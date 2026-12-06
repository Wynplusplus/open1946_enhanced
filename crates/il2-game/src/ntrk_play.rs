//! Playing the original game's `.ntrk` tracks: the recording (`il2_formats::ntrk_play`) is turned
//! into OpenIL2's own track frames, so the ordinary playback path shows it
//! (`docs/formats/ntrk.md`, "Playback").

use crate::track::{AircraftState, Frame, Track, STEP};
use glam::{DQuat, DVec3, Quat, Vec3};
use il2_formats::mission::Mission;
use il2_formats::ntrk_play::{AircraftEvent, NetUpdate, Recording};

/// Seconds the gear and flaps take to follow their controls (the updates carry only the lever).
const GEAR_TIME: f32 = 5.0;
const FLAP_TIME: f32 = 3.0;

fn orient(u: &NetUpdate) -> Quat {
    let [y, p, r] = u.ypr.map(|a| (a as f64).to_radians());
    (DQuat::from_rotation_z(y) * DQuat::from_rotation_y(p) * DQuat::from_rotation_x(r)).as_quat()
}

/// Which frame id each recorded aircraft takes: mission-created aircraft have ascending net ids
/// in mission order (wings as listed, planes in order); the player is frame id 0 and the rest
/// count up in the order `Traffic::from_mission` spawns them.
pub fn frame_ids(rec: &Recording, m: &Mission) -> Vec<(u16, u32)> {
    let mut slots = Vec::new();
    let mut next = 1;
    for w in &m.wings {
        let is_player = m.player_wing.as_deref() == Some(w.name.as_str());
        for i in 0..w.planes {
            if is_player && i == m.player_num {
                slots.push(0);
            } else {
                slots.push(next);
                next += 1;
            }
        }
    }
    rec.aircraft.keys().copied().zip(slots).collect()
}

