//! Assembles a playable scene from game data: map terrain, aircraft model and flight model.

use glam::{DQuat, DVec3};
use il2_fm::{Aircraft, ContactKind, GearPoint, Sim};
use il2_formats::map::HeightField;
use il2_formats::SectFile;
use il2_render::scene::Loader;
use il2_render::MeshData;
use il2_vfs::Vfs;

/// Marks the water pixels of `field` from the land-type map and its water slots.
pub fn set_water(field: &mut HeightField, types: &(u32, u32, Vec<u8>), water: &[bool; 32]) {
    if types.0 as usize != field.width || types.1 as usize != field.height {
        eprintln!(
            "land-type map {}x{} differs from the height map {}x{}: no water contact",
            types.0, types.1, field.width, field.height
        );
        return;
    }
    field.water = types.2.iter().map(|&t| water[(t & 31) as usize]).collect();
}

/// A collision hull (`docs/formats/msh.md`, "Collision parts") in node coordinates.
pub struct Hull {
    pub name: String,
    pub verts: Vec<glam::Vec3>,
    pub faces: Vec<[u32; 3]>,
    pub lo: glam::Vec3,
    pub hi: glam::Vec3,
}

/// The collision hulls each node of `him` lists with `CollisionObject`, from its mesh file.
pub fn load_hulls(vfs: &Vfs, him: &str) -> Vec<Vec<Hull>> {
    let Ok(hier) = vfs
        .read(him)
        .map_err(|e| e.to_string())
        .and_then(|d| il2_formats::him::Hier::parse(&d).map_err(|e| e.to_string()))
    else {
        return Vec::new();
    };
    let dir = &him[..him.rfind('/').map_or(0, |i| i + 1)];
    hier.nodes
        .iter()
        .map(|n| {
            let (Some(mesh), false) = (&n.mesh, n.collision_objects.is_empty()) else {
                return Vec::new();
            };
            let Ok(m) = vfs
                .read(&format!("{dir}{mesh}.msh"))
                .map_err(|e| e.to_string())
                .and_then(|d| il2_formats::msh::Mesh::parse(&d).map_err(|e| e.to_string()))
            else {
                return Vec::new();
            };
            n.collision_objects
                .iter()
                .filter_map(|want| {
                    let want = want.trim().trim_start_matches('.');
                    let part = m
                        .collision
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(want))?;
                    let verts: Vec<glam::Vec3> =
                        part.vertices.iter().map(|&v| glam::Vec3::from(v)).collect();
                    let lo = verts
                        .iter()
                        .copied()
                        .fold(glam::Vec3::splat(f32::MAX), glam::Vec3::min);
                    let hi = verts
                        .iter()
                        .copied()
                        .fold(glam::Vec3::splat(f32::MIN), glam::Vec3::max);
                    (!part.faces.is_empty()).then(|| Hull {
                        name: want.to_owned(),
                        verts,
                        faces: part.faces.clone(),
                        lo,
                        hi,
                    })
                })
                .collect()
        })
        .collect()
}

pub struct AircraftAssets {
    /// The aircraft's class (`air.IL_2_1940Early`).
    pub class: String,
    /// The model's hierarchy file.
    pub him: String,
    /// Hook frames in body coordinates (rest pose): gun muzzles, wheel and airframe points, …
    pub hook_frames: Vec<(String, glam::Mat4)>,
    /// Each hook's chunk (the player's aircraft only): wing and fuselage bombs for the
    /// release modes.
    pub hook_chunks: Vec<(String, String)>,
    /// The pilot's cockpit, in body coordinates.
    pub cockpit: Option<crate::cockpit::Cockpit>,
    /// The other crew stations the player may take: gunners (`Classes::cockpits`), in order.
    pub stations: Vec<(il2_data::CockpitInfo, crate::cockpit::Cockpit)>,
    /// The bomb sight's side slip step and limit, degrees, by sight family (docs/behavior/
    /// weapons.md, "Bomb sights").
    pub sight_slip: (f64, f64),
    pub mesh: MeshData,
    pub rig: il2_render::scene::Rig,
    pub tracks: Vec<il2_data::anim::Track>,
    pub fm: Aircraft,
    /// `[Gear] H` and `Pitch` (degrees): parked origin height and attitude.
    pub parked: (f64, f64),
    /// Nodes hidden at the start (`Hidden` in the hierarchy): damage states, caps, …
    pub hidden: Vec<bool>,
    /// The chunk each of `fm.gear`'s contact points belongs to.
    pub gear_chunks: Vec<String>,
    /// Twin-fin layout (`Scheme2a`, `Scheme5`, `Scheme7`).
    pub twin_fin: bool,
    /// Per node: the box around its geometry in node space (for bullet hits).
    pub boxes: Vec<Option<(glam::Vec3, glam::Vec3)>>,
    /// Per node: its collision hulls (`x…` chunk hull, `xx…` internal parts), node space.
    pub hulls: std::sync::Arc<Vec<Vec<Hull>>>,
    /// The chunks holding the fuel tanks and engines (their `_Tank<n>Burn`/`_Engine<n>Smoke`
    /// hooks).
    pub tank_chunks: [Option<String>; 4],
    pub engine_chunks: Vec<Option<String>>,
    /// The class chain when the class has its own `hitBone` damage code.
    pub hit_chain: Option<std::sync::Arc<Vec<il2_data::classfile::ClassFile>>>,
    /// `[Toughness]` per part (`il2_fm::damage::PART_NAMES`), × 10⁻⁴; `NullPart` can't be damaged.
    pub toughness: [f64; 44],
    /// The class implements `TypeFighter`.
    pub fighter: bool,
    /// The class implements `TypeStormovik` (attack aircraft).
    pub stormovik: bool,
    /// The class implements `TypeBomber`.
    pub bomber: bool,
    /// The class implements `TypeTransport`.
    pub transport: bool,
    /// What steers its course autopilot, if it has one (`TypeHasNorden`, `TypePatinAutopilot`),
    /// and whether it has a Patin unit (`AUX1` keys turn its course) or a sight that turns the
    /// autopilot (`TypeBomberAPBombSight`).
    pub course: Course,
    pub patin: bool,
    pub ap_sight: bool,
    /// The class implements `TypeDiveBomber`.
    pub dive_bomber: bool,
    /// Turret arcs (`gunners::Arc`) per turret, when the class defines them.
    pub turret_arcs: Option<Vec<Vec<Vec<bool>>>>,
}

