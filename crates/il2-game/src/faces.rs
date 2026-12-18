//! Pilot faces and nose art (`GUIAirArming` Pilot and Noseart, docs/behavior/arming.md): the
//! 8-bit palette pictures of the install's `PaintSchemes/Pilots` (256×256) and
//! `PaintSchemes/Noseart` (256×512), the pilot's choices, and the textures they become.

use il2_render::render::Image;
use std::path::Path;

/// An uncompressed 8-bit palette BMP: size, palette (RGB) and indices, rows from the top.
pub struct Bmp8 {
    pub width: u32,
    pub height: u32,
    pub palette: Vec<[u8; 3]>,
    pub pixels: Vec<u8>,
}

impl Bmp8 {
    pub fn parse(d: &[u8]) -> Option<Bmp8> {
        let u16_at = |o: usize| Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?));
        let u32_at = |o: usize| Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?));
        if d.get(0..2)? != b"BM" {
            return None;
        }
        let data = u32_at(10)? as usize;
        let header = u32_at(14)? as usize;
        let width = u32_at(18)? as i32;
        let height = u32_at(22)? as i32;
        if u16_at(28)? != 8 || u32_at(30)? != 0 || width <= 0 || height == 0 {
            return None;
        }
        let used = match u32_at(46)? {
            0 => 256,
            n => n.min(256) as usize,
        };
        let pal_at = 14 + header;
        let palette = (0..256)
            .map(|i| {
                if i < used {
                    d.get(pal_at + i * 4..pal_at + i * 4 + 3)
                        .map_or([0; 3], |c| [c[2], c[1], c[0]])
                } else {
                    [0; 3]
                }
            })
            .collect();
        let (w, h) = (width as usize, height.unsigned_abs() as usize);
        let stride = (w + 3) & !3;
        let mut pixels = Vec::with_capacity(w * h);
        for row in 0..h {
            // Stored bottom-up unless the height is negative.
            let src = if height > 0 { h - 1 - row } else { row };
            let at = data + src * stride;
            pixels.extend_from_slice(d.get(at..at + w)?);
        }
        Some(Bmp8 {
            width: w as u32,
            height: h as u32,
            palette,
            pixels,
        })
    }

    fn colour(&self, i: u8) -> [u8; 3] {
        self.palette[i as usize]
    }
}

/// An uncompressed 8-bit BMP's size, from its header alone.
fn header_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut h = [0u8; 34];
    std::fs::File::open(path).ok()?.read_exact(&mut h).ok()?;
    let u16_at = |o: usize| u16::from_le_bytes([h[o], h[o + 1]]);
    let i32_at = |o: usize| i32::from_le_bytes([h[o], h[o + 1], h[o + 2], h[o + 3]]);
    (&h[0..2] == b"BM" && u16_at(28) == 8 && i32_at(30) == 0 && i32_at(18) > 0)
        .then(|| (i32_at(18) as u32, i32_at(22).unsigned_abs()))
}

fn pictures(root: &Path, dir: &str, size: (u32, u32)) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(root.join("PaintSchemes").join(dir)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().ends_with(".bmp") && n.len() <= 122)
        .filter(|n| header_size(&root.join("PaintSchemes").join(dir).join(n)) == Some(size))
        .collect();
    out.sort();
    out
}

/// The faces offered (`fillPilots`): 8-bit palette 256×256 pictures, by name.
pub fn faces(root: &Path) -> Vec<String> {
    pictures(root, "Pilots", (256, 256))
}

/// The nose art offered (`fillNoseart`): 8-bit palette 256×512 pictures, by name.
pub fn nose_arts(root: &Path) -> Vec<String> {
    pictures(root, "Noseart", (256, 512))
}

fn read(root: &Path, dir: &str, file: &str) -> Option<Bmp8> {
    Bmp8::parse(&std::fs::read(root.join("PaintSchemes").join(dir).join(file)).ok()?)
}

/// A face as the `Pilot1` material's texture (`BMP8PalToTGA3`: its colours, opaque).
pub fn face_texture(root: &Path, file: &str) -> Option<Image> {
    let b = read(root, "Pilots", file)?;
    let rgba = b
        .pixels
        .iter()
        .flat_map(|&i| {
            let c = b.colour(i);
            [c[0], c[1], c[2], 255]
        })
        .collect();
    Some(Image {
        width: b.width,
        height: b.height,
        rgba,
    })
}