/// Converts the recording to frames at the track step.
pub fn to_track(rec: &Recording, m: &Mission, mission_path: &str) -> Track {
    let ids = frame_ids(rec, m);
    let n = (rec.duration_ms as f64 / 1000.0 / STEP).ceil() as usize + 1;
    // Per aircraft: event cursor, gear/flap positions, destroyed.
    let mut cursor = vec![0usize; ids.len()];
    let mut gear = vec![-1.0f32; ids.len()];
    let mut flaps = vec![0.0f32; ids.len()];
    let mut gone = vec![false; ids.len()];
    // Engine speed: updates carry it only when it changed.
    let mut engine_w = vec![0.0f32; ids.len()];
    let mut seen = vec![0usize; ids.len()];
    let mut frames = Vec::with_capacity(n);
    for k in 0..n {
        let t = k as f64 * STEP;
        let t_ms = (t * 1000.0) as u32;
        let mut f = Frame {
            t,
            ..Default::default()
        };
        for (j, &(net_id, frame_id)) in ids.iter().enumerate() {
            let a = &rec.aircraft[&net_id];
            let Some((u0, u1, s)) = a.sample(t_ms) else {
                continue;
            };
            let pos = DVec3::from_array(u0.pos).lerp(DVec3::from_array(u1.pos), s as f64);
            let ori = orient(u0).slerp(orient(u1), s);
            let vel = Vec3::from_array(u0.vel).lerp(Vec3::from_array(u1.vel), s);
            let gear_cmd = if u0.ctl & 1 != 0 { 1.0 } else { 0.0 };
            if gear[j] < 0.0 {
                gear[j] = gear_cmd;
                flaps[j] = u0.flaps();
            }
            gear[j] +=
                (gear_cmd - gear[j]).clamp(-(STEP as f32) / GEAR_TIME, STEP as f32 / GEAR_TIME);
            flaps[j] +=
                (u0.flaps() - flaps[j]).clamp(-(STEP as f32) / FLAP_TIME, STEP as f32 / FLAP_TIME);
            let [ail, ele, rud] = u0.controls.unwrap_or([0.0; 3]);
            while seen[j] < a.updates.len() && a.updates[seen[j]].0 <= t_ms {
                if let Some(&(w, _)) = a.updates[seen[j]].1.engines.first() {
                    engine_w[j] = w;
                }
                seen[j] += 1;
            }
            let throttle = (engine_w[j] / 250.0).min(1.0);
            while cursor[j] < a.events.len() && a.events[cursor[j]].0 <= t_ms {
                match &a.events[cursor[j]].1 {
                    AircraftEvent::Hits { part, count, .. } => f.damage.push((
                        frame_id,
                        format!("{}_D0", il2_fm::damage::PART_NAMES[*part as usize]),
                        *count,
                    )),
                    AircraftEvent::Cut { part } => f.damage.push((
                        frame_id,
                        format!("{}_D0", il2_fm::damage::PART_NAMES[*part as usize]),
                        4,
                    )),
                    AircraftEvent::Explode => {
                        f.booms.push((pos, 2.0));
                        gone[j] = true;
                    }
                    AircraftEvent::Destroyed => gone[j] = true,
                    AircraftEvent::State { cmd, a: i, b: v } => {
                        use crate::track::SystemSet as S;
                        use il2_formats::ntrk_play::as_cmd;
                        let set = match *cmd {
                            as_cmd::ENGINE_STATE => Some((S::Engine, *v)),
                            as_cmd::ENGINE_EXPLODE => Some((S::Engine, 4)),
                            as_cmd::TANK_STATE => Some((S::Tank, *v)),
                            as_cmd::TANK_EXPLODE => Some((S::Tank, 6)),
                            as_cmd::OIL_STATE => Some((S::Oil, *v)),
                            as_cmd::BAIL_OUT => Some((S::BailOut, 0)),
                            _ => None,
                        };
                        if let Some((what, state)) = set {
                            f.systems.push((frame_id, what, *i, state));
                        }
                    }
                    AircraftEvent::HitProp { .. } | AircraftEvent::Dead { .. } => {}
                }
                cursor[j] += 1;
            }
            // Past its last update a plane that is gone stays where it ended.
            f.aircraft.push(AircraftState {
                id: frame_id,
                pos,
                ori,
                vel,
                ct: [
                    ail,
                    ele,
                    rud,
                    flaps[j],
                    gear[j],
                    throttle,
                    if u0.ctl & 64 != 0 { 1.0 } else { 0.0 },
                ],
                destroyed: gone[j] && t_ms > a.last_update_ms(),
                triggers: if gone[j] { 0 } else { u0.wct & 0x0f },
            });
        }
        frames.push(f);
    }
    Track {
        options: vec!["--mission".into(), mission_path.into()],
        frames,
        start_time: rec.start_time_ms.unwrap_or(0) as f64 / 1000.0,
        mission_actors: Some((
            m.wings.iter().map(|w| w.planes as usize).sum(),
            rec.units.clone(),
        )),
    }
}

/// The aircraft classes of the install (`air.ini`) by class finger.
fn class_fingers(vfs: &il2_vfs::Vfs) -> std::collections::HashMap<u32, String> {
    let mut out = std::collections::HashMap::new();
    let Ok(d) = vfs.read("com/maddox/il2/objects/air.ini") else {
        return out;
    };
    let air = il2_formats::SectFile::parse(&d);
    for (_, v) in air
        .section_ci("AIR")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        if let Some(class) = v.split_whitespace().next() {
            let full = format!("com.maddox.il2.objects.{class}");
            out.insert(il2_formats::finger::int(&full) as u32, class.to_owned());
        }
    }
    out
}