/// Loads the height field of a map's `load.ini`.
pub fn load_heights(vfs: &Vfs, ini_path: &str) -> Result<HeightField, String> {
    let ini = SectFile::parse(&vfs.read(ini_path).map_err(|e| e.to_string())?);
    let dir = &ini_path[..ini_path.rfind('/').map_or(0, |i| i + 1)];
    let h = ini
        .section_ci("MAP")
        .and_then(|s| s.get_ci("HeightMap"))
        .map(|v| v.trim_start_matches(['=', ' ']).trim().to_owned())
        .ok_or("no HeightMap")?;
    let data = vfs.read(&format!("{dir}{h}")).map_err(|e| e.to_string())?;
    let img = image::load_from_memory_with_format(&data, image::ImageFormat::Tga)
        .map_err(|e| e.to_string())?
        .to_luma8();
    let mut field =
        HeightField::from_raw(img.width() as usize, img.height() as usize, img.as_raw());
    field.mask = water_mask(vfs, &ini, dir, field.width, field.height);
    Ok(field)
}

/// The map's water mask (`docs/formats/map.md`, "Water mask"), when it has one.
fn water_mask(
    vfs: &Vfs,
    ini: &SectFile,
    dir: &str,
    w: usize,
    h: usize,
) -> Option<il2_formats::water_mask::WaterMask> {
    let c = ini
        .section_ci("MAP")
        .and_then(|s| s.get_ci("ColorMap"))
        .map(|v| v.trim_start_matches(['=', ' ']).trim().to_owned())?;
    let table = vfs.read(&format!("{dir}{c}_table")).ok()?;
    let data = vfs.read(&format!("{dir}{c}")).ok()?;
    let img = image::load_from_memory_with_format(&data, image::ImageFormat::Tga)
        .ok()?
        .to_luma8();
    let aw = img.width() as usize;
    il2_formats::water_mask::WaterMask::new(&table, aw, img.into_raw(), w, h)
}

