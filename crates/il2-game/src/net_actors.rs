//! The mission's actors in the order the original creates them, for the actor id list a server
//! sends with a mission (`docs/network/mission.md`, "Actor ids").

use il2_formats::mission::Mission;
use il2_formats::ntrk_play::UnitKind;
use il2_vfs::Vfs;

/// One entry of the actor list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// A bridge of the map (`LongBridge`): id 0 builds it locally.
    Bridge,
    /// A land airfield of the map (`AirportGround`): id 0 builds it locally.
    Airport,
    /// An aircraft of a mission wing that starts with the mission.
    Aircraft,
    /// A unit of a chief (column, train, ship) or an `[NStationary]` object.
    Unit(UnitKind),
    /// The `[Buildings]` manager.
    Houses,
    /// A `[Stationary]` object (old missions).
    Stationary,
    /// A `[Rocket]` launcher.
    Rocket,
    /// A `[StaticCamera]` view point.
    Camera,
}

impl Entry {
    /// Whether the client still builds this actor when given id 0 (older servers did so). The
    /// others are not made at all (stationary objects, rockets) or are destroyed (chief units,
    /// wing aircraft). Land airfields built that way lack a network object and fail on every
    /// update, so a server names one for everything.
    pub fn local_ok(self) -> bool {
        matches!(self, Entry::Bridge | Entry::Airport)
    }
}

/// The runway ends of the map's first static file grouped into airfields the way
/// `AirportStatic.make` does: an end joins the first airfield holding an end facing it from
/// 800–2500 m ahead within 15 m of its centre line; otherwise it starts a new airfield.
/// Returns each airfield's first end.
pub fn airfields(ends: &[(f64, f64, f64)]) -> Vec<(f64, f64)> {
    let mut fields: Vec<Vec<(f64, f64, f64)>> = Vec::new();
    for &(x, y, yaw) in ends {
        // The runtime's orientations turn the other way from the stored yaw.
        let (s, c) = (-yaw).to_radians().sin_cos();
        let joins = fields.iter().position(|f| {
            f.iter().any(|&(ox, oy, oyaw)| {
                // The other end in this end's frame.
                let (dx, dy) = (ox - x, oy - y);
                let (fx, fy) = (dx * c + dy * s, -dx * s + dy * c);
                let facing = (oyaw - yaw).to_radians().cos() < -0.9;
                fy.abs() < 15.0 && fx < -800.0 && fx > -2500.0 && facing
            })
        });
        match joins {
            Some(i) => fields[i].push((x, y, yaw)),
            None => fields.push(vec![(x, y, yaw)]),
        }
    }
    fields.iter().map(|f| (f[0].0, f[0].1)).collect()
}

/// The actor list for `text` (a mission file) on map `map_ini` (`maps/<map>`), in creation
/// order. `ground_kinds` are the chief units and `[NStationary]` objects in creation order
/// (`Ground::actors`); `is_water` tells seaplane bases from airfields.
pub fn plan(
    vfs: &Vfs,
    text: &str,
    ground_kinds: &[UnitKind],
    is_water: &dyn Fn(f64, f64) -> bool,
) -> Vec<Entry> {
    let m = Mission::parse(text.as_bytes());
    let mut out = Vec::new();
    // The map: bridges, then airfields, both from its first static file.
    let map_ini = format!("maps/{}", m.map);
    if let Some(st) = first_static(vfs, &map_ini) {
        out.extend(std::iter::repeat_n(Entry::Bridge, st.bridges.len()));
        let ends: Vec<(f64, f64, f64)> = st
            .runway_ends()
            .map(|p| (p.x as f64, p.y as f64, p.yaw as f64))
            .collect();
        out.extend(
            airfields(&ends)
                .into_iter()
                .filter(|&(x, y)| !is_water(x, y))
                .map(|_| Entry::Airport),
        );
    }
    // Wings starting with the mission (later ones are made by the server when they start).
    let sect = il2_net::mission::SectFile::parse(text);
    for w in &m.wings {
        let start = sect
            .section(&w.name)
            .and_then(|l| l.iter().find(|(k, _)| k == "StartTime"))
            .and_then(|(_, v)| v.trim().parse::<i32>().ok())
            .unwrap_or(0);
        if start <= 0 {
            out.extend(std::iter::repeat_n(Entry::Aircraft, w.planes as usize));
        }
    }
    // Chief units and named stationary objects, as the ground model makes them, with the
    // `[Buildings]` manager between the two.
    let chief_units = ground_kinds.len().saturating_sub(m.stationary.len());
    out.extend(ground_kinds[..chief_units].iter().map(|&k| Entry::Unit(k)));
    if sect.section("Buildings").is_some_and(|l| !l.is_empty()) {
        out.push(Entry::Houses);
    }
    out.extend(ground_kinds[chief_units..].iter().map(|&k| Entry::Unit(k)));
    let lines = |name: &str| sect.section(name).map_or(0, |l| l.len());
    out.extend(std::iter::repeat_n(Entry::Stationary, lines("Stationary")));
    // Rockets need all seven leading fields.
    let rockets = sect.section("Rocket").map_or(0, |l| {
        l.iter()
            .filter(|(k, v)| {
                std::iter::once(k.as_str())
                    .chain(v.split_whitespace())
                    .count()
                    >= 7
            })
            .count()
    });
    out.extend(std::iter::repeat_n(Entry::Rocket, rockets));
    out.extend(std::iter::repeat_n(Entry::Camera, lines("StaticCamera")));
    out
}

