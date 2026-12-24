//! `il2 export-aircraft`: writes the install's aircraft models as binary glTF (`.glb`) plus an
//! `index.json`, for engines that can show the models of a user's own install (for example
//! Plane Game 2's model import). The output is derived from the user's game files and must stay
//! on their computer; it is never part of this repository.
//!
//! Per aircraft: the main hierarchical mesh (`hier.him`), level 0 of every LOD group, one glTF
//! node per hierarchy node with its local transform and name (so a viewer can spin `Prop*` or
//! move `Aroone*`), textures as embedded PNG, and the materials' alpha test/blend/unlit flags.
//! A root node converts the game's axes (X forward, Y left, Z up) to glTF's (−Z forward, +Y up,
//! +X right).

use glam::{Mat4, Vec3};
use il2_render::render::{BlendMode, Image, MeshData};
use il2_render::scene::Loader;
use il2_vfs::Vfs;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// Game axes → glTF axes: forward X → −Z, left Y → −X, up Z → +Y.
pub fn axis_conversion() -> Mat4 {
    Mat4::from_cols(
        glam::Vec4::new(0.0, 0.0, -1.0, 0.0),
        glam::Vec4::new(-1.0, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 1.0, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, 0.0, 1.0),
    )
}

/// JSON string literal.
fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(v: f32) -> String {
    if v.is_finite() {
        let s = format!("{v}");
        if s.contains(['.', 'e']) {
            s
        } else {
            format!("{s}.0")
        }
    } else {
        "0.0".into()
    }
}

fn mat(m: &Mat4) -> String {
    let c = m.to_cols_array();
    format!(
        "[{}]",
        c.iter().map(|v| num(*v)).collect::<Vec<_>>().join(",")
    )
}

#[derive(Default)]
struct Bin {
    data: Vec<u8>,
    views: Vec<String>,
}

impl Bin {
    /// Appends `bytes` (4-byte aligned) as a buffer view; returns its index.
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let off = self.data.len();
        self.data.extend_from_slice(bytes);
        let t = target
            .map(|t| format!(",\"target\":{t}"))
            .unwrap_or_default();
        self.views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{off},\"byteLength\":{}{t}}}",
            bytes.len()
        ));
        self.views.len() - 1
    }
}

/// Key of a glTF material: texture and the batch's material flags.
#[derive(Clone, Copy, PartialEq)]
struct MatKey {
    texture: usize,
    cutoff: f32,
    blend: BlendMode,
    unlit: bool,
    /// Decals drawn with a depth offset in the game (`tfDepthOffset`): glTF has no polygon
    /// offset, so these surfaces are lifted off the skin along their normals instead.
    decal: bool,
}

/// How far decal surfaces are lifted (m): enough to win the depth test at combat distances.
const DECAL_LIFT: f32 = 0.004;