/// Wheel contact points (`docs/behavior/gear.md`, "Contact points"): the gear-down hooks when the gear
/// animation moves them, else hook x/y with heights solved from `[Gear] H`/`Pitch`.
fn gear_points(hooks: &[(String, glam::Vec3)], fmd: &SectFile, gear_moves: bool) -> Vec<GearPoint> {
    let num = |k: &str, d: f64| {
        fmd.section_ci("Gear")
            .and_then(|s| s.get_ci(k))
            .and_then(il2_formats::sectfile::atof)
            .map_or(d, f64::from)
    };
    let (h, pitch) = (num("H", 2.0), num("Pitch", 10.0).to_radians());
    let hook = |n: &str| {
        hooks
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(n))
            .map(|(_, p)| *p)
    };
    // `WaterClipList`: two digits per `_ClipNN` point a seaplane floats on, besides its wheel points.
    let floats: Vec<u32> = fmd
        .section_ci("Gear")
        .and_then(|s| s.get_ci("WaterClipList"))
        .map(|v| {
            let v: Vec<char> = v.trim_start_matches(['=', ' ']).trim().chars().collect();
            v.chunks(2)
                .filter_map(|c| c.iter().collect::<String>().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for (name, kind) in [
        ("_ClipLGear", ContactKind::Wheel),
        ("_ClipRGear", ContactKind::Wheel),
        ("_ClipCGear", ContactKind::Castor),
    ] {
        if let Some(p) = hook(name) {
            let x = p.x as f64;
            let z = if gear_moves {
                p.z as f64
            } else {
                // Lowered by the springs' static compression so the parked attitude matches H/Pitch.
                -(h + x * pitch.sin()) / pitch.cos() - il2_fm::sim::GEAR_STATIC_SINK
            };
            out.push(GearPoint {
                pos: DVec3::new(x, p.y as f64, z),
                kind,
                float: true,
            });
        }
    }
    // Airframe collision points: hooks named _Clip followed by digits.
    for (name, p) in hooks {
        if name.len() > 5
            && name[..5].eq_ignore_ascii_case("_clip")
            && name[5..].chars().all(|c| c.is_ascii_digit())
        {
            out.push(GearPoint {
                pos: p.as_dvec3(),
                kind: ContactKind::Body,
                float: floats.contains(&name[5..].parse::<u32>().unwrap_or(u32::MAX)),
            });
        }
    }
    out
}

/// The hooks `gear_points` takes its points from, in the same order.
fn gear_hook_names(hooks: &[(String, glam::Vec3)]) -> Vec<String> {
    let mut out: Vec<String> = ["_ClipLGear", "_ClipRGear", "_ClipCGear"]
        .iter()
        .filter(|n| hooks.iter().any(|(h, _)| h.eq_ignore_ascii_case(n)))
        .map(|n| n.to_string())
        .collect();
    for (name, _) in hooks {
        if name.len() > 5
            && name[..5].eq_ignore_ascii_case("_clip")
            && name[5..].chars().all(|c| c.is_ascii_digit())
        {
            out.push(name.clone());
        }
    }
    out
}

/// Parked origin height and nose-up pitch (degrees) from the wheel points, like the runtime's land
/// pose: the line through the main-wheel mid-point and the third wheel is level; the height is
/// lowered by the springs' sink `m·g/2 700 000`.
fn land_pose(gear: &[GearPoint], mass: f64) -> Option<(f64, f64)> {
    let wheels: Vec<&GearPoint> = gear
        .iter()
        .filter(|g| g.kind == ContactKind::Wheel)
        .collect();
    let c = gear.iter().find(|g| g.kind == ContactKind::Castor)?;
    if wheels.len() < 2 {
        return None;
    }
    let (mx, mz) = (
        (wheels[0].pos.x + wheels[1].pos.x) * 0.5,
        (wheels[0].pos.z + wheels[1].pos.z) * 0.5,
    );
    let (dx, dz) = (mx - c.pos.x, mz - c.pos.z);
    let mut pitch = -dz.atan2(dx).to_degrees();
    if dx < 0.0 {
        pitch += 180.0;
    }
    let h = (dx * c.pos.z - dz * c.pos.x).abs() / dx.hypot(dz).max(1e-6);
    Some((h - mass * 9.80665 / 2_700_000.0, pitch))
}

/// Loads an aircraft by runtime class name (e.g. `air.BF_109G6`).
pub fn load_aircraft(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
) -> Result<AircraftAssets, String> {
    load_aircraft_with(vfs, fms, class, true)
}

/// Like `load_aircraft`; `with_cockpit: false` skips the cockpit (AI aircraft).
pub fn load_aircraft_with(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
    with_cockpit: bool,
) -> Result<AircraftAssets, String> {
    load_aircraft_painted(vfs, fms, class, with_cockpit, &Paint::new(), None, None)
}

/// Paint-scheme materials for the loader (`Loader::paint`).
pub type Paint = std::collections::HashMap<String, (Vec<String>, Vec<[f32; 3]>)>;

/// The markings of plane `index` (from 0) of mission wing `wing` (`USN_VT_9A02`: regiment
/// `USN_VT_9A`, squadron 0, flight 2), from the class's paint scheme in the install
/// (`docs/behavior/markings.md`). Without `numbers` the per-plane numbers are left off (AI
/// aircraft of a class share one model).
pub fn markings(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
    wing: &str,
    index: usize,
    numbers: bool,
) -> Paint {
    let mut out = Paint::new();
    let digits: Vec<i32> = wing
        .chars()
        .rev()
        .take(2)
        .filter_map(|c| c.to_digit(10).map(|d| d as i32))
        .collect();
    let [flight, squadron] = digits[..] else {
        return out;
    };
    let Some(reg) = il2_data::markings::Regiment::load(vfs, &wing[..wing.len() - 2]) else {
        return out;
    };
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    match classes.markings(class, &reg, squadron, flight, flight * 4 + index as i32 + 1) {
        Ok(changes) => {
            for c in changes {
                out.insert(c.material.to_ascii_lowercase(), (c.textures, c.colors));
            }
        }
        Err(e) => eprintln!("markings {class} {wing}: {e}"),
    }
    if !numbers {
        for m in ["overlay1", "overlay2", "overlay3", "overlay4"] {
            out.insert(m.into(), (vec!["null.tga".into()], vec![[1.0; 3]]));
        }
    }
    out
}

/// Like `load_aircraft_with`, with the paint scheme's materials.
pub fn load_aircraft_painted(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
    with_cockpit: bool,
    paint: &Paint,
    skin: Option<&il2_render::render::Image>,
    country: Option<&str>,
) -> Result<AircraftAssets, String> {
    load_aircraft_look(
        vfs,
        fms,
        class,
        with_cockpit,
        paint,
        skin,
        &std::collections::HashMap::new(),
        country,
    )
}

/// The country of flight `wing`'s regiment (`us`, `de`, …).
pub fn country_of(vfs: &Vfs, wing: &str) -> Option<String> {
    let reg = wing.get(..wing.len().checked_sub(2)?)?;
    il2_data::markings::Regiment::load(vfs, reg).map(|r| r.country)
}

/// Like `load_aircraft_painted`, with materials given other pictures (`Loader::swap`: the
/// pilot's face, nose art).
pub fn load_aircraft_look(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
    with_cockpit: bool,
    paint: &Paint,
    skin: Option<&il2_render::render::Image>,
    swap: &std::collections::HashMap<String, il2_render::render::Image>,
    country: Option<&str>,
) -> Result<AircraftAssets, String> {
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let info = classes
        .aircraft(class)
        .ok_or_else(|| format!("aircraft class {class} not found"))?;
    // The country's own model when the class has one (`meshName_<country>`).
    let him = classes
        .mesh_for(class, country)
        .filter(|m| vfs.read(m).is_ok())
        .or_else(|| info.meshes.first().cloned())
        .ok_or("aircraft class names no model")?;
    let fmd_name = info.flight_model.as_str();
    let tracks = classes.animations(class);
    let mut loader = Loader::new(vfs);
    loader.season = Some("summer".into());
    loader.paint = paint.clone();
    loader.skin = skin.cloned();
    loader.swap = swap.clone();
    // Every node is loaded, hidden damage states too; `hidden` says which show at first.
    let mut mesh = loader.load_hier(&him, true)?;
    let rig = loader.hier_rig(&him)?;
    let hidden = il2_formats::him::Hier::parse(&vfs.read(&him).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?
        .nodes
        .iter()
        .map(|n| n.hidden)
        .collect();
    // Wheel hooks are taken with the gear extended (the meshes are modelled retracted).
    let mut assets_for_pose = AircraftAssets {
        class: class.to_owned(),
        him: him.clone(),
        hook_frames: Vec::new(),
        hook_chunks: Vec::new(),
        cockpit: None,
        stations: Vec::new(),
        sight_slip: (1.0, 45.0),
        mesh: MeshData::default(),
        rig: rig.clone(),
        tracks: tracks.clone(),
        fm: Aircraft::empty(),
        parked: (0.0, 0.0),
        hidden: Vec::new(),
        gear_chunks: Vec::new(),
        twin_fin: false,
        boxes: Vec::new(),
        hulls: Default::default(),
        tank_chunks: Default::default(),
        engine_chunks: Vec::new(),
        hit_chain: None,
        toughness: [0.01; 44],
        fighter: false,
        stormovik: false,
        transport: false,
        bomber: false,
        course: Course::None,
        patin: false,
        ap_sight: false,
        dive_bomber: false,
        turret_arcs: None,
    };
    // The arrestor hook's contact point is taken lowered as well.
    let down = pose_rig(
        &assets_for_pose.rig,
        &assets_for_pose.tracks,
        &il2_fm::Inputs {
            gear: 1.0,
            arrestor: 1.0,
            ..Default::default()
        },
        &Readings::default(),
    );
    assets_for_pose.tracks.clear();
    let hooks = loader.hier_hooks_posed(&him, &down)?;
    mesh.textures = loader.take_images();
    let fmd = fms.sect_file(fmd_name).map_err(|e| e.to_string())?;
    let rest = assets_for_pose.rig.pose(&[]);
    let gear_moves = down
        .iter()
        .zip(&rest)
        .any(|(a, b)| !a.abs_diff_eq(*b, 1e-4));
    let from_ini = fmd
        .section_ci("Gear")
        .and_then(|s| s.get_ci("FromIni"))
        .and_then(il2_formats::sectfile::atof)
        .unwrap_or(0.0)
        != 0.0;
    // Use the hooks only if they give a plausible stance: some classes' gear animations import only in
    // part (docs/behavior/gear.md, "Contact points").
    let fmd_pitch = fmd
        .section_ci("Gear")
        .and_then(|s| s.get_ci("Pitch"))
        .and_then(il2_formats::sectfile::atof)
        .map_or(10.0, f64::from);
    let hook_points = gear_points(&hooks, &fmd, true);
    let plausible = land_pose(&hook_points, 0.0).is_some_and(|(_, p)| {
        let nose = hook_points
            .iter()
            .any(|g| g.kind == ContactKind::Castor && g.pos.x > -1.0);
        if nose {
            p.abs() <= 6.0
        } else {
            (3.0..=25.0).contains(&p) && (p - fmd_pitch).abs() <= 4.0
        }
    });
    let use_hooks = gear_moves && !from_ini && plausible;
    let gear = if use_hooks {
        hook_points
    } else {
        gear_points(&hooks, &fmd, false)
    };
    if std::env::var_os("IL2_GEAR").is_some() {
        eprintln!("gear {class}: moves {gear_moves} from_ini {from_ini} plausible {plausible} use_hooks {use_hooks}");
        for g in &gear {
            if g.kind != ContactKind::Body {
                eprintln!("  {:?} {:.2?}", g.kind, g.pos);
            }
        }
    }
    let mut fm = Aircraft::load(
        &fmd,
        |fam| fms.sect_file(&format!("FlightModels/{fam}.emd")).ok(),
        gear,
    )
    .map_err(|e| e.to_string())?;
    fm.arrestor_hook = hooks
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("_ClipAGear"))
        .map(|(_, p)| p.as_dvec3());
    // The runtime picks these rocket burn rates by aircraft class (docs/behavior/engine.md).
    let short = class.rsplit('.').next().unwrap_or(class);
    let lineage = classes.lineage(class);
    let is = |names: &[&str]| lineage.iter().any(|c| names.contains(&c.as_str()));
    let family = |part: &str| lineage.iter().any(|c| c.contains(part));
    let sight_slip = if family("Lotfe") {
        (0.05, 2.0)
    } else if family("Norden") {
        (0.05, 3.0)
    } else if family("OPB2") {
        (0.5, 30.0)
    } else if family("Type90") {
        (0.5, 15.0)
    } else {
        (1.0, 45.0)
    };
    let radiator = if is(&[
        "GLADIATOR",
        "DXXI_DK",
        "DXXI_DU",
        "DXXI_SARJA3_EARLY",
        "DXXI_SARJA3_LATE",
        "DXXI_SARJA3_SARVANTO",
    ]) {
        il2_fm::engine::RadiatorMode::Closed
    } else if is(&[
        "P_51", "P_38", "YAK_3", "YAK_3P", "YAK_9M", "YAK_9U", "YAK_9UT", "P_63C",
    ]) {
        il2_fm::engine::RadiatorMode::OilThermostat
    } else if is(&["SPITFIRE9", "SPITFIRE8", "SPITFIRE8CLP"]) {
        il2_fm::engine::RadiatorMode::WaterThermostat
    } else {
        il2_fm::engine::RadiatorMode::Governor
    };
    for e in &mut fm.engines {
        e.radiator_mode = radiator;
        e.rocket_burn = match short {
            "BI_1" | "BI_6" => 1.8,
            "MXY_7" => 0.5,
            _ => e.rocket_burn,
        };
    }
    let num = |k: &str, d: f64| {
        fmd.section_ci("Gear")
            .and_then(|s| s.get_ci(k))
            .and_then(il2_formats::sectfile::atof)
            .map_or(d, f64::from)
    };
    let mass = fm.mass_empty + fm.fuel_max + fm.nitro_max;
    let parked = if use_hooks {
        land_pose(&fm.gear, mass)
    } else {
        None
    }
    .unwrap_or((num("H", 2.0), num("Pitch", 10.0)));
    let hook_frames = loader.hier_hook_frames(&him, &rest).unwrap_or_default();
    let hook_chunks = if with_cockpit {
        loader.hier_hook_chunks(&him).unwrap_or_default()
    } else {
        Vec::new()
    };
    let cockpit = with_cockpit
        .then(|| crate::cockpit::Cockpit::load(vfs, &classes, class, &him, paint, skin))
        .flatten();
    let stations = if with_cockpit && cockpit.is_some() {
        classes
            .cockpits(class)
            .into_iter()
            .filter(|c| {
                matches!(
                    c.kind,
                    il2_data::CockpitKind::Gunner
                        | il2_data::CockpitKind::Bombardier
                        | il2_data::CockpitKind::Copilot
                )
            })
            .filter_map(|c| {
                let cp = crate::cockpit::Cockpit::load_class(
                    vfs, &classes, &c.class, &c.him, &him, paint, skin,
                )?;
                Some((c, cp))
            })
            .collect()
    } else {
        Vec::new()
    };
    let owners = loader.hier_hook_owners(&him).unwrap_or_default();
    // Where the tanks and engines sit: the chunks carrying their effect hooks.
    let owner_of = |hook: &str| {
        owners
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(hook))
            .map(|(_, node)| node.clone())
    };
    let tank_chunks: [Option<String>; 4] =
        std::array::from_fn(|i| owner_of(&format!("_Tank{}Burn", i + 1)));
    let engine_chunks: Vec<Option<String>> = (0..fm.engines.len())
        .map(|i| owner_of(&format!("_Engine{}Smoke", i + 1)))
        .collect();
    fm.tank_parts = std::array::from_fn(|i| {
        tank_chunks[i]
            .as_deref()
            .map(il2_fm::damage::part)
            .filter(|&p| p < il2_fm::damage::NULL_PART)
    });
    fm.engine_parts = engine_chunks
        .iter()
        .map(|c| {
            c.as_deref()
                .map(il2_fm::damage::part)
                .filter(|&p| p < il2_fm::damage::NULL_PART)
        })
        .collect();
    fm.scheme1 = is(&["Scheme1"]);
    let gear_chunks = gear_hook_names(&hooks)
        .iter()
        .map(|h| {
            owners
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(h))
                .map_or_else(|| "CF_D0".to_owned(), |(_, node)| node.clone())
        })
        .collect();
    let twin_fin = is(&["Scheme2a", "Scheme5", "Scheme7"]);
    let mut boxes: Vec<Option<(glam::Vec3, glam::Vec3)>> = vec![None; rig.names.len()];
    for v in &mesh.vertices {
        let Some(b) = boxes.get_mut(v.node as usize) else {
            continue;
        };
        let p = glam::Vec3::from(v.pos);
        *b = Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
    }
    let mut toughness = [0.01; 44];
    for (i, part) in il2_fm::damage::PART_NAMES.iter().enumerate() {
        let v = fmd
            .get("Toughness", part)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(100.0);
        toughness[i] = v * 1e-4;
    }
    toughness[43] = f64::INFINITY;
    let hulls = std::sync::Arc::new(load_hulls(vfs, &him));
    Ok(AircraftAssets {
        class: class.to_owned(),
        him,
        hook_frames,
        hook_chunks,
        cockpit,
        stations,
        sight_slip,
        mesh,
        rig,
        tracks,
        fm,
        parked,
        hidden,
        gear_chunks,
        twin_fin,
        boxes,
        hulls,
        tank_chunks,
        engine_chunks,
        hit_chain: {
            let chain = classes.class_chain(class);
            il2_data::anim::has_hit_bone(&chain).then(|| std::sync::Arc::new(chain))
        },
        toughness,
        fighter: classes.interfaces(class).iter().any(|i| i == "TypeFighter"),
        stormovik: classes
            .interfaces(class)
            .iter()
            .any(|i| i == "TypeStormovik"),
        bomber: classes.interfaces(class).iter().any(|i| i == "TypeBomber"),
        transport: classes
            .interfaces(class)
            .iter()
            .any(|i| i == "TypeTransport"),
        course: Course::of(&classes, class),
        patin: classes
            .interfaces(class)
            .iter()
            .any(|i| i == "TypePatinAutopilot"),
        ap_sight: classes
            .interfaces(class)
            .iter()
            .any(|i| i == "TypeBomberAPBombSight"),
        dive_bomber: classes
            .interfaces(class)
            .iter()
            .any(|i| i == "TypeDiveBomber"),
        turret_arcs: {
            let turrets = classes
                .aircraft_weapons(class)
                .map(|w| {
                    w.triggers
                        .iter()
                        .filter(|&&t| t >= 10)
                        .map(|&t| (t - 9) as usize)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            (turrets > 0)
                .then(|| classes.turret_limits(class, turrets))
                .flatten()
        },
    })
}

/// Node transforms for the current control positions (`docs/behavior/animation.md`).
pub fn pose(a: &AircraftAssets, sim: &il2_fm::Sim) -> Vec<glam::Mat4> {
    pose_rig(&a.rig, &a.tracks, &sim.ct, &Readings::of(sim))
}

/// Animated values that are not control positions.
#[derive(Clone, Copy, Debug, Default)]
pub struct Readings {
    /// Nose or tail wheel steering, degrees.
    pub steering: f64,
    /// Deepest wheel sinking, metres.
    pub wheel_sink: f64,
    /// First engine's radiator flaps, 0 .. 1.
    pub radiator: f64,
}

impl Readings {
    pub fn of(sim: &il2_fm::Sim) -> Self {
        Readings {
            steering: sim.gear.steer_angle,
            wheel_sink: sim.gear.sinking.iter().copied().fold(0.0, f64::max),
            radiator: sim.engines.first().map_or(0.0, |e| e.radiator),
        }
    }
}

pub fn pose_rig(
    rig: &il2_render::scene::Rig,
    tracks: &[il2_data::anim::Track],
    ct: &il2_fm::Inputs,
    r: &Readings,
) -> Vec<glam::Mat4> {
    use il2_data::anim::Channel;
    let mut motion: Vec<Option<il2_render::scene::NodeMotion>> = vec![None; rig.names.len()];
    // Parts the class code hides at this position (`chunkVisible(…, false)`).
    let mut hidden = vec![false; rig.names.len()];
    for t in tracks {
        let x = match t.channel {
            Channel::Rudder => ct.rudder,
            Channel::Elevator => ct.elevator,
            Channel::Aileron => ct.aileron,
            Channel::Flaps => ct.flaps,
            Channel::Gear => ct.gear,
            Channel::Arrestor => ct.arrestor,
            Channel::WingFold => ct.wing_fold,
            Channel::BayDoor => ct.bay_door,
            Channel::AirBrake => ct.airbrake,
            Channel::Canopy => ct.canopy,
            Channel::Steering => r.steering,
            Channel::WheelSink => r.wheel_sink,
            Channel::Radiator => r.radiator,
        } as f32;
        for (name, st) in t.eval(x) {
            if let Some(i) = rig.find(name) {
                motion[i] = Some(il2_render::scene::NodeMotion {
                    angles: st.angles,
                    offset: st.offset,
                });
                if let Some(v) = st.visible {
                    hidden[i] = !v;
                }
            }
        }
    }
    let mut out = rig.pose(&motion);
    // Hiding a part hides only its own mesh; its children were placed above.
    for (m, h) in out.iter_mut().zip(hidden) {
        if h {
            *m = glam::Mat4::ZERO;
        }
    }
    out
}

/// A parked aircraft for static display: model, gear-down node transforms, origin height above the
/// ground and nose-up pitch in degrees (`docs/formats/mission.md`, "Static aircraft").
pub struct Parked {
    pub him: String,
    pub nodes: Vec<glam::Mat4>,
    pub height: f32,
    pub pitch: f32,
}

pub fn parked_model(vfs: &Vfs, fms: &il2_data::FlightModels, class: &str) -> Option<Parked> {
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let info = classes.aircraft(class)?;
    let him = info.meshes.first()?.clone();
    let loader = Loader::new(vfs);
    let rig = loader.hier_rig(&him).ok()?;
    let nodes = pose_rig(
        &rig,
        &classes.animations(class),
        &il2_fm::Inputs {
            gear: 1.0,
            ..Default::default()
        },
        &Readings::default(),
    );
    let hooks = loader.hier_hooks_posed(&him, &nodes).ok()?;
    let hook = |n: &str| {
        hooks
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(n))
            .map(|(_, p)| *p)
    };
    let fmd = fms.sect_file(&info.flight_model).ok();
    // Without a decoded gear animation the hooks stay retracted; use the flight model's figures.
    let rest = rig.pose(&[]);
    let gear_moves = nodes
        .iter()
        .zip(&rest)
        .any(|(a, b)| !a.abs_diff_eq(*b, 1e-4));
    let from_ini = !gear_moves
        || fmd
            .as_ref()
            .and_then(|f| f.section_ci("Gear")?.get_ci("FromIni"))
            .and_then(il2_formats::sectfile::atof)
            .unwrap_or(0.0)
            != 0.0;
    let (height, pitch) = match (hook("_ClipLGear"), hook("_ClipRGear"), hook("_ClipCGear")) {
        (Some(l), Some(r), Some(c)) if !from_ini => {
            let (mx, mz) = ((l.x + r.x) * 0.5, (l.z + r.z) * 0.5);
            let (dx, dz) = (mx - c.x, mz - c.z);
            let mut pitch = -dz.atan2(dx).to_degrees();
            if dx < 0.0 {
                pitch += 180.0;
            }
            // Distance from the origin to the line through the main and tail wheels.
            let height = (dx * c.z - dz * c.x).abs() / dx.hypot(dz).max(1e-6);
            (height, pitch)
        }
        _ => {
            let num = |k: &str| {
                fmd.as_ref()
                    .and_then(|f| f.section_ci("Gear")?.get_ci(k))
                    .and_then(il2_formats::sectfile::atof)
                    .unwrap_or(-0.5)
            };
            (num("H"), num("Pitch"))
        }
    };
    Some(Parked {
        him,
        nodes,
        height,
        pitch,
    })
}

/// Runway ends of a map (from the `.static` files listed in its `load.ini`).
pub fn load_runways(vfs: &Vfs, ini_path: &str) -> Vec<il2_formats::statics::Placed> {
    let Ok(d) = vfs.read(ini_path) else {
        return Vec::new();
    };
    let ini = SectFile::parse(&d);
    let dir = &ini_path[..ini_path.rfind('/').map_or(0, |i| i + 1)];
    let mut out = Vec::new();
    for (name, _) in ini
        .section_ci("static")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        if let Some(st) = vfs
            .read(&format!("{dir}{name}"))
            .ok()
            .and_then(|d| il2_formats::statics::Statics::parse(&d).ok())
        {
            out.extend(st.runway_ends().cloned());
        }
    }
    out
}