/// A dogfight track's mission has no flights: every aircraft spawned over the net becomes a
/// one-plane flight at its spawn point, in net-id order, and the recording pilot's is the player's.
fn add_spawned_flights(rec: &Recording, vfs: &il2_vfs::Vfs) -> Result<String, String> {
    let classes = class_fingers(vfs);
    let mut spawns = rec.spawns.clone();
    spawns.sort_by_key(|s| s.id);
    if spawns.len() != rec.aircraft.len() {
        return Err(format!(
            "{} aircraft fly in the track but {} spawns decode",
            rec.aircraft.len(),
            spawns.len()
        ));
    }
    let mut wing_list = String::new();
    let mut sections = String::new();
    let mut player = None;
    for (i, s) in spawns.iter().enumerate() {
        let class = classes
            .get(&s.finger)
            .ok_or_else(|| format!("aircraft {} ({}): class not in air.ini", s.id, s.name))?;
        let red = match s.name.as_bytes().first() {
            Some(b'r') => true,
            Some(b'g') => false,
            _ => s.flag != 0x10,
        };
        let wing = format!("{}{}{}", if red { "r01" } else { "g01" }, i / 4, i % 4);
        if s.user.is_some() && s.user == rec.track_writer {
            player = Some(wing.clone());
        }
        wing_list.push_str(&format!("  {wing}\n"));
        sections.push_str(&format!(
            "[{wing}]\n  Planes 1\n  Skill 2\n  Class {class}\n  Fuel {:.0}\n  weapons {}\n[{wing}_Way]\n  NORMFLY {:.2} {:.2} {:.2} 300.00 &0\n",
            (s.fuel * 100.0).max(25.0),
            s.weapons,
            s.pos[0],
            s.pos[1],
            s.pos[2]
        ));
    }
    let player = player.unwrap_or_else(|| "r0100".into());
    let mut text = rec
        .mission
        .replacen("[MAIN]\n", &format!("[MAIN]\n  player {player}\n"), 1);
    text.push_str(&format!("[Wing]\n{wing_list}{sections}"));
    Ok(text)
}

/// Reads an `.ntrk` file: writes its mission to the temp dir and returns the track.
pub fn load(path: &std::path::Path, vfs: &il2_vfs::Vfs) -> Result<Track, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut rec = il2_formats::ntrk_play::read_recording(&bytes).map_err(|e| format!("{e:?}"))?;
    let mut m = Mission::parse(rec.mission.as_bytes());
    if m.wings.is_empty() && !rec.spawns.is_empty() {
        rec.mission = add_spawned_flights(&rec, vfs)?;
        m = Mission::parse(rec.mission.as_bytes());
    }
    // The recording pilot's aircraft decides the player's seat (co-op missions name none).
    // A spectator's track has neither: the view follows the first aircraft.
    let slot = match rec.player_aircraft {
        Some(id) => rec.aircraft.keys().position(|&k| k == id),
        None if m.player().is_none() => Some(0),
        None => None,
    };
    if let Some(slot) = slot {
        let mut left = slot as u32;
        let seat = m.wings.iter().find_map(|w| {
            if left < w.planes {
                Some((w.name.clone(), left))
            } else {
                left -= w.planes;
                None
            }
        });
        if let Some((wing, num)) = seat {
            let main: String = rec
                .mission
                .lines()
                .filter(|l| {
                    let k = l.split_whitespace().next().unwrap_or("");
                    !k.eq_ignore_ascii_case("player") && !k.eq_ignore_ascii_case("playerNum")
                })
                .map(|l| format!("{l}\n"))
                .collect();
            rec.mission = main.replacen(
                "[MAIN]\n",
                &format!("[MAIN]\n  player {wing}\n  playerNum {num}\n"),
                1,
            );
            m = Mission::parse(rec.mission.as_bytes());
        }
    }
    if m.player().is_none() {
        return Err("the track's mission has no player flight".into());
    }
    let stem = path
        .file_stem()
        .map_or("track".into(), |s| s.to_string_lossy().replace(' ', "_"));
    let mis = std::env::temp_dir().join(format!("openil2-ntrk-{stem}.mis"));
    std::fs::write(&mis, &rec.mission).map_err(|e| e.to_string())?;
    Ok(to_track(&rec, &m, &mis.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    /// Every shipped `.ntrk` converts to a playable track whose aircraft all have frame slots.
    #[test]
    fn all_shipped_tracks_convert() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let Ok(vfs) = il2_vfs::Vfs::open_install(std::path::Path::new(&root)) else {
            return;
        };
        let Ok(dir) = std::fs::read_dir(std::path::Path::new(&root).join("records")) else {
            return;
        };
        let mut n = 0;
        for e in dir.flatten() {
            let p = e.path();
            if !p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("ntrk"))
            {
                continue;
            }
            let t = super::load(&p, &vfs).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert!(t.frames.len() > 100, "{}", p.display());
            assert!(
                t.frames[t.frames.len() / 2]
                    .aircraft
                    .iter()
                    .any(|a| a.id == 0),
                "{}: no player",
                p.display()
            );
            n += 1;
        }
        assert!(n >= 40, "{n} tracks");
    }
}