/// Nose art as the `Overlay9` (top half) and `OverlayA` (bottom half) textures
/// (`BMP8PalTo2TGA4`): the palette index of the pixel in the first column of the second row
/// from the bottom is the background, see-through; everything else is opaque.
pub fn nose_art_textures(b: &Bmp8) -> Option<(Image, Image)> {
    let (w, h) = (b.width as usize, b.height as usize);
    if h != 2 * w || h < 2 {
        return None;
    }
    let key = b.pixels[(h - 2) * w];
    let rgba: Vec<u8> = b
        .pixels
        .iter()
        .flat_map(|&i| {
            let c = b.colour(i);
            [c[0], c[1], c[2], if i == key { 0 } else { 255 }]
        })
        .collect();
    let half = w * (h / 2) * 4;
    let img = |px: &[u8]| Image {
        width: w as u32,
        height: (h / 2) as u32,
        rgba: px.to_vec(),
    };
    Some((img(&rgba[..half]), img(&rgba[half..])))
}

pub fn nose_art(root: &Path, file: &str) -> Option<(Image, Image)> {
    nose_art_textures(&read(root, "Noseart", file)?)
}

/// Whether aircraft `class` may wear nose art (`selectNoseart`): its class says `noseart 1`,
/// and its regiment's country is the US.
pub fn nose_art_allowed(classes: &il2_data::Classes, class: &str, country: Option<&str>) -> bool {
    let props = classes.class_properties(&format!(
        "com.maddox.il2.objects.{}",
        class.trim_start_matches("com.maddox.il2.objects.")
    ));
    matches!(props.get("noseart"), Some(il2_data::anim::Value::Num(n)) if *n == 1.0)
        && country == Some("us")
}

/// The pilot's choices: one face for every aircraft (`UserCfg.netPilot`) and nose art per
/// aircraft type (`UserCfg.getNoseart`), in `looks.ini` of the pilot's folder (`pilot=<file>`,
/// `<air.ini key>=<file>`).
pub mod chosen {
    use std::path::Path;

    const FILE: &str = "looks.ini";