/// The map's bridges in mission numbering (`Bridge<index>`, every static file's records in
/// turn): the world position of each one's middle (`docs/formats/static.md`, "Bridges").
pub fn load_bridges(vfs: &Vfs, ini_path: &str) -> Vec<(f64, f64)> {
    let Ok(d) = vfs.read(ini_path) else {
        return Vec::new();
    };
    let ini = SectFile::parse(&d);
    let dir = &ini_path[..ini_path.rfind('/').map_or(0, |i| i + 1)];
    // Pixel rows count from the north edge: the height map's height.
    let hmap = ini
        .section_ci("MAP")
        .and_then(|s| s.get_ci("HeightMap"))
        .map(|v| v.trim_start_matches(['=', ' ']).trim().to_owned())
        .unwrap_or_default();
    let Some(rows) = vfs
        .read(&format!("{dir}{hmap}"))
        .ok()
        .filter(|h| h.len() >= 18)
        .map(|h| u16::from_le_bytes([h[14], h[15]]) as f64)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, _) in ini
        .section_ci("static")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        if let Some(st) = vfs
            .read(&format!("{dir}{name}"))
            .ok()
            .and_then(|d| il2_formats::statics::Statics::parse(&d).ok())
        {
            for b in &st.bridges {
                let px = (b.begin.0 + b.end.0) as f64 / 2.0 + 0.5;
                let py = (b.begin.1 + b.end.1) as f64 / 2.0 + 0.5;
                out.push((px * 200.0, (rows - 1.0 - py) * 200.0));
            }
        }
    }
    out
}