/// The map's first static file (`[static]` in its `load.ini`): the only one the runtime loads.
pub fn first_static(vfs: &Vfs, map_ini: &str) -> Option<il2_formats::statics::Statics> {
    let d = vfs.read(map_ini).ok()?;
    let ini = il2_formats::SectFile::parse(&d);
    let name = ini.section_ci("static")?.entries.first()?.0.clone();
    let dir = &map_ini[..map_ini.rfind('/').map_or(0, |i| i + 1)];
    il2_formats::statics::Statics::parse(&vfs.read(&format!("{dir}{name}")).ok()?).ok()
}

/// Network ids for a plan: one per entry, from `first` upwards.
/// The names of the mission's aircraft that start with it, in the actor list's order (wing
/// name and number: `r01000`).
pub fn wing_aircraft(text: &str) -> Vec<String> {
    let m = il2_formats::mission::Mission::parse(text.as_bytes());
    let sect = il2_net::mission::SectFile::parse(text);
    let mut out = Vec::new();
    for w in &m.wings {
        let start = sect
            .section(&w.name)
            .and_then(|l| l.iter().find(|(k, _)| k == "StartTime"))
            .and_then(|(_, v)| v.trim().parse::<i32>().ok())
            .unwrap_or(0);
        if start <= 0 {
            out.extend((0..w.planes as usize).map(|k| format!("{}{k}", w.name)));
        }
    }
    out
}

/// Tests: how many entries of each kind a plan has.
pub fn summary(plan: &[Entry]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for e in plan {
        let k = format!("{e:?}");
        match out.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1 += 1,
            None => out.push((k, 1)),
        }
    }
    out
}

pub fn ids(plan: &[Entry], first: u16) -> Vec<u16> {
    (0..plan.len() as u16).map(|i| first + i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runway_ends_facing_each_other_make_one_field() {
        // The two ends of a 1500 m runway along x (each facing away from the other), and a
        // lone end far away.
        let ends = [(0.0, 0.0, 180.0), (1500.0, 3.0, 0.0), (9000.0, 0.0, 90.0)];
        assert_eq!(airfields(&ends).len(), 2);
        // Too short: two fields.
        let ends = [(0.0, 0.0, 180.0), (500.0, 0.0, 0.0)];
        assert_eq!(airfields(&ends).len(), 2);
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;

    /// The shipped tracks carry the actor lists original servers sent (`Mission` message 3):
    /// the plan must have as many entries, with id 0 only where the client builds the actor.
    #[test]
    #[ignore]
    fn plans_match_shipped_tracks() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let vfs = Vfs::open_install(&root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let mut files: Vec<_> = std::fs::read_dir(root.join("records"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "ntrk"))
            .collect();
        files.sort();
        for p in files {
            let Ok(rec) = il2_formats::ntrk_play::read_recording(&std::fs::read(&p).unwrap())
            else {
                continue;
            };
            let m = Mission::parse(rec.mission.as_bytes());
            let Ok(mut field) = crate::world::load_heights(&vfs, &format!("maps/{}", m.map)) else {
                println!("{}: no map {}", p.display(), m.map);
                continue;
            };
            let g = crate::ground::Ground::from_mission(&vfs, &fms, &m, &field, "summer");
            let kinds: Vec<UnitKind> = g.actors.iter().map(|a| a.0).collect();
            let mut loader = il2_render::scene::Loader::new(&vfs);
            if let Ok(t) = loader.load_terrain(&format!("maps/{}", m.map)) {
                crate::world::set_water(&mut field, &t.types, &t.water);
            }
            let plan = plan(&vfs, &rec.mission, &kinds, &|x, y| field.is_water(x, y));
            let zeros_bad = rec
                .units
                .iter()
                .zip(&plan)
                .filter(|(u, e)| u.net_id == 0 && !e.local_ok())
                .count();
            let lead0 = rec.units.iter().take_while(|u| u.net_id == 0).count();
            let plan0 = plan.iter().take_while(|e| e.local_ok()).count();
            if std::env::var_os("NET_PLAN_DETAIL").is_some() {
                let mut counts = std::collections::BTreeMap::new();
                for e in &plan {
                    *counts.entry(format!("{e:?}")).or_insert(0) += 1;
                }
                println!("  {counts:?}");
                let ids: Vec<u16> = rec.units.iter().map(|u| u.net_id).collect();
                println!("  ids {ids:?}");
            }
            println!(
                "{:28} track {:4} plan {:4} | leading zeros {:3} vs {:3} | zero where id needed {}",
                p.file_name().unwrap().to_string_lossy(),
                rec.units.len(),
                plan.len(),
                lead0,
                plan0,
                zeros_bad
            );
        }
    }
}