    fn lines(dir: &Path) -> Vec<(String, String)> {
        std::fs::read_to_string(dir.join(FILE))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                Some((k.trim().to_owned(), v.trim().to_owned()))
            })
            .collect()
    }

    fn get(dir: &Path, key: &str) -> Option<String> {
        lines(dir)
            .into_iter()
            .find(|(k, v)| k.eq_ignore_ascii_case(key) && !v.is_empty())
            .map(|(_, v)| v)
    }

    fn set(dir: &Path, key: &str, value: Option<&str>) {
        let mut all: Vec<(String, String)> = lines(dir)
            .into_iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case(key))
            .collect();
        if let Some(v) = value {
            all.push((key.to_owned(), v.to_owned()));
        }
        let text: String = all.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(FILE), text);
    }

    pub fn face(dir: &Path) -> Option<String> {
        get(dir, "pilot")
    }

    pub fn set_face(dir: &Path, file: Option<&str>) {
        set(dir, "pilot", file);
    }

    pub fn nose_art(dir: &Path, air: &str) -> Option<String> {
        get(dir, &format!("noseart.{air}"))
    }

    pub fn set_nose_art(dir: &Path, air: &str, file: Option<&str>) {
        set(dir, &format!("noseart.{air}"), file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hand-made 8-bit BMP, bottom-up, with the given palette and rows (top first).
    fn bmp(w: usize, rows: &[Vec<u8>], palette: &[[u8; 3]]) -> Vec<u8> {
        let h = rows.len();
        let stride = (w + 3) & !3;
        let data = 14 + 40 + 256 * 4;
        let mut d = vec![0u8; data + stride * h];
        d[0..2].copy_from_slice(b"BM");
        d[10..14].copy_from_slice(&(data as u32).to_le_bytes());
        d[14..18].copy_from_slice(&40u32.to_le_bytes());
        d[18..22].copy_from_slice(&(w as u32).to_le_bytes());
        d[22..26].copy_from_slice(&(h as u32).to_le_bytes());
        d[26..28].copy_from_slice(&1u16.to_le_bytes());
        d[28..30].copy_from_slice(&8u16.to_le_bytes());
        for (i, c) in palette.iter().enumerate() {
            let o = 54 + i * 4;
            d[o..o + 3].copy_from_slice(&[c[2], c[1], c[0]]);
        }
        for (r, row) in rows.iter().enumerate() {
            let o = data + (h - 1 - r) * stride;
            d[o..o + w].copy_from_slice(row);
        }
        d
    }

    #[test]
    fn rows_come_out_top_first() {
        let d = bmp(2, &[vec![1, 2], vec![3, 4]], &[[0; 3], [10, 20, 30]]);
        let b = Bmp8::parse(&d).unwrap();
        assert_eq!((b.width, b.height), (2, 2));
        assert_eq!(b.pixels, vec![1, 2, 3, 4]);
        assert_eq!(b.palette[1], [10, 20, 30]);
    }

    #[test]
    fn nose_art_keys_out_its_background_and_splits_in_two() {
        // 2×4: background index 5 (grey); the key is read at column 0 of row 2 (from the top).
        let pal = {
            let mut p = vec![[0u8; 3]; 6];
            p[5] = [129, 129, 129];
            p[1] = [255, 0, 0];
            p
        };
        let rows = vec![vec![1, 5], vec![5, 5], vec![5, 1], vec![1, 1]];
        let b = Bmp8::parse(&bmp(2, &rows, &pal)).unwrap();
        let (top, bottom) = nose_art_textures(&b).unwrap();
        assert_eq!((top.width, top.height), (2, 2));
        assert_eq!(&top.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(top.rgba[7], 0);
        assert_eq!(&bottom.rgba[4..8], &[255, 0, 0, 255]);
        assert_eq!(bottom.rgba[3], 0);
        // Not twice as tall as wide: no nose art.
        let sq = Bmp8::parse(&bmp(2, &rows[..2], &pal)).unwrap();
        assert!(nose_art_textures(&sq).is_none());
    }

    #[test]
    fn choices_are_kept() {
        let dir = std::env::temp_dir().join(format!("looks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(chosen::face(&dir), None);
        chosen::set_face(&dir, Some("De_01.bmp"));
        chosen::set_nose_art(&dir, "P-51D-20NA", Some("Bang_Bang.bmp"));
        assert_eq!(chosen::face(&dir).as_deref(), Some("De_01.bmp"));
        assert_eq!(
            chosen::nose_art(&dir, "p-51d-20na").as_deref(),
            Some("Bang_Bang.bmp")
        );
        chosen::set_face(&dir, None);
        assert_eq!(chosen::face(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The player's aircraft's swapped materials (`Mission.prepareSkinInWing` for the player): the
/// pilot's face on `pilot1`, and on aircraft that may wear it the nose art chosen for the type
/// on `overlay9` / `overlaya`. `wing` names the player's flight (its regiment gives the
/// country).
pub fn player_swap(
    vfs: &il2_vfs::Vfs,
    classes: &il2_data::Classes,
    class: &str,
    wing: Option<&str>,
) -> std::collections::HashMap<String, Image> {
    let mut out = std::collections::HashMap::new();
    let dir = crate::pilots::pilot_dir();
    let root = vfs.root();
    if let Some(img) = chosen::face(&dir).and_then(|f| face_texture(root, &f)) {
        out.insert("pilot1".to_owned(), img);
    }
    let country = wing
        .map(|w| &w[..w.len().saturating_sub(2)])
        .and_then(|r| il2_data::markings::Regiment::load(vfs, r))
        .map(|r| r.country);
    let allowed = nose_art_allowed(classes, class, country.as_deref());
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!(
            "looks: face {:?}, country {country:?}, nose art allowed {allowed}",
            chosen::face(&dir)
        );
    }
    if !allowed {
        return out;
    }
    let art = crate::skins::key_of(vfs, class)
        .and_then(|k| chosen::nose_art(&dir, &k))
        .and_then(|f| nose_art(root, &f));
    if let Some((top, bottom)) = art {
        out.insert("overlay9".to_owned(), top);
        out.insert("overlaya".to_owned(), bottom);
    }
    out
}