fn forward(yaw_deg: f32) -> (f64, f64) {
    let r = (yaw_deg as f64).rem_euclid(360.0).to_radians();
    (r.cos(), -r.sin())
}

/// Takeoff position for a waypoint (`docs/formats/static.md`, "Runways and takeoff"):
/// returns position on the ground and heading (radians, counter-clockwise from east).
/// `AirportStatic.nearestRunway`: the runway end nearest a point (within 15 km), as position
/// and outward heading (radians, counter-clockwise from east).
pub fn nearest_runway_end(
    ends: &[il2_formats::statics::Placed],
    x: f64,
    y: f64,
) -> Option<(f64, f64, f64)> {
    let near = ends
        .iter()
        .min_by(|a, b| {
            let da = (a.x as f64 - x).hypot(a.y as f64 - y);
            let db = (b.x as f64 - x).hypot(b.y as f64 - y);
            da.total_cmp(&db)
        })
        .filter(|e| (e.x as f64 - x).hypot(e.y as f64 - y) <= 15_000.0)?;
    let (fx, fy) = forward(near.yaw);
    Some((near.x as f64, near.y as f64, fy.atan2(fx)))
}

pub fn takeoff_spot(
    ends: &[il2_formats::statics::Placed],
    x: f64,
    y: f64,
) -> Option<(f64, f64, f64)> {
    let near = ends
        .iter()
        .min_by(|a, b| {
            let da = (a.x as f64 - x).hypot(a.y as f64 - y);
            let db = (b.x as f64 - x).hypot(b.y as f64 - y);
            da.total_cmp(&db)
        })
        .filter(|e| (e.x as f64 - x).hypot(e.y as f64 - y) <= 15_000.0)?;
    let (fx, fy) = forward(near.yaw);
    let opposite = ends.iter().find(|b| {
        let (dx, dy) = (b.x as f64 - near.x as f64, b.y as f64 - near.y as f64);
        let along = dx * fx + dy * fy;
        let side = -dx * fy + dy * fx;
        let (bx, by) = forward(b.yaw);
        side.abs() < 15.0 && along < -800.0 && along > -2500.0 && bx * fx + by * fy < -0.9
    });
    let d = opposite.map_or(1000.0, |b| {
        (b.x as f64 - near.x as f64).hypot(b.y as f64 - near.y as f64)
    });
    Some((near.x as f64 - d * fx, near.y as f64 - d * fy, fy.atan2(fx)))
}