/// Builds a `.glb` from loaded mesh data and its node tree. `names`/`parents` come from the
/// hierarchy (`Rig`); `mesh.node_init` holds each node's rest transform in model space.
pub fn build_glb(
    mesh: &MeshData,
    images: &[Image],
    names: &[String],
    parents: &[Option<usize>],
) -> Result<Vec<u8>, String> {
    let n_nodes = names.len().max(1);
    let world = |i: usize| mesh.node_init.get(i).copied().unwrap_or(Mat4::IDENTITY);
    // Primitives per node: (node, material) -> triangle list of global vertex indices.
    let mut mats: Vec<MatKey> = Vec::new();
    let mut prims: BTreeMap<(usize, usize), Vec<u32>> = BTreeMap::new();
    for b in &mesh.batches {
        if let Some((_, level)) = b.lod {
            if level != 0 {
                continue;
            }
        }
        let key = MatKey {
            texture: b.texture,
            cutoff: b.alpha_cutoff,
            blend: b.blend,
            unlit: b.unlit,
            decal: b.depth_offset,
        };
        let m = match mats.iter().position(|k| *k == key) {
            Some(i) => i,
            None => {
                mats.push(key);
                mats.len() - 1
            }
        };
        let idx = &mesh.indices[b.first as usize..(b.first + b.count) as usize];
        for tri in idx.chunks_exact(3) {
            let node = mesh.vertices[tri[0] as usize].node as usize;
            prims
                .entry((node.min(n_nodes - 1), m))
                .or_default()
                .extend_from_slice(tri);
        }
    }
    let mut bin = Bin::default();
    let mut accessors: Vec<String> = Vec::new();
    let mut meshes: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for ((node, m), tris) in &prims {
        // Compact the vertices this primitive uses.
        let mut remap: BTreeMap<u32, u32> = BTreeMap::new();
        let mut pos = Vec::new();
        let mut nrm = Vec::new();
        let mut uv = Vec::new();
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        let mut index_bytes = Vec::with_capacity(tris.len() * 4);
        for &g in tris {
            let next = remap.len() as u32;
            let lift = if mats[*m].decal { DECAL_LIFT } else { 0.0 };
            let local = *remap.entry(g).or_insert_with(|| {
                let v = &mesh.vertices[g as usize];
                let p = Vec3::from(v.pos) + Vec3::from(v.normal).normalize_or_zero() * lift;
                lo = lo.min(p);
                hi = hi.max(p);
                pos.extend(p.to_array().iter().flat_map(|f| f.to_le_bytes()));
                let n = Vec3::from(v.normal).normalize_or_zero();
                nrm.extend(n.to_array().iter().flat_map(|f| f.to_le_bytes()));
                uv.extend(v.uv.iter().flat_map(|f| f.to_le_bytes()));
                next
            });
            index_bytes.extend(local.to_le_bytes());
        }
        let count = remap.len();
        let vp = bin.view(&pos, Some(34962));
        accessors.push(format!(
            "{{\"bufferView\":{vp},\"componentType\":5126,\"count\":{count},\"type\":\"VEC3\",\"min\":[{},{},{}],\"max\":[{},{},{}]}}",
            num(lo.x), num(lo.y), num(lo.z), num(hi.x), num(hi.y), num(hi.z)
        ));
        let a_pos = accessors.len() - 1;
        let vn = bin.view(&nrm, Some(34962));
        accessors.push(format!(
            "{{\"bufferView\":{vn},\"componentType\":5126,\"count\":{count},\"type\":\"VEC3\"}}"
        ));
        let a_nrm = accessors.len() - 1;
        let vu = bin.view(&uv, Some(34962));
        accessors.push(format!(
            "{{\"bufferView\":{vu},\"componentType\":5126,\"count\":{count},\"type\":\"VEC2\"}}"
        ));
        let a_uv = accessors.len() - 1;
        let vi = bin.view(&index_bytes, Some(34963));
        accessors.push(format!(
            "{{\"bufferView\":{vi},\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}",
            tris.len()
        ));
        let a_idx = accessors.len() - 1;
        meshes.entry(*node).or_default().push(format!(
            "{{\"attributes\":{{\"POSITION\":{a_pos},\"NORMAL\":{a_nrm},\"TEXCOORD_0\":{a_uv}}},\"indices\":{a_idx},\"material\":{m}}}"
        ));
    }
    // Textures used by the materials, as PNG.
    let mut tex_index: BTreeMap<usize, usize> = BTreeMap::new();
    let mut images_json = Vec::new();
    for k in &mats {
        if tex_index.contains_key(&k.texture) {
            continue;
        }
        let Some(img) = images.get(k.texture) else {
            continue;
        };
        let mut png = Vec::new();
        let buf = image::RgbaImage::from_raw(img.width, img.height, img.rgba.clone())
            .ok_or("bad texture size")?;
        buf.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let v = bin.view(&png, None);
        images_json.push(format!("{{\"bufferView\":{v},\"mimeType\":\"image/png\"}}"));
        tex_index.insert(k.texture, images_json.len() - 1);
    }
    let materials: Vec<String> = mats
        .iter()
        .map(|k| {
            let tex = tex_index
                .get(&k.texture)
                .map(|t| format!(",\"baseColorTexture\":{{\"index\":{t}}}"))
                .unwrap_or_default();
            let alpha = match k.blend {
                BlendMode::Opaque if k.cutoff > 0.0 => format!(",\"alphaMode\":\"MASK\",\"alphaCutoff\":{}", num(k.cutoff)),
                BlendMode::Opaque => String::new(),
                _ => ",\"alphaMode\":\"BLEND\"".into(),
            };
            let unlit = if k.unlit { ",\"extensions\":{\"KHR_materials_unlit\":{}}" } else { "" };
            format!(
                "{{\"pbrMetallicRoughness\":{{\"metallicFactor\":0.0,\"roughnessFactor\":0.8{tex}}},\"doubleSided\":true{alpha}{unlit}}}"
            )
        })
        .collect();
    // Nodes: 0 = axis root, hierarchy node i = glTF node i + 1, with a local transform.
    let mut mesh_json = Vec::new();
    let mut nodes = vec![String::new(); n_nodes + 1];
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n_nodes + 1];
    for i in 0..n_nodes {
        let parent = parents.get(i).copied().flatten();
        let local = match parent {
            Some(p) => world(p).inverse() * world(i),
            None => world(i),
        };
        children[parent.map_or(0, |p| p + 1)].push(i + 1);
        let mesh_ref = meshes.remove(&i).map(|p| {
            mesh_json.push(format!("{{\"primitives\":[{}]}}", p.join(",")));
            format!(",\"mesh\":{}", mesh_json.len() - 1)
        });
        let name = names.get(i).cloned().unwrap_or_else(|| format!("node{i}"));
        nodes[i + 1] = format!(
            "{{\"name\":{},\"matrix\":{}{}",
            js(&name),
            mat(&local),
            mesh_ref.unwrap_or_default()
        );
    }
    nodes[0] = format!(
        "{{\"name\":\"il2_axes\",\"matrix\":{}",
        mat(&axis_conversion())
    );
    for (i, n) in nodes.iter_mut().enumerate() {
        if !children[i].is_empty() {
            let _ = write!(
                n,
                ",\"children\":[{}]",
                children[i]
                    .iter()
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            );
        }
        n.push('}');
    }
    let samplers = if images_json.is_empty() {
        ""
    } else {
        ",\"samplers\":[{\"magFilter\":9729,\"minFilter\":9987}]"
    };
    let textures: Vec<String> = (0..images_json.len())
        .map(|i| format!("{{\"sampler\":0,\"source\":{i}}}"))
        .collect();
    let uses_unlit = mats.iter().any(|k| k.unlit);
    let ext = if uses_unlit {
        ",\"extensionsUsed\":[\"KHR_materials_unlit\"]"
    } else {
        ""
    };
    while bin.data.len() % 4 != 0 {
        bin.data.push(0);
    }
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"open1946 il2 export-aircraft\"}}{ext},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{}],\"meshes\":[{}],\"materials\":[{}],\"textures\":[{}],\"images\":[{}]{samplers},\"accessors\":[{}],\"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]}}",
        nodes.join(","),
        mesh_json.join(","),
        materials.join(","),
        textures.join(","),
        images_json.join(","),
        accessors.join(","),
        bin.views.join(","),
        bin.data.len()
    );
    let mut j = json.into_bytes();
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    let total = 12 + 8 + j.len() + 8 + bin.data.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((j.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&j);
    out.extend((bin.data.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin.data);
    Ok(out)
}

/// One aircraft in `index.json`.
pub struct Entry {
    pub class: String,
    pub key: String,
    pub name: String,
    pub army: u8,
    pub nation: String,
    pub flyable: bool,
    pub file: String,
    pub nodes: usize,
    pub hooks: Vec<(String, Vec3)>,
}

pub fn index_json(entries: &[Entry], game_version: &str) -> String {
    let conv = axis_conversion();
    let rows: Vec<String> = entries
        .iter()
        .map(|e| {
            let hooks: Vec<String> = e
                .hooks
                .iter()
                .map(|(n, p)| {
                    let q = conv.transform_point3(*p);
                    format!("{}:[{},{},{}]", js(n), num(q.x), num(q.y), num(q.z))
                })
                .collect();
            format!(
                "{{\"class\":{},\"key\":{},\"name\":{},\"army\":{},\"nation\":{},\"flyable\":{},\"file\":{},\"nodes\":{},\"hooks\":{{{}}}}}",
                js(&e.class), js(&e.key), js(&e.name), e.army, js(&e.nation), e.flyable, js(&e.file), e.nodes, hooks.join(",")
            )
        })
        .collect();
    format!(
        "{{\"format\":1,\"source\":\"IL-2 Sturmovik 1946 install\",\"game_version\":{},\"axes\":\"glTF: -Z forward, +Y up, +X right, metres\",\"aircraft\":[\n{}\n]}}\n",
        js(game_version),
        rows.join(",\n")
    )
}

/// Exports every aircraft of `air.ini` (or only `only`); flyable ones unless `include_ai`.
pub fn export(
    vfs: &Vfs,
    out: &Path,
    only: &[String],
    include_ai: bool,
) -> Result<(usize, usize), String> {
    let fms = il2_data::FlightModels::open(vfs).map_err(|e| e.to_string())?;
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let air = il2_formats::SectFile::parse(
        &vfs.read("com/maddox/il2/objects/air.ini")
            .map_err(|e| e.to_string())?,
    );
    let names = vfs
        .read("i18n/plane.properties")
        .map(|d| il2_formats::properties::parse(&d))
        .unwrap_or_default();
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut failed = 0;
    let mut seen = std::collections::HashSet::new();
    for (key, v) in air
        .section_ci("AIR")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        let t: Vec<&str> = v.split_whitespace().collect();
        let Some(&class) = t.first() else { continue };
        if !seen.insert(class.to_owned())
            || (!only.is_empty() && !only.iter().any(|o| o.eq_ignore_ascii_case(class)))
        {
            continue;
        }
        let flyable = classes.cockpit(class).is_some();
        if !flyable && !include_ai && only.is_empty() {
            continue;
        }
        // Columns after the class: optional army digit, optional NOINFO, nation, season.
        let army = t.get(1).and_then(|a| a.parse().ok()).unwrap_or(1);
        let rest: Vec<&str> = t
            .iter()
            .skip(1)
            .filter(|s| s.parse::<u8>().is_err() && **s != "NOINFO")
            .copied()
            .collect();
        let nation = rest.first().copied().unwrap_or("").to_owned();
        let season = rest.get(1).map(|s| s.to_ascii_lowercase());
        let result = (|| -> Result<Entry, String> {
            let assets = classes.aircraft(class).ok_or("no class")?;
            let him = assets.meshes.first().ok_or("no mesh")?.clone();
            if std::env::var("IL2_EXPORT_DEBUG").is_ok() {
                eprintln!("meshes {class}: {:?}", assets.meshes);
            }
            let mut loader = Loader::new(vfs);
            loader.season = season.clone();
            loader.fallback_seasons = ["summer", "winter", "desert"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            // Spinning-propeller discs start hidden; viewers swap them in at speed.
            loader.also_hidden = vec!["proprot".into()];
            let mesh = loader.load_hier(&him, false)?;
            for w in &loader.warnings {
                eprintln!("warning {class}: {w}");
            }
            let images = loader.take_images();
            let rig = loader.hier_rig(&him)?;
            let hooks = loader.hier_hooks(&him).unwrap_or_default();
            let glb = build_glb(&mesh, &images, &rig.names, &rig.parents)?;
            let file = format!("{class}.glb");
            std::fs::write(out.join(&file), glb).map_err(|e| e.to_string())?;
            Ok(Entry {
                class: class.to_owned(),
                key: key.clone(),
                name: names.get(key).cloned().unwrap_or_else(|| key.clone()),
                army,
                nation: nation.clone(),
                flyable,
                file,
                nodes: rig.names.len(),
                hooks,
            })
        })();
        match result {
            Ok(e) => {
                println!("exported {} ({})", e.class, e.name);
                entries.push(e);
            }
            Err(e) => {
                failed += 1;
                eprintln!("skipped {class}: {e}");
            }
        }
    }
    let version = vfs
        .read("bldconf.ini")
        .map(|d| {
            String::from_utf8_lossy(&d)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_owned()
        })
        .unwrap_or_default();
    std::fs::write(out.join("index.json"), index_json(&entries, &version))
        .map_err(|e| e.to_string())?;
    Ok((entries.len(), failed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use il2_render::render::{Batch, Vertex};

    fn tri_mesh() -> MeshData {
        let v = |x: f32, node: u32| Vertex {
            pos: [x, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            node,
        };
        MeshData {
            vertices: vec![
                v(0.0, 0),
                v(1.0, 0),
                v(0.0, 0),
                v(0.0, 1),
                v(1.0, 1),
                v(1.0, 1),
            ],
            indices: vec![0, 1, 2, 3, 4, 5],
            batches: vec![
                Batch {
                    color: [1.0; 4],
                    double_side: false,
                    clamp: false,
                    first: 0,
                    count: 3,
                    texture: 0,
                    alpha_cutoff: 0.0,
                    blend: BlendMode::Opaque,
                    depth_offset: false,
                    unlit: false,
                    uv: il2_render::render::UV_IDENTITY,
                    lod: None,
                    night: false,
                    reticle: false,
                },
                Batch {
                    color: [1.0; 4],
                    double_side: false,
                    clamp: false,
                    first: 3,
                    count: 3,
                    texture: 0,
                    alpha_cutoff: 0.5,
                    blend: BlendMode::Opaque,
                    depth_offset: false,
                    unlit: true,
                    uv: il2_render::render::UV_IDENTITY,
                    lod: Some((0, 0)),
                    night: false,
                    reticle: false,
                },
            ],
            textures: vec![],
            lod_distances: vec![],
            node_count: 2,
            node_init: vec![
                Mat4::IDENTITY,
                Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)),
            ],
            mirror_texture: None,
        }
    }

    #[test]
    fn writes_a_valid_glb() {
        let img = Image {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        };
        let glb = build_glb(
            &tri_mesh(),
            &[img],
            &["body".into(), "Prop1_D0".into()],
            &[None, Some(0)],
        )
        .unwrap();
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(
            u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize,
            glb.len()
        );
        let jlen = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let json = std::str::from_utf8(&glb[20..20 + jlen]).unwrap();
        assert!(json.contains("\"name\":\"Prop1_D0\""));
        assert!(json.contains("\"alphaMode\":\"MASK\""));
        assert!(json.contains("KHR_materials_unlit"));
        assert!(json.contains("image/png"));
        // Node 2 (Prop1_D0) sits 2 m along +Y of its parent: a local transform.
        assert!(json.contains("0.0,0.0,0.0,1.0,0.0,0.0,0.0,0.0,1.0,0.0,0.0,2.0,0.0,1.0"));
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(js("a\"b\\c\n"), "\"a\\\"b\\\\c\\u000a\"");
    }

    /// `IL2_ROOT=/path/to/game cargo test -p il2-tools -- --ignored`
    #[test]
    #[ignore]
    fn exports_from_an_install() {
        let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
        let out = std::env::temp_dir().join("il2_export_test");
        let (n, failed) = export(&vfs, &out, &["air.BF_109F4".into()], false).unwrap();
        assert_eq!((n, failed), (1, 0));
        let index = std::fs::read_to_string(out.join("index.json")).unwrap();
        assert!(index.contains("\"flyable\":true"));
        assert!(
            std::fs::metadata(out.join("air.BF_109F4.glb"))
                .unwrap()
                .len()
                > 100_000
        );
    }
}