/// The parked aircraft a flight's `i`-th aircraft starts in place of (`spawnN`): only for the
/// taxi-out take-offs (`TAKEOFF_004`, `_005`), which OpenIL2 can drive from there.
pub fn static_start(
    wing: &il2_formats::mission::Wing,
    i: usize,
) -> Option<&(String, f64, f64, f64)> {
    let w0 = wing.waypoints.first()?;
    if !w0.kind.starts_with("TAKEOFF") || !matches!(w0.subtype(), 4 | 5) {
        return None;
    }
    wing.spawns.get(i)?.as_ref()
}

/// Where a flight's `i`-th aircraft stands for a pair or line take-off (`TAKEOFF_002`,
/// `_003`, and `_004`, which lines up the same way at its parking place before taxiing out;
/// `Wing.setonpair`, `setonline`): the leader on the first waypoint facing the second,
/// the others by the take-off spacing (the `TRIGGERS` line's third number, metres). Pairs: the
/// second to the right, the third behind the leader, the fourth behind the second (diagonal
/// `√2·spacing`); lines: each one `spacing` further to the right. `None` for other take-offs.
pub fn formed_takeoff(way: &[il2_formats::mission::Waypoint], i: usize) -> Option<(f64, f64, f64)> {
    let w0 = way.first()?;
    let kind = w0.subtype();
    if !(2..=4).contains(&kind) {
        return None;
    }
    let heading = way
        .get(1)
        .map_or(0.0, |w1| (w1.y - w0.y).atan2(w1.x - w0.x));
    let s = w0.extra(2);
    let right = -std::f64::consts::FRAC_PI_2;
    let (angle, d) = if kind == 2 {
        match i {
            1 => (heading + right, s),
            2 => (heading + std::f64::consts::PI, s),
            3 => (
                heading - 0.75 * std::f64::consts::PI,
                std::f64::consts::SQRT_2 * s,
            ),
            _ => (heading, 0.0),
        }
    } else {
        (heading + right, s * i as f64)
    };
    Some((w0.x + d * angle.cos(), w0.y + d * angle.sin(), heading))
}

/// Parks the aircraft on the ground at a takeoff spot, at its `[Gear] H`/`Pitch` attitude.
pub fn spawn_on_ground(
    ac: Aircraft,
    field: &HeightField,
    x: f64,
    y: f64,
    heading: f64,
    h: f64,
    pitch_deg: f64,
) -> Sim {
    let z = field.height_at(x, y) + h;
    let ori = DQuat::from_rotation_z(heading) * DQuat::from_rotation_y(-pitch_deg.to_radians());
    let mut sim = Sim::new(ac, DVec3::new(x, y, z), ori, 0.0);
    sim.set_engines_idle(true);
    sim
}

/// Starts airborne at a point, heading towards another.
pub fn spawn_at(ac: Aircraft, pos: DVec3, toward: DVec3, speed: f64) -> Sim {
    let d = toward - pos;
    let heading = d.y.atan2(d.x);
    Sim::new(ac, pos, DQuat::from_rotation_z(heading), speed)
}

/// Starts airborne over the map center, heading north.
pub fn spawn_airborne(ac: Aircraft, field: &HeightField, agl: f64, speed: f64) -> Sim {
    let (x, y) = (field.width as f64 * 100.0, field.height as f64 * 100.0);
    let z = field.height_at(x, y) + agl;
    let heading_north = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
    Sim::new(ac, DVec3::new(x, y, z), heading_north, speed)
}

#[cfg(test)]
mod bridge_tests {
    /// Original missions give a bridge objective's position after its name; ours must agree.
    #[test]
    fn bridge_positions_match_original_missions() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let Ok(vfs) = il2_vfs::Vfs::open_install(std::path::Path::new(&root)) else {
            return;
        };
        for (map, i, x, y) in [
            ("Smolensk/load.ini", 88, 156100.0, 90996.0),
            ("Smolensk/load.ini", 188, 59900.0, 35700.0),
            ("Moscow/load.ini", 163, 122400.0, 80800.0),
            ("Kiev/load.ini", 394, 207352.0, 67152.0),
            ("Berlin/load.ini", 147, 97116.0, 10900.0),
            ("Crimea/load.ini", 0, 107300.0, 162700.0),
        ] {
            let b = super::load_bridges(&vfs, &format!("maps/{map}"));
            let near: Vec<usize> = (0..b.len())
                .filter(|&j| (b[j].0 - x).hypot(b[j].1 - y) < 1500.0)
                .collect();
            assert_eq!(near, [i], "{map} Bridge{i}");
        }
    }
}

/// What steers an aircraft's course autopilot (`Controls.update`, `docs/behavior/controls.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Course {
    /// No course autopilot.
    #[default]
    None,
    /// The Norden sight's turn (`SchemeBomberNorden.getBombSightPDI`).
    Norden,
    /// The heading bug: its error over this many degrees is a full turn (the Lotfe 7C's 20, the
    /// Do 335's Patin unit's 30).
    Bug(f64),
    /// Wings level only (the Ju 88's Patin unit, the Ju 88 torpedo bomber's sight).
    Level,
}

impl Course {
    pub fn of(classes: &il2_data::Classes, class: &str) -> Course {
        let ifs = classes.interfaces(class);
        let has = |i: &str| ifs.iter().any(|x| x == i);
        let lineage = classes.lineage(class);
        let from = |c: &str| lineage.iter().any(|x| x == c);
        if has("TypeHasNorden") {
            Course::Norden
        } else if has("TypeBomberAPBombSight") {
            if from("JU_88TorpedoBomber") {
                Course::Level
            } else {
                Course::Bug(20.0)
            }
        } else if has("TypePatinAutopilot") {
            if from("DO_335") {
                Course::Bug(30.0)
            } else {
                Course::Level
            }
        } else {
            Course::None
        }
    }
}
