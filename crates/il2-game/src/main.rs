mod ai;
mod aim_test;
mod airframe;
mod arming;
mod assist;
mod audio;
mod beacons;
mod bindings;
mod blast;
mod bombsight;
mod briefing;
mod clouds;
mod cockpit;
mod collide;
mod curves;
mod damage;
mod deck;
mod defence_table;
mod devicelink;
mod dgen;
mod difficulty;
mod effects;
mod faces;
mod far_icons;
mod flak;
mod forest;
mod ground;
mod group_love;
mod gui;
mod gunners;
mod head_shake;
mod hitbone;
mod hitbox;
mod hud;
mod joystick;
mod maneuver;
mod menu;
mod mission_objects;
mod mouse_aim;
mod music;
mod net;
mod net_actors;
mod net_client;
mod net_coop;
mod net_server;
mod ntrk_play;
mod objectives;
mod objects;
mod orders;
mod pad;
mod paratroopers;
mod particles;
mod pathfind;
mod pause;
mod pilots;
mod qmb_stats;
mod quick;
mod radio;
mod radio_nav;
mod roads;
mod roster;
mod score;
mod setup;
mod skins;
mod sky;
mod smoke;
mod track;
mod traffic;
mod training;
mod view;
mod vis;
mod weapons;
mod world;

use clap::Parser;
#[cfg(feature = "gamepad")]
use gilrs::{Axis, Gilrs};
use glam::{DMat4, DQuat, DVec3, Mat4};
use il2_fm::{Inputs, Sim, TICK};
use il2_formats::map::HeightField;
use il2_render::{GpuMesh, Renderer};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::WindowId;

#[derive(Parser)]
#[command(about = "OpenIL2: fly an aircraft over a map")]
struct Args {
    #[arg(long, env = "IL2_ROOT")]
    root: PathBuf,
    #[arg(long, default_value = "maps/Slovakia/load.ini")]
    map: String,
    /// Aircraft class, as in missions.
    #[arg(long, default_value = "air.BF_109G6")]
    aircraft: String,
    /// Mission file (e.g. Missions/Single/SK/Bf-109F-4/Bf-109F-4_1.mis); sets map, aircraft and start.
    #[arg(long)]
    mission: Option<String>,
    /// Start position "x,y" in world metres (without a mission; default: map centre).
    #[arg(long, value_delimiter = ',')]
    at: Option<Vec<f64>>,
    /// Start altitude above ground, metres (without a mission).
    #[arg(long, default_value_t = 1500.0)]
    agl: f64,
    /// Joystick axes, e.g. "aileron=0,elevator=1,rudder=3,throttle=-2" (minus inverts).
    #[arg(long)]
    joy_map: Option<String>,
    /// Time of day, hours (overrides the mission's).
    #[arg(long)]
    time: Option<f64>,
    /// Fly the level-speed check for every aircraft in air.ini and print a table.
    #[arg(long)]
    survey: bool,
    /// An AI aircraft of this class 150 m ahead, flying straight (gunnery practice, tests).
    #[arg(long)]
    enemy: Option<String>,
    /// Render a menu screen to a PNG: `main|single|quick,out.png`.
    #[arg(long, value_delimiter = ',')]
    menu_shot: Option<Vec<String>>,
    /// Host a multiplayer game on this UDP port (the flight's options go to those who join).
    #[arg(long)]
    host: Option<u16>,
    /// Join a multiplayer game at this address (`host:port`), flying `--aircraft`.
    #[arg(long)]
    join: Option<String>,
    /// Pilot name in multiplayer.
    #[arg(long)]
    name: Option<String>,
    /// Multiplayer over the original protocol: the server's password (hosting: clients must
    /// give it; joining: the one to give).
    #[arg(long)]
    password: Option<String>,
    /// With `--join`: the game uses the original's protocol (an original game's server, or
    /// OpenIL2 hosting a dogfight mission).
    #[arg(long)]
    original: bool,
    /// Co-op (set by the host when joining a mission game): our place in the player's flight.
    #[arg(long)]
    coop_slot: Option<usize>,
    /// Co-op: the flight the pilots fly (co-op missions name none).
    #[arg(long)]
    coop_wing: Option<String>,
    /// Co-op host: its own place in that flight (from its lobby).
    #[arg(long)]
    coop_num: Option<usize>,
    /// Co-op: the host's place in the player's flight.
    #[arg(long)]
    coop_host_slot: Option<usize>,
    /// Co-op client: the host's flight, when it is not ours (set by the host).
    #[arg(long, hide = true)]
    coop_host_wing: Option<String>,
    /// With `--serve`: the missions that follow `--mission` in turn (paths under
    /// `Missions/`, comma-separated), each running `--serve-time` seconds.
    #[arg(long, value_delimiter = ',')]
    serve_cycle: Vec<String>,
    /// With `--serve-cycle`: how long each mission runs (seconds).
    #[arg(long, default_value_t = 600.0)]
    serve_time: f64,
    /// Co-op client: the place chosen in the lobby (`<flight>,<place>`, or
    /// `<flight>,<place>,<cockpit>` for a gunner's place), asked of the host.
    #[arg(long)]
    coop_place: Option<String>,
    /// Co-op client over the original protocol: we man this cockpit of our place's aircraft
    /// instead of flying it (from `--coop-place`).
    #[arg(skip)]
    coop_gunner: Option<usize>,
    /// Co-op host over the original protocol: start this many seconds after launch instead
    /// of on Enter (tests).
    #[arg(long)]
    coop_start: Option<f64>,
    /// Hosting over the original protocol: the server's name shown to clients (default: the
    /// host's callsign) and its player limit, 2–32 (the hosting pilot counts).
    #[arg(long)]
    server_name: Option<String>,
    /// Damage an earlier sortie of the campaign left (`docs/formats/mission.md`, "Saved damage"):
    /// a section file whose `[AddBridge]` adds to the mission's own.
    #[arg(long)]
    statics: Option<PathBuf>,
    #[arg(long, default_value_t = 32)]
    max_players: usize,
    /// Side in a multiplayer dogfight: 1 red, 2 blue (picks the born place).
    #[arg(long, default_value_t = 1)]
    army: u8,
    /// Start at this born place of a multiplayer dogfight (its place in the mission's list,
    /// from 0); by default the first of `--army`.
    #[arg(long)]
    born: Option<usize>,
    /// Start this far (x,y metres) from the usual start (given to multiplayer pilots).
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    spawn_offset: Option<Vec<f64>>,
    /// Fly this aircraft even in a mission that names another (multiplayer).
    #[arg(long)]
    force_aircraft: Option<String>,
    /// Easier engine management: the mixture looks after itself.
    #[arg(long)]
    easy_engine: bool,
    /// Leave the flight after this many seconds (automated runs).
    #[arg(long)]
    quit_after: Option<f64>,
    /// Record the flight to this track file (OpenIL2's own format).
    #[arg(long)]
    record: Option<std::path::PathBuf>,
    /// Play back a track recorded with `--record`, or an original `.ntrk` track.
    #[arg(long)]
    play: Option<std::path::PathBuf>,
    /// Leave when the track being played ends (instead of holding its last seconds).
    #[arg(long)]
    exit_at_end: bool,
    /// Time runs this many times faster (track playback, automated runs).
    #[arg(long, default_value_t = 1.0)]
    time_scale: f64,
    /// Save the window's view as `<capture-prefix>-<t>.png` at these flight times (seconds).
    #[arg(long, value_delimiter = ',')]
    capture_at: Vec<f64>,
    #[arg(long, default_value = "capture")]
    capture_prefix: String,
    /// Outside cameras follow this aircraft: 0 own, n = the n-th AI aircraft (F8 cycles in flight).
    #[arg(long, default_value_t = 0)]
    view_plane: usize,
    /// Write the flight's outcome (success, objectives) to this file when it ends.
    #[arg(long)]
    result: Option<std::path::PathBuf>,
    /// Serve DeviceLink on this UDP port (else `[DeviceLink] port` in the install's `conf.ini`).
    #[arg(long)]
    devicelink: Option<u16>,
    /// Show the menus (also the default without any options).
    #[arg(long)]
    menu: bool,
    /// Leave out the mission's AI aircraft.
    #[arg(long)]
    no_ai: bool,
    /// AI level bombing test: `class,loadout`; the bomber starts 8 km before a target on flat
    /// ground at 1500 m and attacks it.
    #[arg(long, value_delimiter = ',')]
    bomb_test: Option<Vec<String>>,
    /// Fly the aircraft by the AI around a square of waypoints and print its track.
    #[arg(long)]
    ai_test: bool,
    /// Fly the mouse-aim scenarios headless for these aircraft classes (comma separated; `-`
    /// for a default set) and print how fast each reaches its target. Gains can be overridden
    /// with IL2_AIM="name=value,...", scenarios filtered with IL2_AIM_ONLY.
    #[arg(long, value_delimiter = ',')]
    aim_test: Option<Vec<String>>,
    /// Fly headless level-flight tests instead of opening a window.
    #[arg(long)]
    test: bool,
    /// Fly hands-off for `--seconds`, render one chase-camera frame to this PNG and exit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    #[arg(long, default_value_t = 3.0)]
    seconds: f64,
    /// Screenshot: orbit camera "yaw,pitch,distance" (degrees relative to the aircraft heading, metres).
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    orbit: Option<Vec<f64>>,
    /// Start with mouse aim (F4 toggles in flight): the mouse moves a target direction that the
    /// camera looks along, and the aircraft is flown onto it.
    #[arg(long)]
    mouse_aim: bool,
    /// Fly without the stability assist (F7 toggles in flight).
    #[arg(long)]
    no_assist: bool,
    /// Host a server for the original game's clients on this UDP port, with `--mission`
    /// (a path under `Missions/`).
    #[arg(long)]
    serve: Option<u16>,
    /// The menu's dogfight: mark the enemy aircraft on screen (box and distance, an arrow when
    /// off screen), and the enemy flights know where the player is from the start.
    #[arg(long)]
    mark_enemies: bool,
    /// OpenIL2's status panel (speed, engine, controls) in place of the original's speed bar.
    #[arg(long)]
    status_panel: bool,
    /// Difficulty settings: the original's `DifficultySettings` bit mask
    /// (docs/behavior/difficulty.md); without it, Normal.
    #[arg(long)]
    difficulty: Option<u64>,
    /// The pilot's arming settings: convergence of machine guns, cannons and rockets (m),
    /// rocket lifetime and bomb delay (s), number on (0/1), comma separated
    /// (docs/behavior/arming.md); without it, the arming.ini of the user data directory.
    #[arg(long)]
    arming: Option<String>,
    /// Instructor lines shown while the flight or track runs (a training `.msg` file:
    /// `m:ss text` under `[all]`).
    #[arg(long)]
    subtitles: Option<PathBuf>,
    /// Run in a window instead of full screen (the menus pass it on to their flights).
    #[arg(long)]
    windowed: bool,
    /// Let the stability assist work the rudder too (by default the pedals move it directly,
    /// with an automatic rudder trim).
    #[arg(long)]
    assist_rudder: bool,
    /// Scripted mouse-aim moves for tests: "t,right,up,..." triples (seconds, degrees): at time t
    /// the target turns by that much.
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    aim_script: Vec<f64>,
    /// Weapon loadout (overrides the mission's), e.g. R1-SC500.
    #[arg(long)]
    loadout: Option<String>,
    /// Original-protocol games: our aircraft's network name (regiment, squadron digit, `0`,
    /// two-digit number), e.g. `I_JG522007`.
    #[arg(long)]
    net_name: Option<String>,
    /// Fuel in percent (overrides the mission's; a co-op pilot's own unless the mission has
    /// `WEAPONSCONSTANT 1`).
    #[arg(long)]
    fuel: Option<f64>,
    /// Start pitched nose-down by this many degrees (without a mission).
    #[arg(long)]
    dive: Option<f64>,
    /// Screenshot: camera position "x,y,z" (world metres), looking at `--target`.
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    eye: Option<Vec<f64>>,
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    target: Option<Vec<f64>>,
    /// Screenshot: hold the triggers (all guns) during the simulated seconds.
    #[arg(long)]
    fire: bool,
    /// Screenshot: hold these inputs (aileron, elevator, rudder, flaps, gear, dive brake, canopy,
    /// bomb bay).
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    hold: Option<Vec<f64>>,
    /// Screenshot: from the cockpit, looking "yaw,pitch" degrees off the nose.
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true, num_args = 0..)]
    cockpit: Option<Vec<f64>>,
    /// Screenshot with `--cockpit`: from gunner station N (1 the first gunner) instead.
    #[arg(long)]
    station: Option<usize>,
    /// Screenshot at a gunner station: the gun's "yaw,tangage" in degrees.
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    gun_aim: Option<Vec<f32>>,
    /// Screenshot at a bombardier station: look through the bomb sight.
    #[arg(long)]
    bomb_sight: bool,
    /// Screenshot at the bomb sight: its forward angle in degrees (default the needed one).
    #[arg(long, allow_hyphen_values = true)]
    sight_angle: Option<f32>,
    /// Screenshot: strike these chunks at the start (e.g. `WingLOut_D0,StabL_D0`).
    #[arg(long, value_delimiter = ',')]
    damage: Option<Vec<String>>,
    /// Screenshot: detonate "x,y,z,kg[,count]" of TNT at the start (e.g. on a bridge).
    #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
    blast: Option<Vec<f64>>,
}

/// Chase-camera view-projection and the eye position (scene is drawn relative to the eye).
fn chase_camera(s: &Sim, field: &HeightField, aspect: f32) -> (Mat4, DVec3) {
    let fwd = s.ori * DVec3::X;
    let flat = DVec3::new(fwd.x, fwd.y, 0.0).normalize_or(DVec3::Y);
    let mut eye = s.pos - flat * 22.0 + DVec3::Z * 5.0;
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 2.0);
    let target = s.pos + DVec3::Z * 1.0;
    let view = DMat4::look_at_rh(DVec3::ZERO, target - eye, DVec3::Z);
    let proj = Mat4::perspective_rh(65f32.to_radians(), aspect, 0.5, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// `HookViewFly`: a camera left 2 s ahead on the flight path, 10 m off to the side and above
/// (below when climbing), at least 25 m over the ground, watching the aircraft go by; it moves
/// on once the aircraft is twice as far from it as it was placed (at least 20 m).
fn fly_camera(
    s: &Sim,
    field: &HeightField,
    aspect: f32,
    place: &mut Option<(DVec3, f64)>,
) -> (Mat4, DVec3) {
    let gone = place.is_none_or(|(p0, max)| s.pos.distance(p0) > max);
    if gone {
        let speed = s.vel.length();
        let (dir, v) = if speed < 0.01 {
            (s.ori * DVec3::X, 20.0)
        } else {
            (s.vel / speed, speed)
        };
        let mut p0 = s.pos + dir * v * 2.0;
        let climbing = (s.ori * DVec3::X).z > 0.0;
        p0.z += if climbing { -10.0 } else { 10.0 };
        if (p0.x - s.pos.x).abs() > (p0.y - s.pos.y).abs() {
            p0.y += 10.0;
            p0.x += 2.5;
        } else {
            p0.x += 10.0;
            p0.y += 2.5;
        }
        p0.z = p0.z.max(field.height_at(p0.x, p0.y) + 25.0);
        let d = s.pos.distance(p0);
        *place = Some((p0, if d < 10.0 { 20.0 } else { 2.0 * d }));
    }
    let (eye, _) = place.expect("placed");
    let view = DMat4::look_at_rh(DVec3::ZERO, s.pos - eye, DVec3::Z);
    let proj = Mat4::perspective_rh(55f32.to_radians(), aspect, 0.3, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// `HookViewEnemy`: from behind the viewed aircraft along the line to `target`, `dist` back and
/// a fifth of that up, both in view. Close to the ground the line is pulled down
/// (`pullVector`: `(10 − clamp(h/10, 1, 10))/10` off its z), and the camera stays 2 m up.
fn look_camera(
    s: &Sim,
    target: DVec3,
    field: &HeightField,
    aspect: f32,
    dist: f64,
) -> (Mat4, DVec3) {
    let mut ve = (target - s.pos).normalize_or(s.ori * DVec3::X);
    let h = s.pos.z - field.height_at(s.pos.x, s.pos.y);
    ve.z -= (10.0 - (h * 0.1).clamp(1.0, 10.0)) * 0.1;
    let mut eye = s.pos - ve * dist;
    eye.z += 0.2 * dist;
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 2.0);
    let view = DMat4::look_at_rh(DVec3::ZERO, ve, DVec3::Z);
    let proj = Mat4::perspective_rh(55f32.to_radians(), aspect, 0.3, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// Saves a screenshot (`ScrShot.grab`) as `Screenshots/grabNNNN` under the data folder, the
/// number one past the highest there: `.tga`, `.jpg` or both (`type` 0, 1, 2; both take
/// successive numbers). Pixels are RGBA, top row first.
fn save_grab(px: &[u8], w: u32, h: u32, kind: u8) {
    let dir = menu::data_dir().join("Screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let next = || {
        std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                let stem = n.strip_prefix("grab")?.split('.').next()?.to_owned();
                stem.parse::<u32>().ok()
            })
            .map(|k| k + 1)
            .max()
            .unwrap_or(0)
    };
    let rgb: Vec<u8> = px
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    for ext in match kind {
        0 => &["tga"][..],
        1 => &["jpg"][..],
        _ => &["tga", "jpg"][..],
    } {
        let path = dir.join(format!("grab{:04}.{ext}", next()));
        let r = image::save_buffer(&path, &rgb, w, h, image::ExtendedColorType::Rgb8);
        match r {
            Ok(()) => eprintln!("screenshot {}", path.display()),
            Err(e) => eprintln!("screenshot {}: {e}", path.display()),
        }
    }
}

/// The pilot's 6DoF limits (`Cockpit.limits6DoF`): spine length, face length, spine offset
/// forward, lean to the side, lean forward and back, raise up and down (m, rad).
const LIMITS_6DOF: [f64; 8] = [0.7, 0.055, -0.07, 0.11, 0.12, -0.11, 0.03, -0.03];
/// The upright lean forward (`leanForwardDefault`: `asin(spineOffsetX / spineL)`).
const LEAN_DEFAULT: f64 = -0.100_167_421_161_559_8;

/// Following a bomb or rocket (`OrdinanceView`): 15 m behind it along its path and 3 m up.
fn ordnance_camera(at: DVec3, vel: DVec3, field: &HeightField, aspect: f32) -> (Mat4, DVec3) {
    let dir = vel.normalize_or(DVec3::X);
    let mut eye = at - dir * 15.0 + DVec3::Z * 3.0;
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 1.5);
    let view = DMat4::look_at_rh(DVec3::ZERO, at - eye, DVec3::Z);
    let proj = Mat4::perspective_rh(55f32.to_radians(), aspect, 0.3, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// Following the player's paratrooper: 14 m off and a little above, looking at him.
fn para_camera(at: DVec3, field: &HeightField, aspect: f32) -> (Mat4, DVec3) {
    let mut eye = at + DVec3::new(-10.0, -8.0, 4.0);
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 1.5);
    let target = at + DVec3::Z * 1.0;
    let view = DMat4::look_at_rh(DVec3::ZERO, target - eye, DVec3::Z);
    let proj = Mat4::perspective_rh(65f32.to_radians(), aspect, 0.3, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// The mouse-aim camera: behind and a little above the aircraft, looking along the target
/// direction, so the target is at the centre of the screen and the aircraft below it.
fn aim_camera(
    s: &Sim,
    field: &HeightField,
    aspect: f32,
    aim: mouse_aim::Aim,
    dist: f64,
) -> (Mat4, DVec3) {
    let mut eye = s.pos - aim.dir * dist + aim.up * (dist * 0.22);
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 2.0);
    let view = DMat4::look_at_rh(DVec3::ZERO, aim.dir, aim.up);
    let proj = Mat4::perspective_rh(60f32.to_radians(), aspect, 0.5, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// Screen position (pixels from the top left) of world point `p`, if in front of the camera.
fn project(vp: Mat4, eye: DVec3, p: DVec3, w: f32, h: f32) -> Option<[f32; 2]> {
    let c = vp * (p - eye).as_vec3().extend(1.0);
    if c.w <= 1e-3 {
        return None;
    }
    let (x, y) = (c.x / c.w, c.y / c.w);
    (x.abs() <= 0.97 && y.abs() <= 0.97).then(|| [(x * 0.5 + 0.5) * w, (0.5 - y * 0.5) * h])
}

/// Enemy markers for the HUD: each live enemy aircraft's screen point, or its direction from the
/// screen centre when off screen, and its distance from the player.
fn enemy_marks(
    traffic: Option<&traffic::Traffic>,
    vp: Mat4,
    eye: DVec3,
    me: DVec3,
    w: f32,
    h: f32,
) -> Vec<(Result<[f32; 2], [f32; 2]>, String)> {
    let Some(t) = traffic else {
        return Vec::new();
    };
    t.planes
        .iter()
        .filter(|p| p.army != t.player_army && !p.removed && !p.sim.structure.destroyed)
        .filter_map(|p| {
            let d = (p.sim.pos - me).length();
            let label = if d < 1000.0 {
                format!("{:.0} m", d)
            } else {
                format!("{:.1} km", d / 1000.0)
            };
            let at = match project(vp, eye, p.sim.pos, w, h) {
                Some(pt) => Ok(pt),
                None => {
                    let c = vp * (p.sim.pos - eye).as_vec3().extend(1.0);
                    let (x, y) = (c.x * c.w.signum(), -c.y * c.w.signum());
                    let l = (x * x + y * y).sqrt();
                    if l < 1e-6 {
                        return None;
                    }
                    Err([x / l, y / l])
                }
            };
            Some((at, label))
        })
        .collect()
}

/// What steers the course autopilot now (`getBombSightPDI` / `getPDI`), −1 (left) … 1. A
/// clutched Norden sight turns toward the heading it is clutched to.
fn course_pdi(
    sim: &Sim,
    course: world::Course,
    on: bool,
    bug: f64,
    (turn, clutch, clutched): (&mut f64, bool, f64),
    slip: f64,
) -> f64 {
    let hdg = compass(sim);
    let err = |to: f64| (to - hdg + 540.0).rem_euclid(360.0) - 180.0;
    if course == world::Course::Norden && clutch {
        *turn = (err(clutched) / 30.0).clamp(-1.0, 1.0);
    }
    if !on {
        return 0.0;
    }
    match course {
        world::Course::Norden => *turn - slip / 3.0,
        world::Course::Bug(k) => (err(bug) / k).clamp(-1.0, 1.0),
        _ => 0.0,
    }
}

/// The aircraft's compass heading, degrees (0 north, 90 east).
fn compass(s: &Sim) -> f64 {
    let fwd = s.ori * DVec3::X;
    (90.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0)
}

/// The mouse-aim flight panel (label, value) and warnings.
fn aim_panel(
    s: &Sim,
    field: &HeightField,
    pilot: &mouse_aim::AimPilot,
) -> (Vec<(String, String)>, Vec<String>) {
    let fwd = s.ori * DVec3::X;
    let heading = (90.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0);
    let agl = s.pos.z - field.height_at(s.pos.x, s.pos.y);
    let mut p = vec![
        ("IAS".to_owned(), format!("{:.0} km/h", s.ias * 3.6)),
        ("ALT".to_owned(), format!("{:.0} m", s.pos.z)),
        (
            "THR".to_owned(),
            format!(
                "{:.0} %{}",
                s.ct.throttle * 100.0,
                if s.ct.wep { " WEP" } else { "" }
            ),
        ),
        ("HDG".to_owned(), format!("{heading:03.0}°")),
        ("G".to_owned(), format!("{:.1}", s.overload)),
    ];
    if agl < 300.0 {
        p.push(("AGL".to_owned(), format!("{agl:.0} m")));
    }
    if s.ct.gear > 0.02 && s.ac.controls.retractable {
        p.push((
            "Gear".to_owned(),
            if s.ct.gear > 0.98 { "down" } else { "moving" }.to_owned(),
        ));
    }
    if s.ct.flaps > 0.02 {
        p.push(("Flaps".to_owned(), format!("{:.0} %", s.ct.flaps * 100.0)));
    }
    if s.airbrake > 0.5 {
        p.push(("Air brake".to_owned(), "out".to_owned()));
    }
    let mut w = Vec::new();
    let (crit, _) = s.aoa_crit();
    if !s.on_ground && s.aoa > crit {
        w.push("STALL".to_owned());
    } else if !s.on_ground && (pilot.status.limited || s.aoa > crit - 2.0) {
        w.push("Critical angle of attack".to_owned());
    }
    if s.overload > s.structure.limit_load {
        w.push("OVERLOAD".to_owned());
    }
    if !s.on_ground && agl < 150.0 && s.vel.z < -15.0 {
        w.push("PULL UP".to_owned());
    }
    (p, w)
}

/// The pilot's view: the eye at the cockpit's `CAMERA` hook, the head turned by (yaw, pitch).
/// Returns the world view-projection, the cockpit pass's (closer near plane) and the eye.
fn cockpit_camera(
    s: &Sim,
    cam: glam::Vec3,
    (yaw, pitch): (f64, f64),
    aspect: f32,
    shake: Option<&head_shake::Head>,
    fov_x: f32,
) -> (Mat4, Mat4, DVec3) {
    // The shaken head (`HookPilot`): the eye moved, the head turned a little more (azimuth
    // to the right, tangage up, roll).
    let (off, turn) = shake.map_or((DVec3::ZERO, DVec3::ZERO), |h| (h.offset, h.turn));
    let eye = s.pos + s.ori * (cam.as_dvec3() + off);
    let head = s.ori
        * DQuat::from_rotation_z(yaw - turn.x.to_radians())
        * DQuat::from_rotation_y(-(pitch + turn.y.to_radians()))
        * DQuat::from_rotation_x(turn.z.to_radians());
    let view = DMat4::look_at_rh(DVec3::ZERO, head * DVec3::X, head * DVec3::Z).as_mat4();
    // The horizontal field of view: 90° by default, as the original's.
    let fovy = 2.0 * ((fov_x * 0.5).to_radians().tan() / aspect).atan();
    let world = Mat4::perspective_rh(fovy, aspect, 0.5, 150_000.0) * view;
    let near = Mat4::perspective_rh(fovy, aspect, 0.02, 20.0) * view;
    (world, near, eye)
}

/// A gunner station's view: from the cockpit's `CAMERA` hook (body coordinates, posed with
/// the turret), looking along its x axis (`HookGunner`).
fn station_camera(s: &Sim, frame: Mat4, aspect: f32, fov_x: f32) -> (Mat4, Mat4, DVec3) {
    let frame = frame.as_dmat4();
    let eye = s.pos + s.ori * frame.w_axis.truncate();
    let fwd = s.ori * frame.x_axis.truncate().normalize();
    let up = s.ori * frame.z_axis.truncate().normalize();
    let view = DMat4::look_at_rh(DVec3::ZERO, fwd, up).as_mat4();
    let fovy = 2.0 * ((fov_x.to_radians() / 2.0).tan() / aspect).atan();
    let world = Mat4::perspective_rh(fovy, aspect, 0.5, 150_000.0) * view;
    let near = Mat4::perspective_rh(fovy, aspect, 0.02, 20.0) * view;
    (world, near, eye)
}

/// A station's view frame (body coordinates, looking along x) and horizontal field of view: a
/// gunner's along the gun, a bombardier's head turned by `aim` (azimuth, tangage) or, at the
/// sight, the sight's line (docs/behavior/cockpit.md, "Bombardier stations").
fn station_view(
    info: &il2_data::CockpitInfo,
    cp: &cockpit::Cockpit,
    aim: (f32, f32),
) -> (Mat4, f32) {
    if !is_auxiliary(info) {
        return (cp.camera_frame(), 90.0);
    }
    if cp.sighting {
        return (cp.sight_frame(), cp.sight_fov());
    }
    let at = cp.camera_frame().w_axis.truncate();
    (
        Mat4::from_translation(at) * cockpit::orient_matrix(aim.0, aim.1, 0.0),
        90.0,
    )
}

fn is_bombardier(info: &il2_data::CockpitInfo) -> bool {
    info.kind == il2_data::CockpitKind::Bombardier
}

/// A station where the player turns the head rather than a gun (`CockpitAuxiliary`: the
/// bombardier's and the copilot's).
fn is_auxiliary(info: &il2_data::CockpitInfo) -> bool {
    matches!(
        info.kind,
        il2_data::CockpitKind::Bombardier | il2_data::CockpitKind::Copilot
    )
}

/// Hides the crew figures (nodes `Pilot…`, `Head…`) of an aircraft seen from its cockpit.
fn hide_crew(nodes: &mut [Mat4], names: &[String]) {
    for (m, name) in nodes.iter_mut().zip(names) {
        let n = name.to_ascii_lowercase();
        if n.starts_with("pilot") || n.starts_with("head") {
            *m = Mat4::ZERO;
        }
    }
}

fn gun_readings(guns: &[weapons::Gun]) -> Vec<cockpit::GunReading<'_>> {
    guns.iter()
        .map(|g| cockpit::GunReading {
            hook: g.hook.as_deref().unwrap_or(""),
            ammo: g.ammo,
            firing: g.firing,
            trigger: g.trigger,
        })
        .collect()
}

/// Structural failures, ground strikes and wreckage for one tick, with their dust and fire.
fn airframe_step(
    af: &mut airframe::Airframe,
    sim: &mut Sim,
    field: &HeightField,
    combat: &mut Combat,
    view: &mut view::WorldView,
) {
    af.update(sim, field, TICK);
    for (at, power) in std::mem::take(&mut af.crashes) {
        let what = if power > 0.0 {
            particles::Impact::Blast { power }
        } else {
            particles::Impact::Shot { mass: 1.0 }
        };
        particles::impact(&mut view.effects, at, what, false, true, &mut combat.rng);
        if power > 0.0 {
            combat.booms.push((at, power));
        }
    }
    // Spray or dust under an aircraft skimming the surface, about twice a second.
    if sim.on_ground && sim.vel.length() > 16.67 && combat.rng.uniform() < 0.06 {
        let ground = field.height_at(sim.pos.x, sim.pos.y);
        let at = DVec3::new(sim.pos.x, sim.pos.y, ground + 0.2);
        particles::surface_touch(&mut view.effects, at, sim.gear.water_points > 0, false);
    }
    for (a, b, width) in std::mem::take(&mut view.objects.collapses) {
        eprintln!("bridge part down at {:.0?}", a.lerp(b, 0.5));
        particles::bridge_collapse(&mut view.effects, a, b, width, &mut combat.rng);
    }
}

/// The player's damaged systems this tick (`il2_fm::systems`): tank and engine explosions,
/// messages, and the smoke and fire trails.
fn systems_step(
    af: &mut airframe::Airframe,
    sim: &mut Sim,
    assets: &world::AircraftAssets,
    view: &mut view::WorldView,
    combat: &mut Combat,
    trails: &mut smoke::Trails,
) {
    for ev in std::mem::take(&mut sim.systems.events) {
        system_event(af, sim, assets, &ev);
        if let il2_fm::systems::Event::EngineExplodes(e) = ev {
            let at = sim.pos
                + sim.ori
                    * assets
                        .hook_frames
                        .iter()
                        .find(|(h, _)| h.eq_ignore_ascii_case(&format!("_Engine{}Smoke", e + 1)))
                        .map_or(DVec3::ZERO, |(_, m)| m.w_axis.truncate().as_dvec3());
            particles::impact(
                &mut view.effects,
                at,
                particles::Impact::Blast { power: 1.248 },
                false,
                true,
                &mut combat.rng,
            );
        }
    }
    let wing: [bool; 4] = std::array::from_fn(|t| {
        assets.tank_chunks[t]
            .as_deref()
            .is_some_and(|c| c.to_ascii_lowercase().starts_with("wing"))
    });
    trails.update(&mut view.effects, sim, &assets.hook_frames, &wing);
    crash_fire(af, sim, view, combat, trails);
}

/// Realistic Landings (`Gear.processingCollisionEffect`): the player's aircraft on land sinking
/// faster than 20 m/s catches fire 2 % of the ticks, once a flight, and explodes 20–50 s later
/// (at once with bombs aboard); fire and heavy black smoke rise from it meanwhile.
fn crash_fire(
    af: &mut airframe::Airframe,
    sim: &mut Sim,
    view: &mut view::WorldView,
    combat: &mut Combat,
    trails: &mut smoke::Trails,
) {
    let up = DVec3::Z;
    if let Some((left, ids)) = trails.crash.as_mut() {
        for &id in ids.iter() {
            view.effects.follow(id, sim.pos, up);
        }
        *left -= TICK;
        if *left > 0.0 {
            return;
        }
        for id in std::mem::take(ids) {
            view.effects.detach(id);
        }
        trails.crash = None;
        if !sim.structure.destroyed {
            af.collision(sim, "CF_D0");
            particles::impact(
                &mut view.effects,
                sim.pos,
                particles::Impact::Blast { power: 10.0 },
                false,
                true,
                &mut combat.rng,
            );
        }
        return;
    }
    let on_land = sim.gear.on_ground() && sim.gear.water_points == 0;
    if trails.crash_used
        || !sim.realistic_landings
        || !on_land
        || sim.vel.dot(up) >= -20.0
        || combat.rng.uniform() >= 0.02
    {
        return;
    }
    trails.crash_used = true;
    let bombs = combat
        .stores
        .iter()
        .find(|s| s.trigger == 3)
        .is_some_and(|s| s.count > 0);
    let delay = if bombs {
        0.0
    } else {
        20.0 + 30.0 * combat.rng.uniform()
    };
    let ids = if delay > 0.0 {
        ["FireGND", "BlackHeavyGND"]
            .iter()
            .filter_map(|e| {
                let path = format!("3DO/Effects/Aircraft/{e}.eff");
                view.effects.attach(&path, sim.pos, up, 1.0)
            })
            .collect()
    } else {
        Vec::new()
    };
    eprintln!("hard landing: fire, explosion in {delay:.0} s");
    trails.crash = Some((delay, ids));
}

/// Where crew member `seat` leaves the aircraft (`_ExternalBail0<seat+1>`, else the aircraft's
/// position), turned by a random −45…45° in yaw: position and orientation.
pub fn bail_place(
    sim: &Sim,
    assets: &world::AircraftAssets,
    seat: usize,
    r: f64,
) -> (DVec3, glam::DQuat) {
    let hook = format!("_ExternalBail0{}", seat + 1);
    let local = assets
        .hook_frames
        .iter()
        .find(|(h, _)| h.eq_ignore_ascii_case(&hook))
        .map_or(Mat4::IDENTITY, |(_, m)| *m)
        .as_dmat4();
    let (_, rot, at) = local.to_scale_rotation_translation();
    let yaw = glam::DQuat::from_rotation_z(((r * 90.0) - 45.0).to_radians());
    (sim.pos + sim.ori * at, sim.ori * rot * yaw)
}

/// One system event on an aircraft's airframe (shared by the player and the AI).
pub fn system_event(
    af: &mut airframe::Airframe,
    sim: &mut Sim,
    assets: &world::AircraftAssets,
    ev: &il2_fm::systems::Event,
) {
    use il2_fm::systems::Event;
    match ev {
        Event::TankExplodes(t) => {
            if let Some(c) = assets.tank_chunks.get(*t).cloned().flatten() {
                af.collision(sim, &c);
            }
            if sim.systems.scheme1 {
                af.collision(sim, "CF_D0");
            }
        }
        Event::EngineExplodes(e) => {
            if let Some(c) = assets.engine_chunks.get(*e).cloned().flatten() {
                af.collision(sim, &c);
            }
        }
        Event::Message(m) => af.messages.push((*m).to_owned()),
        Event::CrewDead(0) => af.messages.push("PilotKilled".to_owned()),
        Event::CrewBails(i) => af.bailed.push(*i),
        Event::CanopyOff => af.blow_off(sim, "Blister1_D0"),
        _ => {}
    }
}

/// Everything bullets can hit this tick: the player (id 0) and the AI aircraft.
/// An aircraft's turrets' rest frames (`Turret<k>A` at rest), which gunners' angles are
/// measured in.
fn turret_rest(assets: &world::AircraftAssets) -> Vec<glam::DMat3> {
    let names = &assets.rig.names;
    let find = |n: &str| names.iter().position(|s| s.eq_ignore_ascii_case(n));
    let rest = assets.rig.pose(&[]);
    (1..=9)
        .map_while(|k| {
            let a = find(&format!("Turret{k}A_D0"))?;
            find(&format!("Turret{k}B_D0"))?;
            Some(glam::DMat3::from_mat4(rest.get(a)?.as_dmat4()))
        })
        .collect()
}

fn build_targets(
    sim: &Sim,
    assets: &world::AircraftAssets,
    af: &airframe::Airframe,
    traffic: Option<&traffic::Traffic>,
    ground: Option<&ground::Ground>,
    net: Option<&net::Net>,
) -> Vec<hitbox::Target> {
    let mut nodes = world::pose(assets, &sim);
    af.apply(&mut nodes, sim);
    let mut out = vec![
        hitbox::Target::new(0, sim.pos, sim.ori, &nodes, &assets.boxes).with_hulls(&assets.hulls),
    ];
    if let Some(t) = traffic {
        t.targets(&mut out);
    }
    if let Some(g) = ground {
        g.targets(&mut out);
    }
    if let Some(n) = net {
        n.targets(&mut out);
    }
    out
}

/// Blasts on aircraft (bombs, rockets, shells, flak bursts), as the runtime's `msgExplosion`
/// (`blast`).
fn aircraft_blasts(
    combat: &mut Combat,
    targets: &[hitbox::Target],
    sim: &mut Sim,
    af: &mut airframe::Airframe,
    assets: &world::AircraftAssets,
    traffic: Option<&mut traffic::Traffic>,
) {
    struct V<'a> {
        sim: &'a mut Sim,
        af: &'a mut airframe::Airframe,
        assets: &'a world::AircraftAssets,
        traffic: Option<&'a mut traffic::Traffic>,
    }
    impl blast::Victims for V<'_> {
        fn visible(&self, id: usize, part: &str) -> bool {
            if id == 0 {
                self.af.visible_level(part).is_some()
            } else {
                self.traffic
                    .as_ref()
                    .is_some_and(|t| t.part_visible(id - 1, part))
            }
        }
        fn hit_by(&mut self, id: usize, owner: usize) {
            if let (true, Some(t)) = (id > 0, self.traffic.as_deref_mut()) {
                t.hit_by(id - 1, owner);
            }
        }
        fn levels(&mut self, id: usize, n: usize, chunk: &str) {
            if id == 0 {
                self.af.next_dmg_levels(self.sim, n, chunk);
            } else if let Some(t) = self.traffic.as_deref_mut() {
                t.dmg_levels(id - 1, n, chunk);
            }
        }
        fn chunk(&mut self, id: usize, node: usize, tnt: f64) {
            if id == 0 {
                self.af.shot(self.sim, node, tnt, &self.assets.toughness);
            } else if let Some(t) = self.traffic.as_deref_mut() {
                t.shot(id - 1, node, tnt);
            }
        }
        fn splinter(
            &mut self,
            id: usize,
            parts: &[hitbox::PartHit],
            vel: DVec3,
            mass: f64,
            kind: i32,
        ) {
            if id == 0 {
                let mut shot = airframe::Shot::new(vel, self.sim.vel, self.sim.ori, mass, kind);
                let mut jams = Vec::new();
                hitbone::bullet(self.af, self.sim, self.assets, parts, &mut shot, &mut jams);
            } else if let Some(t) = self.traffic.as_deref_mut() {
                t.bullet(id - 1, parts, vel, mass, kind);
            }
        }
    }
    if combat.blasts.is_empty() {
        return;
    }
    let mut v = V {
        sim,
        af,
        assets,
        traffic,
    };
    if std::env::var_os("IL2_TRACE").is_some() {
        for b in &combat.blasts {
            eprintln!(
                "blast {:.3} kg type {} radius {:.0} m at {:.0?}",
                b.power, b.power_type, b.radius, b.at
            );
        }
    }
    blast::apply(&combat.blasts, targets, &mut v, &mut combat.rng, |id| {
        id < ground::ID_BASE && id < net::ID_BASE
    });
}

/// Credits the aircraft and ground units destroyed this step to the player (`army`), when
/// the player had a hand in it (`ScoreCounter`).
fn credit_deaths(
    tally: &mut score::Tally,
    traffic: Option<&mut traffic::Traffic>,
    ground: Option<&mut ground::Ground>,
    army: u8,
) -> CoopNews {
    let mut news = CoopNews::default();
    let trace = std::env::var_os("IL2_TRACE").is_some();
    // Co-op client pilots (`REMOTE` + number): their part goes to them; here they count as
    // someone else.
    let remote = |w: Option<usize>| {
        w.and_then(|k| k.checked_sub(traffic::REMOTE))
            .map(|k| k as u32)
    };
    let local = |w: Option<usize>| w.map(|k| if k >= traffic::REMOTE { usize::MAX } else { k });
    if let Some(t) = traffic {
        // A co-op client's aircraft follow the host's, which credits the kills.
        let puppet = t.puppet;
        for (n, a, entry, killer, assist, branch) in t.take_deaths() {
            if puppet {
                continue;
            }
            // For the radio: who shot it down (`speakNiceKill`).
            if let Some(k) = killer.filter(|&k| k < traffic::REMOTE) {
                news.kills.push((k, a, n));
            }
            let enemy_of = |pilot_army: u8| a != pilot_army && a != 0;
            for (to, is_killer) in [(remote(killer), true), (remote(assist), false)] {
                let (Some(to), Some(entry)) = (to, entry) else {
                    continue;
                };
                // The client is on the host's side in co-op.
                news.credits.push((
                    to,
                    net::Credit {
                        n,
                        entry,
                        enemy: enemy_of(army),
                        killer: is_killer,
                        assist: if is_killer {
                            if assist.is_some() {
                                2
                            } else {
                                0
                            }
                        } else {
                            1
                        },
                        branch: branch.clone(),
                    },
                ));
            }
            let (killer, assist) = (local(killer), local(assist));
            if trace && (killer == Some(0) || assist == Some(0)) {
                eprintln!("score: aircraft {n} destroyed (killer {killer:?}, assist {assist:?})");
            }
            // Shared Kills Historical: both killer and assister of such a country.
            let country = |who: usize| {
                if who == 0 {
                    tally.player_country.clone()
                } else {
                    t.planes
                        .get(who - 1)
                        .map(|p| p.country.clone())
                        .unwrap_or_default()
                }
            };
            let assist = assist.filter(|&s| {
                !tally.historical
                    || killer.is_some_and(|k| {
                        k != usize::MAX
                            && score::shares_historically(&country(k))
                            && score::shares_historically(&country(s))
                    })
            });
            tally.victim = branch;
            tally.credit(entry, a != army && a != 0, killer, assist);
        }
    }
    if let Some(g) = ground {
        for (a, entry, killer, col, unit) in g.take_deaths() {
            if trace && killer == Some(0) {
                eprintln!("score: ground unit destroyed, entry {entry:?}");
            }
            news.ground.push((col, unit, killer == Some(0)));
            if let Some(k) = killer.filter(|&k| k < traffic::REMOTE) {
                news.targets.push((k, a));
            }
            tally.credit(entry, a != army && a != 0, local(killer), None);
        }
    }
    news
}

/// What the co-op pilots are to hear of the deaths credited this step.
#[derive(Default)]
struct CoopNews {
    /// Kills of the host's AI aircraft to credit to client pilots (pilot number, credit).
    credits: Vec<(u32, net::Credit)>,
    /// Ground units destroyed: column, unit, by us.
    ground: Vec<(usize, usize, bool)>,
    /// For the radio: aircraft and ground units destroyed (who did it, as `hit_by` codes them,
    /// and the victim's side).
    kills: Vec<(usize, u8, usize)>,
    targets: Vec<(usize, u8)>,
}

impl CoopNews {
    /// Sends it: the host credits its clients and tells everyone of every ground unit lost; a
    /// client tells the host of the units it destroyed.
    fn send(self, mut net: Option<&mut net::Net>) {
        // Over the original protocol: the statics and guns we destroyed (the host: all).
        if let Some(net) = net.as_deref_mut().filter(|n| n.original_role().is_some()) {
            let host = net.original_role() == Some(true);
            for (col, unit, ours) in self.ground {
                if host || ours {
                    net.ground_dead(col, unit);
                }
            }
            return;
        }
        let Some(net) = net.filter(|n| n.is_coop()) else {
            return;
        };
        let host = net.is_coop_host();
        for (to, c) in &self.credits {
            net.coop_credit(*to, c);
        }
        for (col, unit, ours) in self.ground {
            if host || ours {
                net.ground_dead(col, unit);
            }
        }
    }
}

/// The mission's front markers (`[FrontMarker]`: name, x, y, army).
fn front_markers(mission: Option<&str>) -> Vec<(f64, f64, u8)> {
    let Some(data) = mission
        .filter(|p| std::path::Path::new(p).is_absolute())
        .and_then(|p| std::fs::read(p).ok())
    else {
        return Vec::new();
    };
    let f = il2_formats::SectFile::parse(&data);
    f.section_ci("FrontMarker")
        .map(|s| {
            s.entries
                .iter()
                .filter_map(|(_, v)| {
                    let t: Vec<f64> = v
                        .split_whitespace()
                        .filter_map(|x| x.parse().ok())
                        .collect();
                    (t.len() >= 3).then(|| (t[0], t[1], t[2] as u8))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether (x, y) is enemy ground for `army`: the nearest front marker belongs to the other side
/// (false without markers).
fn enemy_ground(markers: &[(f64, f64, u8)], x: f64, y: f64, army: u8) -> bool {
    markers
        .iter()
        .min_by(|a, b| {
            let d = |m: &(f64, f64, u8)| (m.0 - x).powi(2) + (m.1 - y).powi(2);
            d(a).total_cmp(&d(b))
        })
        .is_some_and(|m| m.2 != 0 && m.2 != army)
}

/// The flight report's lines on the player's flight (`docs/behavior/campaign.md`, "Roster"):
/// `flight <place> <lost> <dead> <bailed> <aircraft kills> <ground kills> <wounded>
/// <enemy ground>`, the player's own line marked `player`.
fn flight_report(
    traffic: Option<&traffic::Traffic>,
    tally: &score::Tally,
    sim: &Sim,
    mission: Option<&str>,
) -> String {
    let Some(t) = traffic else {
        return String::new();
    };
    let markers = front_markers(mission);
    let army = t.player_army;
    let mut out = String::new();
    if let Some(slot) = t.player_slot() {
        let (air, ground) = tally.kills();
        let wound = sim.systems.crew.first().copied().unwrap_or(0);
        out += &format!(
            "flight {slot} {} {} {} {air} {ground} {} {} player\n",
            sim.structure.destroyed as u8,
            (wound >= 100) as u8,
            sim.systems.bailing_out as u8,
            (wound > 0 && wound < 100) as u8,
            enemy_ground(&markers, sim.pos.x, sim.pos.y, army) as u8,
        );
    }
    for (n, slot, lost, dead, bailed, wounded, (x, y)) in t.player_flight() {
        let (air, ground) = tally.by_ai.get(&n).copied().unwrap_or_default();
        out += &format!(
            "flight {slot} {} {} {} {air} {ground} {} {}\n",
            lost as u8,
            dead as u8,
            bailed as u8,
            wounded as u8,
            enemy_ground(&markers, x, y, army) as u8,
        );
    }
    out
}

/// The sides' losses for DGen's front: `sides <planes red> <planes blue> <crews red>
/// <crews blue> <ground red> <ground blue>`: aircraft lost and pilots killed (the player's
/// among them), and ground units destroyed.
fn sides_report(
    traffic: Option<&traffic::Traffic>,
    ground: Option<&ground::Ground>,
    sim: &Sim,
) -> String {
    let Some(t) = traffic else {
        return String::new();
    };
    let (mut planes, mut crew) = t.losses();
    let me = (t.player_army.clamp(1, 2) - 1) as usize;
    planes[me] += sim.structure.destroyed as u32;
    crew[me] += sim.systems.crew.first().is_some_and(|&w| w >= 100) as u32;
    let mut lost = [0u32; 2];
    for (_, c, u) in ground.into_iter().flat_map(|g| g.units()) {
        if !u.alive && (1..=2).contains(&c.army) {
            lost[(c.army - 1) as usize] += 1;
        }
    }
    format!(
        "sides {} {} {} {} {} {}\n",
        planes[0], planes[1], crew[0], crew[1], lost[0], lost[1]
    )
}

/// Gunfire and blasts on ground units; destroyed ones burst into flames.
fn ground_hits(combat: &mut Combat, ground: &mut ground::Ground, view: &mut view::WorldView) {
    let mut killed = Vec::new();
    for (b, h) in &combat.hits {
        let weapons::Hit::Aircraft(id, node, _, _) = h else {
            continue;
        };
        if *id >= ground::ID_BASE {
            let ty = b.ty();
            let v = b.vel.length();
            let e = 0.5 * ty.mass * v * v;
            if let Some(at) = ground.shot(*id, *node, b.vel, e, b.owner, &mut combat.rng) {
                killed.push(at);
            }
        }
    }
    for &(at, power, owner) in &combat.tick_booms {
        killed.extend(ground.explode(at, power, owner, &mut combat.rng));
    }
    for at in killed {
        eprintln!("ground unit destroyed at {:.0?}", at);
        particles::impact(
            &mut view.effects,
            at,
            particles::Impact::Blast { power: 5.0 },
            false,
            true,
            &mut combat.rng,
        );
        combat.booms.push((at, 5.0));
    }
}

/// Bullet hits on aircraft from the last step: kinetic energy as TNT (2.4·10⁻⁷ kg/J) plus half the
/// charge of high-explosive rounds.
fn apply_aircraft_hits(
    combat: &Combat,
    sim: &mut Sim,
    af: &mut airframe::Airframe,
    assets: &world::AircraftAssets,
    mut traffic: Option<&mut traffic::Traffic>,
) -> Vec<(i32, i32)> {
    let mut player_jams = Vec::new();
    for (b, h) in &combat.hits {
        let weapons::Hit::Aircraft(id, node, _, parts) = h else {
            continue;
        };
        let ty = b.ty();
        // The round itself through the parts it crosses; its explosive goes off as a blast
        // (`aircraft_blasts`).
        if std::env::var_os("IL2_TRACE").is_some() {
            eprintln!(
                "{} hit aircraft {id} in node {node}: {} parts",
                b.spec.name,
                parts.len()
            );
        }
        if *id == 0 {
            let mut shot = airframe::Shot::new(b.vel, sim.vel, sim.ori, ty.mass, ty.shot_type());
            let mut jams = Vec::new();
            hitbone::bullet(af, sim, assets, parts, &mut shot, &mut jams);
            player_jams.extend(jams);
        } else if *id < ground::ID_BASE {
            if let Some(t) = traffic.as_deref_mut() {
                t.hit_by(id - 1, b.owner);
                t.bullet(id - 1, parts, b.vel, ty.mass, ty.shot_type());
            }
        }
    }
    player_jams
}

/// Our rounds that hit other pilots' aircraft: the damage goes to their owners.
fn net_hits(combat: &Combat, net: &mut net::Net) {
    for (b, h) in &combat.hits {
        let weapons::Hit::Aircraft(id, node, _, _) = h else {
            continue;
        };
        if *id >= net::ID_BASE {
            let ty = b.ty();
            let speed = b.vel.length();
            let mut tnt = 0.5 * ty.mass * speed * speed * 2.4e-7;
            if ty.power > 0.0 && ty.power_radius > 0.0 {
                tnt += 0.5 * (ty.power + 0.03 * ty.mass);
            }
            net.shot(*id, *node, tnt);
        }
    }
}

/// Command-line options without the named ones (and their values).
fn options_without(names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in std::env::args().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if names.contains(&a.as_str()) {
            skip = true;
            continue;
        }
        if names.iter().any(|n| a.starts_with(&format!("{n}="))) {
            continue;
        }
        out.push(a);
    }
    out
}

/// The command-line options a recorded track repeats: everything but recording, playback and result
/// options.
fn record_options() -> Vec<String> {
    options_without(&[
        "--record",
        "--play",
        "--result",
        "--root",
        "--quit-after",
        "--time-scale",
        "--capture-at",
        "--capture-prefix",
        "--view-plane",
        "--exit-at-end",
        "--host",
        "--join",
        "--name",
        "--password",
        "--server-name",
        "--max-players",
    ])
}

struct Playback {
    track: track::Track,
    /// The last frame whose events are applied.
    idx: usize,
    t: f64,
    /// Ground units the track destroys: time, column, unit, where; soonest last.
    deaths: Option<Vec<(f64, ground::Victim)>>,
    /// Vehicles' recorded paths (track s, x, y), soonest first point last.
    paths: Vec<Vec<(f64, glam::DVec2)>>,
    /// Big ships' part-state and settling messages: track s, column, unit, message; soonest
    /// last.
    ship_msgs: Vec<(f64, usize, usize, Vec<u8>)>,
}

fn new_airframe(a: &world::AircraftAssets) -> airframe::Airframe {
    airframe::Airframe::new(
        a.rig.names.clone(),
        a.rig.parents.clone(),
        &a.hidden,
        a.gear_chunks.clone(),
    )
}

fn place(r: &Renderer, terrain: &il2_render::GpuTerrain, plane: &GpuMesh, s: &Sim, eye: DVec3) {
    r.set_transform(&terrain.mesh, Mat4::from_translation((-eye).as_vec3()));
    r.set_transform(
        plane,
        DMat4::from_rotation_translation(s.ori, s.pos - eye).as_mat4(),
    );
}

/// What the weapon selector fires (Tab, gamepad L to choose, gamepad R to fire), by the
/// original's trigger groups: 0 machine guns, 1 cannons, 2 rockets, 3 bombs and torpedoes
/// (`docs/behavior/controls.md`, "Weapon selection").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WeaponGroup {
    AllGuns,
    MachineGuns,
    Cannons,
    Rockets,
    Bombs,
}

impl WeaponGroup {
    const ORDER: [WeaponGroup; 5] = [
        WeaponGroup::AllGuns,
        WeaponGroup::MachineGuns,
        WeaponGroup::Cannons,
        WeaponGroup::Rockets,
        WeaponGroup::Bombs,
    ];

    fn triggers(self) -> [bool; 4] {
        match self {
            WeaponGroup::AllGuns => [true, true, false, false],
            WeaponGroup::MachineGuns => [true, false, false, false],
            WeaponGroup::Cannons => [false, true, false, false],
            WeaponGroup::Rockets => [false, false, true, false],
            WeaponGroup::Bombs => [false, false, false, true],
        }
    }

    fn name(self) -> &'static str {
        match self {
            WeaponGroup::AllGuns => "all guns",
            WeaponGroup::MachineGuns => "machine guns",
            WeaponGroup::Cannons => "cannons",
            WeaponGroup::Rockets => "rockets",
            WeaponGroup::Bombs => "bombs",
        }
    }

    /// Rounds or stores left for this group.
    fn ammo(self, c: &Combat) -> i32 {
        let t = self.triggers();
        let on = |trigger: i32| usize::try_from(trigger).is_ok_and(|n| t.get(n) == Some(&true));
        c.guns
            .iter()
            .filter(|g| on(g.trigger))
            .map(|g| g.ammo.max(0))
            .sum::<i32>()
            + c.stores
                .iter()
                .filter(|s| on(s.trigger))
                .map(|s| s.count.max(0))
                .sum::<i32>()
    }

    /// The groups this aircraft has something left for. Machine guns and cannons are offered on
    /// their own only when it carries both.
    fn available(c: &Combat) -> Vec<WeaponGroup> {
        let has = |trigger: i32| {
            c.guns.iter().any(|g| g.trigger == trigger && g.ammo > 0)
                || c.stores.iter().any(|s| s.trigger == trigger && s.count > 0)
        };
        let both = has(0) && has(1);
        WeaponGroup::ORDER
            .into_iter()
            .filter(|g| match g {
                WeaponGroup::AllGuns => has(0) || has(1),
                WeaponGroup::MachineGuns | WeaponGroup::Cannons => both,
                WeaponGroup::Rockets => has(2),
                WeaponGroup::Bombs => has(3),
            })
            .collect()
    }
}

/// The player's guns and the bullets in flight.
struct Combat {
    /// Realistic Gunnery off: the player's rounds fly arcade-style and the guns don't kick.
    arcade: bool,
    guns: Vec<weapons::Gun>,
    stores: Vec<weapons::Store>,
    projectiles: Vec<weapons::Projectile>,
    bullets: Vec<weapons::Bullet>,
    rng: weapons::Rng,
    /// The player released bombs since last asked.
    bombs_away: bool,
    hits: Vec<(weapons::Bullet, weapons::Hit)>,
    /// Explosions of the last steps (point, kg TNT), for sound.
    booms: Vec<(DVec3, f64)>,
    /// Explosions of the last step only (bombs, rockets, shells), for ground units, with who
    /// caused them (0 the player, 1 + n AI aircraft n).
    tick_booms: Vec<(DVec3, f64, usize)>,
    /// The same explosions with their kind, reach and mass, for aircraft (`blast`).
    blasts: Vec<blast::Blast>,
    /// All explosions since the track recorder last looked.
    boom_log: Vec<(DVec3, f64)>,
    /// What the player destroyed (`score`).
    tally: score::Tally,
    /// The player's shooting (`ScoreCounter`): rounds fired, rounds that struck something other
    /// than the ground, of those aircraft; bombs released and struck; rockets fired and struck.
    shots: [u32; 7],
    /// The player's bomb and rocket release modes.
    modes: weapons::ReleaseModes,
}

impl Combat {
    /// Counts the player's bombs and rockets that struck something: a map object, or a ground
    /// unit or ship where they came down.
    fn count_impacts(&mut self, ground: Option<&ground::Ground>) {
        let list = std::mem::take(
            &mut *weapons::PLAYER_IMPACTS
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        for (rocket, at, struck) in list {
            let unit = ground.is_some_and(|g| {
                g.ship_at(at).is_some()
                    || g.living().iter().any(|(_, p, _)| {
                        (p.x - at.x).hypot(p.y - at.y) < 6.0 && (p.z - at.z).abs() < 8.0
                    })
            });
            if struck || unit {
                self.shots[if rocket { 6 } else { 4 }] += 1;
            }
        }
    }

    fn new(guns: Vec<weapons::Gun>, stores: Vec<weapons::Store>) -> Self {
        Combat {
            arcade: false,
            guns,
            stores,
            projectiles: Vec::new(),
            bullets: Vec::new(),
            rng: weapons::Rng::new(0x5EED),
            bombs_away: false,
            hits: Vec::new(),
            booms: Vec::new(),
            tick_booms: Vec::new(),
            blasts: Vec::new(),
            boom_log: Vec::new(),
            tally: score::Tally::default(),
            shots: [0; 7],
            modes: weapons::ReleaseModes::default(),
        }
    }

    fn step(
        &mut self,
        sim: &mut Sim,
        triggers: &[bool; 4],
        field: &HeightField,
        view: &mut view::WorldView,
        targets: &[hitbox::Target],
    ) {
        let objects = &mut view.objects;
        let fired_from = self.bullets.len();
        let recoil = weapons::fire(
            &mut self.guns,
            triggers,
            sim.pos,
            sim.ori,
            sim.vel,
            TICK,
            &mut self.rng,
            0,
            &mut self.bullets,
        );
        for b in &mut self.bullets[fired_from..] {
            b.arcade = self.arcade;
        }
        self.shots[0] += (self.bullets.len() - fired_from) as u32;
        // The guns kick only with Realistic Gunnery (`Gun`: `gunMomentum`).
        if recoil != DVec3::ZERO && !self.arcade {
            // Gun recoil acts on the aircraft.
            sim.vel += sim.ori * recoil / sim.mass();
            // And shakes it (`gunMomentum`: the recoil moment × 3.5e-5; OpenIL2 takes the
            // recoil force with a 1 m arm).
            let k = recoil.length() / TICK * 3.5e-5;
            sim.produced_shake = sim.produced_shake.max(k);
        }
        let before = self.projectiles.len();
        sim.bay_lever |= weapons::release(
            &mut self.stores,
            triggers,
            sim.pos,
            sim.ori,
            sim.vel,
            TICK,
            &mut self.rng,
            &mut self.projectiles,
        );
        // Bombs went (trigger 3): those holding theirs for the player let go too.
        self.bombs_away |= triggers[3] && self.projectiles.len() > before;
        for q in &mut self.projectiles[before..] {
            q.owner = 0;
            // Rockets and guided bombs count as rockets (`RocketBomb`), the rest as bombs.
            if q.spec.rocket || q.spec.guided {
                self.shots[5] += 1;
            } else {
                self.shots[3] += 1;
            }
        }
        self.blasts.clear();
        let booms = weapons::fly(
            &mut self.projectiles,
            TICK,
            field,
            objects,
            &mut self.rng,
            Some(&mut self.blasts),
        );
        for &(at, power, killed, _) in &booms {
            eprintln!(
                "explosion of {power:.1} kg TNT at {:.0?}: {killed} objects destroyed",
                at
            );
        }
        self.hits.clear();
        weapons::advance(
            &mut self.bullets,
            TICK,
            field,
            objects,
            &mut self.rng,
            targets,
            &mut self.hits,
        );
        let fx = &mut view.effects;
        self.tick_booms.clear();
        self.tick_booms.extend(
            booms
                .iter()
                .map(|&(at, power, _, owner)| (at, power, owner)),
        );
        self.boom_log
            .extend(booms.iter().map(|&(at, power, _, _)| (at, power)));
        for (b, h) in &self.hits {
            let ty = b.ty();
            if ty.power > 0.0 && ty.power_radius > 0.0 {
                let at = match h {
                    weapons::Hit::Ground(p)
                    | weapons::Hit::Object(_, p, _)
                    | weapons::Hit::Aircraft(_, _, p, _)
                    | weapons::Hit::Air(p) => *p,
                };
                self.tick_booms
                    .push((at, ty.power + 0.03 * ty.mass, b.owner));
                // A round that struck an aircraft explodes in the chunk it hit.
                let direct = match h {
                    weapons::Hit::Aircraft(id, node, _, _) => Some((*id, *node)),
                    _ => None,
                };
                self.blasts.push(blast::Blast {
                    at,
                    power: ty.power + 0.03 * ty.mass,
                    power_type: ty.power_type,
                    radius: ty.power_radius,
                    mass: ty.mass,
                    direct,
                    owner: b.owner,
                });
            }
        }
        for &(at, power, _, _) in &booms {
            self.booms.push((at, power));
            particles::impact(
                fx,
                at,
                particles::Impact::Blast { power },
                at.z < 0.5,
                false,
                &mut self.rng,
            );
        }
        for (b, h) in &self.hits {
            if b.owner == 0 {
                match h {
                    weapons::Hit::Aircraft(id, ..) => {
                        self.shots[1] += 1;
                        self.shots[2] += (*id < ground::ID_BASE) as u32;
                    }
                    weapons::Hit::Object(..) => self.shots[1] += 1,
                    _ => {}
                }
            }
            let ty = b.ty();
            let (at, object) = match h {
                weapons::Hit::Ground(p) => (*p, false),
                weapons::Hit::Object(_, p, _) | weapons::Hit::Aircraft(_, _, p, _) => (*p, true),
                weapons::Hit::Air(p) => (*p, true),
            };
            let what = if ty.power > 0.0 && ty.power_radius > 0.0 {
                particles::Impact::Blast { power: ty.power }
            } else {
                particles::Impact::Shot { mass: ty.mass }
            };
            particles::impact(fx, at, what, at.z < 0.5 && !object, object, &mut self.rng);
            match h {
                weapons::Hit::Object(_, _, true) => {
                    eprintln!("{} destroyed a building", b.spec.name)
                }
                weapons::Hit::Object(_, _, false) if std::env::var_os("IL2_TRACE").is_some() => {
                    eprintln!("hit object")
                }
                weapons::Hit::Ground(p) if std::env::var_os("IL2_TRACE").is_some() => {
                    eprintln!("hit ground at {:.0?}", p)
                }
                _ => {}
            }
        }
        fx.update(TICK);
    }
}

struct Game {
    /// Smoke and fire of the player's damaged systems.
    trails: smoke::Trails,
    sim: Sim,
    airframe: airframe::Airframe,
    traffic: Option<traffic::Traffic>,
    ground: Option<ground::Ground>,
    flak: Vec<flak::Battery>,
    player_army: u8,
    mission: Option<il2_formats::mission::Mission>,
    /// The mission's wind with Wind & Turbulence on (`Wind`), and the draws its turbulence
    /// takes.
    wind: Option<il2_fm::wind::Wind>,
    wind_rng: weapons::Rng,
    /// The mission's time of day at the start, hours.
    start_hour: f64,
    /// The pilot's head with Head Shake or Wind & Turbulence (`HookPilot.headRoll`).
    head_motion: head_shake::Head,
    /// The stick response curves (Setup, Input) and their filters' last values.
    curves: curves::Curves,
    curve_last: [f64; 4],
    head_shake_on: bool,
    /// `i18n/hud_log`: the control log's texts.
    hud_log: std::collections::HashMap<String, String>,
    /// The radio orders menu shown (`OrdersTree`): 0 main, 1 wingman, 2 group, 3 technical;
    /// and the texts of `i18n/hud_order`.
    orders_menu: Option<orders::Menu>,
    /// Who the open orders page commands (`cset`).
    order_set: Vec<usize>,
    /// Frequency Enemy: the enemy's radio is heard, and no one of ours hears orders.
    order_freq_enemy: bool,
    /// Drop Bombs On My Command: the flight lets go when the player does.
    drop_with_me: bool,
    /// The player's regiment: its branch and country (`World.getPlayerLastCountry`).
    player_reg: Option<(String, String)>,
    /// Ground control's replies waiting to be said: when, speech country, actor and words.
    radio_later: Vec<(f64, &'static str, usize, Vec<String>)>,
    /// When the player's distance from an AI leader is next looked at (`speakDeviate…`).
    deviate_next: f64,
    /// The player flies an IL-2 (`IL_2` or a subclass): its gunner complains of high g.
    il2_family: bool,
    /// Kills and ground units destroyed since the radio last looked (`kill_calls`).
    call_news: (Vec<(usize, u8, usize)>, Vec<(usize, u8)>),
    /// Radio chatter of the player's flight.
    radio: radio::Radio,
    hud_order: std::collections::HashMap<String, String>,
    /// Misc Settings' HUD Log and Kill Info.
    hud_log_on: bool,
    kill_info: bool,
    /// Misc Settings' Show Morse As Text.
    show_morse: bool,
    /// Misc Settings' Mission Info HUD, and when targets were last checked for it (s).
    mission_info: bool,
    mission_info_at: f64,
    devicelink: Option<devicelink::DeviceLink>,
    recorder: Option<track::Recorder>,
    net: Option<net::Net>,
    /// Multiplayer: the aircraft as it started, with its full loadout, to fly again from.
    refly: Option<Box<(Sim, Vec<weapons::Gun>, Vec<weapons::Store>)>>,
    fms: il2_data::FlightModels,
    playback: Option<Playback>,
    /// Gun data by name, for rounds of played-back tracks.
    gun_specs: std::collections::HashMap<String, std::sync::Arc<weapons::GunSpec>>,
    /// Bomb and rocket types other pilots of a network game have released.
    ordnance_specs:
        std::collections::HashMap<String, Option<std::sync::Arc<weapons::OrdnanceSpec>>>,
    clock: f64,
    /// Original-protocol houses: how much of the kill log was looked at, and the objects the
    /// others destroyed.
    houses_seen: usize,
    remote_houses: std::collections::HashSet<usize>,
    /// Leave after this many seconds (automated runs).
    quit_after: Option<f64>,
    /// When the game started (wall clock), and the co-op host's automatic start (s after it).
    launched: Instant,
    coop_start: Option<f64>,
    objectives: objectives::Tracker,
    dl_axes: [Option<f64>; 3],
    dl_fire: [bool; 4],
    plane_name: String,
    assets: world::AircraftAssets,
    field: HeightField,
    terrain_data: Option<il2_render::TerrainData>,
    plane_data: Option<il2_render::MeshData>,
    renderer: Option<Renderer>,
    terrain: Option<il2_render::GpuTerrain>,
    plane: Option<GpuMesh>,
    cockpit_state: Option<cockpit::Cockpit>,
    cockpit: Option<GpuMesh>,
    /// The crew station the player sits at: 0 the pilot's, n the n-th gunner's
    /// (`assets.stations`), with each gunner's gun direction (`Orient` yaw, tangage) and mesh.
    station: usize,
    station_aim: Vec<(f32, f32)>,
    station_gpu: Vec<Option<GpuMesh>>,
    /// While the player mans a gun: the direction the aircraft holds (the pilot's seat empty).
    station_course: Option<DVec3>,
    /// The AI pilot flying the player's aircraft (Autopilot, or the player away from the pilot's
    /// seat) along the route (docs/behavior/controls.md, "Autopilot").
    autopilot: Option<ai::AiPilot>,
    /// The player switched the autopilot on.
    autopilot_on: bool,
    /// The pilot has bailed out: the aircraft flies on without him.
    player_out: bool,
    /// A remote pilot at one of our aircraft's guns (`docs/network/coop.md`, "Gunners"), and
    /// our turrets' rest frames (`Turret<k>A`) its angles are measured in.
    own_manned: Option<traffic::MannedTurret>,
    own_turret_rest: Vec<glam::DMat3>,
    /// The server has gone on to its next mission: this game ends and the next is set up.
    next_mission: bool,
    /// Co-op over the original protocol: we man a gun (the place's flight, aircraft and
    /// cockpit) of an aircraft another machine flies; our aircraft rides it. Its turret, and
    /// the hit targets that are the ridden aircraft (left out of our hits and collisions).
    gunner_seat: Option<(String, usize, usize)>,
    gunner_turret: usize,
    ride_ids: Vec<usize>,
    /// The level stabilizer is on (`CT.StabilizerControl`).
    stabilizer: bool,
    /// The course autopilot is on (`CT.courseAutopilotControl`), the heading bug (compass
    /// degrees, `headingBug`), and the Norden sight's turn (−1…1 of 30°), clutch and the
    /// heading it is clutched to.
    course_ap: bool,
    heading_bug: f64,
    norden_turn: f64,
    norden_clutch: bool,
    norden_clutched: f64,
    /// The rudder the stabilizer or course autopilot holds (`RudderControl`, which the pilot
    /// can't move while they fly).
    ap_rudder: f64,
    /// Held pilot commands that repeat after half a second (`HotKeyCmdFire.tick`), and since
    /// when.
    held_cmds: Vec<(&'static str, f64)>,
    /// `PadlockViewForward` held; `CockpitShow` hid the cockpit; `soundMuteKey`.
    padlock_forward: bool,
    cockpit_hidden: bool,
    muted: bool,
    /// The Setup's mouse sensitivity factor (`Setup::mouse_factor`).
    mouse_sens: f64,
    /// The cockpit view's horizontal field of view, degrees (`Main3D.FOVX`).
    fov: f32,
    /// What the aircraft icons show (`iconTypes`, 0–3).
    setup_icon_types: u8,
    /// The speed bar's units (`HUD.iDrawSpeed`): 0 off, 1 metric, 2 knots and feet, 3 mph and
    /// feet; OpenIL2's status panel instead with `--status-panel`.
    draw_speed: u8,
    status_panel: bool,
    /// `showMirror` (`Main3D.viewMirror`): 0 off, 1 without static objects, 2 all.
    view_mirror: u8,
    /// `autopilotAuto`: leaving the pilot's seat for a gun engages the AI pilot.
    auto_autopilot: bool,
    /// `cockpitUp`: the pilot's head raised over the open canopy (`HookPilot.bUp`).
    head_up: bool,
    /// The keyboard views (`HookKeys`): pan mode (else snap), the snap keys held (azimuth sum
    /// and count, tangage sum and count), and where the head is turning to (`_Azimut`,
    /// `_Tangage`, degrees, azimuth positive to the right).
    pan_view: bool,
    snaps: (i32, i32, i32, i32),
    head_to: Option<(f64, f64)>,
    /// The head's 6DoF moves (`HookPilot`): keys held (up, down, forward, back, right,
    /// left), and lean forward, lean to the left, raise (radians, radians, metres), each
    /// current and target.
    head_keys: [bool; 6],
    /// The network statistics shown (`HUD.bDrawNetStat`), and their page.
    net_stat: Option<usize>,
    /// `RudderLeft` / `RudderRight` held: full rudder (−1, 1), 0 none.
    rudder_full: i8,
    /// `ScreenShot` pressed: this frame is saved (`ScrShot`); in a network game at most one
    /// every 10 s (real time). The format from Setup.
    grab: bool,
    last_grab: Option<Instant>,
    screenshot_type: u8,
    /// `i18n/plane` and `i18n/army`, read when the statistics are first shown.
    stat_names: Option<(
        std::collections::HashMap<String, String>,
        std::collections::HashMap<String, String>,
    )>,
    lean: [f64; 3],
    lean_to: [f64; 3],
    /// The speed bar's G warning blink (`cnt`, `timeLoadLimit`).
    g_blink: (u32, f64),
    /// `OrdinanceView`: the camera follows the player's latest bomb or rocket.
    ord_view: bool,
    /// The mission's static cameras (`[StaticCamera]`: place, army) and the one viewed from
    /// (`StationaryCameraView`).
    static_cams: Vec<(DVec3, u8)>,
    static_view: Option<usize>,
    /// `OutsideViewFly`: on (`Some`), with the fly-by camera's place once chosen.
    fly_cam: Option<Option<(DVec3, f64)>>,
    /// `ViewEnemyAir` and the like: (ground, enemy, directed, the target) the outside camera
    /// keeps in view past the viewed aircraft; the target is a view index (aircraft) or a
    /// ground unit index.
    look: Option<(bool, bool, bool, usize)>,
    /// Gunsight dimmer and cockpit lamps (`cockpitDimControl`, `cockpitLightControl`).
    cockpit_dim: bool,
    cockpit_light: bool,
    /// The radio tuned to beacons (docs/behavior/radio-navigation.md), the side's decoys, the
    /// installed tables, and whether the aircraft has a ZB receiver and one pilot or engine.
    nav: radio_nav::Radio,
    /// The music (`CmdMusic`): the player, the mission's date for the stations' dated
    /// folders, the station and loudness last given it, the take-off/in-flight state
    /// (`RealFlightModel.airborneState`: 0 at the start, 1 on the ground, 2 airborne), and
    /// whether the crash music has played.
    music: music::Player,
    music_date: (u32, u32, u32),
    music_station: Option<String>,
    music_level: f32,
    music_air: u8,
    music_crashed: bool,
    nav_decoys: Vec<glam::DVec2>,
    nav_tables: radio_nav::Tables,
    nav_zb: bool,
    nav_single: bool,
    /// The gunsight reticle's brightness, 0 … 1.4 in steps of 0.2 (`CockpitPilot`
    /// `reticleBrightness`).
    reticle_brightness: f32,
    /// Time compression (`Time.setSpeed`): 0.25…8 in single player.
    time_speed: f64,
    /// Time skip (`TimeSkip`) under way: the waypoint it started at, the hits taken then, and
    /// whether the autopilot was already on.
    skip: Option<(usize, u32, bool)>,
    /// The player's own paratrooper, whom the camera follows.
    player_para: Option<u64>,
    /// The aircraft's bomb sight (docs/behavior/weapons.md, "Bomb sights").
    sight: bombsight::BombSight,
    /// The sight has released the bombs: the bomb trigger stays held.
    sight_release: bool,
    /// Hours since midnight.
    time_of_day: f64,
    /// In the cockpit (F1), head turned by (yaw, pitch).
    in_cockpit: bool,
    /// The aircraft the outside cameras look at: 0 own, n = AI aircraft n − 1 (F8 cycles).
    view_target: usize,
    exit_at_end: bool,
    head: (f64, f64),
    /// Padlock (`HookPilot`): the AI aircraft the head follows, and how long (s) it has been
    /// out of the head's reach or gone.
    padlock: Option<(Padlocked, f64)>,
    view: view::WorldView,
    env: il2_render::Environment,
    combat: Combat,
    collisions: collide::Collisions,
    vfs: Arc<il2_vfs::Vfs>,
    audio: audio::Audio,
    hud: hud::Hud,
    keys: HashSet<KeyCode>,
    /// Training: instructor lines (s from the start, text), the next one's index, and the
    /// line shown.
    subtitles: Vec<(f64, String)>,
    subtitle_next: usize,
    subtitle: Option<String>,
    /// The key bindings (`controls.ini` of the user data directory).
    bind: bindings::Bindings,
    #[cfg(feature = "gamepad")]
    gilrs: Option<Gilrs>,
    /// The stick, and the axes `--joy-map` gives it instead of the saved ones.
    joystick: Option<(joystick::Joystick, Option<Vec<joystick::AxisBind>>)>,
    /// What each move command last set from its axis.
    axis_last: HashMap<&'static str, f64>,
    /// The joystick is a gamepad and no axis mapping was given: the gamepad scheme applies.
    pad_mode: bool,
    /// The install, and a settings page from the Esc menu with its input for the next frame.
    install: PathBuf,
    settings: Option<Box<menu::Menu>>,
    settings_open: bool,
    settings_input: menu::embed::Input,
    settings_atlas: bool,
    pending_page: Option<menu::embed::Page>,
    settings_closed: bool,
    /// The map pad (`GUIPad`, M), and the right mouse button.
    map_pad: pad::Pad,
    right_down: bool,
    /// Keys the gamepad's buttons hold down.
    pad_held: Vec<KeyCode>,
    /// The modifier held (1 Shift, 2 Ctrl, 3 Alt) and the keys pressed as combinations.
    mods: u8,
    combo_held: HashMap<KeyCode, usize>,
    /// The stick's buttons and hat direction as last seen, and the commands they hold.
    joy_buttons: [bool; 32],
    joy_pov: Option<bindings::Trigger>,
    trig_held: HashMap<bindings::Trigger, usize>,
    /// The gamepad's fire button (R) is held: fires `weapon`.
    pad_fire: bool,
    /// The weapon the selector has chosen (Tab, gamepad L).
    weapon: WeaponGroup,
    inputs: Inputs,
    last: Instant,
    acc: f64,
    /// Free orbit camera around the aircraft: (yaw, pitch, distance), relative to the heading.
    orbit: Option<(f64, f64, f64)>,
    dragging: bool,
    cursor: Option<(f64, f64)>,
    /// Mouse aim (F4): the target direction, the pilot that flies the nose onto it, the camera
    /// distance; while C is held the camera looks around on its own (`free_look`) and the
    /// target stays. `manual` marks the axes the keyboard or stick are overriding.
    mouse_aim: bool,
    aim: mouse_aim::Aim,
    aim_pilot: mouse_aim::AimPilot,
    /// Stability assist for flying by hand (`assist`).
    assist: assist::Assist,
    /// Enemy aircraft are marked on the HUD (`--mark-enemies`: the dogfight mission).
    mark_enemies: bool,
    aim_dist: f64,
    free_look: Option<mouse_aim::Aim>,
    /// The free look was started by the gamepad's right stick (ends when it is let go).
    pad_free_look: bool,
    manual: [bool; 3],
    aim_script: Vec<(f64, f64, f64)>,
    focused: bool,
    /// The Esc menu is open (`pause`); single-player time stands still meanwhile.
    paused: bool,
    /// A left click on the Esc menu, for the next frame.
    pause_click: bool,
    pause_labels: Option<pause::Labels>,
    /// Quit Mission was chosen.
    quit: bool,
    /// Return to mission was chosen (applied after the frame).
    resume: bool,
    /// Start in a window instead of full screen (`--windowed`).
    windowed: bool,
    /// The difficulty settings (`--difficulty`).
    difficulty: difficulty::Difficulty,
    /// Fuel, rounds per gun and stores per rack at the start (for endless fuel and ammunition).
    full: (f64, Vec<i32>, Vec<i32>),
    time_scale: f64,
    /// Pending `--capture-at` times, ascending.
    captures: Vec<f64>,
    capture_prefix: String,
}

/// What the padlock follows: an AI aircraft or a ground unit (by index).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Padlocked {
    Air(usize),
    Ground(usize),
}

impl Padlocked {
    /// The (friend, ground) kind to look in for "next" (enemies of the same kind).
    fn kind(self) -> (bool, bool) {
        (false, matches!(self, Padlocked::Ground(_)))
    }
}

/// The speed bar: flight and engine readouts.
fn hud_lines(s: &Sim, field: &HeightField) -> Vec<String> {
    let fwd = s.ori * DVec3::X;
    let heading = (90.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0);
    let agl = s.pos.z - field.height_at(s.pos.x, s.pos.y);
    let mut l = vec![format!(
        "Speed {:.0} km/h   Alt {:.0} m ({:.0} AGL)   Hdg {:03.0}°   Thr {:.0}%{}",
        s.ias * 3.6,
        s.pos.z,
        agl,
        heading,
        s.ct.throttle * 100.0,
        if s.ct.wep { " WEP" } else { "" }
    )];
    if let Some(e) = s.engines.first() {
        l.push(format!(
            "Engine {}  {:.0} rpm   Oil {:.0}°   Water {:.0}°   Rad {}   Prop {}   Mix {:.0}%   Mag {}   Fuel {:.0} kg",
            match e.stage {
                0 => "off",
                1..=5 => "starting",
                6 => "on",
                7 => "dead",
                _ => "seized",
            },
            e.rpm(),
            e.t_oil_out,
            e.t_water,
            e.radiator_manual
                .map_or("auto".to_owned(), |r| format!("{:.0}%", r * 100.0)),
            e.prop_manual
                .map_or("auto".to_owned(), |p| format!("{:.0}%", p * 100.0)),
            e.mix * 100.0,
            ["off", "L", "R", "L+R"][e.magneto.min(3) as usize],
            s.fuel
        ));
    }
    l.push(format!(
        "Flaps {:.0}%   Gear {}   Trim {:+.2}{}{}{}{}{}{}",
        s.ct.flaps * 100.0,
        if s.ct.gear > 0.98 {
            "down"
        } else if s.ct.gear < 0.02 {
            "up"
        } else {
            "moving"
        },
        s.trim[1] * 100.0,
        if s.airbrake > 0.5 { "   Air brake" } else { "" },
        if s.ct.arrestor > 0.5 {
            if s.gear.towed.is_some() {
                "   Hook (wire)"
            } else {
                "   Hook down"
            }
        } else {
            ""
        },
        if s.ct.wing_fold > 0.5 {
            "   Wings folded"
        } else {
            ""
        },
        if s.ct.canopy > 0.5 {
            "   Canopy open"
        } else {
            ""
        },
        if s.ct.bay_door > 0.5 {
            "   Bomb bay open"
        } else {
            ""
        },
        if s.gear.water_points > 0 {
            "   In water"
        } else if s.on_ground {
            "   On ground"
        } else {
            ""
        }
    ));
    l
}

/// Orbit camera "yaw, pitch, distance" (radians relative to the aircraft heading, metres).
fn orbit_camera(
    s: &Sim,
    field: &HeightField,
    aspect: f32,
    (yaw, pitch, dist): (f64, f64, f64),
) -> (Mat4, DVec3) {
    let fwd = s.ori * DVec3::X;
    let heading = fwd.y.atan2(fwd.x);
    let a = heading + yaw;
    let mut eye =
        s.pos + DVec3::new(a.cos() * pitch.cos(), a.sin() * pitch.cos(), pitch.sin()) * dist;
    eye.z = eye.z.max(field.height_at(eye.x, eye.y) + 1.0);
    let view = DMat4::look_at_rh(DVec3::ZERO, s.pos - eye, DVec3::Z);
    let proj = Mat4::perspective_rh(55f32.to_radians(), aspect, 0.3, 150_000.0);
    (proj * view.as_mat4(), eye)
}

/// Keyboard stick: holds deflect at a fixed rate, release recenters.
fn key_axis(cur: f64, neg: bool, pos: bool, dt: f64) -> f64 {
    let target = match (neg, pos) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        _ => 0.0,
    };
    let rate = if target == 0.0 { 4.0 } else { 1.5 };
    cur + (target - cur).clamp(-rate * dt, rate * dt)
}

/// The radio's channel messages replace each other in the control log (`hudLogBeaconId`).
const BEACON_LOG_ID: u32 = 0x7e72;

/// The reticle brightness messages replace each other in the control log
/// (`hudLogSightReticleId`).
const RETICLE_LOG_ID: u32 = 0x7e71;

impl Game {
    /// `beaconPlus` / `beaconMinus`: with Realistic Navigation Instruments, from the pilot's
    /// or a navigator's seat (docs/behavior/radio-navigation.md, "Tuning").
    /// The flight's music: the stations' music on the receiver, and the take-off, in-flight
    /// and crash folders (`RealFlightModel.checkAirborneState`, `World.onActorDied`).
    fn music_frame(&mut self, dt: f64) {
        if self.playback.is_some() {
            return;
        }
        // `Mission.initRadioSounds`: with a station of our side the music starts silent and
        // the take-off and in-flight music is not played.
        let stations = self
            .map_pad
            .beacons
            .iter()
            .any(|b| b.kind == beacons::Kind::Station);
        if self.music_air == 0 && stations {
            self.nav.music_level = 0.001;
        }
        if self.nav.station_music != self.music_station {
            self.music_station = self.nav.station_music.clone();
            if let Some(st) = &self.music_station {
                let folder = radio_nav::station_folder(&self.vfs, st, self.music_date);
                self.music.path(&mut self.audio, &self.vfs, &folder, true);
                self.music.play(&mut self.audio);
            }
        }
        if (self.nav.music_level - self.music_level).abs() > 1e-6 {
            self.music_level = self.nav.music_level;
            self.music.set_current(&mut self.audio, self.music_level);
        }
        let s = &self.sim;
        if !self.player_out && !s.structure.destroyed {
            let agl = s.pos.z - self.field.height_at(s.pos.x, s.pos.y);
            let v = s.vel.length();
            let to = match self.music_air {
                0 if agl > 40.0 => Some((2, "music/inflight")),
                0 => Some((1, "music/takeoff")),
                1 if agl > 40.0 && v > s.ac.vmin * 1.15 => Some((2, "music/inflight")),
                2 if s.gear.wheels_on_ground > 0 && v < 1.0 => Some((1, "music/takeoff")),
                _ => None,
            };
            if let Some((state, folder)) = to {
                self.music_air = state;
                if !stations {
                    self.music.path(&mut self.audio, &self.vfs, folder, true);
                }
            }
        } else if s.structure.destroyed && !self.music_crashed {
            self.music_crashed = true;
            self.music
                .path(&mut self.audio, &self.vfs, "music/crash", true);
        }
        self.music.tick(&mut self.audio, &self.vfs, dt);
    }

    fn tune_beacon(&mut self, up: bool) {
        let seat_ok = self.station == 0
            || self
                .assets
                .stations
                .get(self.station - 1)
                .is_some_and(|(info, _)| is_auxiliary(info));
        if !self
            .difficulty
            .has(difficulty::Flag::RealisticNavInstruments)
            || !seat_ok
        {
            return;
        }
        let Some((key, arg)) =
            self.nav
                .step(up, &self.map_pad.beacons, self.nav_zb, self.nav_single)
        else {
            return;
        };
        // Channel 0, a Lorenz or a YG beacon: back on the friendly frequency.
        if matches!(
            self.nav.listen,
            radio_nav::Listen::None | radio_nav::Listen::Lorenz | radio_nav::Listen::Yg
        ) {
            self.order_freq_enemy = false;
            self.radio.enemy_freq = false;
        }
        self.radio.off = self.nav.off;
        if self.playback.is_none() && self.hud_log_on {
            let text = self
                .hud_log
                .get(key)
                .cloned()
                .unwrap_or_else(|| key.to_owned())
                .replace("{0}", &arg);
            self.hud.log(BEACON_LOG_ID, text);
        }
    }

    /// `HUD.log`: a control's message from `i18n/hud_log` (not while a track plays).
    fn log(&mut self, key: &str) {
        if self.playback.is_some() || !self.hud_log_on {
            return;
        }
        let text = self
            .hud_log
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_owned());
        self.hud.log(0, text);
    }

    /// The course autopilot on or off (`toggleCourseAutopilot`): the level stabilizer goes off.
    fn toggle_course_ap(&mut self) {
        self.course_ap = !self.course_ap;
        let on = if self.course_ap { "On" } else { "Off" };
        if self.assets.course == world::Course::Norden {
            self.log(&format!("C1Autopilot{on}"));
        } else if self.assets.patin {
            self.log(&format!("CourseAutopilot{on}"));
        }
        if self.course_ap && self.stabilizer {
            self.stabilizer = false;
            self.log("StabilizerOff");
        }
    }

    /// One step of the sight's turn keys or the Patin course keys (`typeBomberTurnLeft`…,
    /// `typePatinCourseLeft`…, `auxPlus`).
    fn course_step(&mut self, name: &str) {
        let right = name.ends_with("RIGHT") || name.ends_with("PLUS");
        let d = if right { 1.0 } else { -1.0 };
        let wrap = |b: f64| {
            if b < 0.0 {
                359.0
            } else if b >= 360.0 {
                0.0
            } else {
                b
            }
        };
        if name.starts_with("AUX1") {
            self.heading_bug = wrap(self.heading_bug + d);
            if self.assets.patin {
                let key = if right {
                    "AutopilotCourseRight"
                } else {
                    "AutopilotCourseLeft"
                };
                let bug = (self.heading_bug as i32).to_string();
                self.log_with(key, &bug);
            }
            return;
        }
        if !self.assets.ap_sight {
            return;
        }
        let turn_key = if right {
            "BombsightTurnRight"
        } else {
            "BombsightTurnLeft"
        };
        if self.assets.course == world::Course::Norden {
            if self.norden_clutch {
                self.norden_clutched += 0.025 * d;
                if self.course_ap {
                    self.log(turn_key);
                }
            } else {
                self.norden_turn = (self.norden_turn + d / 60.0).clamp(-1.0, 1.0);
                let deg = (self.norden_turn * 300.0).round() / 10.0;
                if deg == 0.0 {
                    self.norden_turn = 0.0;
                }
                self.log_with("BombsightHead", &format!("{deg:.1}"));
            }
        } else {
            self.heading_bug = wrap(self.heading_bug + 0.025 * d);
            self.log(turn_key);
        }
    }

    /// The aircraft has an intervalometer for bomb trains (`Aircraft.hasIntervalometer`): a
    /// bomber, with Limited Ammo on.
    fn intervalometer(&self) -> bool {
        self.assets.bomber && self.difficulty.has(difficulty::Flag::LimitedAmmo)
    }

    /// A control log message with its `{0}` filled in.
    fn log_with(&mut self, key: &str, arg: &str) {
        if self.playback.is_some() || !self.hud_log_on {
            return;
        }
        let text = self
            .hud_log
            .get(key)
            .cloned()
            .unwrap_or_else(|| format!("{key} {{0}}"))
            .replace("{0}", arg);
        self.hud.log(0, text);
    }

    /// The engine selection commands (`AircraftHotKeys` 90–110), on F15…F29: select all,
    /// none, left, right, engine 1–4; toggle all, left, right, engine 1–4.
    fn engine_select(&mut self, code: KeyCode) {
        let n = self.sim.engines.len();
        let only = |sim: &mut Sim, list: &[usize]| {
            sim.selected.iter_mut().for_each(|s| *s = false);
            for &i in list {
                if let Some(s) = sim.selected.get_mut(i) {
                    *s = true;
                }
            }
        };
        let flip = |sim: &mut Sim, list: &[usize]| {
            for &i in list {
                if let Some(s) = sim.selected.get_mut(i) {
                    *s = !*s;
                }
            }
        };
        let all: Vec<usize> = (0..n).collect();
        let key = match code {
            KeyCode::F15 => {
                only(&mut self.sim, &all);
                "EngineSelectAll".to_owned()
            }
            KeyCode::F16 => {
                only(&mut self.sim, &[]);
                "EngineSelectNone".to_owned()
            }
            KeyCode::F17 | KeyCode::F18 => {
                let left = code == KeyCode::F17;
                let list = self.sim.engine_side(if left { 1 } else { 2 });
                only(&mut self.sim, list);
                if left {
                    "EngineSelectLeft"
                } else {
                    "EngineSelectRight"
                }
                .to_owned()
            }
            KeyCode::F19 | KeyCode::F20 | KeyCode::F21 | KeyCode::F22 => {
                let i = code as usize - KeyCode::F19 as usize;
                if i >= n {
                    return;
                }
                only(&mut self.sim, &[i]);
                format!("EngineSelect{}", i + 1)
            }
            KeyCode::F23 => {
                flip(&mut self.sim, &all);
                "EngineToggleAll".to_owned()
            }
            KeyCode::F24 | KeyCode::F25 => {
                let left = code == KeyCode::F24;
                let list = self.sim.engine_side(if left { 1 } else { 2 });
                flip(&mut self.sim, list);
                if left {
                    "EngineToggleLeft"
                } else {
                    "EngineToggleRight"
                }
                .to_owned()
            }
            _ => {
                let i = code as usize - KeyCode::F26 as usize;
                if i >= n {
                    return;
                }
                flip(&mut self.sim, &[i]);
                let on = self.sim.selected[i];
                format!("EngineSelect{}{}", i + 1, if on { "" } else { "OFF" })
            }
        };
        self.log(&key);
    }

    /// Turns mouse aim on (target where the nose points, cursor captured, outside view) or off.
    fn set_mouse_aim(&mut self, on: bool) {
        self.mouse_aim = on;
        self.free_look = None;
        if on {
            self.aim = mouse_aim::Aim::new(self.sim.ori);
            if self.aim_pilot.agility.is_none() {
                self.aim_pilot.agility = Some(mouse_aim::Agility::measure(&self.sim.ac));
            }
            self.orbit = None;
            self.in_cockpit = false;
            self.hud
                .message("Mouse aim on (F4 off, C free look, wheel zoom)");
        } else {
            self.hud.message("Mouse aim off");
        }
        self.grab_cursor(on);
    }

    /// Whether the difficulty settings allow the outside view key `code` (F2/F3: own aircraft
    /// outside, F8: other aircraft).
    fn view_allowed(&self, code: KeyCode) -> bool {
        use difficulty::Flag::*;
        let d = self.difficulty;
        if d.has(NoOutsideViews) {
            return false;
        }
        match code {
            KeyCode::F8 => !d.has(NoAircraftViews),
            _ => !d.has(NoOwnPlayerViews),
        }
    }

    /// The difficulty's endless fuel and ammunition (`Limited_Fuel`, `Limited_Ammo` off): what
    /// was used is put back each step.
    fn refill(&mut self) {
        use difficulty::Flag::*;
        if !self.difficulty.has(LimitedFuel) {
            self.sim.fuel = self.sim.fuel.max(self.full.0);
        }
        if !self.difficulty.has(LimitedAmmo) {
            for (g, &n) in self.combat.guns.iter_mut().zip(&self.full.1) {
                g.ammo = g.ammo.max(n);
            }
            for (st, &n) in self.combat.stores.iter_mut().zip(&self.full.2) {
                st.count = st.count.max(n);
            }
        }
    }

    /// Opens or closes the Esc menu (the cursor is set free for it under mouse aim).
    fn set_paused(&mut self, on: bool) {
        self.paused = on;
        self.pause_click = false;
        self.dragging = false;
        if self.mouse_aim {
            self.grab_cursor(!on && self.focused);
        }
    }

    /// Opens a settings page over the paused flight (the menu is made the first time).
    fn open_settings(&mut self, page: menu::embed::Page) {
        if self.settings.is_none() {
            let Ok(vfs) = il2_vfs::Vfs::open_install(&self.install) else {
                return;
            };
            let window = self.renderer.as_ref().and_then(|r| r.window.clone());
            self.settings = Some(Box::new(menu::Menu::for_flight(
                self.install.clone(),
                vfs,
                window,
            )));
        }
        if let Some(m) = self.settings.as_mut() {
            m.open_page(page);
            self.settings_open = true;
            self.settings_atlas = false;
            self.settings_input = Default::default();
            self.settings_input.cursor = self
                .cursor
                .map_or((-1.0, -1.0), |(x, y)| (x as f32, y as f32));
        }
    }

    /// Back from a settings page: the flight's overlay again, and what the page changed
    /// (key bindings, sound volume).
    fn close_settings(&mut self) {
        if let Some(r) = self.renderer.as_mut() {
            r.fog_scale = setup::Setup::load(&menu::data_dir()).fog_factor();
        }
        self.bind = bindings::Bindings::load(&pilots::pilot_dir());
        self.curves = curves::Curves::load(&pilots::pilot_dir());
        let setup = setup::Setup::load(&menu::data_dir());
        self.audio.volume = setup.volume();
        self.audio.set_max_voices(setup.max_voices());
        self.mouse_sens = setup.mouse_factor();
        // Misc Settings changed in flight take effect at once.
        self.radio.on = setup.misc[0];
        self.map_pad.wp_labels = setup.misc[setup::MAP_WP_LABELS];
        self.hud.log_low = setup.misc[setup::LOW_INFO];
        self.hud_log_on = setup.misc[setup::HUD_LOG];
        self.kill_info = setup.misc[setup::KILL_INFO];
        self.show_morse = setup.misc[setup::SHOW_MORSE];
        self.audio.voice = setup.voice_volume();
        self.music.settings = setup.music_settings();
        self.music.apply(&mut self.audio);
        self.mission_info = setup.misc[setup::MISSION_INFO];
    }

    /// `Selector.look`: the enemy aircraft within 3 km nearest to the view's direction and
    /// within half the field of view (45°); after `skip` when looking for the next.
    fn padlock_pick(
        &self,
        (friend, ground): (bool, bool),
        skip: Option<Padlocked>,
        back: bool,
    ) -> Option<Padlocked> {
        let eye = self.sim.pos;
        let view = self.sim.ori
            * DQuat::from_rotation_z(self.head.0)
            * DQuat::from_rotation_y(-self.head.1)
            * DVec3::X;
        // `Selector.isUse`: of the wanted side, within 3 km (ground units 5 km).
        let side_ok = |a: u8| a != 0 && (a == self.player_army) == friend;
        let cands: Vec<(Padlocked, DVec3)> = if ground {
            self.ground
                .as_ref()
                .map(|g| {
                    g.living()
                        .into_iter()
                        .filter(|&(_, p, a)| side_ok(a) && p.distance(eye) <= 5000.0)
                        .map(|(i, p, _)| (Padlocked::Ground(i), p))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            self.traffic
                .as_ref()
                .map(|t| {
                    t.planes
                        .iter()
                        .enumerate()
                        .filter(|(_, p)| {
                            !p.removed
                                && !p.sim.structure.destroyed
                                && side_ok(p.army)
                                && p.sim.pos.distance(eye) <= 3000.0
                        })
                        .map(|(i, p)| (Padlocked::Air(i), p.sim.pos))
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut c: Vec<(f64, Padlocked)> = cands
            .into_iter()
            .map(|(t, p)| (1.0 - view.dot((p - eye).normalize_or_zero()), t))
            .filter(|(k, _)| *k <= 1.0 - 45f64.to_radians().cos())
            .collect();
        c.sort_by(|a, b| a.0.total_cmp(&b.0));
        match skip {
            Some(s) => {
                let at = c.iter().position(|x| x.1 == s)?;
                let n = c.len();
                c.get(if back { (at + n - 1) % n } else { (at + 1) % n })
                    .map(|x| x.1)
            }
            None => c.first().map(|x| x.1),
        }
    }

    /// Turns the head to the padlocked aircraft; out of reach (or gone) for 4 s, it lets go
    /// (`padlockSet`).
    fn padlock_step(&mut self, dt: f64) {
        let Some((i, mut out)) = self.padlock else {
            return;
        };
        let target = match i {
            Padlocked::Air(n) => self
                .traffic
                .as_ref()
                .and_then(|t| t.planes.get(n))
                .filter(|p| !p.removed && !p.sim.structure.destroyed)
                .map(|p| p.sim.pos),
            Padlocked::Ground(n) => self
                .ground
                .as_ref()
                .and_then(|g| g.living().into_iter().find(|u| u.0 == n).map(|u| u.1)),
        };
        let mut lost = target.is_none() || !self.in_cockpit;
        // `checkPadlockState` (`VisibilityChecker.computeVisibility`): the ground or a cloud in
        // the way counts as out of sight. (The cockpit frame and other objects are not tested.)
        if let Some(p) = target {
            let eye = self.sim.pos;
            // A ground unit is looked at a little above its base.
            let p = if matches!(i, Padlocked::Ground(_)) {
                p + DVec3::Z * 3.0
            } else {
                p
            };
            let terrain = (1..64).any(|i| {
                let q = eye.lerp(p, i as f64 / 64.0);
                q.z < self.field.height_at(q.x, q.y)
            });
            let cloud = self
                .view
                .clouds
                .as_ref()
                .is_some_and(|c| c.sky.visibility(eye, p) < 0.05);
            lost |= terrain || cloud;
        }
        if self.padlock_forward && !lost {
            self.head = (0.0, 0.0);
            self.head_to = None;
            self.padlock = Some((i, 0.0));
            return;
        }
        if let Some(p) = target {
            let d = self.sim.ori.inverse() * (p - self.sim.pos).normalize_or_zero();
            let (yaw, pitch) = (d.y.atan2(d.x), d.z.clamp(-1.0, 1.0).asin());
            let (cy, cp) = (yaw.clamp(-2.6, 2.6), pitch.clamp(-0.6, 1.4));
            lost |= cy != yaw || cp != pitch;
            self.head = (cy, cp);
        }
        out = if lost { out + dt } else { 0.0 };
        if out > 4.0 {
            self.padlock = None;
            self.head = (0.0, 0.0);
            self.head_to = None;
        } else {
            self.padlock = Some((i, out));
        }
    }

    /// The player's place for the orders menu (alone when there is no traffic).
    fn order_role(&self) -> orders::Role {
        let idx = self
            .traffic
            .as_ref()
            .and_then(|t| t.player_slot())
            .unwrap_or(0);
        self.traffic
            .as_ref()
            .and_then(|t| t.order_role(idx))
            .unwrap_or(orders::Role {
                index: 0,
                planes: 1,
                flight: 0,
                flights: [true, false, false, false],
                transport: false,
            })
    }

    /// Whether entry `i` of `page` is greyed out (`attrib` 1) for the player's place.
    fn order_greyed(page: orders::Page, i: usize, role: &orders::Role) -> bool {
        match page {
            orders::Page::Main => role.greyed_main().get(i).copied().unwrap_or(false),
            orders::Page::Technical => i == 1 && role.start_engines_greyed(),
            _ => false,
        }
    }

    /// An order's text (`HUD.order`): `<key>_<country>` first, then `<key>`.
    fn order_text(&self, key: &str) -> String {
        self.player_reg
            .as_ref()
            .and_then(|(_, c)| self.hud_order.get(&format!("{key}_{c}")))
            .or_else(|| self.hud_order.get(key))
            .cloned()
            .unwrap_or_else(|| key.to_owned())
    }

    /// The orders menu's lines (`HUD.renderOrder`): the title, then "key. entry" with the last
    /// on key 0, coloured normal (red), greyed (dark red) or submenu (orange); all grey on the
    /// enemy's frequency.
    fn order_lines(&self) -> Vec<(String, [f32; 4])> {
        let Some(m) = &self.orders_menu else {
            return Vec::new();
        };
        let role = self.order_role();
        let army = self.player_army;
        let entries = orders::entries(m.page, &role);
        let last = entries.iter().rposition(|e| e.is_some()).unwrap_or(0);
        let mut out = vec![(self.order_text(m.title), [1.0, 0.0, 0.0, 1.0])];
        for (i, e) in entries.iter().enumerate().skip(1) {
            let Some(e) = e else {
                out.push((String::new(), [0.0; 4]));
                continue;
            };
            let n = if i == last { 0 } else { i };
            let c = if self.order_freq_enemy || self.nav.off {
                [0.5, 0.5, 0.5, 0.5]
            } else if Self::order_greyed(m.page, i, &role) {
                [0.5, 0.0, 0.0, 1.0]
            } else if matches!(e, orders::Entry::Sub { .. }) {
                [1.0, 0.5, 0.0, 1.0]
            } else {
                [1.0, 0.0, 0.0, 1.0]
            };
            out.push((
                format!("{}. {}", orders::key_label(n), self.order_text(e.key(army))),
                c,
            ));
        }
        out
    }

    /// The player's speech country and side for ground control and its own flight.
    fn player_voice(&self) -> (&'static str, u8) {
        let branch = self.player_reg.as_ref().map_or("", |r| r.0.as_str());
        (
            radio::speech_country(branch, self.player_army),
            self.player_army,
        )
    }

    /// Something said on the radio by AI aircraft `i` (one of `choices`).
    fn say_by(&mut self, i: usize, kind: &'static str, choices: &[&[&str]]) {
        if let Some((branch, army, actor)) = self.traffic.as_ref().and_then(|t| t.voice_of(i)) {
            let c = radio::speech_country(&branch, army);
            self.radio.say(self.clock, kind, 0.5, c, actor, choices);
        }
    }

    /// As `say_by`, with `prefix` words first (a callsign).
    fn say_by_with(
        &mut self,
        i: usize,
        kind: &'static str,
        prefix: Option<String>,
        choices: &[&[&str]],
    ) {
        if let Some((branch, army, actor)) = self.traffic.as_ref().and_then(|t| t.voice_of(i)) {
            let c = radio::speech_country(&branch, army);
            let prefix: Vec<String> = prefix.into_iter().collect();
            self.radio
                .say_with(self.clock, kind, 0.5, c, actor, &prefix, choices);
        }
    }

    /// The player's own gunners on the radio, while the AI mans the first turret
    /// (`Voice.actorVoice` 4/7): a fighter newly on our tail (`speakDanger(4)`: the gunner,
    /// "Maneuver immediately, enemy on our tail", "Break right" or "Break left", at most every
    /// 27 s, while the gunner's injury is under 90), and an enemy picked up with none in sight
    /// before (`speakRearGunEA`: "Attention", "Fighters", "Bombers" or "bandits", and its clock
    /// place, at most every 60 s, while the gunner's health is above 0.4).
    fn gunner_calls(&mut self) {
        let Some(t) = self.traffic.as_mut() else {
            return;
        };
        let attacked = std::mem::take(&mut t.player_attacked);
        let spotted = t.gunner_spotted.take();
        let turrets = self.combat.guns.iter().filter(|g| g.trigger >= 10).count();
        let turrets = self
            .assets
            .turret_arcs
            .as_ref()
            .map_or(turrets.min(1), |a| a.len());
        if turrets == 0 || self.station != 0 || self.sim.structure.destroyed || self.player_out {
            return;
        }
        // `astatePilotStates[turret.length]`: past the crew, a seat counts as unhurt.
        let gunner = self.sim.systems.crew.get(turrets).copied().unwrap_or(0);
        let (country, _) = self.player_voice();
        let now = self.clock;
        if attacked && gunner < 90 {
            self.radio.say(
                now,
                "gunner_danger",
                27.0,
                country,
                5,
                &[
                    &["Maneuver_immediately_Enemy_on_our_tail"],
                    &["Break_right"],
                    &["Break_left"],
                ],
            );
        }
        let Some(id) = spotted.filter(|_| gunner < 60) else {
            return;
        };
        let Some(t) = self.traffic.as_ref() else {
            return;
        };
        let Some(p) = t.planes.get(id - 1) else {
            return;
        };
        let kind = if t.is_fighter(id) {
            "Fighters"
        } else if t.is_bomber(id) {
            "Bombers"
        } else {
            "bandits"
        };
        let fwd = self.sim.ori * DVec3::X;
        let heading = (90.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0);
        let clock = radio::clock_word(self.sim.pos, heading, p.sim.pos);
        self.radio.say(
            now,
            "reargun_ea",
            60.0,
            country,
            1,
            &[&["Attention", kind, &clock]],
        );
    }

    /// The flight's and squadron's calls on kills and empty guns: `speakNiceKill` for enemy
    /// aircraft shot down (two in three), `speakTargetDestroyed` for enemy ground units,
    /// `speakEndOfAmmo` for AI aircraft out of ammunition. Only the player's side is heard.
    fn kill_calls(&mut self, kills: &[(usize, u8, usize)], targets: &[(usize, u8)]) {
        let Some(t) = self.traffic.as_mut() else {
            return;
        };
        let out: Vec<usize> = std::mem::take(&mut t.out_of_ammo);
        let shouts = std::mem::take(&mut t.shouts);
        let six = std::mem::take(&mut t.check_six);
        let covers = std::mem::take(&mut t.cover_calls);
        let now = self.clock;
        let alive = !self.sim.structure.destroyed;
        let me = alive.then_some(self.sim.pos);
        let army = self.player_army;
        let mut said: Vec<(String, usize, Vec<String>)> = Vec::new();
        let t = self.traffic.as_ref().unwrap();
        for &(killer, victim, n) in kills {
            // `testTargDestr`: a bomber shot down by a fighter; with a friend of the bomber's
            // about (not the player), its side calls for help, at most every 25 minutes.
            if victim == army && t.is_fighter(killer) && !t.is_fighter(1 + n) {
                let friend = t.nearest_friend(1 + n, me).filter(|&f| f != 0);
                if friend.is_some()
                    && self
                        .radio
                        .ready("bombers_attacked1", army as usize, now, 1500.0)
                {
                    if let Some((_, branch)) = t.side_of(1 + n) {
                        let w = if t.on_target(n) {
                            "We_are_under_attack_requesting_immediate_assistance"
                        } else {
                            "Where_are_you_fighters_We_need_immediate_assistance"
                        };
                        let c = radio::speech_country(&branch, army).to_owned();
                        said.push((c, 2, vec![w.to_owned()]));
                    }
                }
            }
            let Some((side, branch)) = t.side_of(killer) else {
                continue;
            };
            if side == victim || side != army || self.combat.rng.uniform() >= 0.66 {
                continue;
            }
            if !self.radio.ready("nicekill", killer, now, 5.0) {
                continue;
            }
            let Some(place) = t.squadron_place(killer) else {
                continue;
            };
            // The nearest friend's voice (none for the player or in a dogfight).
            let friend = t
                .nearest_friend(killer, me)
                .filter(|&f| f != 0)
                .and_then(|f| t.voice_of_pilot(f));
            let r = if killer == 0 {
                0.0
            } else if friend.is_none() {
                1.0
            } else {
                self.combat.rng.uniform()
            };
            let c = radio::speech_country(&branch, side).to_owned();
            if r > 0.5 {
                if let (Some((_, _, v)), Some(ti)) =
                    (t.own_voice(killer, alive), radio::this_is(place))
                {
                    let w = ["I_got_I_got_one", "He_s_going_down"]
                        [(self.combat.rng.uniform() * 2.0) as usize % 2];
                    said.push((c, v, vec![ti, w.to_owned()]));
                }
            } else if let (Some(v), Some(o)) = (friend, orders::place_word(place / 4, place % 4)) {
                let w = ["Good_shooting", "Good_kill_The_way_in_hell", "Nice_shot"]
                    [(self.combat.rng.uniform() * 3.0) as usize % 3];
                said.push((c, v, vec![o.to_owned(), w.to_owned()]));
            }
        }
        for &(killer, unit) in targets {
            let Some((side, branch)) = t.side_of(killer) else {
                continue;
            };
            if side == unit || side != army {
                continue;
            }
            // The player's AI gunner, 5.5 s later: one of the target words and "Good job" or
            // "Well done" (`speakTargetDestroyed`, `speakRearGunTargetDestroyed`).
            if killer == 0 {
                if self.gunner_fit() && self.radio.ready("targetdestroyed", 0, now, 60.0) {
                    let r = &mut self.combat.rng;
                    let w = [
                        "Target_destroyed",
                        "Direct_hit_Target_destroyed",
                        "Target_in_fire_Direct_hit",
                    ][(r.uniform() * 3.0) as usize % 3];
                    let g = ["Good_job", "Well_done"][(r.uniform() * 2.0) as usize % 2];
                    let (c, _) = self.player_voice();
                    self.radio_later
                        .push((now + 5.5, c, 5, vec![w.into(), g.into()]));
                }
                continue;
            }
            let (Some((_, _, v)), Some(ti)) = (
                t.own_voice(killer, alive),
                t.squadron_place(killer).and_then(radio::this_is),
            ) else {
                continue;
            };
            if !self.radio.ready("targetdestroyed", killer, now, 60.0) {
                continue;
            }
            let w = [
                "Target_destroyed",
                "Direct_hit_Target_destroyed",
                "Target_in_fire_Direct_hit",
            ][(self.combat.rng.uniform() * 3.0) as usize % 3];
            let c = radio::speech_country(&branch, side).to_owned();
            said.push((c, v, vec![ti, w.to_owned()]));
        }
        for m in out {
            let who = 1 + m;
            let Some((side, branch)) = t.side_of(who) else {
                continue;
            };
            let (Some((_, _, v)), Some(ti)) = (
                t.own_voice(who, alive),
                t.squadron_place(who).and_then(radio::this_is),
            ) else {
                continue;
            };
            if side != army || !self.radio.ready("endofammo", who, now, 300.0) {
                continue;
            }
            let w = ["I_ve_gone_my_guns", "I_m_out_of_ammo"]
                [(self.combat.rng.uniform() * 2.0) as usize % 2];
            let c = radio::speech_country(&branch, side).to_owned();
            said.push((c, v, vec![ti, w.to_owned()]));
        }
        for (m, client, clock) in six {
            let helper = 1 + m;
            let Some((side, branch)) = t.side_of(helper) else {
                continue;
            };
            if side != army {
                continue;
            }
            let c = radio::speech_country(&branch, side).to_owned();
            // `speakCheckYour6`: the leader's nearest friend (not the player) names it and the
            // attacker's place, at most every 2 minutes per leader.
            let friend = t
                .nearest_friend(client, me)
                .filter(|&f| f != 0)
                .and_then(|f| t.voice_of_pilot(f));
            let place = t
                .squadron_place(client)
                .and_then(|k| orders::place_word(k / 4, k % 4));
            if let (Some(v), Some(o)) = (friend, place) {
                if self.radio.ready("checksix", client, now, 120.0) {
                    said.push((c.clone(), v, vec![o.to_owned(), "Check".into(), clock]));
                }
            }
            // `speakHelpFromAir(1)`: the helper's answer, at most every 45 s.
            let (Some((_, _, v)), Some(ti)) = (
                t.own_voice(helper, alive),
                t.squadron_place(helper).and_then(radio::this_is),
            ) else {
                continue;
            };
            if self.radio.ready("helpfromair", helper, now, 45.0) {
                let w = [
                    "I_ll_be_right_there",
                    "I_got_it_Hold_on",
                    "I_ll_be_right_there",
                ][(self.combat.rng.uniform() * 3.0) as usize % 3];
                said.push((c, v, vec![ti, w.to_owned()]));
            }
        }
        // Answers to cover requests (`speakHelpFromAir`, at most every 45 s, and
        // `speakCoverProvided`, every 30 s, on one clock per pilot).
        for (h, r, kind) in covers {
            let helper = 1 + h;
            let (Some((side, branch)), Some((_, _, v)), Some(ti)) = (
                t.side_of(helper),
                t.own_voice(helper, alive),
                t.squadron_place(helper).and_then(radio::this_is),
            ) else {
                continue;
            };
            let cooldown = if kind == 3 { 30.0 } else { 45.0 };
            if side != army || !self.radio.ready("helpfromair", helper, now, cooldown) {
                continue;
            }
            let c = radio::speech_country(&branch, side).to_owned();
            let pick3 = |rng: &mut weapons::Rng, w: [&str; 3]| {
                w[(rng.uniform() * 3.0) as usize % 3].to_owned()
            };
            let mut words = vec![ti];
            match kind {
                0 => words.push(pick3(
                    &mut self.combat.rng,
                    ["Negative", "Unable", "Unable_to_comply"],
                )),
                1 => words.push(pick3(
                    &mut self.combat.rng,
                    [
                        "I_ll_be_right_there",
                        "I_got_it_Hold_on",
                        "I_ll_be_right_there",
                    ],
                )),
                2 => words.push(pick3(
                    &mut self.combat.rng,
                    ["You_re_all_clear", "Your_six_is_clear", "Your_six_is_clear"],
                )),
                _ => {
                    // Half the time the place of the pilot covered first.
                    if self.combat.rng.uniform() < 0.5 {
                        if let Some(o) = t
                            .squadron_place(1 + r)
                            .and_then(|k| orders::place_word(k / 4, k % 4))
                        {
                            words.push(o.to_owned());
                        }
                    }
                    words.push(pick3(
                        &mut self.combat.rng,
                        [
                            "Roger_I_ve_got_you_covered",
                            "Roger_I_m_right_with_you",
                            "Copy_I_ll_cover_you",
                        ],
                    ));
                }
            }
            said.push((c, v, words));
        }
        for (m, from, shout) in shouts {
            let who = 1 + m;
            let Some((_, army, v)) = t.own_voice(who, alive) else {
                continue;
            };
            let Some((_, branch)) = t.side_of(who) else {
                continue;
            };
            if army != self.player_army {
                continue;
            }
            let c = radio::speech_country(&branch, army).to_owned();
            match shout {
                traffic::Shout::CheckFire => {
                    // `speakCheckFire`: the shooter's place, then the complaint.
                    let Some(o) = t
                        .squadron_place(from)
                        .and_then(|k| orders::place_word(k / 4, k % 4))
                    else {
                        continue;
                    };
                    if from == who || !self.radio.ready("checkfire", who, now, 15.0) {
                        continue;
                    }
                    let w = [
                        "Cease_fire_shooting_at_friendly",
                        "Watch_it_You_re_shooting_at_one_of_ours",
                    ][(self.combat.rng.uniform() * 2.0) as usize % 2];
                    said.push((c, v, vec![o.to_owned(), w.to_owned()]));
                }
                traffic::Shout::ClearTail | traffic::Shout::Defending => {
                    // `speakDanger` (27 s) → `speakClearTail` (37 s); turning to defend asks
                    // `speakClearTail` directly.
                    let Some(ti) = t.squadron_place(who).and_then(radio::this_is) else {
                        continue;
                    };
                    if (shout == traffic::Shout::ClearTail
                        && !self.radio.ready("danger", who, now, 27.0))
                        || !self.radio.ready("cleartail", who, now, 37.0)
                    {
                        continue;
                    }
                    let r = self.combat.rng.uniform();
                    let a = if r < 0.33 {
                        "Damn"
                    } else if r < 0.66 {
                        "Anybody"
                    } else {
                        "Somebody"
                    };
                    let b = if self.combat.rng.uniform() < 0.5 {
                        "get_him_off_me"
                    } else {
                        "Clear_my_tail"
                    };
                    said.push((c, v, vec![ti, a.to_owned(), b.to_owned()]));
                }
            }
        }
        for (c, v, words) in said {
            let w: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            self.radio.say(now, "flight", 0.0, &c, v, &[&w]);
        }
    }

    /// The AI flight leaders of the player's regiment on their way (`Traffic::leader_calls`):
    /// time to target, and mission accomplished with the way home, the height and a bomber's
    /// thanks to its escort. Spoken by the squadron's first voice (`actorVoice` 3).
    /// The player's AI gunner can speak: the aircraft has turrets and the gunner is fit
    /// (`astatePilotStates[1] < 90`).
    fn gunner_fit(&self) -> bool {
        self.assets
            .turret_arcs
            .as_ref()
            .is_some_and(|a| !a.is_empty())
            && self.sim.systems.crew.get(1).is_some_and(|&c| c < 90)
    }

    /// Calls about the player's own flying: the AI leader's when the player straggles
    /// (`RealFlightModel`, every 128 ticks: `speakDeviateSmall`/`Big`), a friend's when an AI
    /// aircraft pulls up low (`speakPullUp`), and an IL-2 gunner's under high g
    /// (`IL_2.update`: `speakRearGunShake`).
    fn player_calls(&mut self) {
        let now = self.clock;
        let army = self.player_army;
        let alive = !self.sim.structure.destroyed;
        // The IL-2 family (`IL_2` and its subclasses).
        if alive
            && self.il2_family
            && self.gunner_fit()
            && (self.sim.overload > 7.0 || self.sim.overload < -0.7)
            && self.radio.ready("reargunshake", 0, now, 20.0)
        {
            let w = if self.combat.rng.uniform() < 0.5 {
                "Damn_what_are_you_doing"
            } else {
                "Look_out_Stop_that_Or_NO"
            };
            let (c, _) = self.player_voice();
            self.radio.say(now, "reargun", 0.0, c, 5, &[&[w]]);
        }
        let Some(t) = self.traffic.as_mut() else {
            return;
        };
        let pulls = std::mem::take(&mut t.pull_ups);
        let deviate = if alive && now >= self.deviate_next && !self.sim.on_ground {
            self.deviate_next = now + 128.0 * TICK;
            t.player_straggles(self.sim.pos)
        } else {
            None
        };
        let t = self.traffic.as_ref().unwrap();
        let me = alive.then_some(self.sim.pos);
        let mut said: Vec<(String, usize, Vec<String>)> = Vec::new();
        for n in pulls {
            // The nearest friend (not the player) names the pilot: "Pull up!" and the like,
            // at most every 30 s.
            let who = 1 + n;
            let (Some((side, branch)), Some(o)) = (
                t.side_of(who),
                t.squadron_place(who)
                    .and_then(|k| orders::place_word(k / 4, k % 4)),
            ) else {
                continue;
            };
            let Some(v) = t
                .nearest_friend(who, me)
                .filter(|&f| f != 0)
                .and_then(|f| t.voice_of_pilot(f))
            else {
                continue;
            };
            if side != army || !self.radio.ready("pullup", 0, now, 30.0) {
                continue;
            }
            let w = [
                "Pull_up_Pull_up",
                "You_re_getting_too_close_Pull_up",
                "Watch_the_ground_Pull_up",
            ][(self.combat.rng.uniform() * 3.0) as usize % 3];
            let c = radio::speech_country(&branch, side).to_owned();
            said.push((c, v, vec![o.to_owned(), w.to_owned()]));
        }
        if let Some((lead, big)) = deviate {
            // The squadron's first voice: "What the hell, stay on leader's course" (beyond
            // 1.7 km, once in 4 minutes per side) or an oath and "Where are you, stay on
            // course" (beyond 3 km, once in 10 minutes), then the leader's heading and height.
            let side = army as usize;
            let (c, _) = self.player_voice();
            let mut first = Vec::new();
            if big {
                if self.radio.ready("deviatebig", side, now, 600.0) {
                    let r = &mut self.combat.rng;
                    let oath = if r.uniform() < 0.5 {
                        ["Damn", "Damn1"][(r.uniform() * 2.0) as usize % 2]
                    } else {
                        ["What_the_Hell", "What_the_Hell1"][(r.uniform() * 2.0) as usize % 2]
                    };
                    let w = ["Where_are_you", "Stay_on_course"][(r.uniform() * 2.0) as usize % 2];
                    first = vec![oath.to_owned(), w.to_owned()];
                }
            } else if self.radio.ready("deviatesmall", side, now, 240.0) {
                let w = ["What_the_Hell", "Stay_on_leader_s_course"]
                    [(self.combat.rng.uniform() * 2.0) as usize % 2];
                first = vec![w.to_owned()];
            }
            if !first.is_empty() {
                said.push((c.to_owned(), 1, first));
                if let Some((track, z)) = t.track(lead) {
                    if self.radio.ready("heading", side, now, 20.0) {
                        let h = orders::heading_word(track.trunc() + 180.0);
                        said.push((c.to_owned(), 1, vec!["Vector".into(), h.into()]));
                    }
                    if self.radio.ready("height", side, now, 20.0) {
                        said.push((
                            c.to_owned(),
                            1,
                            vec!["Height".into(), radio::height_word(z)],
                        ));
                    }
                }
                if !big {
                    said.push((c.to_owned(), 1, vec!["Over".into()]));
                }
            }
        }
        for (c, v, words) in said {
            let w: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            self.radio.say(now, "flight", 0.0, &c, v, &[&w]);
        }
    }

    fn leader_calls(&mut self) {
        use traffic::LeaderCall as L;
        let alive = !self.sim.structure.destroyed;
        let Some(t) = self.traffic.as_mut() else {
            return;
        };
        let calls = t.leader_calls();
        if calls.is_empty() {
            return;
        }
        let t = self.traffic.as_ref().unwrap();
        let now = self.clock;
        let mut said: Vec<(String, Vec<String>)> = Vec::new();
        let mut bombers: Vec<(String, Vec<String>)> = Vec::new();
        let pick = |rng: &mut weapons::Rng, w: &[&str]| -> String {
            w[(rng.uniform() * w.len() as f64) as usize % w.len()].to_owned()
        };
        for call in calls {
            let n = match call {
                L::FiveMinutes(n)
                | L::OneMinute(n)
                | L::Accomplished { n, .. }
                | L::Mayday(n)
                | L::UnderAttack { n, .. }
                | L::Escort(n)
                | L::GroundBegin { n, .. }
                | L::BombsAway(n)
                | L::Rockets(n)
                | L::GroundEnd { n, .. } => n,
            };
            // "This is <n>" + a word, in the pilot's own voice, at most once a minute per side
            // and place in the flight (`speakAttackByBombs`, `speakAttackByRockets`).
            if let L::BombsAway(_) | L::Rockets(_) = call {
                let (Some((branch, army, voice)), Some(place)) =
                    (t.own_voice(1 + n, alive), t.squadron_place(1 + n))
                else {
                    continue;
                };
                let Some(ti) = radio::this_is(place) else {
                    continue;
                };
                let (kind, w) = if let L::BombsAway(_) = call {
                    ("bombs_away", "Bombs_away".to_owned())
                } else {
                    let w = pick(
                        &mut self.combat.rng,
                        &["Firing_rockets", "Attacking_with_rockets", "Rockets_gone"],
                    );
                    ("rockets", w)
                };
                let key = army as usize * 4 + place % 4;
                if army != self.player_army || !self.radio.ready(kind, key, now, 60.0) {
                    continue;
                }
                let c = radio::speech_country(&branch, army);
                self.radio_later.push((now, c, voice, vec![ti, w]));
                continue;
            }
            if let L::Mayday(n) = call {
                // `speakMayday`: a second later, at most once a minute, our side only.
                let (Some((branch, army, voice)), Some(ti)) = (
                    t.own_voice(1 + n, alive),
                    t.squadron_place(1 + n).and_then(radio::this_is),
                ) else {
                    continue;
                };
                if army != self.player_army || !self.radio.ready("mayday", 1 + n, now, 60.0) {
                    continue;
                }
                let w = pick(
                    &mut self.combat.rng,
                    &[
                        "I_m_hit_I_m_hit",
                        "Damn_I_m_hit",
                        "Mayday_Mayday_I_m_going_down",
                    ],
                );
                let c = radio::speech_country(&branch, army);
                self.radio_later.push((now + 1.0, c, voice, vec![ti, w]));
                continue;
            }
            let Some((branch, army, _)) = t.own_voice(1 + n, alive) else {
                continue;
            };
            let c = radio::speech_country(&branch, army).to_owned();
            let side = army as usize;
            match call {
                L::Mayday(_) | L::BombsAway(_) | L::Rockets(_) => {}
                // The squadron's first voice: "Attention, we are on target, starting our attack
                // run" and the target and "Attack" (`speakBeginGattack`), for a flight of two
                // or more.
                L::GroundBegin { kinds, .. } => {
                    if army == self.player_army && t.flight_size(n) >= 2 {
                        let mut w = vec![
                            "Attention".to_owned(),
                            "We_are_on_target_starting_our_attack_run".to_owned(),
                        ];
                        use crate::ground::*;
                        let what = [
                            (TGT_VEHICLE, "Transport_column"),
                            (TGT_TANK, "Tanks"),
                            (TGT_FLAK, "Flak"),
                            (TGT_TRAIN, "Train"),
                            (TGT_SHIP, "Enemy_ships"),
                        ]
                        .iter()
                        .find(|(k, _)| kinds & k != 0);
                        if let Some((_, word)) = what {
                            w.push(word.to_string());
                            w.push("Attack".into());
                        }
                        said.push((c, w));
                    }
                }
                // The leader of a flight of two or more that is not of bombers, 10 s after its
                // pass, at most once a minute per side (`speakEndGattack`).
                L::GroundEnd { destroyed, .. } => {
                    if army == self.player_army
                        && t.squadron_place(1 + n).is_some_and(|p| p % 4 == 0)
                        && t.flight_size(n) >= 2
                        && !t.is_bomber(1 + n)
                        && self.radio.ready("end_gattack", side, now, 60.0)
                    {
                        let w = if destroyed {
                            "Target_destroyed"
                        } else {
                            "Repeat_attack"
                        };
                        self.radio_later.push((
                            now + 10.0,
                            radio::speech_country(&branch, army),
                            1,
                            vec!["Attention".into(), w.into(), "Over".into()],
                        ));
                    }
                }
                // Bombers speak in the second voice (`actorVoice` 6).
                L::UnderAttack { on_target, .. } => {
                    if army == self.player_army
                        && self.radio.ready("bombers_attacked", side, now, 25.0 * 60.0)
                    {
                        let w = if on_target {
                            "We_are_coming_under_attack_request_assistance_over"
                        } else {
                            "We_are_under_attack_requesting_immediate_assistance"
                        };
                        bombers.push((c, vec![w.to_owned()]));
                    }
                }
                L::Escort(_) => {
                    if army == self.player_army
                        && self.radio.ready("near_bombers", side, now, 300.0 * 60.0)
                    {
                        let w = [
                            "Hello_guys",
                            "Nice_to_see_you",
                            "Thanks_for_joining_us",
                            "Over",
                        ];
                        bombers.push((c, w.iter().map(|s| s.to_string()).collect()));
                    }
                }
                L::FiveMinutes(_) => {
                    if self.radio.ready("5min", side, now, 40.0) {
                        let w = pick(
                            &mut self.combat.rng,
                            &[
                                "5_minutes_to_target",
                                "Approaching_our_target_5_minutes_out",
                            ],
                        );
                        said.push((c, vec!["Attention".into(), w]));
                    }
                }
                L::OneMinute(_) => {
                    if self.radio.ready("1min", side, now, 40.0) {
                        let w = pick(
                            &mut self.combat.rng,
                            &["1_minute_to_target", "Approaching_our_target_1_minute_out"],
                        );
                        said.push((c, vec!["Attention".into(), w]));
                    }
                }
                L::Accomplished { clean, .. } => {
                    let done = if clean {
                        "Mission_accomplished_Excellent_Just_like_the_movies"
                    } else {
                        "Mission_accomplished"
                    };
                    let home = pick(
                        &mut self.combat.rng,
                        &[
                            "Return_to_base_I_repeat_return_to_home_base",
                            "Everyone_let_s_go_home",
                            "We_are_heading_home",
                        ],
                    );
                    said.push((c.clone(), vec!["Attention".into(), done.into(), home]));
                    if let Some((track, z)) = t.track(n) {
                        // `speakHeading` names the track turned about.
                        if self.radio.ready("heading", side, now, 20.0) {
                            let h = orders::heading_word(track.trunc() + 180.0);
                            said.push((c.clone(), vec!["Vector".into(), h.into()]));
                        }
                        if self.radio.ready("height", side, now, 20.0) {
                            said.push((c.clone(), vec!["Height".into(), radio::height_word(z)]));
                        }
                    }
                    let (escort, fighter) = t.escorted(n, 50_000.0);
                    if !fighter && escort && self.radio.ready("endbombing", side, now, 1.0e9) {
                        let w = match t.bombers_lost(n) {
                            0 => "Thanks_for_the_support_have_a_good_trip_home",
                            1 => "Thanks_for_the_cover_see_you_back_at_home_base",
                            _ => "Thanks_for_the_cover",
                        };
                        said.push((c, vec!["Fighters".into(), w.into()]));
                    }
                }
            }
        }
        for (c, words) in said {
            let w: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            self.radio.say(now, "leader", 0.0, &c, 1, &[&w]);
        }
        for (c, words) in bombers {
            let w: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            self.radio.say(now, "bombers", 0.0, &c, 2, &[&w]);
        }
    }

    /// Ground control (`actor` 4 home base, 6 the tower) says `words`, after `delay` s.
    fn ground_says(&mut self, delay: f64, actor: usize, words: &[&str]) {
        let (c, _) = self.player_voice();
        self.radio_later.push((
            self.clock + delay,
            c,
            actor,
            words.iter().map(|w| w.to_string()).collect(),
        ));
    }

    /// A command (`order0`…`order17`) in the orders menu (`OrdersTree.execCmd`): a page, an
    /// order (then the menu closes), or Back.
    fn order_pick(&mut self, n: usize) {
        let Some(mut m) = self.orders_menu.take() else {
            return;
        };
        let role = self.order_role();
        let entries = orders::entries(m.page, &role);
        let Some((i, e)) = orders::pick(&entries, n) else {
            self.orders_menu = Some(m);
            return;
        };
        if Self::order_greyed(m.page, i, &role) {
            return;
        }
        match e {
            orders::Entry::Back => {
                if m.back() {
                    self.orders_menu = Some(m);
                }
            }
            orders::Entry::Sub { page, set, .. } => {
                // With the radio tuned away, opening a page sets it back to channel 0
                // (`Orders.run`).
                if self.nav.off && self.nav.reset() {
                    self.radio.off = false;
                    self.order_freq_enemy = false;
                    self.radio.enemy_freq = false;
                    if self.playback.is_none() && self.hud_log_on {
                        let text = self
                            .hud_log
                            .get("BeaconNONE")
                            .cloned()
                            .unwrap_or_else(|| "BeaconNONE".into());
                        self.hud.log(BEACON_LOG_ID, text);
                    }
                }
                if let Some(set) = set {
                    // On the enemy's frequency no one of ours hears the orders.
                    self.order_set = if self.order_freq_enemy {
                        Vec::new()
                    } else {
                        self.traffic
                            .as_ref()
                            .map(|t| t.command_set(set, role.index))
                            .unwrap_or_default()
                    };
                }
                m.open(page, e.key(self.player_army));
                self.orders_menu = Some(m);
            }
            orders::Entry::Act(key, a) => {
                let text = self.order_text(key);
                self.hud.message(text);
                self.order_act(a);
            }
        }
    }

    /// What an order does, and who answers.
    fn order_act(&mut self, a: orders::Act) {
        use orders::Act::*;
        use traffic::RadioOrder as O;
        let set = self.order_set.clone();
        let first = set.first().copied();
        let unable: &[&[&str]] = &[&["Unable"], &["Unable_to_comply"]];
        let ok: &[&[&str]] = &[&["Roger"]];
        let radio_order = |a: orders::Act, me: &Self| -> Option<O> {
            Some(match a {
                CoverMe => O::CoverMe,
                TargetAll => O::AttackAll,
                AttackFighters => O::AttackFighters,
                AttackBombers => O::AttackBombers,
                AttackMyTarget => match me.padlock_pick((false, false), None, false) {
                    Some(Padlocked::Air(i)) => O::AttackTarget(1 + i),
                    _ => O::AttackAll,
                },
                Break => O::Break,
                Rejoin => O::Rejoin,
                ReturnToBase => O::ReturnHome,
                _ => return None,
            })
        };
        if let Some(order) = radio_order(a, self) {
            let ack: &[&[&str]] = match a {
                CoverMe => &[
                    &["Roger_I_ve_got_you_covered"],
                    &["Roger_I_m_right_with_you"],
                    &["Copy_I_ll_cover_you"],
                ],
                TargetAll => &[
                    &["Roger_we_re_targeting_freely"],
                    &["Roger_targeting_freely"],
                    &["Copy_targeting_all"],
                ],
                AttackFighters => &[
                    &["Roger_we_re_engaging"],
                    &["Roger_here_we_go_Attacking_bandits_now"],
                    &["Copy_engaging_bandits"],
                ],
                AttackBombers => &[
                    &["Roger_here_we_go_Attacking_bombers_now"],
                    &["Copy_attacking_now"],
                ],
                AttackMyTarget => &[&["Copy_that"], &["Copy_attacking_now"]],
                Break => &[
                    &["Roger_disengaging_now"],
                    &["Roger"],
                    &["Copy_disengaging"],
                ],
                Rejoin => &[
                    &["Roger_rejoining_formation"],
                    &["Roger_regrouping"],
                    &["Copy_rejoining"],
                ],
                _ => &[
                    &["Roger_we_are_returning_to_base"],
                    &["Roger_heading_home"],
                    &["Copy_returning_to_base"],
                ],
            };
            let n = self
                .traffic
                .as_mut()
                .map_or(0, |t| t.radio_set(order, &set));
            if let (Some(i), true) = (first, n > 0) {
                // The callsign before it (`speakThisIs`; a leader's `speakIAm` for Break and
                // Rejoin).
                let prefix = self.traffic.as_ref().and_then(|t| {
                    let place = t.squadron_place(1 + i)?;
                    match a {
                        CoverMe | TargetAll | AttackFighters | AttackBombers => {
                            radio::this_is(place)
                        }
                        Break | Rejoin => radio::i_am(place, self.player_army, t.flight_size(i)),
                        _ => None,
                    }
                });
                self.say_by_with(i, "ack", prefix, ack);
            }
            return;
        }
        let pos = self.sim.pos;
        let army = self.player_army;
        match a {
            GroundTarget(k) => {
                let res = match self.traffic.as_mut() {
                    Some(t) => t.ground_order(&set, k, self.ground.as_ref(), &mut self.combat.rng),
                    None => Vec::new(),
                };
                if let Some(&(i, found)) = res.first() {
                    self.say_by(
                        i,
                        "ack",
                        if found {
                            &[
                                &["Roger_we_are_starting_our_attack_run"],
                                &["Copy_attacking_now"],
                            ]
                        } else {
                            unable
                        },
                    );
                }
            }
            DropWithMe | DropAtWill => {
                if let Some(t) = self.traffic.as_mut() {
                    t.drop_with_player_set(&set, a == DropWithMe);
                }
                self.drop_with_me = a == DropWithMe;
                if let Some(i) = first {
                    self.say_by(i, "ack", ok);
                }
            }
            KeepOrdnance | OrdnanceAtWill => {
                if let Some(t) = self.traffic.as_mut() {
                    t.keep_ordnance_set(&set, a == KeepOrdnance);
                }
                if let Some(i) = first {
                    self.say_by(i, "ack", ok);
                }
            }
            DropTanks => {
                let res = self
                    .traffic
                    .as_mut()
                    .map(|t| t.drop_tanks_set(&set))
                    .unwrap_or_default();
                if let Some(&(i, had)) = res.first() {
                    self.say_by(
                        i,
                        "ack",
                        if had {
                            &[&["Roger_we_re_dropping_tanks"], &["Copy_releasing_tanks"]]
                        } else {
                            unable
                        },
                    );
                }
            }
            Tighten | Loosen | Formation(_) => {
                let (kind, k) = match a {
                    Tighten => (None, 0.667),
                    Loosen => (None, 1.5),
                    Formation(f) => (Some(f), 1.0),
                    _ => unreachable!(),
                };
                let n = self
                    .traffic
                    .as_mut()
                    .map_or(0, |t| t.formation_set(&set, kind, k));
                let ack: &[&[&str]] = match a {
                    Tighten => &[
                        &["Roger_closing_formation"],
                        &["Roger_closing_it_in"],
                        &["Copy_tight_formation"],
                    ],
                    Loosen => &[&["Roger_breaking_off"], &["Copy_breaking_off"]],
                    Formation(2) => &[&["Roger_echelon_right_formation"]],
                    Formation(3) => &[&["Roger_echelon_left_formation"]],
                    Formation(6) => &[&["Roger_vic_formation"]],
                    Formation(4) => &[&["Roger_line_abreast_formation"]],
                    Formation(5) | Formation(9) => &[&["Roger_line_astern_formation"]],
                    _ => ok,
                };
                if let (Some(i), true) = (first, n > 0) {
                    self.say_by(i, "ack", ack);
                }
            }
            NextCheckpoint | PrevCheckpoint => {
                let n = self
                    .traffic
                    .as_mut()
                    .map_or(0, |t| t.checkpoint_set(&set, a == NextCheckpoint));
                if let (Some(i), true) = (first, n > 0) {
                    self.say_by(
                        i,
                        "ack",
                        if a == NextCheckpoint {
                            &[
                                &["Roger_next_check_point_We_are_on_our_way"],
                                &["Copy_next_check_point"],
                            ]
                        } else {
                            &[
                                &["Roger_previous_check_point_We_are_on_our_way"],
                                &["Roger_returning_to_previous_check_point"],
                                &["Copy_previous_check_point"],
                            ]
                        },
                    );
                }
            }
            HangOnHere => {
                let n = self.traffic.as_mut().map_or(0, |t| t.hang_on_set(&set));
                if let (Some(i), true) = (first, n > 0) {
                    self.say_by(
                        i,
                        "ack",
                        &[&["Roger_holding_here"], &["Copy_loitering_here"]],
                    );
                }
            }
            StartEngines => {
                let own = self
                    .traffic
                    .as_ref()
                    .map(|t| t.command_set(orders::Set::OwnFlight, 0))
                    .unwrap_or_default();
                if let Some(&i) = own.first() {
                    self.say_by(i, "ack", ok);
                }
            }
            Aborting => {
                // Only the player leaves the flight; the others carry on.
                if let Some(t) = self.traffic.as_mut() {
                    t.player_leaves_flight();
                }
            }
            AnyoneHelpMe => {
                let sq = self
                    .traffic
                    .as_ref()
                    .map(|t| t.command_set(orders::Set::Squadron, 0))
                    .unwrap_or_default();
                let sq = if self.order_freq_enemy {
                    Vec::new()
                } else {
                    sq
                };
                let found = self
                    .traffic
                    .as_mut()
                    .is_some_and(|t| t.help_player(&sq, pos, army));
                if let Some(&i) = sq.first() {
                    self.say_by(
                        i,
                        "ack",
                        if found {
                            &[
                                &["Roger_we_re_engaging"],
                                &["Roger_here_we_go_Attacking_bandits_now"],
                                &["Copy_engaging_bandits"],
                            ]
                        } else {
                            &[&["You_re_all_clear"]]
                        },
                    );
                }
            }
            RequestAssistance => {
                let came = !self.order_freq_enemy
                    && self
                        .traffic
                        .as_mut()
                        .is_some_and(|t| t.request_assistance(pos, army));
                let r = self.combat.rng.uniform() < 0.5;
                let reply = match (came, r) {
                    (true, true) => "Vectoring_fighters_to_your_area_Hang_on_tight",
                    (true, false) => "We_are_sending_fighters_to_your_location_Hang_on",
                    (false, true) => "Negative_no_other_fighters_are_near_by_Good_luck",
                    (false, false) => "Negative_all_available_fighters_are_busy_at_this_time_Sorry",
                };
                self.ground_says(0.0, 4, &["This_is_Home_base", reply]);
            }
            VectorHome | VectorTarget => {
                let (route, cur) = self.map_pad.route();
                let to = if a == VectorHome {
                    route.last()
                } else {
                    route
                        .iter()
                        .skip(cur)
                        .find(|w| w.kind == "GATTACK" || w.target.is_some())
                        .or_else(|| route.iter().rev().find(|w| w.kind == "GATTACK"))
                };
                let Some(to) = to.map(|w| DVec3::new(w.x, w.y, w.z)) else {
                    return;
                };
                let d = pos - to;
                let hdg = d.x.atan2(d.y).to_degrees() + 180.0;
                let word = orders::heading_word(hdg);
                let dist = d.truncate().length();
                let mut delay = 0.0;
                if self
                    .difficulty
                    .has(difficulty::Flag::RealisticNavInstruments)
                {
                    // Heard only within the radio horizon and 90 km, and after a while.
                    if orders::line_of_sight(pos.z, to.z, dist) < 0.0 || dist > 90_000.0 {
                        return;
                    }
                    let k = if a == VectorHome { 7000.0 } else { 6000.0 };
                    delay = 10.0 + self.combat.rng.uniform() * dist / k;
                }
                if a == VectorHome {
                    self.ground_says(
                        delay,
                        4,
                        &["This_is_Home_base", "Vector", word, "Good_luck"],
                    );
                } else {
                    self.ground_says(delay, 4, &["Vector", word, "Good_luck"]);
                }
            }
            RequestLanding => {
                let (route, _) = self.map_pad.route();
                let Some(wp) = route
                    .iter()
                    .rev()
                    .find(|w| w.kind == "LANDING")
                    .map(|w| DVec3::new(w.x, w.y, w.z))
                else {
                    return;
                };
                let gear = self.sim.ct.gear > 0.5;
                let code = self
                    .traffic
                    .as_ref()
                    .map_or(0, |t| t.landing_request(wp, gear));
                let r = (self.combat.rng.uniform() * 3.0) as i32;
                match code {
                    0 => {
                        let role = self.order_role();
                        let place = orders::place_word(role.flight, role.index);
                        let w = [
                            "You_re_cleared_for_full_stop_Watch_the_traffic",
                            "Control_tower_confirm_you_re_cleared_to_land",
                            "Approach_control_here_Proceed_you_re_cleared_to_land",
                        ][r as usize % 3];
                        match place {
                            Some(p) => self.ground_says(0.0, 6, &[p, w]),
                            None => self.ground_says(0.0, 6, &[w]),
                        }
                    }
                    1 => self.ground_says(
                        0.0,
                        6,
                        &[[
                            "Attention_Traffic_is_on_the_runway_Go_round_repeat_go_round",
                            "This_is_tower_Abort_approach_Abort_approach",
                        ][r as usize % 2]],
                    ),
                    _ => self.ground_says(
                        0.0,
                        6,
                        &[[
                            "This_is_tower_Abort_approach_Abort_approach",
                            "Wave_off_Wave_off",
                        ][r as usize % 2]],
                    ),
                }
            }
            RequestTakeoff => {
                let ahead = pos + self.sim.ori * DVec3::new(69.0, 0.0, 0.0);
                let clear = self
                    .traffic
                    .as_ref()
                    .is_none_or(|t| t.takeoff_request(ahead));
                self.ground_says(
                    0.0,
                    6,
                    &[if clear {
                        "You_re_cleared_for_take_off"
                    } else {
                        "Ground_control_here_Stand_by"
                    }],
                );
            }
            RunwayLights => {
                let near_field = self
                    .map_pad
                    .airfields
                    .iter()
                    .any(|f| (f.0 - pos.x).hypot(f.1 - pos.y) < 10_000.0);
                if near_field {
                    let enemy = self
                        .traffic
                        .as_ref()
                        .and_then(|t| t.nearest_enemy(pos, 12_000.0))
                        .is_some();
                    self.ground_says(0.0, 6, &[if enemy { "Negative" } else { "Roger" }]);
                }
            }
            Weather => {
                // The mission's wind, felt or not (`Wind.getHDG`).
                let step = match (&self.wind, &self.mission) {
                    (Some(w), _) => w.heading_step(),
                    (None, Some(m)) => (m.wind[0].unwrap_or(0.0) as i32).rem_euclid(360) / 30,
                    _ => 0,
                };
                let word = orders::heading_word(step as f64 * 30.0);
                self.ground_says(0.0, 4, &[word, "Good_luck"]);
            }
            FrequencyFriendly | FrequencyEnemy => {
                self.order_freq_enemy = a == FrequencyEnemy;
                self.radio.enemy_freq = self.order_freq_enemy;
            }
            _ => {}
        }
    }

    /// The window's size in pixels (1280×720 without one).
    fn window_size(&self) -> (f64, f64) {
        self.renderer
            .as_ref()
            .and_then(|r| r.window.as_ref())
            .map(|w| {
                let s = w.inner_size();
                (s.width as f64, s.height as f64)
            })
            .unwrap_or((1280.0, 720.0))
    }

    fn grab_cursor(&self, grab: bool) {
        let Some(w) = self.renderer.as_ref().and_then(|r| r.window.as_ref()) else {
            return;
        };
        use winit::window::CursorGrabMode;
        if grab {
            let _ = w
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined));
        } else {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
        }
        w.set_cursor_visible(!grab);
    }

    /// A key's action in flight (keyboard, or a gamepad button standing in for it). True: leave.
    fn press_key(&mut self, code: KeyCode) -> bool {
        // The radio orders menu (`HotKey orders`): Tab opens and closes it; while it is open
        // 1–9, 0 (Back) and Q…I pick, Esc closes.
        if code == KeyCode::LaunchApp1 {
            self.orders_menu = if self.orders_menu.is_some() || self.traffic.is_none() {
                None
            } else {
                Some(orders::Menu::new())
            };
            return false;
        }
        if self.orders_menu.is_some() {
            if code == KeyCode::Escape {
                self.orders_menu = None;
                return false;
            }
            if let Some(n) = orders::key_command(code) {
                self.order_pick(n);
                return false;
            }
        }
        if self.sight_key(code) {
            return false;
        }
        if code == KeyCode::KeyA {
            self.toggle_autopilot();
            return false;
        }
        if self.time_key(code) {
            return false;
        }
        if matches!(code, KeyCode::AudioVolumeDown | KeyCode::AudioVolumeUp) {
            // `cockpitDim`/`cockpitLight`: only looking from inside, for every crew station.
            if self.in_cockpit && self.orbit.is_none() && self.playback.is_none() {
                let (field, on) = if code == KeyCode::AudioVolumeDown {
                    self.cockpit_dim = !self.cockpit_dim;
                    ("cockpitDimControl", self.cockpit_dim)
                } else {
                    self.cockpit_light = !self.cockpit_light;
                    ("cockpitLightControl", self.cockpit_light)
                };
                if let Some(c) = self.cockpit_state.as_mut() {
                    c.set_switch(field, on);
                }
                for (_, c) in &mut self.assets.stations {
                    c.set_switch(field, on);
                }
            }
            return false;
        }
        if matches!(
            code,
            KeyCode::MediaSelect | KeyCode::MediaTrackPrevious | KeyCode::AudioVolumeMute
        ) {
            // `toggleNavLights`, `toggleLandingLight`, `toggleSmokes` (not while out of the
            // aircraft or in playback). The log speaks only when there are lights to switch.
            if self.playback.is_none() && !self.player_out && !self.sim.structure.destroyed {
                let hooks = &self.assets.hook_frames;
                let has = |p: &str| hooks.iter().any(|(h, _)| h.starts_with(p));
                let t = &mut self.trails;
                match code {
                    KeyCode::MediaSelect => {
                        let had = has("_NavLight");
                        t.nav_lights = !t.nav_lights && had;
                        if had || t.nav_lights {
                            let on = t.nav_lights;
                            self.log(if on {
                                "NavigationLightsON"
                            } else {
                                "NavigationLightsOFF"
                            });
                        }
                    }
                    KeyCode::MediaTrackPrevious => {
                        let had = has("_LandingLight0");
                        t.landing_light = !t.landing_light && had;
                        if had {
                            let on = t.landing_light;
                            self.log(if on {
                                "LandingLightON"
                            } else {
                                "LandingLightOFF"
                            });
                        }
                    }
                    _ => t.show_smoke = !t.show_smoke,
                }
            }
            return false;
        }
        if code == KeyCode::LaunchMail {
            // `Stabilizer`: bombers and aircraft with `CStabilizer` (single player;
            // the controls cut by damage take it away).
            let can = self.assets.bomber || self.sim.ac.controls.stabilizer || self.stabilizer;
            if can && self.playback.is_none() && !self.sim.systems.controls_cut[3] {
                self.stabilizer = !self.stabilizer;
                self.log(if self.stabilizer {
                    "StabilizerOn"
                } else {
                    "StabilizerOff"
                });
                // `toggleLevelStabilizer`: the course autopilot goes off.
                if self.stabilizer && self.course_ap {
                    self.toggle_course_ap();
                }
            }
            return false;
        }
        if code == KeyCode::F12 {
            // Bail out (`ejectPilot`): the crew leave one by one (docs/behavior/damage.md).
            if self.playback.is_none() && !self.sim.systems.bailing_out && !self.player_out {
                self.sim.bail_out();
            }
            return false;
        }
        if let Some(n) = bindings::station_key(code) {
            // A gunner of another's aircraft stays at its gun.
            if self.gunner_seat.is_some() {
                return false;
            }
            match n {
                None => {
                    let n = (self.station + 1) % (self.assets.stations.len() + 1);
                    self.switch_station(n);
                }
                Some(n) => self.switch_station(n),
            }
            return false;
        }
        if matches!(
            code,
            KeyCode::F1
                | KeyCode::F2
                | KeyCode::F3
                | KeyCode::F8
                | KeyCode::Paste
                | KeyCode::Again
                | KeyCode::Copy
                | KeyCode::Cut
        ) {
            self.look = None;
            self.fly_cam = None;
            self.ord_view = false;
            self.static_view = None;
        }
        match code {
            KeyCode::Again | KeyCode::Copy | KeyCode::Cut => {
                self.cycle_view(code != KeyCode::Copy, code != KeyCode::Again);
                return false;
            }
            KeyCode::Find | KeyCode::Open | KeyCode::Props => {
                self.look_view(false, code != KeyCode::Open, code == KeyCode::Props);
                return false;
            }
            KeyCode::Select | KeyCode::Undo | KeyCode::Help => {
                self.look_view(true, code != KeyCode::Undo, code == KeyCode::Help);
                return false;
            }
            k if bindings::fov_key(k).is_some() => {
                // `fov90`…`fov30`: that field of view.
                self.fov = bindings::fov_key(k).unwrap_or(90.0);
                self.hud.message(format!("FOV {:.0}°", self.fov));
                return false;
            }
            KeyCode::Eject | KeyCode::Sleep | KeyCode::WakeUp => {
                // `fovSwitch` (30 → 70 → 90 → 30, from the nearest), `fovInc`, `fovDec` (5°
                // steps within 30…90).
                let f = self.fov;
                self.fov = match code {
                    KeyCode::Eject => {
                        let d = |x: f32| (f - x).powi(2);
                        if d(30.0) <= d(70.0) {
                            70.0
                        } else if d(70.0) <= d(90.0) {
                            90.0
                        } else {
                            30.0
                        }
                    }
                    KeyCode::Sleep => (f.clamp(30.0, 85.0) + 5.0).min(90.0),
                    _ => (f.clamp(35.0, 90.0) - 5.0).max(30.0),
                };
                self.hud.message(format!("FOV {:.0}°", self.fov));
                return false;
            }
            KeyCode::NumpadClearEntry => {
                // `cockpitUp`: in the pilot's cockpit, not aiming, with a cockpit door that is
                // open (or the head already up), and a `CAMERAUP` hook to go to.
                let inside = self.in_cockpit
                    && self.orbit.is_none()
                    && self.view_target == 0
                    && self.station == 0;
                let aiming = self.cockpit_state.as_ref().is_some_and(|c| c.sighting);
                let has = self.cockpit_state.as_ref().is_some_and(|c| c.up.is_some());
                let open = self.inputs.canopy >= 0.5 && self.sim.ct.canopy >= 0.99;
                if std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!(
                        "cockpitUp: inside {inside} aiming {aiming} up hook {has} door {} canopy {:.2}/{:.2}",
                        self.sim.ac.controls.canopy, self.inputs.canopy, self.sim.ct.canopy
                    );
                }
                if inside && !aiming && self.sim.ac.controls.canopy && (self.head_up || open) {
                    if self.head_up || has {
                        self.head_up = !self.head_up;
                    }
                }
                return false;
            }
            KeyCode::NumpadClear => {
                self.auto_autopilot = !self.auto_autopilot;
                let dir = menu::data_dir();
                let mut st = setup::Setup::load(&dir);
                st.auto_autopilot = self.auto_autopilot;
                st.save(&dir);
                self.log(if self.auto_autopilot {
                    "AutopilotAutoON"
                } else {
                    "AutopilotAutoOFF"
                });
                return false;
            }
            KeyCode::FnLock => {
                self.view_mirror = (self.view_mirror + 1) % 3;
                return false;
            }
            KeyCode::Fn => {
                // `showPositionHint`: the speed bar off → metric → knots → mph.
                self.draw_speed = (self.draw_speed + 1) % 4;
                return false;
            }
            KeyCode::PrintScreen => {
                let net_wait = self.net.is_some()
                    && self
                        .last_grab
                        .is_some_and(|t| t.elapsed().as_secs_f64() < 10.0);
                if !net_wait {
                    self.grab = true;
                    self.last_grab = Some(Instant::now());
                }
            }
            KeyCode::Power => {
                // `iconTypes`: none → range → + number → + type (`changeIconTypes`), kept in
                // the setup.
                self.setup_icon_types = (self.setup_icon_types + 1) % 4;
                let dir = menu::data_dir();
                let mut st = setup::Setup::load(&dir);
                st.icon_types = self.setup_icon_types;
                st.save(&dir);
                return false;
            }
            KeyCode::Numpad1
            | KeyCode::Numpad2
            | KeyCode::Numpad3
            | KeyCode::Numpad4
            | KeyCode::Numpad5
            | KeyCode::Numpad6
            | KeyCode::Numpad7
            | KeyCode::Numpad8
            | KeyCode::Numpad9 => {
                // The pan views (`HookKeys.panSet`), in pan mode.
                if self.pan_view {
                    let (a, t) = match code {
                        KeyCode::Numpad5 => (0, 0),
                        KeyCode::Numpad8 => (0, 1),
                        KeyCode::Numpad2 => (0, -1),
                        KeyCode::Numpad4 => (-1, 0),
                        KeyCode::Numpad6 => (1, 0),
                        KeyCode::Numpad7 => (-1, 1),
                        KeyCode::Numpad9 => (1, 1),
                        KeyCode::Numpad1 => (-1, -1),
                        _ => (1, -1),
                    };
                    self.pan_set(a, t);
                }
                return false;
            }
            KeyCode::Meta => {
                // `StationaryCameraView`: the next static camera the side may use, by name
                // (`StaticCamera_<n>` sorted as text), from the first.
                if self.difficulty.has(difficulty::Flag::NoOutsideViews) {
                    return false;
                }
                let mine = self.traffic.as_ref().map_or(1, |t| t.player_army);
                let d = self.difficulty;
                let mut ok: Vec<usize> = (0..self.static_cams.len())
                    .filter(|&i| {
                        let a = self.static_cams[i].1;
                        a == 0
                            || (a == mine && !d.has(difficulty::Flag::NoFriendlyViews))
                            || (a != mine && !d.has(difficulty::Flag::NoEnemyViews))
                    })
                    .collect();
                ok.sort_by_key(|i| format!("StaticCamera_{i}"));
                let next = match self
                    .static_view
                    .and_then(|c| ok.iter().position(|&i| i == c))
                {
                    Some(p) if ok.len() == 1 => {
                        let _ = p;
                        None
                    }
                    Some(p) => Some(ok[(p + 1) % ok.len()]),
                    None => ok.first().copied(),
                };
                if let Some(n) = next {
                    self.static_view = Some(n);
                    self.ord_view = false;
                    self.look = None;
                    self.fly_cam = None;
                    self.in_cockpit = false;
                    // `setViewFlow10`: the outside hook at 10 m, 10° down.
                    self.orbit = Some((0.0, 10f64.to_radians(), 10.0));
                }
                return false;
            }
            KeyCode::Suspend => {
                // `OrdinanceView`: the player's latest bomb or rocket in flight.
                let any = self.combat.projectiles.iter().any(|p| p.owner == 0);
                if any && !self.difficulty.has(difficulty::Flag::NoOutsideViews) {
                    self.ord_view = true;
                    self.in_cockpit = false;
                    self.orbit = None;
                    self.look = None;
                    self.fly_cam = None;
                }
                return false;
            }
            KeyCode::Paste => {
                // `OutsideViewFly`: not on the own aircraft with `NoOwnPlayerViews`.
                use difficulty::Flag::*;
                let d = self.difficulty;
                let own = self.view_target == 0;
                if !d.has(NoOutsideViews) && !(own && d.has(NoOwnPlayerViews)) {
                    self.fly_cam = Some(None);
                    self.in_cockpit = false;
                    self.orbit = None;
                }
                return false;
            }
            _ => {}
        }
        match code {
            KeyCode::Escape => self.set_paused(true),
            KeyCode::F1 if self.player_out => {}
            KeyCode::F1 => {
                self.orbit = None;
                self.in_cockpit = true;
                self.head = (0.0, 0.0);
                self.head_to = None;
            }
            KeyCode::F2 | KeyCode::F3 | KeyCode::F8 if !self.view_allowed(code) => {
                self.hud
                    .message("View not allowed by the difficulty settings");
            }
            KeyCode::F2 => {
                self.orbit = Some(self.orbit.unwrap_or((std::f64::consts::PI, 0.25, 25.0)))
            }
            KeyCode::F3 => {
                self.orbit = None;
                self.in_cockpit = false;
            }
            KeyCode::F4 => {
                let on = !self.mouse_aim;
                self.set_mouse_aim(on);
            }
            KeyCode::Tab => {
                let list = WeaponGroup::available(&self.combat);
                if let Some(first) = list.first().copied() {
                    let at = list.iter().position(|&g| g == self.weapon);
                    self.weapon = at.map_or(first, |n| list[(n + 1) % list.len()]);
                    let msg = format!(
                        "Weapon: {} ({})",
                        self.weapon.name(),
                        self.weapon.ammo(&self.combat)
                    );
                    self.hud.message(&msg);
                }
            }
            KeyCode::F7 => {
                // Cycles: rudder by hand (with rudder trim) → also the rudder → off.
                let a = &mut self.assist;
                (a.on, a.rudder) = match (a.on, a.rudder) {
                    (false, _) => (true, false),
                    (true, false) => (true, true),
                    (true, true) => (false, false),
                };
                self.assist.release(&mut self.sim);
                self.hud
                    .message(match (self.assist.on, self.assist.rudder) {
                        (true, false) => {
                            "Stability assist on, rudder by hand (F7: assist rudder too)"
                        }
                        (true, true) => "Stability assist on, rudder too (F7: off)",
                        _ => "Stability assist off (F7: on)",
                    });
            }
            KeyCode::KeyC if self.mouse_aim && self.free_look.is_none() => {
                self.free_look = Some(self.aim);
            }
            KeyCode::F8 => self.cycle_view(false, false),
            KeyCode::KeyF | KeyCode::KeyV => {
                let f = self.sim.flap_step(self.inputs.flaps, code == KeyCode::KeyF);
                if f != self.inputs.flaps {
                    self.log(if f < 0.01 {
                        "FlapsRaised"
                    } else if f <= 0.21 {
                        "FlapsCombat"
                    } else if f <= 0.34 {
                        "FlapsTakeOff"
                    } else {
                        "FlapsLanding"
                    });
                }
                self.inputs.flaps = f;
            }
            KeyCode::Comma => self.sim.trim(1, -1.0),
            KeyCode::Period => self.sim.trim(1, 1.0),
            KeyCode::BracketLeft => self.sim.trim(0, -1.0),
            KeyCode::BracketRight => self.sim.trim(0, 1.0),
            KeyCode::Semicolon => self.sim.trim(2, -1.0),
            KeyCode::Quote => self.sim.trim(2, 1.0),
            KeyCode::KeyI => {
                let s = &self.sim;
                let at_airfield = s.on_ground && s.vel.length() < 1.0;
                self.sim.toggle_engines(at_airfield);
            }
            // `AUX_C` (`AircraftLH.auxPressed(3)`): the reticle's brightness, up a step,
            // past 1.4 back to 0 (`CockpitPilot.toggleReticleBrightness`).
            KeyCode::NumpadComma => {
                self.reticle_brightness += 0.2;
                if self.reticle_brightness >= 1.6 - 1e-4 {
                    self.reticle_brightness = 0.0;
                }
                if self.playback.is_none() && self.hud_log_on {
                    let n = (self.reticle_brightness * 5.0 + 1.0 + 1e-4) as i32;
                    let text = self
                        .hud_log
                        .get("ReticleBrightness")
                        .cloned()
                        .unwrap_or_else(|| "Reticle brightness: {0}".into())
                        .replace("{0}", &n.to_string());
                    self.hud.log(RETICLE_LOG_ID, text);
                }
            }
            // `AUX_B` (`AircraftLH.auxPressed(2)`): with Bomb Fuzes, an electric fuze's mode
            // switch, instant → short delay → long delay (`toggleELAZFuzeMode`).
            KeyCode::Abort => {
                let has = self
                    .combat
                    .stores
                    .iter()
                    .any(|s| s.fuze.as_ref().is_some_and(|f| f.selection_mode != 0));
                if has && self.difficulty.has(difficulty::Flag::BombFuzes) {
                    let next = match self.combat.stores.first().map_or(1, |s| s.el_mode) {
                        1 => 2,
                        2 => 3,
                        _ => 1,
                    };
                    for s in &mut self.combat.stores {
                        s.el_mode = next;
                        if let Some(tab) = s.fuze.as_ref().and_then(|f| f.el_az) {
                            s.delay = tab[next as usize - 1].2;
                        }
                    }
                    self.log(match next {
                        2 => "EL_AZ_Mode_Short",
                        3 => "EL_AZ_Mode_Long",
                        _ => "EL_AZ_Mode_Instant",
                    });
                }
            }
            // `PadlockViewPrev`: the previous target of the same kind.
            KeyCode::Hiragana => {
                if let Some((t, _)) = self.padlock {
                    if let Some(p) = self.padlock_pick(t.kind(), Some(t), true) {
                        self.padlock = Some((p, 0.0));
                    }
                }
            }
            // `PadlockViewForward`: held, the head looks ahead and the padlock waits.
            KeyCode::Katakana => self.padlock_forward = self.padlock.is_some(),
            // `CockpitShow`: the cockpit hidden (the instruments as text) or shown again; not
            // with Cockpit Always On.
            KeyCode::Hyper => {
                if self.in_cockpit
                    && self.station == 0
                    && !self.difficulty.has(difficulty::Flag::CockpitAlwaysOn)
                {
                    self.cockpit_hidden = !self.cockpit_hidden;
                }
            }
            // `soundMuteKey` (`AudioDevice.toggleMute`).
            KeyCode::Turbo => {
                self.muted = !self.muted;
                self.audio.volume = if self.muted {
                    0.0
                } else {
                    setup::Setup::load(&menu::data_dir()).volume()
                };
            }
            // Padlock on the enemy aircraft nearest the view (again: off), or the next one.
            KeyCode::F31 | KeyCode::F32 | KeyCode::F33 | KeyCode::F34 | KeyCode::F35 => {
                if code != KeyCode::F32 && self.padlock.take().is_some() {
                    self.head = (0.0, 0.0);
                    self.head_to = None;
                } else if !self.difficulty.has(difficulty::Flag::NoPadlock) && self.in_cockpit {
                    // (friend, ground): F31 enemy aircraft, F33 friend aircraft, F34 enemy
                    // ground, F35 friend ground; F32 the next of the same kind.
                    let (skip, kind) = match (code, self.padlock) {
                        (KeyCode::F32, Some((t, _))) => (Some(t), t.kind()),
                        (KeyCode::F33, _) => (None, (true, false)),
                        (KeyCode::F34, _) => (None, (false, true)),
                        (KeyCode::F35, _) => (None, (true, true)),
                        _ => (None, (false, false)),
                    };
                    self.padlock = self.padlock_pick(kind, skip, false).map(|t| (t, 0.0));
                }
            }
            // Engine selection (`EngineSelect…`, `EngineToggle…`), for multi-engined aircraft.
            KeyCode::F15
            | KeyCode::F16
            | KeyCode::F17
            | KeyCode::F18
            | KeyCode::F19
            | KeyCode::F20
            | KeyCode::F21
            | KeyCode::F22
            | KeyCode::F23
            | KeyCode::F24
            | KeyCode::F25
            | KeyCode::F26
            | KeyCode::F27
            | KeyCode::F28
            | KeyCode::F29
                if self.sim.multi_engine() =>
            {
                self.engine_select(code);
            }
            KeyCode::Backspace if self.refly.is_some() => self.fly_again(),
            KeyCode::KeyR => {
                // Radiator: automatic, then 1/3, 2/3, fully open, then automatic again.
                let next = match self.sim.first_selected().and_then(|e| e.radiator_manual) {
                    None => Some(1.0 / 3.0),
                    Some(r) if r < 0.9 => Some((r + 1.0 / 3.0).min(1.0)),
                    Some(_) => None,
                };
                self.sim.set_radiator(next);
                self.log(&match next {
                    None => "RadiatorOFF".to_owned(),
                    Some(r) => format!("RadiatorControl{}", (r * 10.0) as i32),
                });
            }
            KeyCode::KeyO => {
                let auto = self
                    .sim
                    .first_selected()
                    .is_none_or(|e| e.prop_manual.is_none());
                self.sim.set_prop(if auto { Some(1.0) } else { None });
                if !auto {
                    self.log("PropAutoPitch");
                }
            }
            KeyCode::KeyQ | KeyCode::KeyE => {
                let cur = self
                    .sim
                    .first_selected()
                    .and_then(|e| e.prop_manual)
                    .unwrap_or(1.0);
                let d = if code == KeyCode::KeyQ { -0.05 } else { 0.05 };
                self.sim.set_prop(Some((cur + d).clamp(0.0, 1.0)));
            }
            KeyCode::KeyL => {
                self.inputs.tail_lock = !self.inputs.tail_lock;
                if self.sim.ac.controls.tailwheel_lock {
                    self.log(if self.inputs.tail_lock {
                        "TailwheelLockON"
                    } else {
                        "TailwheelLockOFF"
                    });
                }
            }
            KeyCode::KeyY => self.inputs.arrestor = 1.0 - self.inputs.arrestor.round(),
            KeyCode::KeyT => self.inputs.wing_fold = 1.0 - self.inputs.wing_fold.round(),
            KeyCode::KeyP if self.sim.ac.controls.canopy => {
                self.inputs.canopy = 1.0 - self.inputs.canopy.round()
            }
            // Only when the doors have finished moving (`AircraftLH`).
            KeyCode::KeyD if self.sim.ac.controls.bomb_bay => {
                let d = self.sim.ct.bay_door;
                if self.sim.bay_lever && d > 0.99 {
                    self.sim.bay_lever = false;
                } else if !self.sim.bay_lever && d < 0.01 {
                    self.sim.bay_lever = true;
                }
            }
            KeyCode::KeyJ => self.sim.change_mix(-0.05),
            KeyCode::KeyH => self.sim.change_mix(0.05),
            KeyCode::KeyM => {
                let show = !self.difficulty.has(difficulty::Flag::NoPlayerIcon);
                let at = show.then_some((self.sim.pos.x, self.sim.pos.y));
                let (w, h) = self.window_size();
                self.map_pad.toggle(at, w, h);
                if self.mouse_aim {
                    self.grab_cursor(!self.map_pad.open && self.focused);
                }
            }
            KeyCode::F30 => {
                self.sim.cycle_magneto();
                if let Some(m) = self.sim.first_selected().map(|e| e.magneto) {
                    self.log(&format!("MagnetoSetup{m}"));
                }
            }
            KeyCode::KeyN => {
                self.inputs.airbrake = if self.inputs.airbrake > 0.5 { 0.0 } else { 1.0 };
                if self.sim.ac.controls.airbrake {
                    self.log(if self.inputs.airbrake > 0.5 {
                        "DivebrakeON"
                    } else {
                        "DivebrakeOFF"
                    });
                }
            }
            KeyCode::KeyG => {
                // The lever works with hydraulics, in the air, once the gear has finished its
                // travel (`AircraftHotKeys` "Gear").
                let s = &self.sim;
                if s.ac.controls.retractable && !s.on_ground && !s.systems.hydraulics_dead {
                    if self.inputs.gear > 0.5 && s.ct.gear > 0.99 {
                        self.inputs.gear = 0.0;
                        self.log("GearUp");
                    } else if self.inputs.gear < 0.5 && s.ct.gear < 0.01 {
                        self.inputs.gear = 1.0;
                        self.log("GearDown");
                    }
                }
            }
            KeyCode::Digit0 => self.inputs.throttle = 1.0,
            // Boost: throttle to 110 % where allowed, and the WEP switch.
            KeyCode::KeyW => {
                self.inputs.wep = !self.inputs.wep;
                if self.inputs.wep {
                    self.inputs.throttle = 1.1;
                }
            }
            // `Power0` … `Power100` in tens (`Power10` has no key by default).
            KeyCode::Digit1 => self.inputs.throttle = 0.0,
            KeyCode::F13 => self.inputs.throttle = 0.1,
            c @ (KeyCode::Digit2
            | KeyCode::Digit3
            | KeyCode::Digit4
            | KeyCode::Digit5
            | KeyCode::Digit6
            | KeyCode::Digit7
            | KeyCode::Digit8
            | KeyCode::Digit9) => {
                let n = c as u32 - KeyCode::Digit0 as u32;
                self.inputs.throttle = n as f64 / 10.0;
            }
            _ => {}
        }
        false
    }

    fn release_key(&mut self, code: KeyCode) {
        self.keys.remove(&code);
        if code == KeyCode::Katakana {
            self.padlock_forward = false;
        }
        if code == KeyCode::KeyC {
            self.free_look = None;
        }
    }

    /// The right stick turns the view: the head in the cockpit, the orbit camera outside (the
    /// chase view becomes an orbit from behind), the free look under mouse aim (back to the
    /// target when let go). R3 re-centres.
    fn pad_look(&mut self, look: PadLook, dt: f64) {
        // Radians per second at full deflection.
        let rate = 2.5 * dt;
        let (dx, dy) = (look.x * rate, look.y * rate);
        let moved = dx != 0.0 || dy != 0.0;
        if look.recenter {
            self.head = (0.0, 0.0);
            self.head_to = None;
            self.orbit = None;
            self.free_look = None;
            return;
        }
        let aim_view = self.mouse_aim && self.view_target == 0 && self.orbit.is_none();
        if aim_view {
            if moved {
                self.free_look.get_or_insert(self.aim).turn(dx, dy);
                self.pad_free_look = true;
            } else if self.pad_free_look && !self.keys.contains(&KeyCode::KeyC) {
                self.free_look = None;
                self.pad_free_look = false;
            }
            return;
        }
        if !moved {
            return;
        }
        let cockpit = self.in_cockpit && self.cockpit.is_some() && self.view_target == 0;
        match self.orbit.as_mut() {
            Some(o) => {
                o.0 -= dx;
                o.1 = (o.1 + dy).clamp(-1.5, 1.5);
            }
            None if cockpit => {
                self.head.0 = (self.head.0 - dx).clamp(-2.6, 2.6);
                self.head.1 = (self.head.1 - dy).clamp(-0.6, 1.4);
                self.head_to = None;
            }
            None => self.orbit = Some((std::f64::consts::PI + dx, 0.25, 25.0)),
        }
    }

    fn update_inputs(&mut self, dt: f64) {
        // The N1K's gear hydraulics are driven by its engine (`N1K.update`).
        if self.plane_name.starts_with("air.N1K") {
            self.sim.systems.hydraulics_dead =
                !self.sim.engines.first().is_some_and(|e| e.running());
        }
        let k = |c: KeyCode| self.keys.contains(&c);
        let i = &mut self.inputs;
        // With mouse aim the keys override an axis only while held (as in War Thunder).
        let aim = self.mouse_aim;
        let pairs = [
            (KeyCode::ArrowLeft, KeyCode::ArrowRight),
            (KeyCode::ArrowUp, KeyCode::ArrowDown),
            (KeyCode::KeyZ, KeyCode::KeyX),
        ];
        let held = pairs.map(|(a, b)| k(a) || k(b));
        self.manual = held;
        let axes = [&mut i.aileron, &mut i.elevator, &mut i.rudder];
        for ((v, (a, b)), h) in axes.into_iter().zip(pairs).zip(held) {
            if !aim || h {
                *v = key_axis(*v, k(a), k(b), dt);
            }
        }
        if k(KeyCode::PageUp) || k(KeyCode::Equal) {
            i.throttle = (i.throttle + 0.5 * dt).min(1.1);
        }
        if k(KeyCode::PageDown) || k(KeyCode::Minus) {
            i.throttle = (i.throttle - 0.5 * dt).max(0.0);
        }
        i.brakes = if k(KeyCode::KeyB) { 1.0 } else { 0.0 };
        if self.rudder_full != 0 {
            i.rudder = self.rudder_full as f64;
        }
        let mut pad_keys: Option<Vec<KeyCode>> = None;
        let mut pad_look: Option<PadLook> = None;
        let mut axis_vals: Vec<(&'static str, f64)> = Vec::new();
        let mut trig_edges: Vec<(bindings::Trigger, bool)> = Vec::new();
        if let Some((j, _)) = self.joystick.as_mut().filter(|_| self.pad_mode) {
            j.poll();
            let (keys, look) = gamepad_input(
                j,
                i,
                &mut self.manual,
                aim,
                dt,
                (&self.curves, &mut self.curve_last),
            );
            pad_keys = Some(keys);
            pad_look = Some(look);
        } else if let Some((j, over)) = self.joystick.as_mut() {
            j.poll();
            let binds = over.as_ref().unwrap_or(&self.bind.axes);
            axis_vals = binds
                .iter()
                .filter(|b| b.device == 0)
                .filter_map(|b| {
                    let v = j.axis_named(&b.axis)?;
                    Some((b.cmd, if b.invert { -v } else { v }))
                })
                .collect();
            // The buttons and the hat as bound (`Joystick0 JoystickDevice0`, `Pov0
            // JoystickPov0`): pressed and released on their edges.
            for (n, &b) in j.buttons.iter().enumerate() {
                if b != self.joy_buttons[n] {
                    self.joy_buttons[n] = b;
                    trig_edges.push((bindings::Trigger::Button(n as u8), b));
                }
            }
            let (hx, hy) = j.hat();
            let pov = bindings::Trigger::pov_of(hx, hy);
            if pov != self.joy_pov {
                if let Some(old) = self.joy_pov {
                    trig_edges.push((old, false));
                }
                if let Some(new) = pov {
                    trig_edges.push((new, true));
                }
                self.joy_pov = pov;
            }
        }
        // Tests: `IL2_AXES="U=-0.5,X=0.2"` holds axes of a stick that isn't there.
        if let Ok(t) = std::env::var("IL2_AXES") {
            let binds = &self.bind.axes;
            for part in t.split(',') {
                let Some((a, v)) = part.split_once('=') else {
                    continue;
                };
                let Ok(v) = v.trim().parse::<f64>() else {
                    continue;
                };
                for b in binds.iter().filter(|b| b.axis == a.trim()) {
                    axis_vals.push((b.cmd, if b.invert { -v } else { v }));
                }
            }
        }
        #[cfg(feature = "gamepad")]
        if let Some(g) = self.gilrs.as_mut() {
            while g.next_event().is_some() {}
            if let Some((_, pad)) = g.gamepads().next() {
                let dz = |v: f32| if v.abs() < 0.08 { 0.0 } else { v as f64 };
                let (x, y) = (
                    dz(pad.value(Axis::LeftStickX)),
                    dz(pad.value(Axis::LeftStickY)),
                );
                let cv = |n: usize, v: f64| self.curves.0[n].map(v);
                if x != 0.0 {
                    i.aileron = cv(0, x);
                }
                if y != 0.0 {
                    i.elevator = cv(1, y);
                }
                let r = dz(pad.value(Axis::RightStickX));
                if r != 0.0 {
                    i.rudder = cv(2, r);
                }
            }
        }
        self.apply_axes(&axis_vals, aim);
        if !self.paused {
            for (t, down) in trig_edges {
                if down {
                    if let Some(i) = self.bind.trigger_command(t, !self.pan_view) {
                        self.trig_held.insert(t, i);
                        self.command_event(i, true);
                    }
                } else if let Some(i) = self.trig_held.remove(&t) {
                    self.command_event(i, false);
                }
            }
        }
        self.pad_fire = pad_look.as_ref().is_some_and(|l| l.fire);
        if let Some(look) = pad_look {
            self.pad_look(look, dt);
        }
        // Gamepad buttons act as the keys they stand for: pressed and released on the edges.
        if let Some(now) = pad_keys.filter(|_| !self.paused) {
            let before = std::mem::take(&mut self.pad_held);
            for &c in now.iter().filter(|c| !before.contains(c)) {
                // One button changes between cockpit and outside view.
                let c = match c {
                    KeyCode::F1 if self.in_cockpit && self.orbit.is_none() => KeyCode::F3,
                    c => c,
                };
                self.keys.insert(c);
                self.press_key(c);
            }
            for &c in before.iter().filter(|c| !now.contains(c)) {
                self.release_key(c);
                if c == KeyCode::F1 {
                    self.release_key(KeyCode::F3);
                }
            }
            self.pad_held = now;
        }
    }

    /// A bound command pressed or released by a combination, a stick button or the hat, as its
    /// key would be (the keyboard handler's order). True to quit.
    fn command_event(&mut self, i: usize, down: bool) -> bool {
        let c = &bindings::CMDS[i];
        if bindings::named(c) {
            match c.env {
                "pilot" => self.pilot_command(c.name, down),
                "misc" => {
                    if self.net.is_some() {
                        self.net_stat_key(c.name, down);
                    }
                }
                "HeadMove" => self.head_move_key(c.name, down),
                _ => {
                    if !self.pan_view || c.name == "SnapPanSwitch" {
                        self.snap_key(c.name, down);
                    }
                }
            }
            return false;
        }
        let code = c.canon;
        if !down {
            self.release_key(code);
            return false;
        }
        if code == KeyCode::Backquote && self.net.is_some() {
            self.hud.prompt = Some(String::new());
            return false;
        }
        self.keys.insert(code);
        self.press_key(code)
    }

    /// The stick's axes on their move commands (`doCmdPilotMove`, docs/behavior/controls.md
    /// "Joystick axes"). The flight controls follow their axes all the time; the others act
    /// when their axis moves, as the original's axis events do, so the keys can still move
    /// those levers.
    fn apply_axes(&mut self, vals: &[(&'static str, f64)], aim: bool) {
        let dz = |v: f64| if v.abs() < 0.03 { 0.0 } else { v };
        for &(cmd, v) in vals {
            let v = v.clamp(-1.0, 1.0);
            // Moved since it last acted, by at least `step` of what it sets.
            let last = self.axis_last.get(cmd).copied();
            let moved = |x: f64, step: f64, last_map: &mut HashMap<&'static str, f64>| {
                let go = last.is_none_or(|l| (x - l).abs() >= step);
                if go {
                    last_map.insert(cmd, x);
                }
                go
            };
            match cmd {
                "aileron" | "elevator" | "rudder" => {
                    // Under mouse aim a stick only counts once it is clearly moved.
                    if aim && v.abs() <= 0.1 {
                        continue;
                    }
                    let n = match cmd {
                        "aileron" => 0,
                        "elevator" => 1,
                        _ => 2,
                    };
                    let c = &self.curves.0[n];
                    let x = c.map(c.filtered(dz(v), &mut self.curve_last[n]));
                    match n {
                        0 => self.inputs.aileron = x,
                        1 => self.inputs.elevator = x,
                        _ => self.inputs.rudder = x,
                    }
                    self.manual[n] |= aim;
                }
                "power" => {
                    let c = &self.curves.0[3];
                    let x = c.map(c.filtered(v, &mut self.curve_last[3]));
                    let p = (0.55 * x + 0.55).clamp(0.0, 1.1);
                    if moved(p, 0.01, &mut self.axis_last) {
                        self.inputs.throttle = p;
                    }
                }
                // The engines' own levers wait for the start's lever setting to have reached
                // every engine.
                "power1" | "power2" | "power3" | "power4" | "prop1" | "prop2" | "prop3"
                | "prop4"
                    if self.clock < 0.5 => {}
                "power1" | "power2" | "power3" | "power4" => {
                    let p = (0.55 * v + 0.55).clamp(0.0, 1.1);
                    if moved(p, 0.01, &mut self.axis_last) {
                        let e = (cmd.as_bytes()[5] - b'1') as usize;
                        self.sim.set_engine_throttle(e, p);
                    }
                }
                "flaps" => {
                    if self.sim.ac.controls.flap_steps {
                        let f = 0.5 * v + 0.5;
                        if moved(f, 0.005, &mut self.axis_last) {
                            self.inputs.flaps = f;
                        }
                    } else {
                        // Up-and-down flaps: raised below the centre, down above it.
                        let f = if v < 0.0 { 0.0 } else { 1.0 };
                        if moved(f, 0.5, &mut self.axis_last) {
                            self.inputs.flaps = f;
                            self.log(if f == 0.0 {
                                "FlapsRaised"
                            } else {
                                "FlapsLanding"
                            });
                        }
                    }
                }
                "brakes" | "brakes_left" | "brakes_right" => {
                    // OpenIL2's brakes act on both wheels.
                    self.inputs.brakes = self.inputs.brakes.max(0.5 * v + 0.5);
                }
                "pitch" => {
                    let l = 0.5 * v + 0.5;
                    if moved(l, 0.02, &mut self.axis_last) {
                        self.sim.set_prop(Some(l));
                    }
                }
                "prop1" | "prop2" | "prop3" | "prop4" => {
                    let l = 0.5 * v + 0.5;
                    if moved(l, 0.02, &mut self.axis_last) {
                        let e = (cmd.as_bytes()[4] - b'1') as usize;
                        self.sim.set_engine_prop(e, l);
                    }
                }
                "radiator" => {
                    let r = 0.5 * v + 0.5;
                    if moved(r, 0.02, &mut self.axis_last) {
                        self.sim.set_radiator(Some(r));
                    }
                }
                "mixture" => {
                    let m = 0.6 * v + 0.6;
                    if moved(m, 0.02, &mut self.axis_last) {
                        let cur = self.sim.first_selected().map_or(1.0, |e| e.mix);
                        self.sim.change_mix(m - cur);
                    }
                }
                "trimaileron" | "trimelevator" | "trimrudder" => {
                    let t = 0.5 * v;
                    if moved(t, 0.001, &mut self.axis_last) {
                        let k = match cmd {
                            "trimaileron" => 0,
                            "trimelevator" => 1,
                            _ => 2,
                        };
                        self.sim.trim_target[k] = t;
                    }
                }
                "zoom" => {
                    let f = (0.5 * v + 0.5) * 60.0 + 30.0;
                    if moved(f, 0.1, &mut self.axis_last) {
                        self.fov = f as f32;
                    }
                }
                "LeanF" | "LeanS" | "Raise" => {
                    if moved(v, 0.001, &mut self.axis_last) {
                        // `HookPilot`: the axis spans the range with a tenth to spare.
                        let [_, _, _, side_max, f_max, f_min, r_max, r_min] = LIMITS_6DOF;
                        match cmd {
                            "LeanF" => {
                                let range = (f_max - LEAN_DEFAULT).max(LEAN_DEFAULT - f_min) * 1.1;
                                self.lean_to[0] = (v * range + LEAN_DEFAULT).clamp(f_min, f_max);
                            }
                            "LeanS" => {
                                self.lean_to[1] = (v * side_max * 1.1).clamp(-side_max, side_max);
                            }
                            _ => {
                                let range = r_max.max(-r_min) * 1.1;
                                self.lean_to[2] = (v * range).clamp(r_min, r_max);
                            }
                        }
                    }
                }
                // `boost` (a supercharger boost lever) has nothing to move in OpenIL2.
                _ => {}
            }
        }
    }

    /// Multiplayer: messages in (damage to us, others' rounds, news), our state out.
    fn net_step(&mut self) {
        let Some(net) = self.net.as_mut() else { return };
        // Tests (`IL2_COOP_HIT=n,t[,chunk]`, a co-op client): at t s we hit the host's AI
        // aircraft n with enough on a chunk (the left wing's outer part by default) to tear it
        // off.
        if let Some((n, t, chunk)) = std::env::var("IL2_COOP_HIT").ok().and_then(|v| {
            let mut f = v.split(',');
            let n = f.next()?.parse::<usize>().ok()?;
            let t = f.next()?.parse::<f64>().ok()?;
            let chunk = f.next().unwrap_or("WingLOut").to_string();
            Some((n, t, chunk))
        }) {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.clock >= t && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                eprintln!("test: hitting the host's aircraft {n}");
                for _ in 0..6 {
                    net.coop_damage(1 + n, &format!("{chunk}_D0"), 4);
                }
            }
        }
        // Co-op host over the original protocol: `--coop-start` starts by itself.
        if let Some(s) = self.coop_start {
            if !net.coop_running()
                && net.original_role() == Some(true)
                && self.launched.elapsed().as_secs_f64() >= s
            {
                self.coop_start = None;
                net.coop_ready();
            }
        }
        // Tests (`IL2_NET_KILL_HOUSE=n,t`): at t s we destroy mission house n.
        if let Some((n, t)) = std::env::var("IL2_NET_KILL_HOUSE").ok().and_then(|v| {
            let (n, t) = v.split_once(',')?;
            Some((n.parse::<usize>().ok()?, t.parse::<f64>().ok()?))
        }) {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.clock >= t && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let Some(&Some(o)) = self.view.objects.mission_houses.get(n) {
                    eprintln!("test: destroying mission house {n}");
                    self.view.objects.kill(o);
                }
            }
        }
        // Tests (`IL2_NET_KILL_MAP=t`): at t s we destroy the first house of the map's
        // first block and the first half of bridge 0.
        if let Some(t) = std::env::var("IL2_NET_KILL_MAP")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
        {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.clock >= t && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let Some((key, o)) = self.view.objects.first_block_house() {
                    eprintln!("test: destroying map house {key}/0");
                    self.view.objects.kill(o);
                }
                eprintln!("test: destroying bridge 0 segment 0 half 0");
                self.view
                    .objects
                    .kill(objects::MapObjects::bridge_code(0, 0, 0));
            }
        }
        // Mission houses destroyed here since the last look: told to the others (original
        // protocol; the ones the others destroyed are not told back).
        if net.original_role().is_some() {
            let killed = &self.view.objects.killed;
            if self.houses_seen < killed.len() {
                let new: Vec<usize> = killed[self.houses_seen..].to_vec();
                self.houses_seen = killed.len();
                for o in new {
                    if self.remote_houses.remove(&o) {
                        continue;
                    }
                    if let Some((b, seg, half)) = objects::MapObjects::bridge_half(o) {
                        net.bridge_dead(b, seg, half);
                        continue;
                    }
                    if let Some((key, i)) = self.view.objects.block_slot(o) {
                        net.map_house_dead(key, i);
                        continue;
                    }
                    if let Some(n) = self
                        .view
                        .objects
                        .mission_houses
                        .iter()
                        .position(|&h| h == Some(o))
                    {
                        net.house_dead(n as u32);
                    }
                }
            }
        }
        // Tests (`IL2_NET_KILL_GROUND=k,t`): at t s we destroy the k-th shared ground object.
        if let Some((k, t)) = std::env::var("IL2_NET_KILL_GROUND").ok().and_then(|v| {
            let (k, t) = v.split_once(',')?;
            Some((k.parse::<usize>().ok()?, t.parse::<f64>().ok()?))
        }) {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.clock >= t && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let (Some(&(c, u)), Some(g)) = (net.shared_ground().get(k), self.ground.as_mut())
                {
                    eprintln!("test: destroying shared ground object {k} (column {c}, unit {u})");
                    g.destroy_remote(c, u, Some(0));
                }
            }
        }
        // Tests (`IL2_NET_DAMAGE_SHIP=k,t`): at t s a vital part of the k-th shared object
        // (a big ship) takes 0.8 damage.
        if let Some((k, t)) = std::env::var("IL2_NET_DAMAGE_SHIP").ok().and_then(|v| {
            let (k, t) = v.split_once(',')?;
            Some((k.parse::<usize>().ok()?, t.parse::<f64>().ok()?))
        }) {
            static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if self.clock >= t && !DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
                if let (Some(&(c, u)), Some(g)) = (net.shared_ground().get(k), self.ground.as_mut())
                {
                    if let Some(part) = g.vital_part(c, u) {
                        eprintln!("test: damaging part {part} of shared ground object {k}");
                        g.ship_part_damage(c, u, part, 0.8, true, Some(0), &mut self.combat.rng);
                    }
                }
            }
        }
        // Our score for everyone's statistics (`NetUserStat.score`): kills, less friends.
        net.send_stat(self.combat.tally.score(&[], false, false) as f64);
        if let Some(g) = self.ground.as_mut() {
            net.share_vehicles(g);
            // A client keeps its damage to big ships for the master.
            g.record_ship_damage(net.original_role() == Some(false));
            net.share_big_ships(g);
        }
        for e in net.poll(&self.vfs, &self.fms, &self.field) {
            match e {
                net::Event::Damage(chunk, n) => {
                    self.airframe.next_dmg_levels(&mut self.sim, n, &chunk)
                }
                net::Event::State(code, a, b) => net::apply_state_change(&mut self.sim, code, a, b),
                net::Event::Message(m) => self.hud.message(m),
                net::Event::CoopJoined(id, wing, slot) => {
                    if let Some(t) = self.traffic.as_mut() {
                        if let Some(i) = t.coop_place_index(&wing, slot) {
                            t.coop_human(i, id);
                        }
                    }
                }
                net::Event::Left(id) => {
                    if let Some(t) = self.traffic.as_mut() {
                        net.coop_free(id);
                        t.coop_left(id);
                    }
                }
                net::Event::AiCut(n, part) => {
                    if let Some(p) = self.traffic.as_mut().and_then(|t| t.planes.get_mut(n)) {
                        p.airframe.cut_part(&mut p.sim, part);
                    }
                }
                // Co-op: a remote pilot at a gun of an AI aircraft (`NetGunner`).
                net::Event::AiManned {
                    plane,
                    cockpit,
                    gunner,
                    rounds,
                } => {
                    let Some(t) = self.traffic.as_mut() else {
                        continue;
                    };
                    let seat = t.plane_class(plane).and_then(|c| {
                        il2_data::Classes::new(&self.vfs, &self.fms.keys)
                            .seat_infos(c)?
                            .get(cockpit)
                            .copied()
                    });
                    let Some(p) = t.planes.get_mut(plane) else {
                        continue;
                    };
                    if let Some(s) = seat {
                        load_rounds(&mut p.guns, s.weapon_control, &rounds);
                    }
                    p.manned = match (gunner, seat) {
                        (Some(g), Some(s))
                            if s.kind != il2_data::CockpitKind::Pilot && s.turret >= 0 =>
                        {
                            eprintln!(
                                "net: gunner {g} takes turret {} of {} (trigger {})",
                                s.turret + 1,
                                p.name,
                                s.weapon_control
                            );
                            Some(traffic::MannedTurret {
                                gunner: g,
                                turret: s.turret as usize,
                                trigger: s.weapon_control,
                                yaw: 0.0,
                                pitch: 0.0,
                                fire: false,
                                age: 0.0,
                            })
                        }
                        _ => None,
                    };
                }
                net::Event::OwnManned {
                    cockpit,
                    gunner,
                    rounds,
                } => {
                    let seat = il2_data::Classes::new(&self.vfs, &self.fms.keys)
                        .seat_infos(&self.assets.class)
                        .and_then(|v| v.get(cockpit).copied());
                    if let Some(s) = seat {
                        load_rounds(&mut self.combat.guns, s.weapon_control, &rounds);
                    }
                    self.own_manned = match (gunner, seat) {
                        (Some(g), Some(s))
                            if s.kind != il2_data::CockpitKind::Pilot && s.turret >= 0 =>
                        {
                            eprintln!(
                                "net: gunner {g} takes turret {} of our aircraft (trigger {})",
                                s.turret + 1,
                                s.weapon_control
                            );
                            if self.own_turret_rest.is_empty() {
                                self.own_turret_rest = turret_rest(&self.assets);
                            }
                            Some(traffic::MannedTurret {
                                gunner: g,
                                turret: s.turret as usize,
                                trigger: s.weapon_control,
                                yaw: 0.0,
                                pitch: 0.0,
                                fire: false,
                                age: 0.0,
                            })
                        }
                        _ => None,
                    };
                }
                net::Event::GunnerAim(g, yaw, pitch, fire) => {
                    if let Some(m) = self.own_manned.as_mut().filter(|m| m.gunner == g) {
                        if fire != m.fire && std::env::var_os("IL2_NET_LOG").is_some() {
                            eprintln!("net: gunner {g} at {yaw:.0}/{pitch:.0} fires {fire}");
                        }
                        m.yaw = yaw as f64;
                        m.pitch = pitch as f64;
                        m.fire = fire;
                        m.age = 0.0;
                    }
                    if let Some(t) = self.traffic.as_mut() {
                        for p in &mut t.planes {
                            if let Some(m) = p.manned.as_mut().filter(|m| m.gunner == g) {
                                if fire != m.fire && std::env::var_os("IL2_NET_LOG").is_some() {
                                    eprintln!(
                                        "net: gunner {g} at {yaw:.0}/{pitch:.0} fires {fire}"
                                    );
                                }
                                m.yaw = yaw as f64;
                                m.pitch = pitch as f64;
                                m.fire = fire;
                                m.age = 0.0;
                            }
                        }
                    }
                }
                net::Event::GunnerGone(g) => {
                    if self.own_manned.as_ref().is_some_and(|m| m.gunner == g) {
                        self.own_manned = None;
                    }
                    if let Some(t) = self.traffic.as_mut() {
                        for p in &mut t.planes {
                            if p.manned.as_ref().is_some_and(|m| m.gunner == g) {
                                p.manned = None;
                            }
                        }
                    }
                }
                net::Event::AiDead(n, _by) => {
                    if let Some(p) = self.traffic.as_mut().and_then(|t| t.planes.get_mut(n)) {
                        p.sim.structure.destroyed = true;
                    }
                }
                net::Event::AiDamage(who, n, chunk, levels) => {
                    if let Some(t) = self.traffic.as_mut() {
                        if let Some(p) = t
                            .planes
                            .get_mut(n.wrapping_sub(1))
                            .filter(|p| p.human.is_none())
                        {
                            p.airframe
                                .next_dmg_levels(&mut p.sim, levels as usize, &chunk);
                            // The client gets the kill if this brings it down.
                            t.hit_by(n - 1, traffic::REMOTE + who as usize);
                        }
                    }
                }
                net::Event::Credit(c) => {
                    self.combat.tally.victim = c.branch.clone();
                    self.combat.tally.credit(
                        Some(c.entry),
                        c.enemy,
                        Some(if c.killer { 0 } else { usize::MAX }),
                        match c.assist {
                            1 => Some(0),
                            2 => Some(usize::MAX),
                            _ => None,
                        },
                    );
                    eprintln!("net: kill credited by the host");
                }
                net::Event::MapHouseDead(key, i) => {
                    if let Some(o) = self.view.objects.block_object(key, i) {
                        self.remote_houses.insert(o);
                        self.view.objects.kill(o);
                    }
                }
                net::Event::MapHouses(key, bytes) => {
                    if let Some(bits) = self.view.objects.block_bits_of(key, &bytes) {
                        self.view.objects.set_house_state(key, &bits, true);
                    }
                }
                net::Event::BridgeDead(b, seg, half) => {
                    let code = objects::MapObjects::bridge_code(b, seg, half);
                    self.remote_houses.insert(code);
                    self.view.objects.kill(code);
                }
                net::Event::Bridge(b, bytes) => {
                    let bits: Vec<bool> = (0..bytes.len() * 8)
                        .map(|k| bytes[k / 8] >> (k % 8) & 1 != 0)
                        .collect();
                    self.view.objects.set_bridge_state(b, &bits, true);
                }
                net::Event::HouseDead(n) => {
                    if let Some(&Some(o)) = self.view.objects.mission_houses.get(n as usize) {
                        self.remote_houses.insert(o);
                        self.view.objects.kill(o);
                    }
                }
                net::Event::VehicleMove(col, unit, dst, secs) => {
                    if let Some(g) = self.ground.as_mut() {
                        g.steer(col, unit, dst, secs);
                    }
                }
                net::Event::GroundDead(who, col, unit) => {
                    if let Some(g) = self.ground.as_mut() {
                        let by = (who != 0).then_some(traffic::REMOTE + who as usize);
                        g.destroy_remote(col, unit, by);
                    }
                }
                net::Event::ShipMessage(col, unit, body) => {
                    if let Some(g) = self.ground.as_mut() {
                        g.ship_message(col, unit, &body);
                    }
                }
                net::Event::ShipDamage(who, col, unit, part, dmg, right) => {
                    // A sinking shows up among the ground's deaths, which the host tells.
                    if let Some(g) = self.ground.as_mut() {
                        let by = (who != 0).then_some(traffic::REMOTE + who as usize);
                        g.ship_part_damage(col, unit, part, dmg, right, by, &mut self.combat.rng);
                    }
                }
                net::Event::Fire(spawns) => {
                    for b in spawns {
                        let Some(spec) = self.gun_specs.get(&b.gun).cloned().or_else(|| {
                            let classes = il2_data::Classes::new(&self.vfs, &self.fms.keys);
                            let g = weapons::Armoury::default().gun(&classes, &b.gun)?;
                            self.gun_specs.insert(b.gun.clone(), g.clone());
                            Some(g)
                        }) else {
                            continue;
                        };
                        self.combat.bullets.push(weapons::Bullet {
                            pos: b.pos,
                            prev: b.pos,
                            vel: b.vel.as_dvec3(),
                            life: b.life as f64,
                            kind: (b.kind as usize).min(spec.bullets.len().saturating_sub(1)),
                            spec,
                            tracer: b.tracer,
                            owner: usize::MAX,
                            fuse: b.fuse.map(|v| v as f64),
                            id: 0,
                            arcade: false,
                        });
                    }
                }
                net::Event::Ordnance(spawns) => {
                    for o in spawns {
                        let spec = self
                            .ordnance_specs
                            .entry(o.gun.clone())
                            .or_insert_with(|| {
                                let classes = il2_data::Classes::new(&self.vfs, &self.fms.keys);
                                weapons::ordnance(&classes, &o.gun).map(std::sync::Arc::new)
                            })
                            .clone();
                        if let Some(spec) = spec {
                            self.combat
                                .projectiles
                                .push(weapons::Projectile::remote(spec, &o));
                        }
                    }
                }
            }
        }
        // Our bombs and rockets just released go to the others.
        net.queue_ordnance(
            self.combat
                .projectiles
                .iter_mut()
                .filter(|p| p.owner == 0 && !p.shared)
                .map(|p| {
                    p.shared = true;
                    p.spawn()
                }),
        );
        net.send_own(&self.sim, &self.combat.bullets);
        if let (true, Some(t)) = (net.is_coop(), self.traffic.as_mut()) {
            if t.puppet {
                // Damage we did to the host's aircraft goes to the host.
                for (n, p) in t.planes.iter_mut().enumerate() {
                    for (chunk, levels) in std::mem::take(&mut p.airframe.log) {
                        net.coop_damage(1 + n, &chunk, levels);
                    }
                }
            } else {
                // The pilots' aircraft for the AI to see; the AI's for the pilots.
                for r in &net.remotes {
                    t.coop_pose(r.id, r.sim.pos, r.sim.ori, r.sim.vel);
                }
                net.coop_send(&t.coop_states());
                // Over the original protocol: parts torn off and deaths of the AI aircraft.
                let own = net.own_ref();
                let news: Vec<(u32, u64, bool, u32)> = t
                    .planes
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.human.is_none())
                    .map(|(n, p)| {
                        let by = match p.damagers[0] {
                            Some(0) => own as u32,
                            Some(o) if o >= traffic::REMOTE => (o - traffic::REMOTE) as u32,
                            _ => 0,
                        };
                        (
                            1 + n as u32,
                            p.sim.structure.ops(),
                            p.sim.structure.destroyed,
                            by,
                        )
                    })
                    .collect();
                net.coop_news(&news);
            }
        }
    }

    /// Co-op client: the host's AI aircraft take its states; their guns fire for show.
    fn coop_puppets(&mut self, dt: f64) {
        let (Some(net), Some(t)) = (self.net.as_ref(), self.traffic.as_mut()) else {
            return;
        };
        if !t.puppet {
            return;
        }
        let Some(view) = net.coop_view() else { return };
        let ids: Vec<u32> = view.iter().map(|s| s.id).collect();
        if net.coop_lists_all() {
            t.coop_present(&ids);
        }
        if std::env::var_os("IL2_TRACE").is_some() && (self.clock * 2.0).fract() < dt * 2.0 {
            eprintln!(
                "co-op: {} host aircraft shown, first at {:.0?}",
                view.len(),
                view.first().map(|s| s.pos)
            );
        }
        for s in &view {
            let Some(p) = t.planes.get_mut(s.id as usize - 1) else {
                continue;
            };
            let sim = &mut p.sim;
            sim.pos = s.pos;
            sim.ori = s.ori.as_dquat();
            sim.vel = s.vel.as_dvec3();
            let c = s.ct;
            sim.ct.aileron = c[0] as f64;
            sim.ct.elevator = c[1] as f64;
            sim.ct.rudder = c[2] as f64;
            sim.ct.flaps = c[3] as f64;
            sim.ct.gear = c[4] as f64;
            sim.ct.throttle = c[5] as f64;
            sim.airbrake = c[6] as f64;
            if s.destroyed {
                sim.structure.destroyed = true;
            }
            let triggers = std::array::from_fn(|k| s.triggers & (1 << k) != 0);
            for g in p.guns.iter_mut() {
                g.ammo = g.ammo.max(1);
            }
            weapons::fire(
                &mut p.guns,
                &triggers,
                sim.pos,
                sim.ori,
                sim.vel,
                dt,
                &mut self.combat.rng,
                usize::MAX,
                &mut self.combat.bullets,
            );
        }
    }

    /// Track playback: aircraft and ground units take the recorded states, events are replayed.
    fn playback_step(&mut self, dt: f64) {
        let Some(mut pb) = self.playback.take() else {
            return;
        };
        if pb.t == 0.0 && pb.track.start_time > 0.0 {
            // Ships and columns have been under way since the mission began.
            if let Some(g) = self.ground.as_mut() {
                let n = (pb.track.start_time / TICK).ceil() as usize;
                for _ in 0..n {
                    g.step(
                        &self.field,
                        Some(&self.view.objects),
                        pb.track.start_time / n as f64,
                    );
                }
            }
        }
        pb.t += dt;
        // Original tracks: the ground units' deaths. Vehicles die where they were destroyed
        // (the track's columns may come from an older `chief.ini`); guns, fixed objects and
        // ships are matched to ours by creation order.
        if pb.deaths.is_none() {
            pb.deaths = Some(Vec::new());
            if let (Some((planes, units)), Some(g)) =
                (&pb.track.mission_actors, self.ground.as_ref())
            {
                use il2_formats::ntrk_play::{align, UnitKind};
                let expected: Vec<UnitKind> = std::iter::repeat_n(UnitKind::Aircraft, *planes)
                    .chain(g.actors.iter().map(|a| a.0))
                    .collect();
                let kinds: Vec<UnitKind> = units.iter().map(|u| u.kind).collect();
                let aligned = align(&expected, &kinds);
                pb.ship_msgs = aligned
                    .iter()
                    .zip(units)
                    .filter_map(|(e, u)| {
                        let (c, k) = g.actors.get((*e)?.checked_sub(*planes)?)?.1?;
                        Some(
                            u.ship
                                .iter()
                                .map(move |(t, m)| (*t as f64 / 1000.0, c, k, m.clone())),
                        )
                    })
                    .flatten()
                    .collect();
                pb.ship_msgs.sort_by(|a, b| b.0.total_cmp(&a.0));
                let mut d: Vec<(f64, ground::Victim)> = aligned
                    .iter()
                    .zip(units)
                    .filter_map(|(e, u)| {
                        let (t, at) = u.death?;
                        let v = match at {
                            Some(p) => ground::Victim::Near(DVec3::from_array(p)),
                            None => {
                                let (c, k) = g.actors.get((*e)?.checked_sub(*planes)?)?.1?;
                                ground::Victim::Unit(c, k)
                            }
                        };
                        Some((t as f64 / 1000.0, v))
                    })
                    .collect();
                if std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!("track: {} ground units destroyed", d.len());
                }
                d.sort_by(|a, b| b.0.total_cmp(&a.0));
                pb.deaths = Some(d);
                pb.paths = units
                    .iter()
                    .filter(|u| !u.path.is_empty())
                    .map(|u| {
                        u.path
                            .iter()
                            .map(|&(t, p)| (t as f64 / 1000.0, glam::DVec2::new(p[0], p[1])))
                            .collect()
                    })
                    .collect();
                pb.paths
                    .sort_by(|a: &Vec<(f64, glam::DVec2)>, b| b[0].0.total_cmp(&a[0].0));
            }
        }
        // A vehicle takes up its recorded path when the path begins: the nearest one.
        if let Some(g) = self.ground.as_mut() {
            let offset = g.clock() - pb.t;
            while pb.paths.last().is_some_and(|p| p[0].0 <= pb.t) {
                let path = pb.paths.pop().unwrap();
                let p0 = path[0].1;
                if let Some((c, k)) = g.nearest_vehicle(DVec3::new(p0.x, p0.y, 0.0), 500.0) {
                    g.follow(
                        c,
                        k,
                        path.into_iter().map(|(t, p)| (t + offset, p)).collect(),
                    );
                }
            }
        }
        if let Some(g) = self.ground.as_mut() {
            while pb.ship_msgs.last().is_some_and(|x| x.0 <= pb.t) {
                let (_, c, k, m) = pb.ship_msgs.pop().unwrap();
                g.ship_message(c, k, &m);
            }
        }
        if let (Some(d), Some(g)) = (pb.deaths.as_mut(), self.ground.as_mut()) {
            while d.last().is_some_and(|x| x.0 <= pb.t) {
                let (_, v) = d.pop().unwrap();
                g.destroy(v);
            }
        }
        let n = pb.track.frames.len();
        while pb.idx < n && pb.track.frames[pb.idx].t <= pb.t {
            let f = pb.track.frames[pb.idx].clone();
            self.replay_events(&f);
            pb.idx += 1;
        }
        if n > 0 {
            let a = &pb.track.frames[pb.idx.saturating_sub(1).min(n - 1)];
            let b = &pb.track.frames[pb.idx.min(n - 1)];
            let k = if b.t > a.t {
                ((pb.t - a.t) / (b.t - a.t)).clamp(0.0, 1.0) as f32
            } else {
                1.0
            };
            for s in &a.aircraft {
                let e = b.aircraft.iter().find(|x| x.id == s.id).unwrap_or(s);
                let (pos, ori) = track::lerp(s, e, k);
                let sim = if s.id == 0 {
                    Some(&mut self.sim)
                } else {
                    self.traffic
                        .as_mut()
                        .and_then(|t| t.planes.get_mut(s.id as usize - 1))
                        .map(|p| &mut p.sim)
                };
                if let Some(sim) = sim {
                    sim.pos = pos;
                    sim.ori = ori;
                    sim.vel = s.vel.as_dvec3();
                    sim.ias = sim.vel.length()
                        * (il2_fm::atmosphere::density(pos.z) / il2_fm::atmosphere::RHO0).sqrt();
                    let c = s.ct;
                    sim.ct.aileron = c[0] as f64;
                    sim.ct.elevator = c[1] as f64;
                    sim.ct.rudder = c[2] as f64;
                    sim.ct.flaps = c[3] as f64;
                    sim.ct.gear = c[4] as f64;
                    sim.ct.throttle = c[5] as f64;
                    sim.airbrake = c[6] as f64;
                    sim.structure.destroyed = s.destroyed;
                }
            }
            if let Some(g) = self.ground.as_mut() {
                for (u, st) in g
                    .columns
                    .iter_mut()
                    .flat_map(|c| c.units.iter_mut())
                    .zip(&a.units)
                {
                    u.pos = st.pos.as_dvec3();
                    u.yaw = st.yaw as f64;
                    u.alive = st.alive;
                }
            }
            if pb.idx >= n && pb.t > pb.track.frames[n - 1].t + 3.0 {
                if self.exit_at_end {
                    self.quit_after = Some(self.clock);
                }
                self.hud.message("End of track");
                pb.t = pb.track.frames[n - 1].t - 2.9;
            }
        }
        // Tracks that record triggers: the aircraft fire and drop their own weapons, as the
        // original's mirrors do on playback; damage comes from the recorded events.
        let held: Vec<(u32, u8)> = pb
            .track
            .frames
            .get(pb.idx.saturating_sub(1))
            .map(|f| {
                f.aircraft
                    .iter()
                    .filter(|s| s.triggers != 0)
                    .map(|s| (s.id, s.triggers))
                    .collect()
            })
            .unwrap_or_default();
        self.playback = Some(pb);
        for (id, bits) in held {
            let triggers = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0];
            let (sim, guns, stores) = if id == 0 {
                (&self.sim, &mut self.combat.guns, &mut self.combat.stores)
            } else if let Some(p) = self
                .traffic
                .as_mut()
                .and_then(|t| t.planes.get_mut(id as usize - 1))
            {
                (&p.sim, &mut p.guns, &mut p.stores)
            } else {
                continue;
            };
            for g in guns.iter_mut() {
                g.ammo = g.ammo.max(1);
            }
            weapons::fire(
                guns,
                &triggers,
                sim.pos,
                sim.ori,
                sim.vel,
                dt,
                &mut self.combat.rng,
                id as usize,
                &mut self.combat.bullets,
            );
            if id == 0 {
                self.combat.modes.update(stores, &triggers, false, dt);
            }
            let _ = weapons::release(
                stores,
                &triggers,
                sim.pos,
                sim.ori,
                sim.vel,
                dt,
                &mut self.combat.rng,
                &mut self.combat.projectiles,
            );
        }
        let booms = weapons::fly(
            &mut self.combat.projectiles,
            dt,
            &self.field,
            &mut self.view.objects,
            &mut self.combat.rng,
            None,
        );
        // Tracks without unit states (original tracks): ships and columns move on their mission
        // routes as in flight, the way the original runs them locally while playing a track.
        let simulate_units = self
            .playback
            .as_ref()
            .and_then(|pb| pb.track.frames.first())
            .is_some_and(|f| f.units.is_empty());
        if let (true, Some(g)) = (simulate_units, self.ground.as_mut()) {
            let n = (dt / TICK).ceil().max(1.0) as usize;
            for _ in 0..n {
                g.step(&self.field, Some(&self.view.objects), dt / n as f64);
            }
            // Original tracks replay the units' deaths instead.
            let replayed = self
                .playback
                .as_ref()
                .is_some_and(|pb| pb.track.mission_actors.is_some());
            if !replayed {
                for &(at, power, _, _) in &booms {
                    g.explode(at, power, usize::MAX, &mut self.combat.rng);
                }
            }
        }
        for (at, power, _, _) in booms {
            particles::impact(
                &mut self.view.effects,
                at,
                particles::Impact::Blast { power },
                at.z < 0.5,
                false,
                &mut self.combat.rng,
            );
            self.combat.booms.push((at, power));
        }
        weapons::advance_visual(&mut self.combat.bullets, dt, &self.field);
        // Smoke and fire of the recorded system states.
        systems_step(
            &mut self.airframe,
            &mut self.sim,
            &self.assets,
            &mut self.view,
            &mut self.combat,
            &mut self.trails,
        );
        if let Some(t) = self.traffic.as_mut() {
            t.update_trails(&mut self.view.effects);
        }
        self.view.effects.update(dt);
        self.airframe.update(&mut self.sim, &self.field, dt);
        if let Some(t) = self.traffic.as_mut() {
            for p in &mut t.planes {
                p.airframe.update(&mut p.sim, &self.field, dt);
            }
        }
    }

    fn replay_events(&mut self, f: &track::Frame) {
        for &(id, what, i, state) in &f.systems {
            let sim = if id == 0 {
                Some(&mut self.sim)
            } else {
                self.traffic
                    .as_mut()
                    .and_then(|t| t.planes.get_mut(id as usize - 1))
                    .map(|p| &mut p.sim)
            };
            let Some(sim) = sim else { continue };
            let sys = &mut sim.systems;
            let i = i as usize;
            match what {
                track::SystemSet::Engine => {
                    if let Some(e) = sys.engines.get_mut(i) {
                        *e = state;
                    }
                }
                track::SystemSet::Tank => {
                    if let Some(t) = sys.tanks.get_mut(i) {
                        *t = state;
                    }
                }
                track::SystemSet::Oil => {
                    if let Some(o) = sys.oil.get_mut(i) {
                        *o = state;
                    }
                }
                track::SystemSet::BailOut => sim.bail_out(),
            }
        }
        for (id, chunk, n) in &f.damage {
            if *id == 0 {
                self.airframe
                    .next_dmg_levels(&mut self.sim, *n as usize, chunk);
            } else if let Some(p) = self
                .traffic
                .as_mut()
                .and_then(|t| t.planes.get_mut(*id as usize - 1))
            {
                p.airframe.next_dmg_levels(&mut p.sim, *n as usize, chunk);
            }
        }
        for &k in &f.kills {
            self.view.objects.kill(k as usize);
        }
        for &(at, power) in &f.booms {
            particles::impact(
                &mut self.view.effects,
                at,
                particles::Impact::Blast {
                    power: power as f64,
                },
                at.z < 0.5,
                false,
                &mut self.combat.rng,
            );
            self.combat.booms.push((at, power as f64));
        }
        for b in &f.bullets {
            let Some(spec) = self.gun_specs.get(&b.gun) else {
                continue;
            };
            self.combat.bullets.push(weapons::Bullet {
                pos: b.pos,
                prev: b.pos,
                vel: b.vel.as_dvec3(),
                life: b.life as f64,
                spec: spec.clone(),
                kind: (b.kind as usize).min(spec.bullets.len().saturating_sub(1)),
                tracer: b.tracer,
                owner: usize::MAX,
                fuse: b.fuse.map(|v| v as f64),
                id: 0,
                arcade: false,
            });
        }
    }

    /// Track recording: a frame every `track::STEP` seconds with the events since the last one.
    fn record_frame(&mut self) {
        let Some(rec) = self.recorder.as_mut() else {
            self.airframe.log.clear();
            if let Some(t) = self.traffic.as_mut() {
                t.planes.iter_mut().for_each(|p| p.airframe.log.clear());
            }
            self.combat.boom_log.clear();
            return;
        };
        if self.clock < rec.next_t {
            return;
        }
        rec.next_t = self.clock + track::STEP;
        let state = |id: u32, s: &Sim| track::AircraftState {
            id,
            pos: s.pos,
            ori: s.ori.as_quat(),
            vel: s.vel.as_vec3(),
            ct: [
                s.ct.aileron,
                s.ct.elevator,
                s.ct.rudder,
                s.ct.flaps,
                s.ct.gear,
                s.ct.throttle,
                s.airbrake,
            ]
            .map(|v| v as f32),
            destroyed: s.structure.destroyed,
            triggers: 0,
        };
        let mut f = track::Frame {
            t: self.clock,
            ..Default::default()
        };
        f.aircraft.push(state(0, &self.sim));
        f.damage.extend(
            self.airframe
                .log
                .drain(..)
                .map(|(c, n)| (0, c, n.min(255) as u8)),
        );
        if let Some(t) = self.traffic.as_mut() {
            for (i, p) in t.planes.iter_mut().enumerate() {
                f.aircraft.push(state(1 + i as u32, &p.sim));
                f.damage.extend(
                    p.airframe
                        .log
                        .drain(..)
                        .map(|(c, n)| (1 + i as u32, c, n.min(255) as u8)),
                );
            }
        }
        if let Some(g) = &self.ground {
            for u in g.columns.iter().flat_map(|c| c.units.iter()) {
                f.units.push(track::UnitState {
                    pos: u.pos.as_vec3(),
                    yaw: u.yaw as f32,
                    alive: u.alive,
                });
            }
        }
        f.kills = self.view.objects.killed[rec.last_kill..]
            .iter()
            .map(|&k| k as u32)
            .collect();
        rec.last_kill = self.view.objects.killed.len();
        f.booms = self
            .combat
            .boom_log
            .drain(..)
            .map(|(p, w)| (p, w as f32))
            .collect();
        let last = rec.last_bullet;
        for b in self.combat.bullets.iter().filter(|b| b.id > last) {
            rec.last_bullet = rec.last_bullet.max(b.id);
            f.bullets.push(track::BulletSpawn {
                pos: b.pos,
                vel: b.vel.as_vec3(),
                gun: b.spec.name.clone(),
                kind: b.kind as u8,
                tracer: b.tracer,
                life: b.life as f32,
                fuse: b.fuse.map(|v| v as f32),
            });
        }
        rec.write(&f);
    }

    /// Answers DeviceLink queries and applies what they set (`devicelink.rs`).
    /// Takes crew station `n` (`AircraftHotKeys.switchToCockpit`): 0 the pilot's seat, n the
    /// n-th gunner's. Leaving the pilot's seat hands the aircraft to the autopilot
    /// (Auto Autopilot), which holds the heading and height it had; coming back takes it over.
    /// Hands the aircraft to the AI pilot: it flies on from the waypoint the map pad shows; with
    /// no route left it holds the present heading.
    /// Time compression keys (`timeSpeedUp`, `timeSpeedNormal`, `timeSpeedDown`, `timeSkip`;
    /// `timeSpeedPause` does nothing in the original's flight): single player only. Speeds
    /// double or halve between 1/4 and 8, announced in the control log; none while skipping.
    fn time_key(&mut self, code: KeyCode) -> bool {
        let speed = match code {
            KeyCode::NumpadAdd => Some(self.time_speed * 2.0),
            KeyCode::NumpadMultiply => Some(1.0),
            KeyCode::NumpadSubtract => Some(self.time_speed / 2.0),
            KeyCode::Pause => return true,
            KeyCode::NumpadDivide => {
                if self.skip.is_some() {
                    self.stop_skip(None);
                } else {
                    self.start_skip();
                }
                return true;
            }
            _ => None,
        };
        let Some(v) = speed else {
            return false;
        };
        if self.net.is_some() || self.skip.is_some() || !(0.25..=8.0).contains(&v) {
            return true;
        }
        self.time_speed = v;
        let key = match (v * 4.0).round() as i32 {
            1 => "TimeSpeedDown4",
            2 => "TimeSpeedDown2",
            8 => "TimeSpeedUp2",
            16 => "TimeSpeedUp4",
            32 => "TimeSpeedUp8",
            _ => "TimeSpeedNormal",
        };
        self.log(key);
        true
    }

    /// Enemy aircraft or ground units within 4 km across (`TimeSkip.isExistEnemy`).
    fn enemy_near(&self) -> bool {
        let army = self.player_army;
        let p = self.sim.pos;
        let near = |q: DVec3| (q.x - p.x).powi(2) + (q.y - p.y).powi(2) <= 1.6e7;
        let air = self.traffic.as_ref().is_some_and(|t| {
            t.planes.iter().any(|q| {
                !q.removed && !q.sim.structure.destroyed && q.army != army && near(q.sim.pos)
            })
        });
        let ground = self.ground.as_ref().is_some_and(|g| {
            g.living()
                .iter()
                .any(|(_, q, a)| *a != army && *a != 0 && near(*q))
        });
        air || ground
    }

    /// Whether the aircraft can still fly and fight (`FlightModel.isOk`).
    fn aircraft_ok(&self) -> bool {
        !self.sim.structure.destroyed
            && !self.sim.systems.mortal
            && !self.sim.systems.bailing_out
            && !self.player_out
    }

    /// `TimeSkip.start`: in single player, flying, on a plain route leg (else "STargetIsNearby"
    /// before an attack point, "SNowhereToSkip" otherwise), undamaged ("SAicraftDamaged"), with
    /// 5 % of the fuel ("SFuelLow") and no enemy within 4 km ("SEnemiesAreNearby"), time runs at
    /// 256× with the autopilot flying.
    fn start_skip(&mut self) {
        if self.net.is_some() || self.playback.is_some() || self.paused || self.sim.on_ground {
            return;
        }
        let (route, cur) = self.map_pad.route();
        let kind = route.get(cur).map_or("", |w| w.kind.as_str()).to_owned();
        let msg = if kind.starts_with("GATTACK") {
            Some("STargetIsNearby")
        } else if !kind.starts_with("NORMFLY") {
            Some("SNowhereToSkip")
        } else if !self.aircraft_ok() {
            Some("SAicraftDamaged")
        } else if self.sim.fuel < 0.05 * self.sim.ac.fuel_max {
            Some("SFuelLow")
        } else if self.enemy_near() {
            Some("SEnemiesAreNearby")
        } else {
            None
        };
        if let Some(m) = msg {
            self.log(m);
            return;
        }
        let was_on = self.autopilot_on;
        if !was_on {
            self.toggle_autopilot();
        }
        self.skip = Some((cur, self.airframe.hits, was_on));
    }

    /// `TimeSkip.checkStop`, once a second of flight: the skip ends at the next waypoint, on
    /// damage, a hit or collision, low fuel, or an enemy within 4 km, saying why.
    fn check_skip(&mut self) {
        let Some((wp, hits, _)) = self.skip else {
            return;
        };
        let why = if self.map_pad.route().1 != wp {
            Some("WaypointReached")
        } else if !self.aircraft_ok() {
            Some("AicraftDamaged")
        } else if self.airframe.hits != hits {
            Some("EnemiesAreNearby")
        } else if self.sim.fuel < 0.05 * self.sim.ac.fuel_max {
            Some("FuelLow")
        } else if self.enemy_near() {
            Some("EnemiesAreNearby")
        } else {
            None
        };
        if let Some(w) = why {
            self.stop_skip(Some(w));
        }
    }

    fn stop_skip(&mut self, why: Option<&str>) {
        let Some((_, _, was_on)) = self.skip.take() else {
            return;
        };
        if let Some(w) = why {
            self.log(w);
        }
        if !was_on && self.autopilot_on {
            self.toggle_autopilot();
        }
    }

    fn engage_autopilot(&mut self) {
        let f = self.sim.ori * DVec3::X;
        self.station_course = Some(DVec3::new(f.x, f.y, 0.0).normalize_or(DVec3::X));
        let (route, cur) = self.map_pad.route();
        let mut p = ai::AiPilot::new(route.to_vec(), cur, 0, 3);
        p.ct = self.inputs;
        self.autopilot = Some(p);
    }

    /// Autopilot (`autopilot`): on, the AI pilot flies the aircraft along its route; off, the
    /// player has it back (unless at another station, where the AI keeps flying).
    fn toggle_autopilot(&mut self) {
        if self.playback.is_some() || self.sim.structure.destroyed {
            return;
        }
        if !self.autopilot_on && self.sim.on_ground {
            // OpenIL2's AI pilot takes over only in the air.
            return;
        }
        self.autopilot_on = !self.autopilot_on;
        if self.autopilot_on {
            if self.autopilot.is_none() {
                self.engage_autopilot();
            }
            self.log("Autopilot_On");
        } else {
            if self.station == 0 {
                self.autopilot = None;
                self.station_course = None;
            }
            self.log("Autopilot_Off");
        }
    }

    /// Whether the aircraft has a bombardier's station, and so a bomb sight.
    fn has_bomb_sight(&self) -> bool {
        self.assets.stations.iter().any(|(i, _)| is_bombardier(i))
    }

    /// Toggle Gunsight at a bombardier's station and the bomb sight's commands (canonical
    /// keys, `bindings.rs`). True when `code` was one of them.
    fn sight_key(&mut self, code: KeyCode) -> bool {
        if code == KeyCode::F9 {
            if self.station > 0 && self.in_cockpit && self.orbit.is_none() {
                let (info, cp) = &mut self.assets.stations[self.station - 1];
                if is_bombardier(info) && cp.has_sight() {
                    let on = !cp.sighting;
                    cp.set_sighting(on);
                }
            }
            return true;
        }
        let realistic = self.difficulty.has(difficulty::Flag::RealisticBombsights);
        let slip = self.assets.sight_slip;
        let sight = &mut self.sight;
        let msg = match code {
            KeyCode::Lang1 => {
                if !realistic && !sight.automation {
                    sight.to_needed();
                }
                let on = sight.toggle_automation();
                Some((
                    if on {
                        "BombsightAutomationON"
                    } else {
                        "BombsightAutomationOFF"
                    },
                    None,
                ))
            }
            KeyCode::Lang2 | KeyCode::Lang3 => {
                sight.adjust_distance(code == KeyCode::Lang2);
                Some(("BombsightElevation", Some(format!("{:.1}", sight.forward))))
            }
            KeyCode::Lang4 | KeyCode::Lang5 => {
                sight.adjust_slip(code == KeyCode::Lang4, slip);
                // The log shows the Lotfe's and Norden's fine steps tenfold, as the original.
                let shown = if slip.0 < 0.1 {
                    sight.slip * 10.0
                } else {
                    sight.slip
                };
                Some(("BombsightSlip", Some(format!("{shown:.1}"))))
            }
            KeyCode::Convert | KeyCode::NonConvert if realistic => {
                sight.adjust_altitude(code == KeyCode::Convert);
                Some((
                    "BombsightAltitude",
                    Some(format!("{}", sight.altitude as i32)),
                ))
            }
            KeyCode::KanaMode | KeyCode::IntlRo if realistic => {
                sight.adjust_speed(code == KeyCode::KanaMode);
                Some(("BombsightSpeed", Some(format!("{}", sight.speed as i32))))
            }
            KeyCode::Convert | KeyCode::NonConvert | KeyCode::KanaMode | KeyCode::IntlRo => None,
            _ => return false,
        };
        if std::env::var_os("IL2_TRACE").is_some() {
            eprintln!("bomb sight after {code:?}: {:?}", self.sight);
        }
        if !self.has_bomb_sight() {
            return true;
        }
        if let Some((key, arg)) = msg {
            match arg {
                None => self.log(key),
                Some(a) => self.log_with(key, &a),
            }
        }
        true
    }

    /// The pilot's head limits (`CockpitPilot`: steps 45°/30°, ±145°, −60°…90°).
    const HEAD_STEP: (f64, f64) = (45.0, 30.0);
    const HEAD_MAX_AZ: f64 = 145.0;
    const HEAD_TAN: (f64, f64) = (-60.0, 90.0);

    /// Where the head looks now, as the original's azimuth (right) and tangage, degrees.
    fn head_degrees(&self) -> (f64, f64) {
        (-self.head.0.to_degrees(), self.head.1.to_degrees())
    }

    /// Whether the keyboard views act: the pilot's cockpit, no padlock.
    fn head_keys_on(&self) -> bool {
        self.in_cockpit
            && self.orbit.is_none()
            && self.view_target == 0
            && self.station == 0
            && self.padlock.is_none()
    }

    /// `HookPilot.panSet`: steps from where the head is going (none: straight ahead).
    fn pan_set(&mut self, a: i32, t: i32) {
        if !self.head_keys_on() {
            return;
        }
        let (step_a, step_t) = Self::HEAD_STEP;
        let (mut az, mut tan) = self.head_to.unwrap_or_else(|| self.head_degrees());
        if a == 0 && t == 0 {
            (az, tan) = (0.0, 0.0);
        }
        // At a limit, first back onto the step grid.
        if az == -Self::HEAD_MAX_AZ {
            let mut n = (az / step_a) as i32;
            if (-az) % step_a > 0.01 * step_a {
                n -= 1;
            }
            az = n as f64 * step_a;
        } else if az == Self::HEAD_MAX_AZ {
            let mut n = (az / step_a) as i32;
            if az % step_a > 0.01 * step_a {
                n += 1;
            }
            az = n as f64 * step_a;
        }
        az = (az + a as f64 * step_a).clamp(-Self::HEAD_MAX_AZ, Self::HEAD_MAX_AZ);
        tan = (tan + t as f64 * step_t).clamp(Self::HEAD_TAN.0, Self::HEAD_TAN.1);
        self.head_to = Some((az, tan));
    }

    /// The snap views (`HookKeys.snapSet`): while keys are held the head looks at their mean
    /// direction (45° per azimuth unit, 44° per tangage unit; 10 leaves that axis alone).
    fn snap_key(&mut self, name: &str, down: bool) {
        if name == "SnapPanSwitch" {
            if down {
                // `setMode`: the other mode, the held snaps forgotten.
                self.pan_view = !self.pan_view;
                self.snaps = (0, 0, 0, 0);
                self.head_to = None;
            }
            return;
        }
        let Some((a, t)) = name
            .strip_prefix("Snap_")
            .and_then(|r| r.split_once('_'))
            .map(|(a, t)| {
                let n = |s: &str| {
                    s.strip_prefix('m').map_or_else(
                        || s.parse::<i32>().unwrap_or(0),
                        |v| -v.parse::<i32>().unwrap_or(0),
                    )
                };
                (n(a), n(t))
            })
        else {
            return;
        };
        // `Snap_0_2` and `Snap_0_m2` turn only the tangage.
        let a = if t.abs() == 2 && a == 0 { 10 } else { a };
        let s = if down { 1 } else { -1 };
        if a != 10 {
            self.snaps.0 += s * a;
            self.snaps.1 += s;
        }
        self.snaps.2 += s * t;
        self.snaps.3 += s;
        let (sa, na, st, nt) = self.snaps;
        let az = if na > 0 { sa as f64 / na as f64 } else { 0.0 };
        let tan = if nt > 0 { st as f64 / nt as f64 } else { 0.0 };
        if self.head_keys_on() {
            self.head_to = Some((45.0 * az, 44.0 * tan));
        }
    }

    /// The pilot commands sent by name (`AircraftHotKeys.doCmdPilot`): full rudder while
    /// held, rudder and trims to centre, propeller pitch and mixture to fixed settings,
    /// magneto down a step, engines 5–8 selected or toggled.
    fn pilot_command(&mut self, name: &str, down: bool) {
        // Keys that repeat while held.
        const REPEATING: [&str; 4] = [
            "SIGHT_TURN_LEFT",
            "SIGHT_TURN_RIGHT",
            "AUX1_PLUS",
            "AUX1_MINUS",
        ];
        if let Some(&r) = REPEATING.iter().find(|&&r| r == name) {
            self.held_cmds.retain(|(n, _)| *n != r);
            if down {
                self.held_cmds.push((r, self.clock));
            }
        }
        match (name, down) {
            ("BEACON_PLUS", true) => self.tune_beacon(true),
            ("BEACON_MINUS", true) => self.tune_beacon(false),
            ("RudderLeft", true) => self.rudder_full = -1,
            ("RudderRight", true) => self.rudder_full = 1,
            ("RudderLeft" | "RudderRight", false) => {
                self.rudder_full = 0;
                self.inputs.rudder = 0.0;
            }
            (_, false) => {}
            ("AIRCRAFT_RUDDER_CENTRE", _) => self.inputs.rudder = 0.0,
            ("AUX_A", _) => {
                // `auxPressed(1)`: the bombs jettisoned (`dropExternalStores`).
                let c = &mut self.combat;
                let s = &self.sim;
                let before = c.projectiles.len();
                let (_, bay) = weapons::jettison(
                    &mut c.stores,
                    s.pos,
                    s.ori,
                    s.vel,
                    &mut c.rng,
                    &mut c.projectiles,
                );
                for p in &mut c.projectiles[before..] {
                    p.owner = 0;
                }
                self.sim.bay_lever |= bay;
            }
            ("SIGHT_TURN_LEFT" | "SIGHT_TURN_RIGHT" | "AUX1_PLUS" | "AUX1_MINUS", _) => {
                self.course_step(name);
            }
            ("SIGHT_TURN_CENTER", _) => {
                let hdg = compass(&self.sim);
                match self.assets.course {
                    world::Course::Norden => {
                        if self.norden_clutch {
                            self.log("BombsightTurnCenter");
                            self.norden_clutched = hdg;
                        } else {
                            self.norden_turn = 0.0;
                            self.log_with("BombsightHead", "0.0");
                        }
                        self.sight.slip = 0.0;
                    }
                    _ if self.assets.ap_sight => {
                        self.heading_bug = hdg;
                        self.log("AutopilotCourseLevel");
                    }
                    _ => {}
                }
            }
            ("SIGHT_TOGGLE_CLUTCH", _) => {
                if self.assets.course == world::Course::Norden {
                    self.norden_clutch = !self.norden_clutch;
                    self.log(if self.norden_clutch {
                        "BombsightClutchENGAGED"
                    } else {
                        "BombsightClutchDISENGAGED"
                    });
                    if self.norden_clutch {
                        self.norden_clutched =
                            (compass(&self.sim) + self.norden_turn * 30.0).rem_euclid(360.0);
                    }
                }
            }
            ("CourseAutopilot", _) => {
                // A Norden or Patin unit, on a bomber or a Patin aircraft or one with a level
                // stabilizer (single player).
                let a = &self.assets;
                let fits = a.course == world::Course::Norden || a.patin;
                let can = a.bomber || a.patin || self.sim.ac.controls.stabilizer || self.course_ap;
                if fits && can && self.playback.is_none() && !self.sim.systems.controls_cut[3] {
                    self.toggle_course_ap();
                }
            }
            ("BOMB_RELEASE_MODE", _) => {
                let iv = self.intervalometer();
                let c = &mut self.combat;
                if let Some(key) = c.modes.toggle_bomb(&c.stores, iv) {
                    self.log(key);
                }
            }
            ("ROCKET_RELEASE_MODE", _) => {
                let c = &mut self.combat;
                if let Some(key) = c.modes.toggle_rocket(&c.stores) {
                    self.log(key);
                }
            }
            ("BOMB_RELEASE_TRAIN_AMOUNT", _) => {
                if self.intervalometer() {
                    let c = &mut self.combat;
                    if let Some((n, all, switched)) = c.modes.toggle_train_amount(&c.stores) {
                        if switched {
                            self.log("BombReleaseTrain");
                        }
                        let key = if all {
                            "BombReleaseTrainAmountAll"
                        } else {
                            "BombReleaseTrainAmount"
                        };
                        self.log_with(key, &n.to_string());
                    }
                }
            }
            ("BOMB_RELEASE_TRAIN_DELAY", _) => {
                if self.intervalometer() {
                    let c = &mut self.combat;
                    if let Some((ms, switched)) = c.modes.toggle_train_delay(&c.stores) {
                        if switched {
                            self.log("BombReleaseTrain");
                        }
                        self.log_with("BombReleaseTrainDelay", &ms.to_string());
                    }
                }
            }
            ("AIRCRAFT_GEAR_UP_MANUAL" | "AIRCRAFT_GEAR_DOWN_MANUAL", _) => {
                // The hand crank: 2 % a press, without hydraulics, in the air.
                let s = &self.sim;
                if s.ac.controls.retractable
                    && !s.on_ground
                    && s.systems.hydraulics_dead
                    && !s.systems.gear_jammed
                {
                    let up = name == "AIRCRAFT_GEAR_UP_MANUAL";
                    let g = &mut self.inputs.gear;
                    if up && *g > 0.0 {
                        *g = (*g - 0.02).max(0.0);
                        if *g == 0.0 {
                            self.log("GearUp");
                        }
                    } else if !up && *g < 1.0 {
                        *g = (*g + 0.02).min(1.0);
                        if *g == 1.0 {
                            self.log("GearDown");
                        }
                    }
                }
            }
            ("EngineFeather", _) => {
                if let Some(on) = self.sim.toggle_feather() {
                    self.log(&format!("EngineFeather{}", on as u8));
                }
            }
            ("CompressorPlus" | "CompressorMinus", _) => {
                let d = if name == "CompressorPlus" { 1 } else { -1 };
                if let Some(n) = self.sim.step_compressor(d) {
                    self.log(&format!("CompressorSetup{n}"));
                }
            }
            ("EngineExtinguisher", _) => {
                let mut fired = false;
                for e in 0..self.sim.engines.len() {
                    if self.sim.selected.get(e).copied().unwrap_or(false) {
                        fired |= self.sim.extinguish(e);
                    }
                }
                if fired {
                    self.log("ExtinguishersFired");
                }
            }
            ("AIRCRAFT_BRAKESHOE", _) => {
                if self.sim.can_brake_shoe {
                    self.sim.brake_shoe = !self.sim.brake_shoe;
                    self.log(if self.sim.brake_shoe {
                        "BrakeShoeOn"
                    } else {
                        "BrakeShoeOff"
                    });
                }
            }
            ("AIRCRAFT_DROP_TANKS", _) => {
                if self.sim.drop_tanks() {
                    // They fall away as bombs that do no harm (`FuelTank` has no power).
                    let c = &mut self.combat;
                    for st in &mut c.stores {
                        if st.spec.name.contains("FuelTank") && st.count > 0 {
                            let trigger = st.trigger;
                            st.trigger = 3;
                            st.delay = 0.0;
                            while st.count > 0 {
                                st.next = 0.0;
                                let _ = weapons::release(
                                    std::slice::from_mut(st),
                                    &[false, false, false, true],
                                    self.sim.pos,
                                    self.sim.ori,
                                    self.sim.vel,
                                    0.0,
                                    &mut c.rng,
                                    &mut c.projectiles,
                                );
                            }
                            st.trigger = trigger;
                        }
                    }
                }
            }
            ("AIRCRAFT_TRIM_V_0" | "AIRCRAFT_TRIM_H_0" | "AIRCRAFT_TRIM_R_0", _) => {
                let axis = match name {
                    "AIRCRAFT_TRIM_H_0" => 0,
                    "AIRCRAFT_TRIM_V_0" => 1,
                    _ => 2,
                };
                if self.sim.ac.controls.trim[axis] {
                    self.sim.trim_target[axis] = 0.0;
                }
            }
            ("MagnetoMinus", _) => {
                let complex = self.sim.complex_engine;
                if let Some(m) = self.sim.first_selected().map(|e| e.magneto) {
                    if complex && m > 0 {
                        for ((p, st), _) in self
                            .sim
                            .ac
                            .engines
                            .iter()
                            .zip(&mut self.sim.engines)
                            .zip(&self.sim.selected)
                            .filter(|(_, &s)| s)
                        {
                            st.set_magneto(p, m - 1);
                        }
                        self.log(&format!("MagnetoSetup{}", m - 1));
                    }
                }
            }
            _ if name.starts_with("Step") => {
                // Only with complex engine management, and not while the pitch is automatic.
                let v = name[4..].parse::<f64>().unwrap_or(100.0) / 100.0;
                let manual = self
                    .sim
                    .first_selected()
                    .is_some_and(|e| e.prop_manual.is_some());
                if self.sim.complex_engine && manual {
                    self.sim.set_prop(Some(v));
                }
            }
            _ if name.starts_with("Mix") => {
                // Mix100 is the normal mixture (1.0); the setting snaps to the engine's steps.
                let v = name[3..].parse::<f64>().unwrap_or(100.0) / 100.0;
                if self.sim.complex_engine {
                    let cur = self.sim.first_selected().map_or(1.0, |e| e.mix);
                    self.sim.change_mix(v - cur);
                }
            }
            _ if name.starts_with("EngineSelect") || name.starts_with("EngineToggle") => {
                let toggle = name.starts_with("EngineToggle");
                let i = name[12..].parse::<usize>().unwrap_or(1) - 1;
                if i >= self.sim.engines.len() {
                    return;
                }
                if toggle {
                    self.sim.selected[i] = !self.sim.selected[i];
                    let on = self.sim.selected[i];
                    self.log(&format!(
                        "EngineSelect{}{}",
                        i + 1,
                        if on { "" } else { "OFF" }
                    ));
                } else {
                    self.sim.selected.iter_mut().for_each(|s| *s = false);
                    self.sim.selected[i] = true;
                    self.log(&format!("EngineSelect{}", i + 1));
                }
            }
            _ => {}
        }
    }

    /// Presses and releases the command `name` once (DeviceLink's set keys): by its canonical
    /// key, or by name for the commands sent so.
    fn press_command(&mut self, name: &str) {
        let Some(c) = bindings::CMDS.iter().find(|c| c.name == name) else {
            return;
        };
        if bindings::named(c) {
            for down in [true, false] {
                match c.env {
                    "pilot" => self.pilot_command(c.name, down),
                    "HeadMove" => self.head_move_key(c.name, down),
                    "misc" => self.net_stat_key(c.name, down),
                    _ => self.snap_key(c.name, down),
                }
            }
        } else {
            self.press_key(c.canon);
            self.release_key(c.canon);
        }
    }

    /// `onlineRating` held shows the network statistics, `onlineRatingPage` turns their page.
    fn net_stat_key(&mut self, name: &str, down: bool) {
        match (name, down) {
            ("onlineRating", true) => {
                self.net_stat = Some(0);
                if self.stat_names.is_none() {
                    let lang = menu::language();
                    self.stat_names =
                        Some((menu::properties_vfs(&self.vfs, "i18n/plane", &lang), {
                            // The armies' names, and the team score's label from `i18n/gui`.
                            let mut a = menu::properties_vfs(&self.vfs, "i18n/army", &lang);
                            if let Some(t) = menu::properties_vfs(&self.vfs, "i18n/gui", &lang)
                                .remove("netStat.TeamScore")
                            {
                                a.insert("netStat.TeamScore".into(), t);
                            }
                            // `air.ini`: each class's key, as `@class` (the type's name is the
                            // key's in `i18n/plane`).
                            if let Ok(d) = self.vfs.read("com/maddox/il2/objects/air.ini") {
                                let ini = il2_formats::SectFile::parse(&d);
                                for air in quick::air_list(&ini) {
                                    a.entry(format!("@{}", air.class)).or_insert(air.key);
                                }
                            }
                            a
                        }));
                }
            }
            ("onlineRating", false) => self.net_stat = None,
            ("onlineRatingPage", false) => {
                if let Some(p) = self.net_stat.as_mut() {
                    *p += 1;
                }
            }
            _ => {}
        }
    }

    /// The network statistics' rows (`HUD.syncNetStat`): the host first, then the others by
    /// pilot number; number, ping, name, score, army, aircraft name and type.
    fn net_stat_rows(&self) -> Vec<(String, String, String, String, String, String, String, u8)> {
        let Some(net) = self.net.as_ref() else {
            return Vec::new();
        };
        let mut pilots: Vec<(u32, String, u8, String)> = vec![(
            net.id,
            net.name.clone(),
            self.player_army,
            self.plane_name.clone(),
        )];
        for r in &net.remotes {
            pilots.push((r.id, r.name.clone(), r.army, r.class.clone()));
        }
        let none = (
            std::collections::HashMap::new(),
            std::collections::HashMap::new(),
        );
        let (planes, armies) = self.stat_names.as_ref().unwrap_or(&none);
        pilots.sort_by_key(|p| p.0);
        pilots
            .into_iter()
            .enumerate()
            .map(|(k, (id, name, army, class))| {
                let (score, ping) = net.stats.get(&id).copied().unwrap_or((0.0, 0));
                let an = ["None", "Red", "Blue"]
                    .get(army as usize)
                    .copied()
                    .unwrap_or("None");
                let army_name = armies.get(an).cloned().unwrap_or_else(|| an.to_owned());
                let air_key = armies
                    .get(&format!("@{class}"))
                    .cloned()
                    .unwrap_or(class.clone());
                let key = class.trim_start_matches("air.").to_owned();
                let typ = planes.get(&air_key).cloned().unwrap_or(air_key);
                (
                    format!("{}.", k + 1),
                    format!("({ping})"),
                    name,
                    format!("{}", score as i64),
                    format!("({army}){army_name}"),
                    key,
                    typ,
                    army,
                )
            })
            .collect()
    }

    /// The head move keys (`HookKeys` "HeadMove"): held to lean or raise; `Head_RET_TO_DEF`
    /// returns the head and the look ahead (`headMoveToDef`).
    fn head_move_key(&mut self, name: &str, down: bool) {
        let i = match name {
            "Head_UP" => 0,
            "Head_DOWN" => 1,
            "Head_LEANF" => 2,
            "Head_LEANB" => 3,
            "Head_LEANR" => 4,
            "Head_LEANL" => 5,
            _ => {
                if down {
                    self.lean_to = [LEAN_DEFAULT, 0.0, 0.0];
                    self.head_to = Some((0.0, 0.0));
                }
                return;
            }
        };
        self.head_keys[i] = down;
    }

    /// `checkForKeyBInput` and the head's easing (`cValue`), in real time.
    fn move_head(&mut self, dt: f64) {
        let [up, down, fwd, back, right, left] = self.head_keys;
        let aiming = self.cockpit_state.as_ref().is_some_and(|c| c.sighting);
        let k = dt * 1000.0 / 400.0;
        if !aiming {
            // `koofLeanF`, `koofLeanS` 0.4 and `koofRaise` 0.2, halved as read (`HookView`).
            let (kf, ks, kr) = (0.2, 0.2, 0.1);
            if up {
                self.lean_to[2] = self.lean[2] + kr * k;
            }
            if down {
                self.lean_to[2] = self.lean[2] - kr * k;
            }
            if fwd {
                self.lean_to[0] = self.lean[0] + kf * 2.0 * k;
            }
            if back {
                self.lean_to[0] = self.lean[0] - kf * 2.0 * k;
            }
            if left {
                self.lean_to[1] = self.lean[1] + ks * 2.0 * k;
            }
            if right {
                self.lean_to[1] = self.lean[1] - ks * 2.0 * k;
            }
        }
        let [_, _, _, side_max, f_max, f_min, r_max, r_min] = LIMITS_6DOF;
        self.lean_to[0] = self.lean_to[0].clamp(f_min, f_max);
        self.lean_to[1] = self.lean_to[1].clamp(-side_max, side_max);
        self.lean_to[2] = self.lean_to[2].clamp(r_min, r_max);
        for (j, kv) in [0.2, 0.2, 0.1].into_iter().enumerate() {
            let step = kv * dt * 1000.0 / 150.0;
            self.lean[j] += (self.lean_to[j] - self.lean[j]).clamp(-step, step);
        }
    }

    /// The eye's offset in the aircraft from the cockpit's camera point (`moveHead`,
    /// `addNeck`): the neck swung on the spine by the leans and raise, the face 5.5 cm ahead
    /// of the neck along the look.
    fn head_offset(&self) -> glam::Vec3 {
        let [spine, face, off_x, ..] = LIMITS_6DOF;
        let neck = |lf: f64, ls: f64, r: f64| {
            let l = spine + r;
            DVec3::new(l * lf.sin(), l * ls.sin(), l * lf.cos() * ls.cos())
        };
        let n0 = neck(LEAN_DEFAULT, 0.0, 0.0);
        let n = neck(self.lean[0], self.lean[1], self.lean[2]);
        let _ = off_x;
        let (az, tan) = (self.head.0, self.head.1);
        let look = DVec3::new(tan.cos() * az.cos(), tan.cos() * az.sin(), tan.sin());
        ((n - n0) + (look - DVec3::X) * face).as_vec3()
    }

    /// Turns the head toward its keyboard target at `HookView.koofSpeed` (6°/30 ms, 200°/s).
    fn turn_head(&mut self, dt: f64) {
        let Some((az, tan)) = self.head_to else {
            return;
        };
        let step = 200.0 * dt;
        let (ca, ct) = self.head_degrees();
        let towards = |cur: f64, to: f64| cur + (to - cur).clamp(-step, step);
        let (na, nt) = (towards(ca, az), towards(ct, tan));
        self.head = ((-na).to_radians(), nt.to_radians());
    }

    /// Co-op gunner of another machine's aircraft (`docs/network/coop.md`, "Gunners"): we sit
    /// at the place's gun, and our aircraft stands where the ridden one is shown (the host's
    /// AI as told, or the pilot's aircraft).
    fn gunner_frame(&mut self) {
        let Some((w, k, c)) = self.gunner_seat.clone() else {
            return;
        };
        if self.station == 0 {
            let classes = il2_data::Classes::new(&self.vfs, &self.fms.keys);
            let want = classes
                .cockpits(&self.assets.class)
                .get(c)
                .map(|x| x.class.clone());
            self.gunner_turret = classes
                .seat_infos(&self.assets.class)
                .and_then(|v| v.get(c).map(|s| s.turret.max(0) as usize))
                .unwrap_or(0);
            // With Limited Ammunition our `13` tells the rounds of the cockpit's guns.
            let trigger = classes
                .seat_infos(&self.assets.class)
                .and_then(|v| v.get(c).map(|s| s.weapon_control));
            if let (Some(tr), Some(n)) = (trigger, self.net.as_mut()) {
                if self.difficulty.has(difficulty::Flag::LimitedAmmo) {
                    let rounds = self
                        .combat
                        .guns
                        .iter()
                        .filter(|g| g.trigger == tr)
                        .map(|g| {
                            if g.ammo < 0 {
                                -1
                            } else {
                                g.ammo.min(32767) as i16
                            }
                        })
                        .collect();
                    n.set_gunner_rounds(rounds);
                }
            }
            if let Some(s) =
                want.and_then(|w| self.assets.stations.iter().position(|s| s.0.class == w))
            {
                self.switch_station(s + 1);
            }
            if self.own_turret_rest.is_empty() {
                self.own_turret_rest = turret_rest(&self.assets);
            }
        }
        let mut pose = None;
        let mut ids = Vec::new();
        let mut lost = false;
        if let Some(t) = self.traffic.as_ref() {
            if let Some(i) = t.coop_place_index(&w, k) {
                let p = &t.planes[i];
                pose = Some((p.sim.pos, p.sim.ori, p.sim.vel));
                lost = p.sim.structure.destroyed || p.removed;
                ids.push(1 + i);
                if let Some(h) = p.human {
                    ids.push(net::ID_BASE + h as usize);
                }
            }
        }
        if pose.is_none() {
            if let Some(r) = self
                .net
                .as_ref()
                .and_then(|n| n.craft_remote(&format!("{w}{k}")))
            {
                pose = Some((r.sim.pos, r.sim.ori, r.sim.vel));
                lost = r.sim.structure.destroyed;
                ids.push(net::ID_BASE + r.id as usize);
            }
        }
        // The gunner shares its aircraft's fate: when it is destroyed or gone after the ride
        // began, the gunner is dead too (the original's player is the ridden aircraft).
        if (lost || pose.is_none() && !self.ride_ids.is_empty()) && !self.sim.structure.destroyed {
            eprintln!("net: the aircraft our gun rides ({w}{k}) is lost");
            self.sim.structure.destroyed = true;
        }
        if let Some((p, o, v)) = pose {
            self.sim.pos = p;
            self.sim.ori = o;
            self.sim.vel = v;
        }
        if ids != self.ride_ids {
            eprintln!("net: our gun rides {w}{k} (targets {ids:?})");
        }
        self.ride_ids = ids;
    }

    fn switch_station(&mut self, n: usize) {
        if n > self.assets.stations.len()
            || self.sim.structure.destroyed
            || self.playback.is_some()
            || self.cockpit_state.is_none()
        {
            return;
        }
        self.orbit = None;
        self.in_cockpit = true;
        self.view_target = 0;
        if n == self.station {
            return;
        }
        let was = self.station;
        self.head_up = false;
        if was > 0 {
            self.assets.stations[was - 1].1.set_sighting(false);
        }
        self.station = n;
        if n == 0 {
            if !self.autopilot_on && self.auto_autopilot {
                self.station_course = None;
                self.autopilot = None;
            }
            self.grab_cursor(self.mouse_aim);
            self.hud.message("Pilot");
        } else {
            if was == 0 && !self.autopilot_on && self.auto_autopilot {
                self.engage_autopilot();
            }
            let (y, t) = self.station_aim[n - 1];
            let kind = self.assets.stations[n - 1].0.kind;
            if kind == il2_data::CockpitKind::Bombardier {
                self.hud.message("Bombardier");
            } else if kind == il2_data::CockpitKind::Copilot {
                self.hud.message("Copilot");
            } else {
                self.station_aim[n - 1] = self.assets.stations[n - 1].1.aim(y, t);
                self.hud.message(&format!("Gunner {n}"));
            }
            self.grab_cursor(true);
        }
    }

    fn device_link(&mut self) {
        let Some(dl) = self.devicelink.as_mut() else {
            return;
        };
        let firing = self.dl_fire;
        let r = devicelink::Readings {
            sim: &self.sim,
            plane: &self.plane_name,
            time_of_day: self.time_of_day,
            cockpit: self.in_cockpit && self.orbit.is_none(),
            cockpits: self.cockpit_state.is_some() as usize,
            firing,
            wep: self.inputs.wep,
            tail_lock: self.inputs.tail_lock,
        };
        let mut hotkeys = Vec::new();
        for c in dl.poll(&r) {
            use devicelink::Command as C;
            let i = &mut self.inputs;
            match c {
                // Power and flaps axes run −1..1 over the lever's travel.
                C::Power(v) => i.throttle = (v + 1.0) * 0.5,
                C::Flaps(v) => i.flaps = (v + 1.0) * 0.5,
                C::Aileron(v) => self.dl_axes[0] = Some(v),
                C::Elevator(v) => self.dl_axes[1] = Some(v),
                C::Rudder(v) => self.dl_axes[2] = Some(v),
                C::Brakes(v) => i.brakes = (v + 1.0) * 0.5,
                C::PropPitch(v) => self.sim.set_prop(Some((v + 1.0) * 0.5)),
                C::Trim(axis, v) => self.sim.trim_target[axis] = v * 0.5,
                C::ToggleEngine => self
                    .sim
                    .toggle_engines(self.sim.on_ground && self.sim.vel.length() < 1.0),
                C::ToggleWep => i.wep = !i.wep,
                C::ToggleGear => i.gear = if i.gear > 0.5 { 0.0 } else { 1.0 },
                C::ToggleAirbrake => i.airbrake = if i.airbrake > 0.5 { 0.0 } else { 1.0 },
                C::ToggleTailLock => i.tail_lock = !i.tail_lock,
                C::Fire(g, on) => self.dl_fire[g.min(3)] = on,
                C::Hotkey(name) => hotkeys.push(name),
            }
        }
        for name in hotkeys {
            self.press_command(name);
        }
        // Stick axes set over DeviceLink hold until the keyboard moves them.
        let k = |c: KeyCode| self.keys.contains(&c);
        if k(KeyCode::ArrowLeft) || k(KeyCode::ArrowRight) {
            self.dl_axes[0] = None;
        }
        if k(KeyCode::ArrowUp) || k(KeyCode::ArrowDown) {
            self.dl_axes[1] = None;
        }
        if k(KeyCode::KeyZ) || k(KeyCode::KeyX) {
            self.dl_axes[2] = None;
        }
        let i = &mut self.inputs;
        for (k, v) in self.dl_axes.iter().enumerate() {
            if let Some(v) = *v {
                match k {
                    0 => i.aileron = v,
                    1 => i.elevator = v,
                    _ => i.rudder = v,
                }
            }
        }
    }

    /// The aircraft the external view follows instead of ours (F8): AI aircraft, then other
    /// pilots' aircraft; with its name.
    /// Whether aircraft `i` (AI aircraft first, then remote players) may be viewed: not with No
    /// Enemy Views if it's an enemy, nor No Friendly Views if a friend; never once removed.
    fn may_view(&self, i: usize) -> bool {
        use difficulty::Flag::*;
        let planes = self.traffic.as_ref().map_or(&[][..], |t| &t.planes[..]);
        let army = match planes.get(i) {
            Some(p) if p.removed => return false,
            Some(p) => Some(p.army),
            None => None,
        };
        let Some(army) = army else {
            return true;
        };
        let enemy = army != self.player_army;
        !(enemy && self.difficulty.has(NoEnemyViews)
            || !enemy && self.difficulty.has(NoFriendlyViews))
    }

    /// Aircraft `i` in view order (the AI's, then the other players'): its flight model and
    /// side, while it's still flying about.
    fn view_plane(&self, i: usize) -> Option<(&Sim, u8)> {
        let planes = self.traffic.as_ref().map_or(&[][..], |t| &t.planes[..]);
        match planes.get(i) {
            Some(p) if p.removed => None,
            Some(p) => Some((&p.sim, p.army)),
            None => {
                let r = self.net.as_ref()?.remotes.get(i - planes.len())?;
                Some((&r.sim, r.army))
            }
        }
    }

    fn view_count(&self) -> usize {
        self.traffic.as_ref().map_or(0, |t| t.planes.len())
            + self.net.as_ref().map_or(0, |n| n.remotes.len())
    }

    /// `NextView`/`NextViewEnemy` (and their `Follow` forms): the next aircraft of the viewed
    /// side (the player's own among them) or of the other sides that the difficulty lets us
    /// see, then the orbiting or, following, the chase camera on it.
    fn cycle_view(&mut self, enemy: bool, follow: bool) {
        if !self.view_allowed(KeyCode::F8) {
            self.hud
                .message("View not allowed by the difficulty settings");
            return;
        }
        let n = self.view_count();
        let ok = |g: &Game, t: usize| match t {
            0 => !enemy && !g.difficulty.has(difficulty::Flag::NoOwnPlayerViews),
            t => g.view_plane(t - 1).is_some_and(|(s, a)| {
                (a != g.player_army) == enemy && !s.structure.destroyed && g.may_view(t - 1)
            }),
        };
        let Some(next) = (1..=n + 1)
            .map(|k| (self.view_target + k) % (n + 1))
            .find(|&t| ok(self, t))
        else {
            return;
        };
        self.view_target = next;
        self.in_cockpit = false;
        self.fly_cam = None;
        self.look = None;
        self.orbit = if follow {
            None
        } else {
            Some(self.orbit.unwrap_or((std::f64::consts::PI, 0.25, 25.0)))
        };
        let who = self
            .view_focus()
            .map_or("own aircraft".to_owned(), |(_, name)| name);
        self.hud.message(format!("View: {who}"));
    }

    /// `ViewEnemyAir`, `ViewFriendAir`, `ViewEnemyDirectAir` and the ground forms
    /// (`Selector.look`, `HookViewEnemy`): an outside camera on the viewed aircraft that keeps
    /// the nearest enemy (or friend) in view as well: aircraft within 3 km, ground units within
    /// 5 km; the directed forms take the one nearest the nose instead. Pressed again, the next.
    fn look_view(&mut self, ground: bool, enemy: bool, direct: bool) {
        use difficulty::Flag::*;
        let d = self.difficulty;
        if d.has(NoOutsideViews) || d.has(NoOwnPlayerViews) || d.has(NoPadlock) {
            self.hud
                .message("View not allowed by the difficulty settings");
            return;
        }
        let (from, army, skip) = match self.view_target.checked_sub(1) {
            Some(i) => match self.view_plane(i) {
                Some((s, a)) => (s.pos, a, Some(i)),
                None => return,
            },
            None => (self.sim.pos, self.player_army, None),
        };
        let nose = match self.view_target.checked_sub(1) {
            Some(i) => self.view_plane(i).map(|(s, _)| s.ori * DVec3::X),
            None => Some(self.sim.ori * DVec3::X),
        }
        .unwrap_or(DVec3::X);
        let side = |a: u8| {
            if enemy {
                a != army && a != 0
            } else {
                a == army
            }
        };
        let mut found: Vec<(f64, usize)> = Vec::new();
        let range = if ground { 5000.0 } else { 3000.0 };
        let mut add = |id: usize, p: DVec3| {
            let dist = p.distance(from);
            if dist <= range && dist > 1.0 {
                let key = if direct {
                    1.0 - nose.dot((p - from) / dist)
                } else {
                    dist
                };
                found.push((key, id));
            }
        };
        if ground {
            if let Some(g) = self.ground.as_ref() {
                for (id, p, a) in g.living() {
                    if side(a) {
                        add(id, p);
                    }
                }
            }
        } else {
            for i in 0..self.view_count() {
                if Some(i) == skip {
                    continue;
                }
                if let Some((s, a)) = self.view_plane(i) {
                    if side(a) && !s.structure.destroyed {
                        add(i, s.pos);
                    }
                }
            }
            if skip.is_some() && side(self.player_army) {
                add(usize::MAX, self.sim.pos);
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let pick = match self.look {
            Some((g, e, dr, cur)) if (g, e, dr) == (ground, enemy, direct) => found
                .iter()
                .position(|&(_, id)| id == cur)
                .map_or(found.first(), |k| found.get((k + 1) % found.len())),
            _ => found.first(),
        };
        match pick {
            Some(&(_, id)) => {
                self.look = Some((ground, enemy, direct, id));
                self.in_cockpit = false;
                self.orbit = None;
                self.fly_cam = None;
            }
            None => self.look = None,
        }
    }

    /// Where the look camera's target is now.
    fn look_target(&self) -> Option<DVec3> {
        let (ground, _, _, id) = self.look?;
        if ground {
            let g = self.ground.as_ref()?;
            g.living().into_iter().find(|u| u.0 == id).map(|u| u.1)
        } else if id == usize::MAX {
            Some(self.sim.pos)
        } else {
            self.view_plane(id)
                .filter(|(s, _)| !s.structure.destroyed)
                .map(|(s, _)| s.pos)
        }
    }

    fn view_focus(&self) -> Option<(&Sim, String)> {
        let i = self.view_target.checked_sub(1)?;
        let planes = self.traffic.as_ref().map_or(&[][..], |t| &t.planes[..]);
        match planes.get(i) {
            Some(p) => Some((&p.sim, p.name.clone())),
            None => {
                let r = self.net.as_ref()?.remotes.get(i - planes.len())?;
                Some((&r.sim, r.name.clone()))
            }
        }
    }

    /// Multiplayer: a new aircraft at the start (the old one leaves the game).
    fn fly_again(&mut self) {
        let Some(r) = &self.refly else { return };
        self.sim = r.0.clone();
        self.station = 0;
        self.station_course = None;
        for (_, cp) in &mut self.assets.stations {
            cp.set_sighting(false);
        }
        self.sight = bombsight::BombSight::default();
        self.sight_release = false;
        self.autopilot = None;
        self.autopilot_on = false;
        self.player_out = false;
        self.stabilizer = false;
        self.course_ap = false;
        self.norden_turn = 0.0;
        self.norden_clutch = false;
        self.held_cmds.clear();
        self.player_para = None;
        self.time_speed = 1.0;
        self.skip = None;
        if let Some(p) = self.view.paras.as_mut() {
            p.list.clear();
        }
        let tally = std::mem::take(&mut self.combat.tally);
        let arcade = self.combat.arcade;
        self.combat = Combat::new(r.1.clone(), r.2.clone());
        self.combat.tally = tally;
        self.combat.arcade = arcade;
        self.airframe = new_airframe(&self.assets);
        if let Some(n) = self.net.as_mut() {
            n.fly_again();
        }
        self.hud.message("Flying again");
    }

    fn frame(&mut self) {
        if let Some(p) = self.pending_page.take() {
            self.open_settings(p);
        }
        if std::mem::take(&mut self.settings_closed) {
            self.close_settings();
        }
        // Radio chatter: what the flight says now (bail-outs, enemies sighted), then the next
        // phrase when the radio is free.
        if let Some(t) = self.traffic.as_mut() {
            let now = self.clock;
            for (branch, army, actor) in t.new_flight_bailouts() {
                let c = radio::speech_country(&branch, army);
                self.radio.say(
                    now,
                    "bailout",
                    5.0,
                    c,
                    actor,
                    &[
                        &["I_m_bailing_out"],
                        &["I_m_on_fire_bailing_out"],
                        &["I_ve_had_it_I_m_bailing_out"],
                    ],
                );
            }
            // `speakEnemyDetected`: the flight's first aircraft calls enemies within 3 km of
            // the player, at most every 40 s.
            if let (Some((branch, army)), Some((at, fighter, bomber))) =
                (t.ai_leader_voice(), t.nearest_enemy(self.sim.pos, 3000.0))
            {
                let f = self.sim.ori * DVec3::X;
                let heading = (90.0 - f.y.atan2(f.x).to_degrees()).rem_euclid(360.0);
                let clock = radio::clock_word(self.sim.pos, heading, at);
                let kind = if fighter {
                    "Fighters"
                } else if bomber {
                    "Bombers"
                } else {
                    "bandits"
                };
                let c = radio::speech_country(&branch, army);
                self.radio.say(
                    now,
                    "enemy",
                    40.0,
                    c,
                    1,
                    &[&["Attention", kind, clock.as_str()]],
                );
            }
        }
        // Kills, targets destroyed and empty guns.
        let (kills, targets) = std::mem::take(&mut self.call_news);
        self.kill_calls(&kills, &targets);
        self.gunner_calls();
        self.leader_calls();
        self.player_calls();
        // Drop Bombs On My Command: the flight drops with the player, once.
        if std::mem::take(&mut self.combat.bombs_away) && self.drop_with_me {
            self.drop_with_me = false;
            let went = self
                .traffic
                .as_mut()
                .map(|t| t.player_bombs_away())
                .unwrap_or_default();
            if let Some(&i) = went.first() {
                self.say_by(i, "bombs", &[&["Bombs_away"]]);
            }
        }
        // Ground control's replies when they are due.
        let now = self.clock;
        let due: Vec<_> = self
            .radio_later
            .iter()
            .filter(|r| r.0 <= now)
            .cloned()
            .collect();
        self.radio_later.retain(|r| r.0 > now);
        for (_, c, actor, words) in due {
            let w: Vec<&str> = words.iter().map(|s| s.as_str()).collect();
            self.radio.say(now, "ground", 0.0, c, actor, &[&w]);
        }
        if let Some(text) = self.radio.update(self.clock, &mut self.audio, &self.vfs) {
            self.hud.message(text);
        }
        // Kill Info: the player's victories in the control log.
        if let Some(t) = self.traffic.as_mut() {
            let shared = self.difficulty.has(difficulty::Flag::SharedKills);
            let kills = t.new_player_kills(shared);
            if self.kill_info {
                for s in kills {
                    self.log(if s {
                        "EnemyAircraftKillAssisted"
                    } else {
                        "EnemyAircraftDestroyed"
                    });
                }
            }
        }
        // Mission Info HUD: targets completed or failed, checked once a second.
        if self.mission_info && self.clock >= self.mission_info_at + 1.0 {
            self.mission_info_at = self.clock;
            let met = self.objectives.judge(
                self.traffic.as_ref(),
                self.ground.as_ref(),
                &self.view.objects,
            );
            for key in self.objectives.news(&met) {
                self.log(key);
            }
        }
        if self.padlock.is_some() {
            let dt = self.last.elapsed().as_secs_f64().min(0.1);
            self.padlock_step(dt);
        }
        // The keyboard views turn the head in real time (`Time.currentReal`).
        {
            let dt = self.last.elapsed().as_secs_f64().min(0.1);
            self.turn_head(dt);
            self.move_head(dt);
        }
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f64().min(0.25) * self.time_scale;
        // The Esc menu stops single-player time (`GUI.activate`: not in multiplayer).
        let dt = if self.paused && self.net.is_none() {
            0.0
        } else {
            dt
        };
        // Co-op over the original protocol: time stands until the mission starts for all.
        let dt = if self.net.as_ref().is_some_and(|n| !n.coop_running()) {
            0.0
        } else {
            dt
        };
        self.last = now;
        self.update_inputs(dt);
        self.refill();
        self.device_link();
        self.net_step();
        self.coop_puppets(dt);
        // Time compression and the time skip (single player only).
        let speed = if self.net.is_some() {
            1.0
        } else if self.skip.is_some() {
            256.0
        } else {
            self.time_speed
        };
        self.acc += dt * speed;
        self.clock += dt * speed;
        let work_start = Instant::now();
        // Tests: open the Esc menu at a given flight time.
        if let Some(t) = std::env::var("IL2_PAUSE_AT")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
        {
            if !self.paused && self.clock >= t && self.clock - dt < t {
                self.set_paused(true);
                // And a settings page: `IL2_PAGE=video|sound|controls`.
                use menu::embed::Page;
                self.pending_page = match std::env::var("IL2_PAGE").as_deref() {
                    Ok("video") => Some(Page::Video),
                    Ok("sound") => Some(Page::Sound),
                    Ok("controls") => Some(Page::Controls),
                    _ => None,
                };
            }
        }
        // Tests: press keys at given flight times, `IL2_KEYS_AT="2:KeyG,3.5:F15"` (winit names).
        if let Ok(v) = std::env::var("IL2_KEYS_AT") {
            for item in v.split(',') {
                let Some((t, name)) = item.split_once(':') else {
                    continue;
                };
                let Ok(t) = t.trim().parse::<f64>() else {
                    continue;
                };
                // Commands sent by name: `cmd:Head_LEANL` (held half a second).
                if let Some(c) = name.trim().strip_prefix("cmd:") {
                    let c: &'static str = bindings::CMDS
                        .iter()
                        .find(|x| x.name == c)
                        .map_or("", |x| x.name);
                    for (at, down) in [(t, true), (t + 0.5, false)] {
                        if self.clock >= at && self.clock - dt < at {
                            if bindings::PILOT_NAMED.contains(&c) {
                                self.pilot_command(c, down);
                            } else if c.starts_with("onlineRating") {
                                self.net_stat_key(c, down);
                            } else if c.starts_with("Head_") {
                                self.head_move_key(c, down);
                            } else if !c.is_empty() {
                                self.snap_key(c, down);
                            }
                        }
                    }
                    continue;
                }
                // Combinations, stick buttons and hat directions by the original's names:
                // `trig:Ctrl G`, `trig:Joystick0 JoystickDevice0`.
                if let Some(n) = name.trim().strip_prefix("trig:") {
                    let Some(tr) = bindings::Trigger::parse(n) else {
                        continue;
                    };
                    if self.clock >= t && self.clock - dt < t {
                        if let Some(i) = self.bind.trigger_command(tr, !self.pan_view) {
                            self.trig_held.insert(tr, i);
                            self.command_event(i, true);
                        }
                    }
                    if self.clock >= t + 0.5 && self.clock - dt < t + 0.5 {
                        if let Some(i) = self.trig_held.remove(&tr) {
                            self.command_event(i, false);
                        }
                    }
                    continue;
                }
                let code = bindings::key_from_debug(name.trim());
                if self.clock >= t && self.clock - dt < t {
                    if let Some(code) = code {
                        self.press_key(code);
                        self.keys.insert(code);
                    }
                }
                // Held for half a second, for the keys read while down (triggers).
                if self.clock >= t + 0.5 && self.clock - dt < t + 0.5 {
                    if let Some(code) = code {
                        self.release_key(code);
                    }
                }
            }
        }
        // Tests at a gun: `IL2_GUN_AT="4:150,20"` points it (yaw, tangage), and
        // `IL2_GUN_FIRE="5-8"` fires it between those flight times.
        if let (Ok(v), true) = (std::env::var("IL2_GUN_AT"), self.station > 0) {
            for item in v.split(';') {
                let Some((t, a)) = item.split_once(':') else {
                    continue;
                };
                let (Ok(t), Some((y, p))) = (t.trim().parse::<f64>(), a.split_once(',')) else {
                    continue;
                };
                if self.clock >= t && self.clock - dt < t {
                    let n = self.station - 1;
                    let (y, p) = (
                        y.trim().parse().unwrap_or(0.0),
                        p.trim().parse().unwrap_or(0.0),
                    );
                    self.station_aim[n] = self.assets.stations[n].1.aim(y, p);
                }
            }
        }
        let test_fire = std::env::var("IL2_GUN_FIRE").ok().is_some_and(|v| {
            v.split_once('-').is_some_and(|(a, b)| {
                let (a, b) = (a.parse().unwrap_or(f64::MAX), b.parse().unwrap_or(0.0));
                self.clock >= a && self.clock <= b
            })
        });
        if self.playback.is_some() {
            self.acc = 0.0;
            self.playback_step(dt);
        }
        self.gunner_frame();
        // Held sight and course keys repeat after half a second.
        for (name, since) in self.held_cmds.clone() {
            if self.clock - since > 0.5 {
                self.course_step(name);
            }
        }
        let field = &self.field;
        let k = |c| self.keys.contains(&c);
        let dlf = self.dl_fire;
        // A weapon that has run dry hands over to the first that has something left.
        if self.weapon.ammo(&self.combat) == 0 {
            if let Some(g) = WeaponGroup::available(&self.combat).first().copied() {
                self.weapon = g;
                self.hud.message(&format!("Weapon: {}", g.name()));
            }
        }
        let sel = if self.pad_fire {
            self.weapon.triggers()
        } else {
            [false; 4]
        };
        let mut triggers = [
            k(KeyCode::Space) || k(KeyCode::F14) || dlf[0] || sel[0],
            k(KeyCode::Space) || k(KeyCode::Enter) || dlf[1] || sel[1],
            k(KeyCode::KeyU) || dlf[2] || sel[2],
            k(KeyCode::KeyK) || dlf[3] || sel[3],
        ];
        // At a gun: the fire keys and the left button fire it, not the pilot's weapons.
        let bomb_aimer =
            self.station > 0 && is_bombardier(&self.assets.stations[self.station - 1].0);
        if bomb_aimer {
            // At the bombardier's station the fire keys and the left button drop the bombs.
            let drop = triggers[0] || triggers[1] || triggers[3] || self.dragging || test_fire;
            triggers = [false, false, false, drop];
        }
        if self.sight_release {
            if k(KeyCode::KeyK) || WeaponGroup::Bombs.ammo(&self.combat) == 0 {
                self.sight_release = false;
            } else {
                triggers[3] = true;
            }
        }
        let copilot = self.station > 0
            && self.assets.stations[self.station - 1].0.kind == il2_data::CockpitKind::Copilot;
        if copilot {
            // The copilot's seat has no weapons of its own.
            triggers = [false; 4];
        }
        if self.player_out {
            triggers = [false; 4];
        }
        let manned = (self.station > 0 && !bomb_aimer && !copilot && !self.player_out).then(|| {
            let n = self.station - 1;
            let frame = self.assets.stations[n].1.camera_frame().as_dmat4();
            (
                self.assets.stations[n].0.weapon_control,
                frame.x_axis.truncate().normalize(),
                triggers[0] || triggers[1] || self.dragging || test_fire,
            )
        });
        if manned.is_some() {
            triggers = [false; 4];
        }
        // A gunner of another's aircraft tells where its gun points, in the turret's rest
        // frame (`NetGunner` updates).
        if let (Some(_), Some((_, dir, on)), Some(n)) =
            (&self.gunner_seat, manned, self.net.as_mut())
        {
            let local = self
                .own_turret_rest
                .get(self.gunner_turret)
                .map_or(dir, |r| r.transpose() * dir);
            let yaw = (-local.y).atan2(local.x).to_degrees();
            let pitch = local.z.clamp(-1.0, 1.0).asin().to_degrees();
            n.set_gunner_aim(yaw as f32, pitch as f32, on);
        }
        if self.mouse_aim {
            while self.aim_script.first().is_some_and(|a| self.clock >= a.0) {
                let (_, dx, dy) = self.aim_script.remove(0);
                self.aim.turn(dx, -dy);
            }
            let settled = self.aim_pilot.status.off < 25f64.to_radians();
            self.aim.relax(dt, 1.5, settled);
        }
        let aim_flies = self.mouse_aim && self.playback.is_none() && !self.sim.structure.destroyed;
        let has_sight = self.assets.stations.iter().any(|(i, _)| is_bombardier(i));
        let realistic_sight = self.difficulty.has(difficulty::Flag::RealisticBombsights);
        while self.acc >= TICK {
            // Compressed time runs as many ticks as 40 ms of work allow each frame.
            if speed > 1.0 && work_start.elapsed().as_secs_f64() > 0.04 {
                self.acc = 0.0;
                break;
            }
            if has_sight && !self.sim.structure.destroyed {
                // The bomb sight: simple sights measure height above the aimed-at ground and
                // speed; automation tracks and releases.
                if !realistic_sight {
                    let fwd = self.sim.ori * DVec3::X;
                    let flat = DVec3::new(fwd.x, fwd.y, 0.0).normalize_or(DVec3::X);
                    let d = self.sight.distance.max(0.0).min(20_000.0);
                    let at = self.sim.pos + flat * d;
                    let h = self.sim.pos.z - field.height_at(at.x, at.y);
                    self.sight.measure(h, self.sim.vel.length() * 3.6);
                }
                let st = self.sight.step(TICK);
                if st.release && std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!(
                        "bomb sight release: {} stores aboard",
                        WeaponGroup::Bombs.ammo(&self.combat)
                    );
                }
                if st.release && WeaponGroup::Bombs.ammo(&self.combat) > 0 {
                    self.sight_release = true;
                    self.hud.log(
                        0,
                        self.hud_log
                            .get("BombsightBombdrop")
                            .cloned()
                            .unwrap_or_else(|| "Bombs away".into()),
                    );
                }
                if st.automation_off {
                    self.hud.log(
                        0,
                        self.hud_log
                            .get("BombsightAutomationOFF")
                            .cloned()
                            .unwrap_or_else(|| "Bombsight: Automation OFF".into()),
                    );
                }
            }
            if self.player_out {
                // Nobody at the controls: they stay where they were let go.
                self.autopilot = None;
                self.autopilot_on = false;
                self.station_course = None;
            }
            let route_pilot = self
                .autopilot
                .as_mut()
                .filter(|p| p.cur < p.way.len() && (self.autopilot_on || self.station > 0));
            if let Some(p) = route_pilot {
                // The AI pilot flies the route.
                let g = field.height_at(self.sim.pos.x, self.sim.pos.y);
                let terrain = |x: f64, y: f64| field.height_at(x, y);
                let ct = p.update(&self.sim, g, &terrain, TICK);
                let i = &mut self.inputs;
                (i.aileron, i.elevator, i.rudder, i.throttle) =
                    (ct.aileron, ct.elevator, ct.rudder, ct.throttle);
                (i.flaps, i.gear, i.brakes, i.airbrake) =
                    (ct.flaps, ct.gear, ct.brakes, ct.airbrake);
            } else if let (Some(course), true) =
                (self.station_course, self.station > 0 || self.autopilot_on)
            {
                // No route: the autopilot holds the course.
                let (a, e, r) = self.aim_pilot.update(&self.sim, course, TICK);
                (
                    self.inputs.aileron,
                    self.inputs.elevator,
                    self.inputs.rudder,
                ) = (a, e, r);
            }
            if (self.stabilizer || self.course_ap) && self.sim.systems.controls_cut[3] {
                // `setControlsDamage(3)`: the autopilot is lost.
                self.stabilizer = false;
                self.course_ap = false;
                if self.playback.is_none() && self.hud_log_on {
                    let text = self
                        .hud_log
                        .get("FailedAutopilot")
                        .cloned()
                        .unwrap_or_else(|| "FailedAutopilot".to_owned());
                    self.hud.log(0, text);
                }
            }
            let pdi = course_pdi(
                &self.sim,
                self.assets.course,
                self.course_ap,
                self.heading_bug,
                (
                    &mut self.norden_turn,
                    self.norden_clutch,
                    self.norden_clutched,
                ),
                self.sight.slip,
            );
            let flies = self.stabilizer && self.station == 0 || self.course_ap;
            if flies && !self.autopilot_on {
                // `Controls.update` with `StabilizerControl` or `courseAutopilotControl`: wings
                // level, no sideslip, the flight path held level; the course autopilot turns
                // where its sight or heading bug says.
                let s = &self.sim;
                let body_v = s.ori.inverse() * s.vel;
                let aos = body_v.y.atan2(body_v.x).to_degrees();
                let tangage = (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
                let climb = (-500.0 * (s.vel.normalize_or_zero().z - 0.001)).clamp(-0.8, 0.8);
                let bank = s.bank_deg();
                let i = &mut self.inputs;
                let rudder = &mut self.ap_rudder;
                if pdi == 0.0 {
                    i.aileron = (-0.1 * bank - 2.0 * s.w.x).clamp(-1.0, 1.0);
                    *rudder = (-0.1 * aos + 20.0 * s.w.z).clamp(-1.0, 1.0);
                } else {
                    let (gain, least) = if self.assets.fighter {
                        (25.0, 12.0)
                    } else {
                        (16.0, 4.0)
                    };
                    let a = pdi.abs();
                    if a < 0.2 {
                        *rudder += 0.5 * a * pdi;
                        i.aileron = (-0.02 * bank - 2.0 * s.w.x).clamp(-1.0, 1.0);
                    } else {
                        *rudder += 0.3 * a * pdi;
                        let to = (gain * a).max(least) * pdi.signum();
                        let off = (bank - to + 540.0).rem_euclid(360.0) - 180.0;
                        i.aileron = (-0.01 * off).clamp(-1.0, 1.0);
                    }
                    *rudder = rudder.clamp(-0.33, 0.33);
                }
                i.rudder = *rudder;
                i.elevator = (climb - 0.2 * tangage - 0.05 * s.aoa + 25.0 * s.w.y).clamp(-1.0, 1.0);
            }
            if aim_flies && !self.autopilot_on && !self.stabilizer && !self.course_ap {
                let (a, e, r) = self.aim_pilot.update(&self.sim, self.aim.dir, TICK);
                let i = &mut self.inputs;
                for (n, (v, c)) in [
                    (&mut i.aileron, a),
                    (&mut i.elevator, e),
                    (&mut i.rudder, r),
                ]
                .into_iter()
                .enumerate()
                {
                    if !self.manual[n] {
                        *v = c;
                    }
                }
                // The tail wheel locks by itself for the take-off run.
                if self.sim.on_ground {
                    i.tail_lock = self.aim_pilot.wants_tail_lock();
                }
            }
            // The assist runs flaps and engines, and flying by hand the surfaces from the stick.
            let mut fed = self.inputs;
            let live = self.playback.is_none() && !self.sim.structure.destroyed;
            if self.assist.on && live {
                self.assist.manage(&mut self.sim, &mut fed, TICK);
            }
            let by_hand = !aim_flies && live && self.dl_axes.iter().all(Option::is_none);
            if self.assist.on && by_hand {
                let i = &self.inputs;
                (fed.aileron, fed.elevator, fed.rudder) =
                    self.assist
                        .update(&self.sim, (i.aileron, i.elevator, i.rudder), TICK);
            }
            // The air the aircraft flies in (`RealFlightModel`: `getVector` with Wind &
            // Turbulence on).
            self.sim.wind = match &self.wind {
                Some(w) => {
                    let p = self.sim.pos;
                    let surf = ground::Surface(field, self.ground.as_ref());
                    let here = il2_fm::wind::Here {
                        ground: field.height_at(p.x, p.y),
                        water: il2_fm::gear::Ground::is_water(&surf, p.x, p.y),
                        time_ms: self.clock * 1000.0,
                        hour: self.start_hour + self.clock / 3600.0,
                    };
                    let rng = &mut self.wind_rng;
                    w.at(p, &here, |a, b| rng.range(a, b))
                }
                None => DVec3::ZERO,
            };
            // A gunner's aircraft is another machine's: it goes where that one is told.
            if self.gunner_seat.is_none() {
                self.sim
                    .tick(&fed, &ground::Surface(field, self.ground.as_ref()));
            }
            let agl = self.sim.pos.z - field.height_at(self.sim.pos.x, self.sim.pos.y);
            self.map_pad.track(self.sim.pos, agl);
            let mut targets = build_targets(
                &self.sim,
                &self.assets,
                &self.airframe,
                self.traffic.as_ref(),
                self.ground.as_ref(),
                self.net.as_ref(),
            );
            if !self.ride_ids.is_empty() {
                targets.retain(|t| !self.ride_ids.contains(&t.id));
            }
            if !self.combat.modes.ready {
                let bomb_points = self
                    .map_pad
                    .route()
                    .0
                    .iter()
                    .filter(|w| w.kind == "GATTACK")
                    .count();
                let iv = self.intervalometer();
                let c = &mut self.combat;
                c.modes.set_defaults(&mut c.stores, iv, bomb_points);
            }
            let c = &mut self.combat;
            c.modes
                .update(&mut c.stores, &triggers, self.sight_release, TICK);
            self.combat
                .step(&mut self.sim, &triggers, field, &mut self.view, &targets);
            // Aircraft striking aircraft and ships (not while replaying a track).
            if self.playback.is_none() {
                let ships = self
                    .ground
                    .as_ref()
                    .map(|g| g.ship_bodies())
                    .unwrap_or_default();
                let traffic = self.traffic.as_ref();
                let names = |id: usize| -> Option<&[String]> {
                    if id == 0 {
                        Some(&self.assets.rig.names)
                    } else {
                        traffic.and_then(|t| t.node_names(id - 1))
                    }
                };
                let bodies: Vec<collide::Collider> = targets
                    .iter()
                    .filter(|t| t.id < ground::ID_BASE && t.hulls.is_some())
                    .filter_map(|t| {
                        Some(collide::Collider {
                            target: t,
                            names: Some(names(t.id)?),
                            // On the ground, or settling onto a deck.
                            grounded: (if t.id == 0 {
                                self.sim.on_ground
                            } else {
                                traffic.is_some_and(|tr| tr.grounded(t.id - 1))
                            }) || self
                                .ground
                                .as_ref()
                                .and_then(|g| g.deck_at(t.pos))
                                .is_some_and(|(h, _)| t.pos.z - h < 4.0),
                        })
                    })
                    .chain(ships.iter().map(|t| collide::Collider {
                        target: t,
                        names: None,
                        grounded: false,
                    }))
                    .collect();
                let strikes: Vec<(usize, String, DVec3)> = self
                    .collisions
                    .step(&bodies)
                    .into_iter()
                    .filter_map(|s| {
                        let t = targets.iter().find(|t| t.id == s.id)?;
                        let at = t.node_origin(s.node).unwrap_or(DVec3::ZERO);
                        let name = names(s.id)?.get(s.node)?.clone();
                        Some((s.id, name, at))
                    })
                    .collect();
                drop(bodies);
                for (id, name, at) in strikes {
                    if id == 0 {
                        collide::struck(&mut self.airframe, &mut self.sim, &name, at);
                    } else if let Some(t) = self.traffic.as_mut() {
                        t.struck(id - 1, &name, at);
                    }
                }
            }
            // Torpedoes run in the water against the ships.
            let ships = self.ground.as_ref();
            let booms = weapons::run_torpedoes(
                &mut self.combat.projectiles,
                TICK,
                field,
                &mut self.view.objects,
                &mut self.combat.rng,
                &|p| ships.and_then(|g| g.ship_at(p)),
            );
            for &(at, power, killed, owner) in &booms {
                eprintln!("torpedo explosion of {power:.1} kg TNT at {at:.0?}: {killed} objects destroyed");
                self.combat.tick_booms.push((at, power, owner));
                self.combat.boom_log.push((at, power));
            }
            let jams = apply_aircraft_hits(
                &self.combat,
                &mut self.sim,
                &mut self.airframe,
                &self.assets,
                self.traffic.as_mut(),
            );
            weapons::jam(&mut self.combat.guns, &jams);
            if let Some(n) = self.net.as_mut() {
                net_hits(&self.combat, n);
            }
            aircraft_blasts(
                &mut self.combat,
                &targets,
                &mut self.sim,
                &mut self.airframe,
                &self.assets,
                self.traffic.as_mut(),
            );
            {
                let mut flying = self
                    .traffic
                    .as_ref()
                    .map(|t| t.contacts())
                    .unwrap_or_default();
                if !self.sim.structure.destroyed {
                    flying.push((self.sim.pos, self.sim.vel, self.player_army));
                }
                if let Some(g) = self.ground.as_ref() {
                    flak::follow(&mut self.flak, g);
                }
                let contacts = self
                    .ground
                    .as_ref()
                    .map(|g| g.contacts())
                    .unwrap_or_default();
                let engaged = flak::step(
                    &mut self.flak,
                    &flying,
                    &contacts,
                    field,
                    TICK,
                    &mut self.combat.rng,
                    &mut self.combat.bullets,
                );
                if let Some(g) = self.ground.as_mut() {
                    for u in engaged {
                        g.alert(u);
                    }
                }
                // The player's own gunners, on the enemies they have picked up.
                let enemies: Vec<(DVec3, DVec3)> = match self.traffic.as_mut() {
                    Some(t) => t.player_gunner_targets(
                        self.sim.pos,
                        self.player_army,
                        TICK,
                        &mut self.combat.rng,
                    ),
                    None => flying
                        .iter()
                        .filter(|c| c.2 != self.player_army)
                        .map(|c| (c.0, c.1))
                        .collect(),
                };
                if let (Some((trigger, dir, on)), false) = (manned, self.sim.structure.destroyed) {
                    gunners::fire_manned(
                        &mut self.combat.guns,
                        trigger,
                        self.sim.pos,
                        self.sim.ori,
                        self.sim.vel,
                        self.sim.ori * dir,
                        on,
                        TICK,
                        0,
                        &mut self.combat.bullets,
                    );
                }
                // A remote pilot at one of our guns fires it where it aims, for show: its own
                // game decides the hits (`NetAircraft.netCockpitAuto`).
                if let (Some(m), false) = (self.own_manned.as_mut(), self.sim.structure.destroyed) {
                    m.age += TICK;
                    let (y, q) = (m.yaw.to_radians(), m.pitch.to_radians());
                    let local = DVec3::new(q.cos() * y.cos(), -q.cos() * y.sin(), q.sin());
                    let dir = self
                        .own_turret_rest
                        .get(m.turret)
                        .map_or(local, |r| *r * local);
                    gunners::fire_manned(
                        &mut self.combat.guns,
                        m.trigger,
                        self.sim.pos,
                        self.sim.ori,
                        self.sim.vel,
                        self.sim.ori * dir,
                        m.fire && m.age < 2.0,
                        TICK,
                        usize::MAX,
                        &mut self.combat.bullets,
                    );
                }
                if !self.sim.structure.destroyed {
                    let skip: Vec<i32> = manned
                        .map(|m| m.0)
                        .into_iter()
                        .chain(self.own_manned.as_ref().map(|m| m.trigger))
                        .collect();
                    gunners::fire(
                        &mut self.combat.guns,
                        &skip,
                        self.assets.turret_arcs.as_deref(),
                        self.sim.pos,
                        self.sim.ori,
                        self.sim.vel,
                        &enemies,
                        2,
                        TICK,
                        &mut self.combat.rng,
                        0,
                        &mut self.combat.bullets,
                    );
                }
            }
            airframe_step(
                &mut self.airframe,
                &mut self.sim,
                field,
                &mut self.combat,
                &mut self.view,
            );
            systems_step(
                &mut self.airframe,
                &mut self.sim,
                &self.assets,
                &mut self.view,
                &mut self.combat,
                &mut self.trails,
            );
            for seat in std::mem::take(&mut self.airframe.bailed) {
                let r = self.combat.rng.uniform();
                let (at, ori) = bail_place(&self.sim, &self.assets, seat, r);
                let id = self
                    .view
                    .paras
                    .as_mut()
                    .map(|p| p.add(at, ori, self.sim.vel, self.player_army));
                if seat == 0 {
                    self.player_para = id;
                    // The pilot is out: his guns stop, the view goes outside (`ejectPilot`).
                    self.player_out = true;
                    self.station = 0;
                    self.in_cockpit = false;
                }
            }
            if let Some(p) = self.view.paras.as_mut() {
                let water = |x: f64, y: f64| field.is_water(x, y);
                p.step(TICK, &|x, y| field.height_at(x, y), &water);
            }
            self.objectives.update(&self.sim, TICK);
            let mut news = credit_deaths(
                &mut self.combat.tally,
                self.traffic.as_mut(),
                self.ground.as_mut(),
                self.player_army,
            );
            self.call_news.0.append(&mut news.kills);
            self.call_news.1.append(&mut news.targets);
            news.send(self.net.as_mut());
            self.combat.count_impacts(self.ground.as_ref());
            let msgs = std::mem::take(
                &mut *weapons::PLAYER_LOG
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            if self.playback.is_none() && self.hud_log_on {
                for key in msgs {
                    let text = self
                        .hud_log
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| key.to_owned());
                    self.hud.log(0, text);
                }
            }
            if let Some(g) = self.ground.as_mut() {
                ground_hits(&mut self.combat, g, &mut self.view);
                // Ships running into bridges.
                for (col, unit, at, r) in g.moving_ships() {
                    if self.view.objects.ship_rams(at, r, &mut self.combat.rng) {
                        g.ram(col, unit);
                    }
                }
                g.step(field, Some(&self.view.objects), TICK);
            }
            if let Some(t) = self.traffic.as_mut() {
                let firing = self.combat.guns.iter().any(|g| g.firing && g.trigger < 2);
                let (c, b) = traffic::looks(&self.sim.systems, firing);
                t.player_look = (c, b, firing);
                let pl = (
                    self.sim.pos,
                    self.sim.vel,
                    t.player_army,
                    !self.sim.structure.destroyed,
                );
                if !t.puppet {
                    t.step(
                        field,
                        self.ground.as_ref(),
                        TICK,
                        pl,
                        &mut self.combat.rng,
                        &mut self.combat.bullets,
                        &mut self.combat.projectiles,
                    );
                }
                t.update_trails(&mut self.view.effects);
                if let Some(p) = self.view.paras.as_mut() {
                    for (at, ori, vel, army) in std::mem::take(&mut t.paras_new) {
                        p.add(at, ori, vel, army);
                    }
                }
                for (at, power) in std::mem::take(&mut t.booms) {
                    eprintln!("aircraft explosion of {power:.1} kg TNT at {at:.0?}");
                    if let Some(g) = self.ground.as_mut() {
                        for k in g.explode(at, power, usize::MAX, &mut self.combat.rng) {
                            eprintln!("ground unit destroyed at {k:.0?}");
                        }
                    }
                    self.view
                        .objects
                        .explode(at, power, 20.0, &mut self.combat.rng);
                    particles::impact(
                        &mut self.view.effects,
                        at,
                        particles::Impact::Blast { power },
                        false,
                        true,
                        &mut self.combat.rng,
                    );
                }
            }
            self.acc -= TICK;
        }
        if self.skip.is_some() && (self.clock - dt * speed).floor() != self.clock.floor() {
            self.check_skip();
        }
        self.record_frame();
        let order_lines = self.order_lines();
        // The look camera's target; it falls back to the plain view once the target is gone.
        let head_off = self.head_offset();
        let stat_rows = self.net_stat.map(|_| {
            let coop = self.net.as_ref().is_some_and(|n| n.is_coop());
            let team = self
                .stat_names
                .as_ref()
                .and_then(|n| n.1.get("netStat.TeamScore").cloned())
                .unwrap_or_else(|| "Team Score:".into());
            (self.net_stat_rows(), coop, team)
        });
        let look_at = self.look_target();
        if look_at.is_none() {
            self.look = None;
        }
        // The followed bomb or rocket; once it's gone the view goes back to the aircraft.
        let ordnance = self
            .ord_view
            .then(|| {
                self.combat
                    .projectiles
                    .iter()
                    .rev()
                    .find(|p| p.owner == 0)
                    .map(|p| (p.pos, p.vel))
            })
            .flatten();
        if ordnance.is_none() {
            self.ord_view = false;
        }
        // What the radio hears, for the cockpit's instruments (docs/behavior/radio-navigation.md).
        let nav_table = {
            let s = &self.sim;
            let fwd = s.ori * DVec3::X;
            let (route, cur) = self.map_pad.route();
            let f = radio_nav::Frame {
                pos: s.pos,
                yaw: fwd.y.atan2(fwd.x).to_degrees(),
                sun_z: self.traffic.as_ref().map_or(1.0, |t| t.light.to_sun.z),
                field: &self.field,
                realistic: self
                    .difficulty
                    .has(difficulty::Flag::RealisticNavInstruments),
                heading_bug: self.heading_bug,
                waypoint: route.get(cur).map(|w| glam::DVec2::new(w.x, w.y)),
                clock: self.clock,
            };
            self.nav.update(
                &f,
                &self.map_pad.beacons,
                &self.nav_decoys,
                &self.nav_tables,
            );
            self.nav.table(&f, &self.map_pad.beacons, &self.nav_decoys)
        };
        self.music_frame(dt);
        let field = &self.field;
        let (Some(r), Some(terrain), Some(plane)) =
            (self.renderer.as_mut(), self.terrain.as_mut(), &self.plane)
        else {
            return;
        };

        // Chase camera, rendered relative to the eye to keep precision far from the origin.
        let s = &self.sim;
        let focus = self.view_target.checked_sub(1).and_then(|i| {
            let planes = self.traffic.as_ref().map_or(&[][..], |t| &t.planes[..]);
            match planes.get(i) {
                Some(p) => Some(&p.sim),
                None => Some(&self.net.as_ref()?.remotes.get(i - planes.len())?.sim),
            }
        });
        let focus = focus.unwrap_or(s);
        // `cockpitUp`: the head raised to the `CAMERAUP` hook; the head's leans.
        let head_up = self.head_up;
        let cam = self
            .cockpit_state
            .as_ref()
            .map(|c| match c.up {
                Some(u) if head_up => u,
                _ => c.eye,
            } + head_off)
            .filter(|_| {
                self.in_cockpit
                    && self.orbit.is_none()
                    && self.cockpit.is_some()
                    && self.view_target == 0
            });
        // Mouse aim: the camera looks along the target (or around, with free look).
        let aim_view = (self.mouse_aim && self.view_target == 0 && !self.player_out)
            .then(|| self.free_look.unwrap_or(self.aim));
        // After bailing out the camera follows the player's paratrooper.
        let para = self
            .player_para
            .filter(|_| self.view_target == 0)
            .and_then(|id| self.view.paras.as_ref()?.position(id));
        let head = match (aim_view, cam) {
            (Some(a), Some(_)) => {
                let t = s.ori.inverse() * a.dir;
                (t.y.atan2(t.x).clamp(-2.6, 2.6), t.z.asin().clamp(-0.6, 1.4))
            }
            _ => self.head,
        };
        let shaking = self.head_shake_on && cam.is_some() && self.playback.is_none();
        if shaking {
            self.head_motion.update(
                dt,
                s.w,
                s.vel,
                s.ori,
                s.shake_level,
                s.on_ground,
                -head.0.to_degrees(),
                s.head_shake,
            );
        }
        let shaken = shaking.then_some(&self.head_motion);
        // At a gunner's station: its cockpit, posed with the turret, and its sight line.
        let station = (self.station > 0 && cam.is_some()).then(|| self.station - 1);
        let station_nodes = station.map(|n| {
            let cp = &mut self.assets.stations[n].1;
            cp.extra = self.sight.table();
            cp.extra.extend(nav_table.iter().copied());
            cp.reflect_airframe(self.airframe.chunk_states());
            cp.pose(s, &gun_readings(&self.combat.guns), self.time_of_day, dt)
        });
        let (vp, eye, fg_vp) = match (self.orbit, cam) {
            (None, Some(_)) if station.is_some() => {
                let n = station.unwrap();
                let (info, cp) = &self.assets.stations[n];
                let (frame, fov) = station_view(info, cp, self.station_aim[n]);
                let (vp, near, eye) = station_camera(s, frame, r.aspect(), fov);
                (vp, eye, Some(near))
            }
            (Some(o), _) if self.static_view.is_some() => {
                let p = self.static_cams[self.static_view.unwrap()].0;
                let (yaw, pitch, dist) = o;
                let eye = p + DVec3::new(
                    yaw.cos() * pitch.cos(),
                    yaw.sin() * pitch.cos(),
                    pitch.sin(),
                ) * dist;
                let view = DMat4::look_at_rh(DVec3::ZERO, p - eye, DVec3::Z);
                let proj = Mat4::perspective_rh(55f32.to_radians(), r.aspect(), 0.3, 150_000.0);
                (proj * view.as_mat4(), eye, None)
            }
            (None, None) if ordnance.is_some() => {
                let (at, v) = ordnance.unwrap();
                let (vp, eye) = ordnance_camera(at, v, field, r.aspect());
                (vp, eye, None)
            }
            (None, None) if self.fly_cam.is_some() => {
                let place = self.fly_cam.as_mut().expect("fly camera");
                let (vp, eye) = fly_camera(focus, field, r.aspect(), place);
                (vp, eye, None)
            }
            (None, None) if look_at.is_some() => {
                let (vp, eye) = look_camera(focus, look_at.unwrap(), field, r.aspect(), 25.0);
                (vp, eye, None)
            }
            (Some(o), _) => {
                let (vp, eye) = orbit_camera(focus, field, r.aspect(), o);
                (vp, eye, None)
            }
            (None, Some(c)) => {
                let (vp, near, eye) = cockpit_camera(s, c, head, r.aspect(), shaken, self.fov);
                (vp, eye, Some(near))
            }
            (None, None) if para.is_some() => {
                let (vp, eye) = para_camera(para.unwrap(), field, r.aspect());
                (vp, eye, None)
            }
            (None, None) if aim_view.is_some() => {
                let (vp, eye) = aim_camera(s, field, r.aspect(), aim_view.unwrap(), self.aim_dist);
                (vp, eye, None)
            }
            (None, None) => {
                let (vp, eye) = chase_camera(focus, field, r.aspect());
                (vp, eye, None)
            }
        };
        r.place_sea(terrain, eye);
        let terrain = &*terrain;
        place(r, terrain, plane, s, eye);
        self.time_of_day = (self.time_of_day + dt / 3600.0).rem_euclid(24.0);
        let mut mirror = None;
        if let (Some(n), Some(nodes)) = (station, station_nodes.as_ref()) {
            if let Some(Some(c)) = self.station_gpu.get(n) {
                let xf = DMat4::from_rotation_translation(s.ori, s.pos - eye).as_mat4();
                r.set_transform(c, xf);
                r.set_nodes(c, nodes);
            }
        } else if let (Some(c), Some(cs), Some(_)) =
            (&self.cockpit, self.cockpit_state.as_mut(), fg_vp)
        {
            let xf = DMat4::from_rotation_translation(s.ori, s.pos - eye).as_mat4();
            r.set_transform(c, xf);
            cs.reflect_airframe(self.airframe.chunk_states());
            cs.extra.clone_from(&nav_table);
            let nodes = cs.pose(s, &gun_readings(&self.combat.guns), self.time_of_day, dt);
            mirror = cs
                .mirror
                .as_ref()
                .and_then(|m| m.view_proj(xf, &nodes, 150_000.0));
            r.set_nodes(c, &nodes);
        }
        // `showMirror`: 0 off, 1 without the static objects, 2 all.
        r.mirror_no_statics = self.view_mirror == 1;
        r.set_mirror(mirror.filter(|_| self.view_mirror > 0));
        let mut nodes = world::pose(&self.assets, &s);
        self.airframe.apply(&mut nodes, s);
        if fg_vp.is_some() {
            // From the cockpit the aircraft is drawn without its crew figures (`Cockpit`
            // hides the `Pilot…` materials), which would fill the view and the mirror.
            hide_crew(&mut nodes, &self.assets.rig.names);
        }
        // Seen from inside, the skin around the pilot is culled as in the original.
        plane.set_cull(fg_vp.is_some());
        r.set_nodes(plane, &nodes);
        // Sound: engines, guns, explosions (heard from the camera).
        let level = (1.0 / (1.0 + (s.pos - eye).length() / 40.0)) as f32;
        for (i, (p, e)) in s.ac.engines.iter().zip(&s.engines).enumerate() {
            let name = format!("motor.{}", p.sound_name.as_deref().unwrap_or("db605"));
            let preset = self
                .audio
                .preset(&self.vfs, &name)
                .or_else(|| self.audio.preset(&self.vfs, "motor.db605"));
            if let Some(pr) = preset {
                let rpm = if e.stage == 0 || e.stage >= 7 {
                    0.0
                } else {
                    e.rpm() as f32
                };
                self.audio.drive(
                    &self.vfs,
                    1 + i as u64,
                    &pr,
                    &[("rpm", rpm)],
                    audio::ENV_OUTSIDE,
                    level,
                );
            }
        }
        for (i, g) in self.combat.guns.iter().enumerate() {
            let key = 100 + i as u64;
            match (g.firing, g.spec.sound.as_deref()) {
                (true, Some(snd)) => {
                    if let Some(pr) = self.audio.preset(&self.vfs, snd) {
                        self.audio
                            .drive(&self.vfs, key, &pr, &[], audio::ENV_OUTSIDE, level * 0.5);
                    }
                }
                _ => self.audio.stop(key),
            }
        }
        // The receiver's beacon tones and morse, heard in the cockpit.
        self.nav
            .play(&mut self.audio, &self.vfs, self.clock, cam.is_some());
        // Misc Settings' Show Morse As Text (single play, or a server allowing it).
        if let Some(t) = self.nav.morse_text.take() {
            if self.show_morse {
                self.subtitle = t;
            }
        }
        for (at, power) in std::mem::take(&mut self.combat.booms) {
            let name = if power >= 50.0 {
                "explode.big"
            } else if power >= 1.0 {
                "explode.middle"
            } else {
                "explode.bullet"
            };
            if let Some(pr) = self.audio.preset(&self.vfs, name) {
                let d = (at - eye).length() as f32;
                self.audio.play(&self.vfs, &pr, 1.0 / (1.0 + d / 300.0));
            }
        }
        let (w, h) = (r.size().0 as f32, r.size().1 as f32);
        let aim_hud = self.mouse_aim && self.view_target == 0;
        self.hud.lines_color = (!self.status_panel).then_some([1.0, 0.0, 0.0, 0.75]);
        let lines = if !self.status_panel {
            // The original's speed bar (`HUD.renderSpeed`), bottom left, the heading lowest.
            let lim = s.structure.limit_load;
            let diff = lim - s.overload;
            let warn = if diff <= lim * 0.25 && diff > lim * 0.1 {
                self.g_blink = (0, 0.0);
                true
            } else if diff <= lim * 0.1 {
                // Below a tenth: shown 22 frames, then hidden 125 ms.
                if self.clock < self.g_blink.1 {
                    false
                } else {
                    self.g_blink.0 += 1;
                    if self.g_blink.0 == 22 {
                        self.g_blink = (0, self.clock + 0.125);
                    }
                    true
                }
            } else {
                self.g_blink = (0, 0.0);
                false
            };
            let mut l = Vec::new();
            if self.draw_speed != 0 {
                let fwd = s.ori * DVec3::X;
                let hdg = (90.0 - fwd.y.atan2(fwd.x).to_degrees())
                    .rem_euclid(360.0)
                    .round() as i32
                    % 360;
                let (unit, alt, spd) = match self.draw_speed {
                    2 => (
                        "gb",
                        (3.28084 * s.pos.z * 0.02) as i32 * 50,
                        (1.943845 * s.ias * 0.1) as i32 * 10,
                    ),
                    3 => (
                        "us",
                        (3.28084 * s.pos.z * 0.02) as i32 * 50,
                        (2.236936 * s.ias * 0.1) as i32 * 10,
                    ),
                    _ => (
                        "si",
                        (s.pos.z * 0.1) as i32 * 10,
                        (3.6 * s.ias * 0.1) as i32 * 10,
                    ),
                };
                let t = |k: &str| self.hud_log.get(k).map_or(k, |v| v.trim()).to_owned();
                if warn {
                    l.push(t("G"));
                }
                if !self.difficulty.has(difficulty::Flag::NoSpeedBar) {
                    l.push(format!("{} {spd} {}", t("SPD"), t(&format!("SPD.{unit}"))));
                    l.push(format!("{} {alt} {}", t("ALT"), t(&format!("ALT.{unit}"))));
                }
                l.push(format!("{} {hdg} {}", t("HDG"), t(&format!("HDG.{unit}"))));
            }
            l
        } else if (aim_hud && fg_vp.is_none()) || self.difficulty.has(difficulty::Flag::NoSpeedBar)
        {
            Vec::new()
        } else {
            let mut l = hud_lines(s, field);
            if let Some(last) = l.last_mut() {
                let n = self.weapon.ammo(&self.combat);
                if n > 0 {
                    last.push_str(&format!("   Weapon: {} ({n})", self.weapon.name()));
                }
            }
            if let Some(last) = l.last_mut().filter(|_| self.assist.on) {
                last.push_str(if self.assist.rudder {
                    "   Assist+rudder"
                } else {
                    "   Assist"
                });
                if self.assist.limiting && !self.mouse_aim {
                    last.push_str(" (limit)");
                }
                if self.assist.engine_hot {
                    last.push_str(" (engine hot)");
                }
            }
            l
        };
        self.hud.build(
            w,
            h,
            &lines,
            self.orbit.is_none() && fg_vp.is_none() && !aim_hud,
            dt,
        );
        if aim_hud {
            let proj = |p: DVec3| project(vp, eye, p, w, h);
            let range = 1000.0;
            let aim_pt = proj(s.pos + self.aim.dir * range);
            let nose_at = s.pos + s.ori * DVec3::X * range;
            let nose_pt = proj(nose_at);
            // Off screen: which way the nose is, for an arrow at the edge.
            let nose_dir = match nose_pt {
                Some(_) => None,
                None => {
                    let c = vp * (nose_at - eye).as_vec3().extend(1.0);
                    let (x, y) = (c.x * c.w.signum(), -c.y * c.w.signum());
                    let l = (x * x + y * y).sqrt();
                    (l > 1e-6).then(|| [x / l, y / l])
                }
            };
            let (panel, warnings) = aim_panel(s, field, &self.aim_pilot);
            self.hud.aim_overlay(
                w,
                aim_pt,
                nose_pt,
                nose_dir,
                if fg_vp.is_none() { &panel } else { &[] },
                &warnings,
            );
        }
        if let Some(page) = self.net_stat {
            let (rows, coop, gui_team) = stat_rows.clone().unwrap_or_default();
            let shown = self.hud.net_stat(w, h, &rows, page, coop, &gui_team);
            self.net_stat = Some(shown);
        }
        if self.mark_enemies {
            let marks = enemy_marks(self.traffic.as_ref(), vp, eye, s.pos, w, h);
            self.hud.enemy_markers(w, h, &marks);
        }
        // The far aircraft's dots, icons and pointers (`drawFarActors`).
        if let Some(t) = self.traffic.as_ref() {
            use far_icons::*;
            let cockpit_shown = fg_vp.is_some() && !self.cockpit_hidden;
            let icons_on = !self.difficulty.has(difficulty::Flag::NoIcons);
            let fov_x = if fg_vp.is_some() {
                self.fov as f64
            } else {
                90.0
            };
            // `iconFarColor`: grey by the light, half as bright for the lower dot.
            let grey = 0.5 * r.env.light.clamp(0.0, 1.0);
            let fog_rgb = r.env.horizon;
            let dens = (il2_render::render::FOG_DENSITY * r.fog_scale) as f64;
            let padlocked = match self.padlock {
                Some((Padlocked::Air(i), _)) => Some(i),
                _ => None,
            };
            let px = (h / 768.0).max(1.0);
            let font = (12.0 * h / 768.0) / self.hud.line_height().max(1.0);
            let line = self.hud.line_height() * font;
            let (fr, foe) = (DotRange::friendly(), DotRange::foe());
            let army_rgb = |a: u8| {
                if a == 1 {
                    [0.75, 0.0, 0.0]
                } else {
                    [0.0, 0.0, 0.75]
                }
            };
            let mut items: Vec<Item> = Vec::new();
            for (i, p) in t.planes.iter().enumerate() {
                if p.removed || p.human.is_some() && p.army == 0 || i + 1 == self.view_target {
                    continue;
                }
                let d = (p.sim.pos - eye).length();
                if d <= 5.0 || d >= 25_000.0 {
                    continue;
                }
                let rng = if p.army == t.player_army { &fr } else { &foe };
                let (vis_r, short) = t.icon_info(i);
                let k = size_factor(vis_r, fov_x);
                let max = rng.dot * k;
                if d > max {
                    continue;
                }
                let c = vp * (p.sim.pos - eye).as_vec3().extend(1.0);
                let ndc = if c.w.abs() > 1e-6 {
                    [c.x / c.w, c.y / c.w]
                } else {
                    [0.0, 0.0]
                };
                let (sx, sy) = ((ndc[0] * 0.5 + 0.5) * w, (0.5 - ndc[1] * 0.5) * h);
                let on = c.w > 1e-3
                    && c.z <= c.w
                    && sx >= -2.0
                    && sx <= w + 2.0
                    && sy >= -1.0
                    && sy <= h + 1.0;
                if on {
                    // The original tests the depth: the land in between hides them.
                    if !flak::clear_line(field, eye, p.sim.pos) {
                        continue;
                    }
                    let fog = (1.0 - (-dens * d).exp()) as f32;
                    let tint = |v: f32, f: f32| v * (1.0 - fog) + f * fog;
                    if d > 1000.0 {
                        let a_top = rng.alpha_dot(d * 2.2, k) as f32;
                        let a_low = rng.alpha_dot(d, k) as f32;
                        let top = [
                            tint(grey, fog_rgb[0]),
                            tint(grey, fog_rgb[1]),
                            tint(grey, fog_rgb[2]),
                            a_top,
                        ];
                        let low = [
                            tint(grey * 0.5, fog_rgb[0]),
                            tint(grey * 0.5, fog_rgb[1]),
                            tint(grey * 0.5, fog_rgb[2]),
                            a_low,
                        ];
                        let (x0, y0) = (sx - px, sy - 0.5 * px);
                        self.hud.rect(x0, y0 - px, x0 + 2.0 * px, y0, top);
                        self.hud.rect(x0, y0, x0 + 2.0 * px, y0 + px, low);
                    }
                    let a_icon = rng.alpha_icon(d) as f32 * (1.0 - fog);
                    let rgb = if d < rng.color {
                        army_rgb(p.army)
                    } else {
                        [0.0; 3]
                    };
                    if padlocked == Some(i) && self.setup_icon_types != 0 {
                        // The padlocked aircraft's triangle, green with No Icons.
                        let col = if icons_on {
                            [rgb[0], rgb[1], rgb[2], a_icon]
                        } else {
                            [0.0, 1.0, 0.0, a_icon]
                        };
                        let r16 = 16.0 * px;
                        let (cx, cy) = (sx + px, sy);
                        let pts = [
                            [cx - r16 * 0.866, cy + r16 * 0.5],
                            [cx + r16 * 0.866, cy + r16 * 0.5],
                            [cx, cy - r16],
                        ];
                        for j in 0..3 {
                            self.hud.line(pts[j], pts[(j + 1) % 3], px, col);
                        }
                    }
                    if icons_on {
                        if let Some(text) = label(self.setup_icon_types, rng, d, short, &p.typed) {
                            let tw = self.hud.text_width(&text) * font;
                            items.push(Item {
                                x: sx - px,
                                y: sy - 8.0 * px - line,
                                w: tw,
                                depth: d as f32,
                                text,
                                color: [rgb[0], rgb[1], rgb[2], a_icon],
                            });
                        }
                    }
                } else if !cockpit_shown && icons_on {
                    // Off screen: a pointer on the edge, toward it (`drawPointer`).
                    let (hw, hh) = (w as f64 * 0.5, h as f64 * 0.5);
                    let (at, a) =
                        pointer(hw, hh, ndc[0] as f64 * hw, ndc[1] as f64 * hh, c.w <= 1e-3);
                    let alpha = ((1.0 - d / max) * 0.8 + 0.2) as f32;
                    let rgb = army_rgb(p.army);
                    self.hud.rotated_image(
                        "pointer",
                        [(hw + at[0]) as f32, (hh - at[1]) as f32],
                        h / 12.0 * alpha,
                        90.0 - a.to_degrees(),
                        [rgb[0], rgb[1], rgb[2], alpha],
                    );
                }
            }
            for it in declutter(items, line) {
                self.hud.text_sized(it.x, it.y, &it.text, font, it.color);
            }
        }
        // Training: the instructor's line (`HUD.renderTraining`): red, from 30 % across and
        // 5 % down, wrapped at half the width, at most 45 % of the height.
        while self
            .subtitles
            .get(self.subtitle_next)
            .is_some_and(|(t, _)| self.clock >= *t)
        {
            let line = self.subtitles[self.subtitle_next].1.clone();
            self.subtitle = (!line.is_empty()).then_some(line);
            self.subtitle_next += 1;
        }
        if let Some(text) = &self.subtitle {
            let scale = (h / 30.0) / self.hud.line_height().max(1.0);
            let lh = self.hud.line_height() * scale;
            let rows = ((h * 0.45) / lh).max(1.0) as usize;
            let lines = training::wrap(text, w * 0.5, rows, |s| self.hud.text_width(s) * scale);
            for (i, l) in lines.iter().enumerate() {
                self.hud.text_sized(
                    w * 0.3,
                    h * 0.05 + i as f32 * lh,
                    l,
                    scale,
                    [1.0, 0.0, 0.0, 1.0],
                );
            }
        }
        // The time skip shows only the flight time, top right (`TimeSkip.SkipRender`).
        if self.skip.is_some() {
            let t = self.clock.max(0.0) as u64;
            let text = format!("{}:{:02}", t / 60, t % 60);
            let lh = self.hud.line_height();
            self.hud
                .text(w - lh * 4.0, 5.0, &text, [1.0, 1.0, 1.0, 1.0]);
        }
        // The radio orders menu (`HUD.renderOrder`): top left, 5 % across, the title then the
        // numbered items.
        if self.orders_menu.is_some() {
            let lh = self.hud.line_height();
            for (i, (l, c)) in order_lines.into_iter().enumerate() {
                if !l.is_empty() {
                    self.hud.text(w * 0.05, 2.0 * lh + i as f32 * lh, &l, c);
                }
            }
        }
        // The map pad.
        if self.map_pad.open {
            use difficulty::Flag::*;
            let d = self.difficulty;
            let shows = pad::Shows {
                icons: !d.has(NoMapIcons),
                path: !d.has(NoMinimapPath),
                player: !d.has(NoPlayerIcon),
                to_next: !d.has(NoPlayerIcon) && !d.has(RealisticNavInstruments),
            };
            let heading = |o: DQuat| {
                let f = o * DVec3::X;
                (90.0 - f.y.atan2(f.x).to_degrees()).rem_euclid(360.0)
            };
            let others: Vec<(DVec3, f64, [f32; 4])> = self
                .traffic
                .as_ref()
                .map(|t| {
                    t.planes
                        .iter()
                        .filter(|p| !p.removed && !p.sim.structure.destroyed)
                        .map(|p| {
                            let c = if p.army == 1 {
                                [1.0, 0.0, 0.0, 1.0]
                            } else {
                                [0.0, 0.0, 1.0, 1.0]
                            };
                            (p.sim.pos, heading(p.sim.ori), c)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let aaa: Vec<(f64, f64, u8)> = self
                .flak
                .iter()
                .filter(|b| b.alive && b.is_aaa())
                .map(|b| (b.pos.x, b.pos.y, b.army))
                .collect();
            let field = &self.field;
            self.map_pad.draw(
                &mut self.hud,
                w as f64,
                h as f64,
                shows,
                (self.sim.pos, heading(self.sim.ori)),
                &others,
                &aaa,
                |x, y| field.height_at(x, y),
            );
        }
        if self.sim.realism.blackouts && self.playback.is_none() {
            let crew = self.sim.systems.crew.first().copied().unwrap_or(0) as f32;
            let hurt = if self.sim.structure.destroyed {
                0.0
            } else {
                (crew / 100.0).min(1.0)
            };
            self.hud
                .overload(w, h, self.sim.gload.save_deep as f32, hurt);
        }
        // Co-op over the original protocol, before the start: the pilots and their places.
        if let Some(n) = self.net.as_ref().filter(|n| !n.coop_running()) {
            let (lobby, left) = n.coop_lobby();
            let host = n.original_role() == Some(true);
            let mut lines = vec![match (left, host) {
                (Some(ms), _) => format!("The mission starts in {:.0} s", ms as f64 / 1000.0),
                (None, true) => "Co-op: waiting for pilots. Enter starts the mission.".to_owned(),
                (None, false) => "Co-op: waiting for the server to start the mission".to_owned(),
            }];
            for (who, place, ready) in &lobby {
                lines.push(format!(
                    "{who}: {}{}",
                    place.as_ref().map_or("no place".to_owned(), |p| format!(
                        "{} ({})",
                        p.aircraft(),
                        p.class.trim_start_matches("air.")
                    )),
                    if *ready { ", ready" } else { "" }
                ));
            }
            let lh = self.hud.line_height();
            let y0 = h * 0.3;
            for (i, l) in lines.iter().enumerate() {
                let x = (w - self.hud.text_width(l)) / 2.0;
                self.hud
                    .text(x, y0 + i as f32 * lh * 1.3, l, [1.0, 1.0, 0.6, 1.0]);
            }
        }
        if self.paused {
            let c = self
                .cursor
                .map_or((-1.0, -1.0), |(x, y)| (x as f32, y as f32));
            let click = std::mem::take(&mut self.pause_click);
            if let Some(labels) = self.pause_labels.as_ref() {
                if !self.settings_open {
                    match pause::draw(&mut self.hud, labels, w, h, c, click) {
                        pause::Action::Quit => self.quit = true,
                        pause::Action::Resume => self.resume = true,
                        pause::Action::Page(p) => self.pending_page = Some(p),
                        pause::Action::None => {}
                    }
                }
            }
        }
        // A settings page: the menu draws the screen instead of the flight's overlay.
        let mut page_shown = false;
        if self.settings_open {
            if let Some(m) = self.settings.as_mut() {
                let input = std::mem::take(&mut self.settings_input);
                let still = m.page_frame(
                    w,
                    h,
                    menu::embed::Input {
                        held: self.dragging,
                        ..input
                    },
                );
                let (verts, atlas) = m.overlay();
                if !self.settings_atlas {
                    if let Some(a) = atlas {
                        r.set_overlay_atlas(a);
                    }
                    self.settings_atlas = true;
                }
                r.set_overlay(verts);
                page_shown = true;
                if !still {
                    // Back to the flight's overlay; the rest at the next frame.
                    self.settings_open = false;
                    self.settings_atlas = false;
                    if let Some(a) = &self.hud.atlas {
                        r.set_overlay_atlas(a);
                    }
                    self.settings_closed = true;
                }
            }
        }
        if !page_shown {
            r.set_overlay(self.hud.finish());
        }
        let in_station =
            self.station > 0 && self.in_cockpit && self.orbit.is_none() && self.view_target == 0;
        let cockpit: Vec<&GpuMesh> = if in_station {
            self.station_gpu
                .get(self.station - 1)
                .and_then(|g| g.as_ref())
                .into_iter()
                .collect()
        } else if self.cockpit_hidden {
            Vec::new()
        } else {
            self.cockpit.iter().collect()
        };
        if let Some(g) = self.ground.as_mut() {
            // Arrestor wires held by hooks: the player's and the AI's.
            let hooked = std::iter::once(&self.sim).chain(
                self.traffic
                    .iter()
                    .flat_map(|t| t.planes.iter().map(|p| &p.sim)),
            );
            let caught = hooked
                .filter_map(|s| {
                    let (w, hook) = s.gear.caught_wire()?;
                    let (a, b, _) = *g.wires_near(s.pos).get(w)?;
                    Some((a, b, hook))
                })
                .collect();
            g.caught = caught;
        }
        let mut outside: Vec<&GpuMesh> = self
            .traffic
            .as_mut()
            .map(|t| t.prepare(r, eye))
            .unwrap_or_default();
        if let Some(g) = self.ground.as_mut() {
            outside.extend(g.prepare(r, eye));
        }
        if let Some(n) = self.net.as_mut() {
            outside.extend(n.prepare(r, eye));
        }
        // The aircraft itself is part of the world in every view: from the cockpit its wings,
        // nose and tail show around the cockpit, which is drawn over it.
        // With the cockpit hidden (`CockpitShow`) nothing of the aircraft shows from inside.
        if !(self.cockpit_hidden && fg_vp.is_some() && !in_station) {
            outside.push(plane);
        }
        for m in &cockpit {
            m.set_night(self.cockpit_light);
        }
        r.cockpit_lamp = if self.cockpit_light { 0.45 } else { 0.0 };
        // The reticle material's Shine is brightness × 0.75 (0.05 when off), against its
        // usual 0.75.
        r.reticle_gain = (self.reticle_brightness * 0.75).max(0.05) / 0.75;
        let fg = fg_vp.map(|m| (m, cockpit.as_slice()));
        let capture = self.captures.first().is_some_and(|&t| self.clock >= t) || self.grab;
        let px = self.view.draw(
            r,
            field,
            terrain,
            vp,
            eye,
            &outside,
            &self.combat.bullets,
            &self.combat.projectiles,
            fg,
            capture,
        );
        if let (Some(px), true) = (px.as_ref(), self.grab) {
            self.grab = false;
            let (w, h) = r.size();
            save_grab(px, w, h, self.screenshot_type);
        } else if let Some(px) = px {
            let t = self.captures.remove(0);
            let out = format!("{}-{t}.png", self.capture_prefix);
            let (w, h) = r.size();
            match image::save_buffer(&out, &px, w, h, image::ExtendedColorType::Rgba8) {
                Ok(()) => eprintln!("captured {out} at {:.1} s", self.clock),
                Err(e) => eprintln!("capture {out}: {e}"),
            }
        }

        for (i, e) in self.sim.engines.iter_mut().enumerate() {
            for ev in e.events.drain(..) {
                self.hud.message(format!("Engine {}: {ev}", i + 1));
            }
        }
        for m in self.airframe.messages.drain(..) {
            self.hud.message(m);
        }
        r.window.as_ref().unwrap().request_redraw();
    }
}

/// The game's window: borderless full screen on the current monitor, as the original starts,
/// unless `windowed`.
pub fn window_attributes(windowed: bool, el: &ActiveEventLoop) -> winit::window::WindowAttributes {
    let a = winit::window::Window::default_attributes().with_title("OpenIL2");
    if windowed {
        // The Setup's window size (`setup.ini`), when one was chosen.
        let s = setup::Setup::load(&menu::data_dir());
        return a.with_inner_size(winit::dpi::PhysicalSize::new(s.width, s.height));
    }
    // Also sized to the monitor, for desktops without a window manager to honour the request.
    let monitor = el
        .primary_monitor()
        .or_else(|| el.available_monitors().next());
    let a = match &monitor {
        Some(m) => a.with_inner_size(m.size()).with_position(m.position()),
        None => a,
    };
    a.with_fullscreen(Some(winit::window::Fullscreen::Borderless(monitor)))
}

impl ApplicationHandler for Game {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(window_attributes(self.windowed, el))
                .expect("window"),
        );
        let mut r = Renderer::new(window);
        r.env = self.env;
        self.terrain = self.terrain_data.take().map(|d| r.upload_terrain(&d));
        self.plane = self.plane_data.take().map(|d| r.upload(&d));
        self.cockpit = self
            .cockpit_state
            .as_mut()
            .and_then(|c| c.mesh.take())
            .map(|d| r.upload(&d));
        self.station_gpu = self
            .assets
            .stations
            .iter_mut()
            .map(|s| s.1.mesh.take().map(|d| r.upload(&d)))
            .collect();
        self.view.upload(&r);
        if let Some(a) = &self.hud.atlas {
            r.set_overlay_atlas(a);
        }
        r.fog_scale = setup::Setup::load(&menu::data_dir()).fog_factor();
        self.renderer = Some(r);
        self.last = Instant::now();
        if self.mouse_aim {
            self.grab_cursor(true);
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            // At a gun the mouse turns the turret (`HookGunner.mouseMove`), as the cockpit's
            // code allows.
            if self.station > 0 && self.focused && self.orbit.is_none() && self.in_cockpit {
                let k = 0.1 * self.mouse_sens;
                let n = self.station - 1;
                let (y, t) = self.station_aim[n];
                let (info, cp) = &mut self.assets.stations[n];
                self.station_aim[n] = if !is_auxiliary(info) {
                    cp.aim(y - (dx * k) as f32, t - (dy * k) as f32)
                } else if cp.sighting {
                    (y, t)
                } else {
                    // A bombardier's head (`CockpitAuxiliary`): azimuth ±145°, tangage −60…90°.
                    (
                        (y + (dx * k) as f32).clamp(-145.0, 145.0),
                        (t - (dy * k) as f32).clamp(-60.0, 90.0),
                    )
                };
                return;
            }
            if self.mouse_aim && self.focused && self.orbit.is_none() {
                // Finer when zoomed in.
                let k = 0.0022 * (self.aim_dist / 18.0).clamp(0.6, 1.5) * self.mouse_sens;
                match self.free_look.as_mut() {
                    Some(f) => f.turn(dx * k, dy * k),
                    None => self.aim.turn(dx * k, dy * k),
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.hud.prompt.is_some() => {
                // Typing a chat line: keys go to the line, not the controls.
                if event.state != ElementState::Pressed {
                    return;
                }
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                        let line = self.hud.prompt.take().unwrap_or_default();
                        if let (Some(n), false) = (self.net.as_mut(), line.trim().is_empty()) {
                            n.chat(line.trim());
                            self.hud.message(format!("{}: {}", n.name(), line.trim()));
                        }
                    }
                    PhysicalKey::Code(KeyCode::Escape) => self.hud.prompt = None,
                    PhysicalKey::Code(KeyCode::Backspace) => {
                        if let Some(p) = self.hud.prompt.as_mut() {
                            p.pop();
                        }
                    }
                    _ => {
                        if let (Some(t), Some(p)) = (&event.text, self.hud.prompt.as_mut()) {
                            if p.len() < 80 {
                                p.extend(t.chars().filter(|c| !c.is_control()));
                            }
                        }
                    }
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                let st = m.state();
                // One modifier counts (`HotKeyEnv`): Ctrl, then Alt, then Shift.
                self.mods = if st.control_key() {
                    2
                } else if st.alt_key() {
                    3
                } else if st.shift_key() {
                    1
                } else {
                    0
                };
            }
            WindowEvent::KeyboardInput { event, .. } if self.settings_open => {
                if event.state == ElementState::Pressed {
                    if let PhysicalKey::Code(c) = event.physical_key {
                        self.settings_input.keys.push(c);
                    }
                    if let Some(t) = &event.text {
                        self.settings_input.typed.push_str(t);
                    }
                }
            }
            // Co-op over the original protocol, waiting for the start: Enter starts (the host).
            WindowEvent::KeyboardInput { event, .. }
                if self
                    .net
                    .as_ref()
                    .is_some_and(|n| !n.coop_running() && n.original_role() == Some(true))
                    && event.state == ElementState::Pressed
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter)
                    ) =>
            {
                if let Some(n) = self.net.as_mut() {
                    n.coop_ready();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.paused => {
                // The Esc menu: Esc returns to the mission.
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                {
                    self.set_paused(false);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                // A key with a modifier held runs its combination's command if it has one
                // (released with the key, whatever the modifier does meanwhile).
                if let PhysicalKey::Code(c) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    if !down {
                        if let Some(i) = self.combo_held.remove(&c) {
                            if self.command_event(i, false) {
                                el.exit();
                            }
                            return;
                        }
                    } else if self.combo_held.contains_key(&c) {
                        return;
                    } else if self.mods != 0 {
                        let t = bindings::Trigger::Combo(self.mods, c);
                        if let Some(i) = self.bind.trigger_command(t, !self.pan_view) {
                            self.combo_held.insert(c, i);
                            if self.command_event(i, true) {
                                el.exit();
                            }
                            return;
                        }
                    }
                }
                // Snap mode: the snap views' keys first (`HookKeys`).
                if let PhysicalKey::Code(c) = event.physical_key {
                    let down = event.state == ElementState::Pressed;
                    match self.bind.named_of(c) {
                        Some(("pilot", name)) => {
                            if !event.repeat {
                                self.pilot_command(name, down);
                            }
                            return;
                        }
                        Some(("misc", name)) if self.net.is_some() => {
                            if !event.repeat {
                                self.net_stat_key(name, down);
                            }
                            return;
                        }
                        Some(("HeadMove", name)) => {
                            if !event.repeat {
                                self.head_move_key(name, down);
                            }
                            return;
                        }
                        Some((_, name)) if !self.pan_view || name == "SnapPanSwitch" => {
                            if !event.repeat {
                                self.snap_key(name, down);
                            }
                            return;
                        }
                        _ => {}
                    }
                }
                // The key pressed stands for its command's canonical key (bindings.rs).
                let code = match event.physical_key {
                    PhysicalKey::Code(c) => self.bind.translate(c),
                    _ => None,
                };
                if let (Some(KeyCode::Backquote), true, ElementState::Pressed) =
                    (code, self.net.is_some(), event.state)
                {
                    self.hud.prompt = Some(String::new());
                    return;
                }
                if let Some(code) = code {
                    if event.state == ElementState::Pressed {
                        self.keys.insert(code);
                        if self.press_key(code) {
                            el.exit();
                        }
                    } else {
                        self.release_key(code);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.frame();
                if std::mem::take(&mut self.resume) {
                    self.set_paused(false);
                }
                if self.net.as_ref().is_some_and(|n| n.next_mission_ready()) {
                    self.next_mission = true;
                    el.exit();
                }
                if self.quit || self.quit_after.is_some_and(|q| self.clock >= q) {
                    el.exit();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Left,
                ..
            } => {
                if self.settings_open {
                    self.settings_input.clicked |= state == ElementState::Pressed;
                    self.dragging = state == ElementState::Pressed;
                } else if self.paused {
                    self.pause_click |= state == ElementState::Pressed;
                } else {
                    self.dragging = state == ElementState::Pressed;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: winit::event::MouseButton::Right,
                ..
            } => {
                self.right_down = state == ElementState::Pressed;
                if self.right_down && !self.dragging {
                    if let Some(c) = self.cursor {
                        let (w, h) = self.window_size();
                        self.map_pad.right_click(w, h, c);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (pw, ph) = self.window_size();
                let on_pad = self.map_pad.drag(
                    pw,
                    ph,
                    (position.x, position.y),
                    self.dragging,
                    self.right_down,
                );
                if let (Some((x, y)), true) = (self.cursor, self.dragging && !on_pad) {
                    let (dx, dy) = ((position.x - x) * 0.008, (position.y - y) * 0.008);
                    if let Some(o) = self.orbit.as_mut() {
                        o.0 -= dx;
                        o.1 = (o.1 + dy).clamp(-1.5, 1.5);
                    } else if self.in_cockpit {
                        // Looking around: the head turns up to 150° either side.
                        self.head.0 = (self.head.0 - dx).clamp(-2.6, 2.6);
                        self.head.1 = (self.head.1 - dy).clamp(-0.6, 1.4);
                        self.head_to = None;
                    }
                }
                self.cursor = Some((position.x, position.y));
                self.settings_input.cursor = (position.x as f32, position.y as f32);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y as f64,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
                };
                if self.settings_open {
                    self.settings_input.wheel += steps as f32;
                    return;
                }
                let (pw, ph) = self.window_size();
                let pad_took = self
                    .cursor
                    .is_some_and(|c| self.map_pad.wheel(pw, ph, c, steps));
                if pad_took {
                } else if let Some(o) = self.orbit.as_mut() {
                    o.2 = (o.2 * 0.9f64.powf(steps)).clamp(3.0, 5000.0);
                } else if self.mouse_aim {
                    self.aim_dist = (self.aim_dist * 0.9f64.powf(steps)).clamp(8.0, 80.0);
                }
            }
            WindowEvent::Focused(f) => {
                self.focused = f;
                if self.mouse_aim {
                    self.grab_cursor(f);
                }
            }
            _ => {}
        }
    }
}

/// What the gamepad asks of the camera this frame: the right stick's look rates (−1..1 sideways
/// and up/down, after the dead zone) and whether the view should re-centre (R3).
#[derive(Default)]
struct PadLook {
    x: f64,
    y: f64,
    recenter: bool,
    /// R held: fire the selected weapon (`WeaponGroup`).
    fire: bool,
}

/// The default gamepad scheme (docs/behavior/controls.md, "Gamepad scheme"): sets the flight
/// axes and throttle in `i`, and returns the keys the buttons stand for and the camera request.
fn gamepad_input(
    j: &joystick::Joystick,
    i: &mut il2_fm::Inputs,
    manual: &mut [bool; 3],
    aim: bool,
    dt: f64,
    (curves, last): (&curves::Curves, &mut [f64; 4]),
) -> (Vec<KeyCode>, PadLook) {
    use joystick::*;
    let Some(pad) = j.info.pad() else {
        return (Vec::new(), PadLook::default());
    };
    // Dead zone, then a curve that is gentle around the centre for fine aiming.
    let stick = |v: f64| {
        let m = ((v.abs() - 0.12) / 0.88).max(0.0);
        v.signum() * m * (0.35 + 0.65 * m * m)
    };
    let (lx, ly) = (j.raw(pad.left.0), j.raw(pad.left.1));
    for (n, v) in [lx, ly].into_iter().enumerate() {
        let Some(v) = v.map(stick) else { continue };
        // The Setup's response curve on top (straight by default).
        let c = &curves.0[n];
        let v = c.map(c.filtered(v, &mut last[n]));
        // Under mouse aim a stick only counts once it is clearly moved.
        if aim && v.abs() < 0.05 {
            continue;
        }
        match n {
            0 => i.aileron = v,
            _ => i.elevator = v,
        }
        manual[n] |= aim;
    }
    let look = PadLook {
        x: j.raw(pad.right.0).map(stick).unwrap_or(0.0),
        y: j.raw(pad.right.1).map(stick).unwrap_or(0.0),
        recenter: j.held(BTN_THUMBR),
        fire: j.held(BTN_TR),
    };
    // Analog triggers rest at −1; pads without them report buttons.
    let trigger = |axis: Option<u8>, button: u16| {
        j.raw(axis)
            .map(|v| (v + 1.0) * 0.5)
            .unwrap_or(0.0)
            .max(if j.held(button) { 1.0 } else { 0.0 })
    };
    let (lt, rt) = (
        trigger(pad.triggers.0, BTN_TL2),
        trigger(pad.triggers.1, BTN_TR2),
    );
    // Triggers (ZL/ZR): rudder left and right, in proportion.
    let rudder = {
        let c = &curves.0[2];
        c.map(c.filtered(rt - lt, &mut last[2]))
    };
    if rudder.abs() > 0.02 {
        i.rudder = rudder.clamp(-1.0, 1.0);
        manual[2] |= aim;
    }
    // B: wheel brakes.
    if j.held(BTN_B) {
        i.brakes = 1.0;
    }
    let hat = |a: Option<u8>| j.raw(a).unwrap_or(0.0);
    let (hx, hy) = (hat(pad.hat.0), hat(pad.hat.1));
    // Back held: the second layer of the buttons.
    let shift = j.held(BTN_SELECT);
    // D-pad up and down: throttle, at up to 0.6 per second (to 110 % with boost on).
    if !shift && hy.abs() > 0.5 {
        let top: f64 = if i.wep { 1.1 } else { 1.0 };
        i.throttle = (i.throttle - 0.6 * hy.signum() * dt).clamp(0.0, top);
    }
    let mut keys = Vec::new();
    let mut hold = |on: bool, k: KeyCode| {
        if on {
            keys.push(k)
        }
    };
    // L: next weapon.
    hold(j.held(BTN_TL), KeyCode::Tab);
    let layer = |plain: KeyCode, shifted: KeyCode| if shift { shifted } else { plain };
    hold(j.held(BTN_A), layer(KeyCode::KeyG, KeyCode::KeyP));
    hold(shift && j.held(BTN_B), KeyCode::KeyN);
    hold(j.held(BTN_X), layer(KeyCode::KeyN, KeyCode::KeyL));
    hold(j.held(BTN_Y), layer(KeyCode::F1, KeyCode::F8));
    hold(j.held(BTN_START), layer(KeyCode::KeyW, KeyCode::F7));
    hold(j.held(BTN_THUMBL), KeyCode::KeyI);
    // Back with the d-pad up/down: elevator trim (up = nose down, like the stick).
    hold(shift && hy < -0.5, KeyCode::Comma);
    hold(shift && hy > 0.5, KeyCode::Period);
    // D-pad left/right: flaps.
    hold(hx < -0.5, KeyCode::KeyV);
    hold(hx > 0.5, KeyCode::KeyF);
    (keys, look)
}

/// Headless check: hold level flight at full throttle with a simple autopilot and report the
/// stabilised speed, for comparison with the flight model's own Vmax figures.
fn level_flight_test(mut sim: Sim, alt: f64) -> (f64, f64) {
    let ground = |_: f64, _: f64| 0.0;
    // Like the reference figures: healthy engine, radiator closed.
    // Start at the test altitude, with the propeller set for the speed there.
    let speed = sim.vel.length().max(0.85 * sim.ac.vmax_h);
    sim = Sim::new(
        sim.ac.clone(),
        DVec3::new(sim.pos.x, sim.pos.y, alt),
        sim.ori,
        speed,
    );
    sim.ct.gear = 0.0;
    sim.engine_overheat = false;
    sim.set_radiator(Some(0.0));
    let mut inputs = Inputs {
        throttle: 1.1,
        wep: true,
        ..Default::default()
    };
    let mut last = Vec::new();
    for step in 0..(240.0 / TICK) as usize {
        let vz = sim.vel.z;
        let alt_err = alt - sim.pos.z;
        let bank = sim.bank_deg();
        inputs.elevator = (0.01 * alt_err - 0.03 * vz + 0.3 * sim.w.y).clamp(-1.0, 1.0);
        inputs.aileron = (-0.03 * bank - 0.5 * sim.w.x).clamp(-1.0, 1.0);
        inputs.rudder = (0.5 * sim.w.z).clamp(-1.0, 1.0);
        sim.tick(&inputs, &ground);
        if std::env::var_os("IL2_TRACE").is_some() && step % 33 == 0 && step < 33 * 25 {
            let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
            eprintln!(
                "t={:5.1} z={:7.1} V={:6.1} vz={:6.1} pitch={:6.1} bank={:6.1} aoa={:6.1} w={:?} elev={:5.2} thrust={:6.0}",
                step as f64 * TICK, sim.pos.z, sim.vel.length() * 3.6, sim.vel.z, pitch, sim.bank_deg(), sim.aoa,
                (sim.w * 100.0).round() / 100.0, inputs.elevator, sim.thrust
            );
            if let Some(e) = sim.engines.first() {
                eprintln!("   engine stage {} rpm {:.0} pitch {:.1} target {:.1} manifold {:.2} overload {:.2}", e.stage, e.rpm(), e.phi.to_degrees(), e.phi_target.to_degrees(), e.manifold, sim.overload);
            }
        }
        if !sim.pos.is_finite() {
            return (f64::NAN, f64::NAN);
        }
        if step as f64 * TICK > 200.0 {
            last.push((sim.vel.length(), sim.pos.z));
        }
    }
    if let Some(e) = sim
        .engines
        .first()
        .filter(|_| std::env::var_os("IL2_QUIET").is_none())
    {
        eprintln!(
            "  engine at {alt:.0} m: {:.0} rpm, manifold {:.2} ata, pitch {:.1} deg, thrust {:.0} N, prop torque {:.0} N·m",
            e.rpm(), e.manifold, e.phi.to_degrees(), e.thrust, e.prop_torque
        );
    }
    let n = last.len() as f64;
    (
        last.iter().map(|v| v.0).sum::<f64>() / n * 3.6,
        last.iter().map(|v| v.1).sum::<f64>() / n,
    )
}

/// Full-throttle takeoff with a simple pilot: keep straight with rudder, raise the tail at 100 km/h,
/// rotate at 170 km/h. Reports lift-off speed and ground roll.
fn takeoff_test(
    mut sim: Sim,
    field: &HeightField,
    mut ships: Option<&mut ground::Ground>,
) -> String {
    let start = sim.pos;
    let heading0 = (sim.ori * DVec3::X).truncate().normalize();
    let mut inputs = Inputs {
        throttle: 1.1,
        gear: 1.0,
        tail_lock: true,
        ..Default::default()
    };
    let mut t = 0.0;
    let mut last_contact = (0.0, sim.pos, 0.0, heading0);
    for _ in 0..(90.0 / TICK) as usize {
        let fwd = (sim.ori * DVec3::X).truncate().normalize();
        let yaw_err = heading0.perp_dot(fwd); // >0: nose left of the runway heading
        let kmh = (sim.vel - sim.gear.surface_vel).length() * 3.6;
        inputs.rudder = (2.0 * yaw_err + 0.8 * sim.w.z).clamp(-1.0, 1.0);
        let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
        let target = if kmh < 100.0 {
            99.0
        } else if kmh < 170.0 {
            1.5
        } else {
            8.0
        };
        inputs.elevator = if target > 90.0 {
            0.0
        } else {
            (0.08 * (target - pitch) + 0.3 * sim.w.y).clamp(-1.0, 1.0)
        };
        inputs.aileron = (-0.05 * sim.bank_deg() - 0.3 * sim.w.x).clamp(-1.0, 1.0);
        if let Some(g) = ships.as_deref_mut() {
            g.step(field, None, TICK);
            if std::env::var_os("IL2_TRACE").is_some()
                && ((t / TICK).round() as usize).is_multiple_of(33)
            {
                let u = &g.columns[0].units[0];
                let l = glam::DQuat::from_rotation_z(-u.yaw) * (sim.pos - u.pos);
                eprintln!(
                    "local {:.1?} vrel {:.1?} rpm {:.0} thrust {:.0}",
                    l,
                    sim.vel - u.vel,
                    sim.engines[0].rpm(),
                    sim.engines[0].thrust
                );
            }
        }
        sim.tick(&inputs, &ground::Surface(field, ships.as_deref()));
        t += TICK;
        if sim.on_ground {
            last_contact = (t, sim.pos, sim.ias, fwd);
        }
        if std::env::var_os("IL2_TRACE").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(33)
        {
            eprintln!(
                "t={t:5.1} v={kmh:5.0} yaw_err={:6.1} wz={:6.2} rud={:5.2} pitch={:5.1} gnd={} agl={:5.2}",
                yaw_err.asin().to_degrees(), sim.w.z, inputs.rudder,
                (sim.ori * DVec3::X).z.asin().to_degrees(), sim.on_ground, sim.pos.z - field.height_at(sim.pos.x, sim.pos.y)
            );
        }
        // Lift-off: a full second without ground contact (wheels may skip over bumps before).
        if t > 2.0 && !sim.on_ground && t - last_contact.0 > 1.0 {
            let (tl, pl, ias, fl) = last_contact;
            let roll = (pl - start).truncate().length();
            return format!(
                "takeoff: lift-off at {:.0} km/h IAS after {:.0} m ground roll, {:.1} s, heading deviation {:.1} deg",
                ias * 3.6, roll, tl, heading0.angle_to(fl).to_degrees()
            );
        }
    }
    format!(
        "takeoff: no lift-off within 90 s (speed {:.0} km/h, on ground {})",
        sim.vel.length() * 3.6,
        sim.on_ground
    )
}

/// Lands on the carrier `chief`'s deck: from 15 m behind the deck's stern edge, wheels 2.5 m over
/// the deck (origin `h` above them), at 120 km/h airspeed and sinking 1 m/s, gear and hook down,
/// idle. Returns a summary.
fn trap_test(
    mut sim: Sim,
    field: &HeightField,
    ships: &mut ground::Ground,
    chief: &str,
    h: f64,
) -> String {
    let Some(col) = ships.columns.iter().position(|c| c.name == chief) else {
        return "trap: no carrier".to_owned();
    };
    let (ship_pos, yaw, ship_vel) = {
        let u = &ships.columns[col].units[0];
        (u.pos, u.yaw, u.vel)
    };
    let rot = glam::DQuat::from_rotation_z(yaw);
    let deck_z = ships
        .deck_at(ship_pos + DVec3::new(0.0, 0.0, 30.0))
        .map_or(13.0, |d| d.0 - ship_pos.z);
    // Aft edge of the deck: walk aft along the centre line until the deck ends.
    let mut x = 0.0;
    while ships
        .deck_at(ship_pos + rot * DVec3::new(x - 1.0, 0.0, deck_z + 1.0))
        .is_some()
    {
        x -= 1.0;
    }
    sim.ori = rot * glam::DQuat::from_rotation_y(-8f64.to_radians());
    sim.pos = ship_pos + rot * DVec3::new(x - 15.0, 0.0, deck_z + h + 2.5);
    let over_deck = (120.0 / 3.6 - ship_vel.length()).max(15.0);
    sim.vel = ship_vel + rot * DVec3::new(over_deck, 0.0, -1.0);
    sim.w = DVec3::ZERO;
    sim.set_engines_idle(false);
    sim.ct.gear = 1.0;
    sim.ct.flaps = 1.0;
    sim.ct.arrestor = 1.0;
    let mut inputs = Inputs {
        throttle: 0.0,
        gear: 1.0,
        flaps: 1.0,
        arrestor: 1.0,
        ..Default::default()
    };
    let (mut caught, mut max_g, mut t, mut stop) = (None, 0.0f64, 0.0, None);
    while t < 30.0 {
        let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
        inputs.elevator = (0.08 * (10.0 - pitch) + 0.3 * sim.w.y).clamp(-1.0, 1.0);
        inputs.aileron = (-0.05 * sim.bank_deg() - 0.3 * sim.w.x).clamp(-1.0, 1.0);
        ships.step(field, None, TICK);
        let v = sim.vel - sim.gear.surface_vel;
        sim.tick(&inputs, &ground::Surface(field, Some(ships)));
        t += TICK;
        if let Some(w) = sim.gear.towed {
            caught.get_or_insert(w);
            max_g = max_g.max(((sim.vel - sim.gear.surface_vel) - v).length() / TICK / 9.81);
        }
        let u = &ships.columns[col].units[0];
        let local = glam::DQuat::from_rotation_z(-u.yaw) * (sim.pos - u.pos);
        if stop.is_none() && sim.gear.on_deck && (sim.vel - u.vel).length() < 0.5 {
            stop = Some((t, local));
        }
        if std::env::var_os("IL2_TRACE").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(10)
        {
            eprintln!(
                "  trap t={t:4.1} local {:.1?} vrel {:.1} deck {} towed {:?}",
                local,
                (sim.vel - u.vel).length(),
                sim.gear.on_deck,
                sim.gear.towed
            );
        }
    }
    format!(
        "trap: wire {}, peak {:.1} g, stopped {}",
        caught.map_or("none".to_owned(), |w| w.to_string()),
        max_g,
        stop.map_or("never".to_owned(), |(t, l)| format!(
            "after {t:.1} s at {:.0} m from the ship's centre, {:.1} m above the deck",
            l.x,
            l.z - deck_z
        ))
    )
}

/// The AI lands on carrier `chief`: from the gate 5 km behind its landing spot. Returns a summary.
fn carrier_ai_landing_test(
    ac: il2_fm::Aircraft,
    field: &HeightField,
    ships: &mut ground::Ground,
    chief: &str,
) -> String {
    let flat = |x: f64, y: f64| field.height_at(x, y);
    let Some((at, heading)) = ships.carrier_landing(chief, 0) else {
        return "carrier landing: no deck".to_owned();
    };
    let dir = DVec3::new(heading.cos(), heading.sin(), 0.0);
    // `AirportCarrier.landWay`: the circuit from its point 1, abeam the ship.
    let Some((o, x, v)) = ships.carrier_frame(chief, 0, true) else {
        return "carrier landing: no deck".to_owned();
    };
    let way = ai::carrier_way(o, x, &ac);
    let start = way[1].pos;
    let toward = way[2].pos - start;
    let mut sim = Sim::new(
        ac,
        start,
        glam::DQuat::from_rotation_z(toward.y.atan2(toward.x)),
        way[1].speed,
    );
    sim.ai = true;
    sim.ct.gear = 0.0;
    let mut pilot = ai::AiPilot::new(Vec::new(), 0, 0, 2);
    pilot.landing_ship = Some((chief.to_owned(), 0));
    pilot.phase = ai::Phase::Landing { at, heading };
    pilot.circuit = way;
    pilot.ship_speed = Some(v.length());
    pilot.lcur = 1;
    let (mut t, mut caught) = (0.0, None);
    let mut last_cur = 0;
    while t < 600.0 && pilot.phase != ai::Phase::Parked && !sim.structure.destroyed {
        if let Some((at, heading)) = ships.carrier_landing(chief, 0) {
            pilot.phase = ai::Phase::Landing { at, heading };
        }
        if let Some((o, x, v)) = ships.carrier_frame(chief, 0, true) {
            pilot.circuit = ai::carrier_way(o, x, &sim.ac);
            pilot.ship_speed = Some(v.length());
        }
        let g = field.height_at(sim.pos.x, sim.pos.y);
        let inputs = pilot.update(&sim, g, &flat, TICK);
        if std::mem::take(&mut pilot.feedback_due) {
            pilot.ct.gear = 1.0;
        }
        if pilot.lcur != last_cur && std::env::var_os("IL2_TRACE").is_some() {
            eprintln!("  cvland point {} at t={t:.0}", pilot.lcur);
            last_cur = pilot.lcur;
        }
        ships.step(field, None, TICK);
        if pilot.rail {
            sim.ct = inputs;
            pilot.rail_step(&mut sim, g, TICK);
        } else {
            sim.tick(&inputs, &ground::Surface(field, Some(ships)));
        }
        pilot.constrain(&mut sim, g);
        t += TICK;
        if let Some(w) = sim.gear.towed {
            caught.get_or_insert(w);
        }
        if std::env::var_os("IL2_TRACE").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(33)
        {
            let (at, _) = ships
                .carrier_landing(chief, 0)
                .unwrap_or((DVec3::ZERO, 0.0));
            let rel = sim.pos - at;
            eprintln!(
                "  cvland t={t:5.1} along {:6.0} side {:5.1} dz {:5.1} vrel {:4.0} km/h deck {} towed {:?}",
                rel.truncate().dot(dir.truncate()),
                rel.truncate().perp_dot(dir.truncate()),
                rel.z,
                (sim.vel - sim.gear.surface_vel).length() * 3.6,
                sim.gear.on_deck,
                sim.gear.towed
            );
        }
    }
    let on_deck = sim.gear.on_deck;
    format!(
        "carrier landing: {:?} after {t:.0} s, wire {}, {}{}",
        pilot.phase,
        caught.map_or("none".to_owned(), |w| w.to_string()),
        if on_deck {
            "on the deck"
        } else {
            "not on the deck"
        },
        if sim.structure.destroyed {
            ", DESTROYED"
        } else {
            ""
        }
    )
}

/// Open sea at z = 0 (`--test` ditching).
struct Sea;

impl il2_fm::gear::Ground for Sea {
    fn height(&self, _: f64, _: f64) -> f64 {
        0.0
    }
    fn is_water(&self, _: f64, _: f64) -> bool {
        true
    }
}

/// Ditches on open sea: gear up, idle, held 5° nose-up from 3 m at 200 km/h, then left
/// to drift. Returns a summary line.
fn ditch_test(mut sim: Sim) -> String {
    let v0 = 55.0;
    sim.ori = glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
    sim.pos = DVec3::new(0.0, 0.0, 3.0);
    sim.vel = sim.ori * DVec3::new(v0, 0.0, 0.0);
    sim.w = DVec3::ZERO;
    sim.set_engines_idle(false);
    let mut inputs = Inputs {
        throttle: 0.0,
        gear: 0.0,
        ..Default::default()
    };
    let (mut touch, mut stop, mut max_g, mut hits) = (None, None, 0.0f64, 0usize);
    let start_y = sim.pos.y;
    let mut t = 0.0;
    while t < 120.0 {
        let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
        inputs.elevator = (0.1 * (5.0 - pitch) + 0.3 * sim.w.y).clamp(-1.0, 1.0);
        inputs.aileron = (-0.05 * sim.bank_deg() - 0.3 * sim.w.x).clamp(-1.0, 1.0);
        let v = sim.vel;
        sim.tick(&inputs, &Sea);
        t += TICK;
        hits += sim.gear.hits.len();
        sim.gear.hits.clear();
        if sim.gear.water_points > 0 {
            touch.get_or_insert(t);
            max_g = max_g.max((sim.vel - v).length() / TICK / 9.81);
        }
        if std::env::var_os("IL2_TRACE").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(330)
        {
            eprintln!(
                "  t={t:5.1} z={:6.2} v={:5.1} pitch={:5.1} wet={}",
                sim.pos.z,
                sim.vel.length(),
                (sim.ori * DVec3::X).z.asin().to_degrees(),
                sim.gear.water_points
            );
        }
        if touch.is_some() && stop.is_none() && sim.vel.length() < 1.0 {
            stop = Some((t, sim.pos.y - start_y));
        }
    }
    let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
    format!(
        "ditching at {:.0} km/h: touchdown {:.1} s, stopped {}, peak {:.1} g, {} hard hits; after 120 s origin {:.2} m, pitch {:.1}, bank {:.1}",
        v0 * 3.6,
        touch.unwrap_or(f64::NAN),
        stop.map_or("never".to_owned(), |(t, d)| format!("{t:.1} s / {d:.0} m")),
        max_g,
        hits,
        sim.pos.z,
        pitch,
        sim.bank_deg()
    )
}

/// Drops the aircraft from 0.5 m onto flat ground at its parked attitude, brakes on, engine off.
fn parked_test(mut sim: Sim, (h, pitch_deg): (f64, f64)) -> (f64, f64, f64) {
    let ground = |_: f64, _: f64| 0.0;
    // Dropped from 10 cm above its parked stance.
    sim.ori = glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2)
        * glam::DQuat::from_rotation_y(-pitch_deg.to_radians());
    sim.pos.z = h + 0.1;
    sim.vel = DVec3::ZERO;
    sim.set_engines_idle(true);
    let inputs = Inputs {
        brakes: 1.0,
        gear: 1.0,
        ..Default::default()
    };
    for _ in 0..(10.0 / TICK) as usize {
        sim.tick(&inputs, &ground);
    }
    let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
    if let Some(e) = sim
        .engines
        .first()
        .filter(|_| std::env::var_os("IL2_QUIET").is_none())
    {
        eprintln!(
            "  parked: engine {:.0} rpm, thrust {:.0} N",
            e.rpm(),
            e.thrust
        );
    }
    (pitch, sim.pos.z, sim.vel.length())
}

/// How the player starts: from a mission, or airborne over the map centre.
enum Start {
    Takeoff {
        x: f64,
        y: f64,
        heading: f64,
    },
    Air {
        pos: DVec3,
        toward: DVec3,
        speed: f64,
    },
    /// On a carrier's deck: column name and unit index (`TAKEOFF … 0_Chief 0`).
    Deck {
        chief: String,
        unit: usize,
        fallback: DVec3,
    },
    Default,
}

fn main() {
    // A client over the original protocol follows the server from mission to mission on
    // the same connection: the game is set up anew for each (`run`).
    let mut el = None;
    let mut carry = None;
    while let Some(next) = run(&mut el, carry.take()) {
        carry = Some(next);
    }
}

/// Sets up and flies one game; `carry` is the connection and mission file of a server's next
/// mission. Returns them when the server goes on to another mission.
fn run(
    el: &mut Option<EventLoop<()>>,
    carry: Option<(net::Net, std::path::PathBuf)>,
) -> Option<(net::Net, std::path::PathBuf)> {
    let mut args = Args::parse();
    if let Some(ms) = &args.menu_shot {
        menu::screenshot(
            args.root.clone(),
            &ms[0],
            std::path::Path::new(ms.get(1).map_or("menu.png", |s| s.as_str())),
        );
        return None;
    }
    // Without any options: the menus.
    if args.menu || std::env::args().skip(1).all(|a| a == "--windowed") {
        menu::run(args.root.clone(), args.windowed);
        return None;
    }
    let vfs = il2_vfs::Vfs::open_install(&args.root).unwrap_or_else(|e| fail(e));
    let fms = il2_data::FlightModels::open(&vfs).unwrap_or_else(|e| fail(e));
    if let Some(port) = args.serve {
        // A server for original clients: `--mission` names the file under `Missions/`.
        let m = args
            .mission
            .clone()
            .unwrap_or_else(|| fail("--serve needs --mission"));
        let m = m.trim_start_matches("Missions/").to_owned();
        net_server::run(
            &vfs,
            &fms,
            port,
            &m,
            args.password.clone(),
            args.server_name.clone(),
            args.max_players,
            &args.serve_cycle,
            args.serve_time,
        );
    }
    if args.survey {
        survey(&vfs, &fms);
        return None;
    }
    // A batch of tracks (`records/*.TRK`, `[batch]` + one track per line): each plays in turn.
    if let Some(p) = args.play.clone() {
        if let Some(list) = track_batch(&p) {
            play_batch(&p, &list);
            return None;
        }
    }
    // A track: set the flight up from the options it was recorded with.
    let mut playback_track = None;
    if let Some(p) = args.play.clone() {
        // `.ntrk`, or a file in the `InOutStreams` container (training tracks have no
        // extension).
        let is_ntrk = p
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ntrk"))
            || std::fs::read(&p)
                .ok()
                .is_some_and(|d| d.starts_with(&[0x4A, 0x3B, 0x2C, 0x1D]));
        let t = if is_ntrk {
            ntrk_play::load(&p, &vfs)
        } else {
            track::read(&p)
        }
        .unwrap_or_else(|e| fail(format!("{}: {e}", p.display())));
        // The viewer's install, also when it came as `--root` and not `IL2_ROOT`.
        let root_opt = ["--root".to_owned(), args.root.display().to_string()];
        let old = std::mem::replace(
            &mut args,
            Args::parse_from(
                std::iter::once("openil2".to_owned())
                    .chain(root_opt)
                    .chain(t.options.iter().cloned()),
            ),
        );
        args.root = old.root;
        // Viewing options stay the viewer's own.
        args.quit_after = old.quit_after;
        args.time_scale = old.time_scale;
        args.capture_at = old.capture_at;
        args.capture_prefix = old.capture_prefix;
        args.view_plane = old.view_plane;
        args.exit_at_end = old.exit_at_end;
        args.subtitles = old.subtitles;
        args.screenshot = old.screenshot;
        args.seconds = old.seconds;
        args.windowed = old.windowed;
        if old.orbit.is_some() {
            args.orbit = old.orbit;
        }
        eprintln!(
            "playing {} ({} frames, {:.0} s)",
            p.display(),
            t.frames.len(),
            t.frames.last().map_or(0.0, |f| f.t)
        );
        playback_track = Some(t);
    }
    // Multiplayer: a joining pilot flies the host's flight in its own aircraft.
    let mut net_conn = None;
    let pilot = args
        .name
        .clone()
        // The pilot's callsign, as the original's net code names players.
        .unwrap_or_else(|| {
            pilots::Roster::load(&menu::data_dir())
                .pilot()
                .callsign
                .clone()
        });
    if let (Some(addr), true) = (args.join.clone(), args.original) {
        let loadout = args.loadout.clone().unwrap_or_else(|| "default".into());
        let joined = match carry {
            Some(c) => Ok(c),
            None => net::Net::join_original(
                &vfs,
                &fms,
                &addr,
                &pilot,
                args.army,
                &args.aircraft,
                &loadout,
                args.password.as_deref(),
            ),
        };
        match joined {
            Ok((mut n, path)) => {
                args.mission = Some(path.to_string_lossy().into_owned());
                if let Some(name) = &args.net_name {
                    n.set_net_name(name);
                }
                // Co-op: a place from the lobby (`--coop-place wing,n`, else the first pilot's
                // place the server gives us), its aircraft ours.
                if n.original_coop() {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let places = net_coop::places(&vfs, &fms, &text);
                    let asked = args.coop_place.as_deref().and_then(|p| {
                        let mut it = p.split(',');
                        let w = it.next()?.trim().to_owned();
                        let k: usize = it.next()?.trim().parse().ok()?;
                        let c: usize = it.next().map_or(Some(0), |c| c.trim().parse().ok())?;
                        Some((w, k, c))
                    });
                    let want = asked.as_ref().and_then(|(w, k, c)| {
                        places
                            .iter()
                            .position(|x| x.wing == *w && x.plane == *k && x.cockpit == *c)
                    });
                    // A gunner's place asked for is the only one tried.
                    let gunner = asked.as_ref().is_some_and(|a| a.2 > 0);
                    if asked.is_some() && want.is_none() {
                        let list: Vec<String> = places
                            .iter()
                            .map(|p| format!("{},{},{}", p.wing, p.plane, p.cockpit))
                            .collect();
                        eprintln!("net: no such place; the places: {}", list.join(" "));
                    }
                    let candidates: Vec<usize> = want
                        .into_iter()
                        .chain((0..places.len()).filter(|&i| places[i].cockpit == 0 && !gunner))
                        .collect();
                    let mut got = None;
                    for p in candidates {
                        n.coop_request(Some(p));
                        let t0 = std::time::Instant::now();
                        let answer = loop {
                            if let Some(a) = n.coop_given() {
                                break a;
                            }
                            if t0.elapsed().as_secs() > 5 {
                                break None;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        };
                        if answer == Some(p) {
                            got = Some(p);
                            break;
                        }
                    }
                    let place = got
                        .and_then(|p| places.get(p).cloned())
                        .unwrap_or_else(|| fail("co-op: no free place"));
                    eprintln!(
                        "net: co-op place {} ({}), cockpit {}",
                        place.aircraft(),
                        place.class,
                        place.cockpit
                    );
                    if place.cockpit > 0 {
                        n.set_coop_gunner(&place.aircraft(), place.cockpit);
                        args.coop_gunner = Some(place.cockpit);
                    }
                    n.set_coop_name(&vfs, &fms, &place.aircraft(), &place.class, place.army);
                    args.coop_wing = Some(place.wing.clone());
                    args.coop_slot = Some(place.plane);
                    args.aircraft = place.class.clone();
                    args.army = place.army;
                }
                net_conn = Some(n);
            }
            // An OpenIL2 host on its own protocol (co-op): join that way.
            Err(e) if e.contains(net::OWN_PROTOCOL) => args.original = false,
            Err(e) => fail(e),
        }
    }
    if let (Some(addr), false) = (args.join.clone(), args.original || net_conn.is_some()) {
        let (n, options) = net::Net::join(
            &addr,
            &pilot,
            &args.aircraft,
            args.army,
            args.coop_place.as_deref().and_then(|p| {
                let (w, k) = p.rsplit_once(',')?;
                Some((w, k.trim().parse().ok()?))
            }),
        )
        .unwrap_or_else(|e| fail(e));
        let old = std::mem::replace(
            &mut args,
            Args::parse_from(std::iter::once("openil2".to_owned()).chain(options)),
        );
        args.root = old.root;
        // Pilots keep their own loadout and fuel; co-op pilots fly their place's aircraft,
        // others their own.
        args.loadout = old.loadout.clone();
        args.fuel = old.fuel;
        if args.coop_slot.is_none() {
            args.aircraft = old.aircraft.clone();
            args.force_aircraft = Some(old.aircraft);
            args.army = old.army;
        }
        args.quit_after = old.quit_after;
        args.record = old.record;
        args.result = old.result;
        args.capture_at = old.capture_at;
        args.capture_prefix = old.capture_prefix;
        net_conn = Some(n);
    }
    let dogfight = args.mission.as_ref().is_some_and(|p| {
        vfs.read(p)
            .map(|d| crate::net_server::is_dogfight(&String::from_utf8_lossy(&d)))
            .unwrap_or(false)
    });
    if let (Some(port), true) = (args.host, dogfight || args.original) {
        let path = args.mission.clone().unwrap_or_default();
        let under = path.strip_prefix("Missions/").unwrap_or(&path);
        let loadout = args.loadout.clone().unwrap_or_else(|| "default".into());
        let mut n = net::Net::host_original(
            &vfs,
            &fms,
            port,
            under,
            &pilot,
            args.army,
            &args.aircraft,
            &loadout,
            args.password.as_deref(),
            args.server_name.as_deref(),
            args.max_players,
        )
        .unwrap_or_else(|e| fail(e));
        if let Some(name) = &args.net_name {
            n.set_net_name(name);
        }
        // Co-op over the original protocol: the lobby's places, ours the mission's player (or
        // `--coop-wing`/`--coop-num`).
        if !dogfight {
            let text = vfs
                .read(&path)
                .map(|d| String::from_utf8_lossy(&d).into_owned())
                .unwrap_or_default();
            let places = net_coop::places(&vfs, &fms, &text);
            let m = il2_formats::mission::Mission::parse(text.as_bytes());
            let wing = args
                .coop_wing
                .clone()
                .or(m.player_wing.clone())
                .or_else(|| places.first().map(|p| p.wing.clone()));
            let num = args.coop_num.unwrap_or(m.player_num as usize);
            let own = places
                .iter()
                .position(|p| Some(&p.wing) == wing.as_ref() && p.plane == num && p.cockpit == 0);
            if let Some(p) = own.and_then(|i| places.get(i)) {
                n.set_coop_name(&vfs, &fms, &p.aircraft(), &p.class, p.army);
                args.aircraft = p.class.clone();
                args.army = p.army;
                args.coop_wing = Some(p.wing.clone());
                args.coop_num = Some(p.plane);
            }
            n.coop_setup(places, own);
        }
        net_conn = Some(n);
    } else if let Some(port) = args.host {
        let options = options_without(&[
            "--record",
            "--play",
            "--result",
            "--root",
            "--quit-after",
            "--host",
            "--join",
            "--name",
            "--aircraft",
            "--coop-num",
        ]);
        let mut n = net::Net::host(port, &pilot, options).unwrap_or_else(|e| fail(e));
        n.set_own(&args.aircraft, args.army);
        net_conn = Some(n);
    }
    // Co-op: a mission game hosted on our own protocol; the host flies the mission's AI and
    // the clients show it (`docs/network/coop.md`).
    let coop = net_conn.is_some()
        && ((args.host.is_some() && args.mission.is_some() && !dogfight)
            || args.coop_slot.is_some());
    if net_conn.is_some() && !coop {
        // Every machine would fly its own copy of the mission's AI: multiplayer flies without it.
        args.no_ai = true;
    }
    if let Some(bt) = &args.bomb_test {
        print!(
            "{}",
            bomb_test(
                &vfs,
                &fms,
                &bt[0],
                bt.get(1).map_or("default", |s| s.as_str())
            )
        );
        return None;
    }
    if let Some(list) = &args.aim_test {
        let default = [
            "air.BF_109G6",
            "air.SPITFIRE9C",
            "air.P_51D20NA",
            "air.FW_190A8",
            "air.YAK_3",
            "air.A6M2_21",
            "air.IL_2MLate",
            "air.I_16TYPE24",
            "air.ME_262A1A",
            "air.B_25J1",
            "air.HE_111H6",
            "air.B_17G",
            "air.TB_3_4M_17",
        ];
        let classes: Vec<&str> = if list.iter().any(|c| c == "-") {
            default.to_vec()
        } else {
            list.iter().map(|s| s.as_str()).collect()
        };
        let mut parked = Vec::new();
        let planes: Vec<(String, il2_fm::Aircraft, mouse_aim::Agility)> = classes
            .iter()
            .filter_map(|c| match world::load_aircraft_with(&vfs, &fms, c, false) {
                Ok(a) => {
                    let ag = mouse_aim::Agility::measure(&a.fm);
                    if std::env::var_os("IL2_AIM_AGILITY").is_some() {
                        eprintln!("{c}");
                        for r in &ag.rows {
                            eprintln!(
                                "  ias {:4.0} km/h  p_max {:5.2}  tau {:4.2}  q/elev {:5.2}  r/rud {:5.2}",
                                r.ias * 3.6, r.p_max, r.roll_tau, r.q_gain, r.r_gain
                            );
                        }
                    }
                    parked.push(a.parked);
                    Some((c.to_string(), a.fm, ag))
                }
                Err(e) => {
                    eprintln!("{c}: {e}");
                    None
                }
            })
            .collect();
        let params = mouse_aim::Params::default()
            .with_overrides(&std::env::var("IL2_AIM").unwrap_or_default());
        let only = std::env::var("IL2_AIM_ONLY").ok();
        let params = match std::env::var("IL2_AIM_TUNE")
            .ok()
            .and_then(|r| r.parse().ok())
        {
            Some(rounds) => aim_test::tune(&planes, params, rounds),
            None => params,
        };
        let (report, _) = aim_test::run(&planes, &params, only.as_deref());
        print!("{report}");
        if only.as_deref().is_none_or(|o| o.contains("take")) {
            for ((name, ac, ag), p) in planes.iter().zip(&parked) {
                print!("{name}\n{}", aim_test::takeoff(ac, ag, &params, *p));
            }
        }
        return None;
    }
    if args.ai_test {
        let assets = world::load_aircraft_with(&vfs, &fms, &args.aircraft, false)
            .unwrap_or_else(|e| fail(e));
        print!("{}", ai_landing_test(&assets));
        print!("{}", ai_takeoff_test(&assets));
        print!("{}", ai_test(assets.fm.clone()));
        println!("{}", land_test(assets.fm.clone()));
        println!("{}", circuit_test(assets.fm));
        return None;
    }
    let diff = difficulty::Difficulty(
        args.difficulty
            .unwrap_or(difficulty::Difficulty::normal().0),
    );
    difficulty::WORLD.store(diff.0, std::sync::atomic::Ordering::Relaxed);
    cockpit::REALISTIC_NAV.store(
        diff.has(difficulty::Flag::RealisticNavInstruments),
        std::sync::atomic::Ordering::Relaxed,
    );
    let mut start = Start::Default;
    let mut fuel = 1.0;
    let coop_mission = (args.host.is_some() && !dogfight) || args.coop_slot.is_some();
    let mission = args.mission.as_ref().map(|path| {
        let data = if std::path::Path::new(path).is_absolute() {
            std::fs::read(path).unwrap_or_else(|e| fail(e))
        } else {
            vfs.read(path).unwrap_or_else(|e| fail(e))
        };
        let mut m = il2_formats::mission::Mission::parse(&data);
        if !diff.has(difficulty::Flag::TakeoffLanding) {
            difficulty::air_start(&mut m);
        }
        // Co-op missions name no player flight: the host picks one (the first without).
        if coop_mission {
            if let Some(w) = args
                .coop_wing
                .clone()
                .or_else(|| m.player_wing.clone())
                .or_else(|| m.wings.first().map(|w| w.name.clone()))
            {
                if m.player_wing.as_deref() != Some(w.as_str()) {
                    m.player_num = 0;
                }
                m.player_wing = Some(w);
            }
        }
        // Co-op: the place the host gave us in the player's flight, or the host's own.
        if let Some(k) = args.coop_slot.or(args.coop_num) {
            m.player_num = k as u32;
        }
        m
    });
    let dogfight_start = match (&args.mission, &mission) {
        (Some(_), Some(m)) if m.player().is_none() => {
            args.map = format!("maps/{}", m.map);
            Some(
                net_conn
                    .as_mut()
                    .and_then(|n| n.own_start(&vfs, args.born))
                    .unwrap_or_else(|| fail("mission has no player flight")),
            )
        }
        _ => None,
    };
    // Tests: `IL2_NET_START=x,y,heading°` puts a dogfight start on the ground there instead.
    let dogfight_start = dogfight_start.map(|s| {
        let v: Vec<f64> = std::env::var("IL2_NET_START")
            .unwrap_or_default()
            .split(',')
            .filter_map(|t| t.trim().parse().ok())
            .collect();
        match v[..] {
            [x, y, h] => (x, y, h.to_radians()),
            _ => s,
        }
    });
    if let Some((x, y, heading)) = dogfight_start {
        eprintln!(
            "mission: dogfight from a born place at {x:.0} {y:.0}, heading {:.0}",
            heading.to_degrees()
        );
        start = Start::Takeoff { x, y, heading };
        // The pilot's fuel (the dogfight arming screen, `--fuel`).
        if let Some(f) = args.fuel {
            fuel = (f / 100.0).clamp(0.0, 1.0);
        }
    } else if let (Some(path), Some(m)) = (&args.mission, &mission) {
        let wing = m
            .player()
            .unwrap_or_else(|| fail("mission has no player flight"));
        args.map = format!("maps/{}", m.map);
        args.aircraft = args
            .force_aircraft
            .clone()
            .unwrap_or_else(|| wing.class.clone());
        fuel = wing.fuel_percent / 100.0;
        // `WEAPONSCONSTANT 1`: the mission's loadout and fuel, whatever was asked.
        let constant = vfs
            .read(path)
            .ok()
            .or_else(|| std::fs::read(path).ok())
            .map(|d| il2_formats::SectFile::parse(&d))
            .and_then(|s| {
                s.section_ci("MAIN")
                    .and_then(|m| m.get_ci("WEAPONSCONSTANT"))
                    .map(|v| v.trim() == "1")
            })
            .unwrap_or(false);
        if constant {
            args.loadout = None;
            args.fuel = None;
        }
        if let Some(f) = args.fuel {
            fuel = (f / 100.0).clamp(0.0, 1.0);
        }
        eprintln!(
            "mission: {} on {}, flight {} ({} x {})",
            path, m.map, wing.name, wing.planes, wing.class
        );
        let ends = world::load_runways(&vfs, &args.map);
        if let Some(w0) = wing.waypoints.first() {
            let ship = w0
                .target
                .clone()
                .filter(|(t, _)| t.ends_with("_Chief") && w0.kind.starts_with("TAKEOFF"));
            start = if let Some((chief, unit)) = ship {
                Start::Deck {
                    chief,
                    unit: unit as usize,
                    fallback: DVec3::new(w0.x, w0.y, 500.0),
                }
            } else if let Some(&(_, x, y, yaw)) = world::static_start(wing, m.player_num as usize) {
                // At the parked aircraft's place it starts in, to taxi out yourself.
                Start::Takeoff {
                    x,
                    y,
                    heading: -yaw.to_radians(),
                }
            } else if let Some((x, y, heading)) =
                world::formed_takeoff(&wing.waypoints, m.player_num as usize)
            {
                // A pair or line take-off: the player's place in it.
                Start::Takeoff { x, y, heading }
            } else if w0.kind.starts_with("TAKEOFF") {
                match world::takeoff_spot(&ends, w0.x, w0.y) {
                    // The player's place in the flight lines up as the AI's would (`spawn`):
                    // 40 m back per place, odd places 12 m aside.
                    Some((x, y, heading)) => {
                        let k = m.player_num as f64;
                        let back = 40.0 * k;
                        let side = if m.player_num % 2 == 1 { 12.0 } else { 0.0 };
                        let (fx, fy) = (heading.cos(), heading.sin());
                        Start::Takeoff {
                            x: x - fx * back - fy * side,
                            y: y - fy * back + fx * side,
                            heading,
                        }
                    }
                    None => Start::Air {
                        pos: DVec3::new(w0.x, w0.y, 500.0),
                        toward: DVec3::new(w0.x, w0.y + 1.0, 500.0),
                        speed: 100.0,
                    },
                }
            } else {
                let next = wing.waypoints.get(1).unwrap_or(w0);
                // The player's place in the formation, as the AI's (`traffic::spawn`): 40 m
                // back and 30 m right per place.
                let p0 = DVec3::new(w0.x, w0.y, w0.z.max(100.0));
                let dir = (DVec3::new(next.x, next.y, p0.z) - p0).normalize_or(DVec3::Y);
                let right = DVec3::new(dir.y, -dir.x, 0.0);
                let k = m.player_num as f64;
                let pos = p0 - dir * (40.0 * k) + right * (30.0 * k);
                Start::Air {
                    pos,
                    toward: pos
                        + (DVec3::new(next.x, next.y, next.z) - p0)
                        + DVec3::new(0.0, 1e-3, 0.0),
                    speed: (w0.speed / 3.6).max(60.0),
                }
            };
        }
    }
    if args.at.is_some() {
        start = Start::Default;
    }
    let arming = args
        .arming
        .as_deref()
        .and_then(arming::Arming::parse)
        .unwrap_or_else(|| arming::Arming::load(&pilots::pilot_dir()));
    // The player's aircraft wears its flight's markings and, with numbers on, its own number.
    let paint = mission
        .as_ref()
        .and_then(|m| Some((m.player()?, m.player_num)))
        .map(|(w, n)| {
            world::markings(
                &vfs,
                &fms,
                &args.aircraft,
                &w.name,
                n as usize,
                arming.number_on,
            )
        })
        .unwrap_or_default();
    // The pilot's custom skin for this type, chosen on the Arming screen.
    let skin = skins::for_class(&vfs, &args.aircraft);
    // And the pilot's face and nose art.
    let swap = faces::player_swap(
        &vfs,
        &il2_data::Classes::new(&vfs, &fms.keys),
        &args.aircraft,
        mission
            .as_ref()
            .and_then(|m| m.player())
            .map(|w| w.name.as_str()),
    );
    let player_country = mission
        .as_ref()
        .and_then(|m| m.player())
        .and_then(|w| world::country_of(&vfs, &w.name));
    let assets = world::load_aircraft_look(
        &vfs,
        &fms,
        &args.aircraft,
        true,
        &paint,
        skin.as_ref(),
        &swap,
        player_country.as_deref(),
    )
    .unwrap_or_else(|e| fail(e));
    let fmd_name = il2_data::Classes::new(&vfs, &fms.keys)
        .aircraft(&args.aircraft)
        .map(|c| c.flight_model)
        .unwrap_or_default();
    let mut field = world::load_heights(&vfs, &args.map).unwrap_or_else(|e| fail(e));

    let player_army = {
        let armies = traffic::armies(&vfs);
        mission
            .as_ref()
            .and_then(|m| m.player_wing.as_deref())
            .map_or(
                // Without a flight: a network pilot's side (`--army`), else blue.
                if net_conn.is_some() { args.army } else { 2 },
                |w| traffic::wing_army(&armies, w),
            )
    };
    // Over the original protocol the mission's statics stay (their deaths are shared), the
    // moving columns and the guns' fire do not.
    let original_mp = net_conn
        .as_ref()
        .is_some_and(|n| n.original_role().is_some());
    // Co-op hosted over the original protocol: the host's columns move and its guns fire, as
    // in single play (clients see the columns where the mission puts them).
    let original_coop_host = net_conn
        .as_ref()
        .is_some_and(|n| n.original_coop() && n.original_role() == Some(true));
    let mut columns = mission
        .as_ref()
        .filter(|m| {
            let any = !m.chiefs.is_empty() || ground::has_stationary_units(m);
            (original_mp && any) || (!args.no_ai && any)
        })
        .map(|m| {
            let mut g = ground::Ground::from_mission(
                &vfs,
                &fms,
                m,
                &field,
                &objects::season(&vfs, &args.map),
            );
            if original_mp && !original_coop_host {
                g.statics_only();
            }
            g
        });
    if args.play.is_some() {
        // Tracks bring their own deaths and respawns.
        if let Some(g) = columns.as_mut() {
            g.no_respawn();
        }
    }
    let units_in_ground = columns.is_some();
    let mut batteries = Vec::new();
    // Co-op clients: the host's guns do the shooting.
    if let Some(g) = columns
        .as_ref()
        .filter(|_| args.coop_slot.is_none() && (!original_mp || original_coop_host))
    {
        batteries = flak::batteries(&vfs, &fms, g);
        let n = batteries.len();
        batteries.extend(flak::ship_batteries(&vfs, &fms, g, n));
    }
    let mut traffic = mission.as_ref().filter(|_| !args.no_ai).map(|m| {
        // Co-op clients set the AI up as the host does (its place left out), so that the
        // aircraft are numbered alike.
        let host_view;
        let m = match args.coop_host_slot {
            Some(h) if args.coop_slot.is_some() => {
                host_view = il2_formats::mission::Mission {
                    player_num: h as u32,
                    player_wing: args
                        .coop_host_wing
                        .clone()
                        .or_else(|| m.player_wing.clone()),
                    ..m.clone()
                };
                &host_view
            }
            // A gunner flies none of the mission's aircraft: they are all there (its place's
            // as the host or a pilot flies it).
            _ if args.coop_gunner.is_some() => {
                host_view = il2_formats::mission::Mission {
                    player_num: 99,
                    ..m.clone()
                };
                &host_view
            }
            _ => m,
        };
        traffic::Traffic::from_mission(
            &vfs,
            &fms,
            m,
            &field,
            &world::load_runways(&vfs, &args.map),
            columns.as_ref(),
        )
    });
    if let (true, Some(n), Some(t)) = (coop, net_conn.as_mut(), traffic.as_mut()) {
        let me = mission.as_ref().map_or(0, |m| m.player_num as usize);
        if let Some(k) = args.coop_slot {
            n.coop_client();
            t.puppet = true;
            let own = mission
                .as_ref()
                .and_then(|m| m.player_wing.clone())
                .unwrap_or_default();
            if let Some(i) = t.coop_place_index(&own, k) {
                // We start where the mission puts our place (the AI's start for it).
                let p = &t.planes[i].sim;
                let f = p.ori * DVec3::X;
                start = match start {
                    Start::Takeoff { .. } => Start::Takeoff {
                        x: p.pos.x,
                        y: p.pos.y,
                        heading: f.y.atan2(f.x),
                    },
                    Start::Air { speed, .. } => Start::Air {
                        pos: p.pos,
                        toward: p.pos + f,
                        speed: p.vel.length().max(speed),
                    },
                    other => other,
                };
                t.player_queue_shift = None;
                // A gunner rides the aircraft as it is told (the host's AI or its pilot).
                if args.coop_gunner.is_none() {
                    t.coop_human(i, n.id);
                }
            }
        } else {
            // The places (`GUINetAircraft.createListItems`): red flights, then blue, each
            // aircraft of the flights that start at once, are not `OnlyAI` and have a cockpit.
            let data = args
                .mission
                .as_ref()
                .and_then(|p| {
                    if std::path::Path::new(p).is_absolute() {
                        std::fs::read(p).ok()
                    } else {
                        vfs.read(p).ok()
                    }
                })
                .unwrap_or_default();
            let mis = il2_formats::SectFile::parse(&data);
            let classes = il2_data::Classes::new(&vfs, &fms.keys);
            let armies = traffic::armies(&vfs);
            let own_wing = mission
                .as_ref()
                .and_then(|m| m.player_wing.clone())
                .unwrap_or_default();
            let mut list = Vec::new();
            let mut host_place = usize::MAX;
            for army in [1u8, 2] {
                for w in mission.iter().flat_map(|m| &m.wings) {
                    let num = |k: &str| {
                        mis.section_ci(&w.name)
                            .and_then(|s| s.get_ci(k))
                            .and_then(|v| v.trim().parse::<f64>().ok())
                            .unwrap_or(0.0)
                    };
                    if traffic::wing_army(&armies, &w.name) != army
                        || num("StartTime") > 0.0
                        || num("OnlyAI") == 1.0
                        || !classes.has_cockpit(&w.class)
                    {
                        continue;
                    }
                    for k in 0..w.planes.clamp(1, 4) as usize {
                        let ours = w.name == own_wing && k == me;
                        if !ours && t.coop_place_index(&w.name, k).is_none() {
                            continue;
                        }
                        if ours {
                            host_place = list.len();
                        }
                        list.push(net::Place {
                            wing: w.name.clone(),
                            slot: k,
                            class: w.class.clone(),
                            army,
                        });
                    }
                }
            }
            if host_place == usize::MAX {
                // Our own flight, whatever it is, is a place.
                host_place = list.len();
                if let Some(w) = mission.as_ref().and_then(|m| m.player()) {
                    list.push(net::Place {
                        wing: w.name.clone(),
                        slot: me,
                        class: w.class.clone(),
                        army: t.player_army,
                    });
                }
            }
            eprintln!(
                "net: co-op, {} places, ours {}",
                list.len(),
                list.get(host_place)
                    .map_or(String::new(), |p| format!("{}{}", p.wing, p.slot))
            );
            n.coop_host(list, host_place);
        }
    }
    if let Some(t) = traffic.as_mut() {
        t.reveal_player = args.mark_enemies;
    }

    if args.test && !matches!(start, Start::Takeoff { .. } | Start::Deck { .. }) {
        let fmd = fms.sect_file(&fmd_name).unwrap_or_else(|e| fail(e));
        let p = |k: &str| fmd.get("Params", k).unwrap_or("?").to_owned();
        for alt in [500.0, 3000.0, p("HofVmax").parse().unwrap_or(6000.0)] {
            let sim = world::spawn_airborne(assets.fm.clone(), &field, 0.0, 120.0);
            let (kmh, z) = level_flight_test(sim, alt);
            println!("level flight at {alt:5.0} m: {kmh:5.1} km/h (held {z:5.0} m)");
        }
        println!(
            "flight model reference: Vmax {} km/h at sea level, VmaxH {} km/h at {} m",
            p("Vmax"),
            p("VmaxH"),
            p("HofVmax")
        );
        println!(
            "{}",
            ditch_test(world::spawn_airborne(assets.fm.clone(), &field, 0.0, 0.0))
        );
        let (pitch, z, v) = parked_test(
            world::spawn_airborne(assets.fm.clone(), &field, 0.0, 0.0),
            assets.parked,
        );
        println!("parked on flat ground: pitch {pitch:.2} deg, origin {z:.3} m above ground, drift {v:.3} m/s (reference: Pitch {}, H {})",
            fmd.get("Gear", "Pitch").unwrap_or("?"), fmd.get("Gear", "H").unwrap_or("?"));
        println!(
            "{}",
            engine_test(world::spawn_airborne(assets.fm.clone(), &field, 0.0, 0.0))
        );
        return None;
    }

    let terrain = {
        let mut loader = il2_render::scene::Loader::new(&vfs);
        let t = loader.load_terrain(&args.map).unwrap_or_else(|e| fail(e));
        for w in &loader.warnings {
            eprintln!("warning: {w}");
        }
        t
    };
    world::set_water(&mut field, &terrain.types, &terrain.water);
    // Over the original protocol: the houses, statics and guns (with the water known: seaplane bases take no id) shared with the other machines.
    if let (Some(n), Some(path)) = (net_conn.as_mut(), args.mission.as_ref()) {
        if n.original_role().is_some() {
            if let Some(d) = vfs.read(path).ok().or_else(|| std::fs::read(path).ok()) {
                n.bind_ground(&vfs, &String::from_utf8_lossy(&d), columns.as_ref(), &field);
            }
        }
    }
    // Co-op over the original protocol: the mission's aircraft paired with ours by name.
    if let (Some(n), Some(t)) = (net_conn.as_mut(), traffic.as_ref()) {
        if n.original_coop() {
            n.coop_bind(|name| {
                let (w, k) = name.split_at(name.len().checked_sub(1)?);
                t.coop_place_index(w, k.parse().ok()?).map(|i| 1 + i as u32)
            });
        }
    }
    let t0 = Instant::now();
    let map_objects = {
        let statics_ini = objects::statics_ini(&vfs).unwrap_or_else(|e| fail(e));
        let mut b = objects::Builder::new(&vfs, &field, &objects::season(&vfs, &args.map));
        b.add_map(&vfs, &args.map, &statics_ini)
            .unwrap_or_else(|e| fail(e));
        if let Some(m) = &mission {
            mission_objects::add_mission(&mut b, &vfs, &fms, m, &statics_ini, units_in_ground);
        }
        let mut o = b.finish();
        if let Some(path) = &args.mission {
            let data = if std::path::Path::new(path).is_absolute() {
                std::fs::read(path).ok()
            } else {
                vfs.read(path).ok()
            };
            let saved = args.statics.as_ref().and_then(|p| std::fs::read(p).ok());
            if let Some(data) = data {
                load_saved_damage(
                    &mut o,
                    &il2_formats::SectFile::parse(&data),
                    saved.map(|d| il2_formats::SectFile::parse(&d)).as_ref(),
                );
            }
        }
        o
    };
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!("skipped classes: {:?}", map_objects.skipped);
    }
    eprintln!(
        "map objects: {} placed in {:.1} s ({} classes skipped)",
        map_objects.len(),
        t0.elapsed().as_secs_f64(),
        map_objects.skipped.len()
    );
    let (env, time_of_day, latitude) = {
        let ini = vfs
            .read(&args.map)
            .map(|d| il2_formats::SectFile::parse(&d))
            .unwrap_or_default();
        let wp = |k: &str| {
            ini.section_ci("WORLDPOS")
                .and_then(|s| s.get_ci(k))
                .and_then(|v| il2_formats::sectfile::atof(v.trim_start_matches(['=', ' '])))
        };
        let lat = wp("DECLIN").map_or(50.0, f64::from);
        let (month, day) = mission
            .as_ref()
            .and_then(|m| m.date)
            .unwrap_or((wp("MONTH").map_or(6, |m| m as u32), 15));
        let hours = args
            .time
            .or(mission.as_ref().map(|m| m.time_hours))
            .unwrap_or(12.0);
        (
            sky::environment(hours, sky::day_of_year(month, day), lat),
            hours,
            lat,
        )
    };
    if let Some(t) = traffic.as_mut() {
        t.set_latitude(latitude);
    }
    // The Setup's Video Options: forests from Land Detail's middle levels on.
    let video_setup = setup::Setup::load(&menu::data_dir());
    let forest =
        forest::Forest::load(&vfs, &args.map, &terrain.types).filter(|_| video_setup.forests());
    let roads = roads::Roads::load(&vfs, &args.map, &terrain.types, terrain.water);
    // Guns of the chosen loadout and their tracers.
    let guns = {
        let classes = il2_data::Classes::new(&vfs, &fms.keys);
        let loadout = args.loadout.clone().unwrap_or_else(|| {
            mission
                .as_ref()
                .and_then(|m| m.player())
                .map_or("default".to_owned(), |w| w.weapons.clone())
        });
        let mut armoury = weapons::Armoury::default();
        let w = classes.aircraft_weapons(&args.aircraft).unwrap_or_default();
        let mut guns = weapons::mount(&mut armoury, &classes, &w, &loadout, &assets.hook_frames);
        let mut stores = weapons::mount_stores(&classes, &w, &loadout, &assets.hook_frames);
        for s in &mut stores {
            if let Some((_, chunk)) = assets
                .hook_chunks
                .iter()
                .find(|(h, _)| h.eq_ignore_ascii_case(&s.hook))
            {
                s.place = weapons::Place::of_chunk(chunk);
            }
        }
        // The pilot's convergence and timers (`Aircraft.loadWeapons` for the player).
        let los = match classes
            .class_properties(&format!("com.maddox.il2.objects.{}", args.aircraft))
            .get("LOSElevation")
        {
            Some(il2_data::anim::Value::Num(v)) => *v,
            _ => 0.75,
        };
        weapons::converge(&mut guns, arming.mg as f64, arming.cannon as f64, los);
        // The mission's date (`Mission.getMissionDate`) for the fuzes in service.
        let mis_date = mission.as_ref().map_or(19_400_615, |m| {
            let (mo, d) = m.date.unwrap_or((6, 15));
            m.year * 10_000 + mo * 100 + d
        });
        for s in &mut stores {
            match s.trigger {
                2 => s.life = Some(arming.rocket_delay as f64),
                3 => {
                    s.delay = arming.bomb_delay as f64;
                    // The pilot's fuze (`selectFuzeAutomatically` with `UserCfg.fuzeType`).
                    if let Some((f, d)) =
                        weapons::select_fuze(&s.spec.fuzes, arming.fuze_type, s.delay, mis_date)
                    {
                        s.delay = match &f.el_az {
                            Some(tab) => tab[0].2,
                            None => d,
                        };
                        s.fuze = Some(f);
                    }
                }
                _ => {}
            }
        }
        eprintln!(
            "loadout {loadout}: {}",
            guns.iter()
                .map(|g| format!("{} ({})", g.spec.name, g.ammo))
                .chain(
                    stores
                        .iter()
                        .map(|s| format!("{} ({})", s.spec.name, s.count))
                )
                .collect::<Vec<_>>()
                .join(", ")
        );
        (guns, stores)
    };
    let (guns, stores) = guns;
    let mut assets = assets;
    let nav_zb = radio_nav::has_zb_receiver(
        &il2_data::Classes::new(&vfs, &fms.keys).lineage(&assets.class),
        player_country.as_deref().unwrap_or(""),
    );
    let nav_single = assets.fm.crew <= 1 || assets.fm.engines.len() <= 1;
    let plane_mesh = std::mem::take(&mut assets.mesh);
    let (h, pitch) = assets.parked;
    let mut sim = match start {
        Start::Takeoff { x, y, heading } => {
            // In the takeoff queue with the AI (`AirportStatic.setTakeoff`).
            let d = traffic
                .as_ref()
                .and_then(|t| t.player_queue_shift)
                .unwrap_or(0.0);
            let (x, y) = (x + d * heading.cos(), y + d * heading.sin());
            world::spawn_on_ground(assets.fm.clone(), &field, x, y, heading, h, pitch)
        }
        Start::Air { pos, toward, speed } => world::spawn_at(assets.fm.clone(), pos, toward, speed),
        Start::Deck {
            ref chief,
            unit,
            fallback,
        } => match columns.as_ref().and_then(|g| {
            let m = mission.as_ref()?;
            let slot = traffic::deck_slots(m)
                .get(&(m.player_wing.clone()?, m.player_num as usize))
                .map_or(0, |s| s.2);
            g.carrier_takeoff(chief, unit, slot, assets.fm.length, assets.fm.wingspan)
        }) {
            Some((at, heading, vel)) => {
                eprintln!("start: on the deck of {chief} at {at:.0?}");
                let mut sim = world::spawn_on_ground(
                    assets.fm.clone(),
                    &field,
                    at.x,
                    at.y,
                    heading,
                    h,
                    pitch,
                );
                sim.pos.z = at.z + h;
                sim.vel = vel;
                sim
            }
            None => {
                eprintln!("start: no carrier deck for {chief}; starting in the air");
                world::spawn_at(assets.fm.clone(), fallback, fallback + DVec3::Y, 100.0)
            }
        },
        Start::Default => {
            let mut sim = world::spawn_airborne(assets.fm.clone(), &field, args.agl, 110.0);
            if let Some([x, y]) = args
                .at
                .as_deref()
                .and_then(|a| <[f64; 2]>::try_from(a).ok())
            {
                sim.pos = DVec3::new(x, y, field.height_at(x, y) + args.agl);
            }
            if let Some(d) = args.dive {
                sim.ori *= glam::DQuat::from_rotation_y(d.to_radians());
                sim.vel = sim.ori * DVec3::new(sim.vel.length(), 0.0, 0.0);
            }
            sim
        }
    };
    sim.fuel *= fuel;
    // The I-16's gear is wound up and down by hand (`I_16.onAircraftLoaded`, the player's).
    if args.aircraft.starts_with("air.I_16") {
        sim.systems.hydraulics_dead = true;
    }
    // External fuel tanks, full (`FuelTank.fill`: 0.9 of the tank's mass is fuel).
    for s in stores.iter().filter(|s| s.spec.name.contains("FuelTank")) {
        for _ in 0..s.count.max(0) {
            sim.ext_tanks.push(0.9 * s.spec.mass);
            sim.ext_dry += 0.1 * s.spec.mass;
        }
    }
    if let Some(o) = &args.spawn_offset {
        sim.pos.x += o.first().copied().unwrap_or(0.0);
        sim.pos.y += o.get(1).copied().unwrap_or(0.0);
        let ground = field.height_at(sim.pos.x, sim.pos.y);
        sim.pos.z = sim.pos.z.max(ground + assets.parked.0);
    }
    sim.structure.twin_fin = assets.twin_fin;
    sim.systems.parachutes = mission
        .as_ref()
        .and_then(|m| m.player())
        .is_none_or(|w| w.parachute);
    // Full realism: the pilot sets the mixture (`--easy-engine`, or the difficulty without
    // complex engine management, leaves it to the engine).
    sim.complex_engine = !args.easy_engine && diff.has(difficulty::Flag::ComplexEManagement);
    sim.engine_overheat = diff.has(difficulty::Flag::EngineOverheat);
    sim.separate_start = diff.has(difficulty::Flag::SeparateEStart);
    sim.realistic_landings = diff.has(difficulty::Flag::RealisticLandings);
    sim.head_shake = diff.has(difficulty::Flag::HeadShake);
    sim.reliability = diff.has(difficulty::Flag::Reliability);
    sim.realism = il2_fm::sim::Realism {
        stalls: diff.has(difficulty::Flag::StallsSpins),
        torque: diff.has(difficulty::Flag::TorqueGyro),
        flutter: diff.has(difficulty::Flag::Flutter),
        g_limits: diff.has(difficulty::Flag::GLimits),
        blackouts: diff.has(difficulty::Flag::Blackouts),
    };
    // The mission's wind (`Mission.load`), felt with Wind & Turbulence on.
    let wind = mission
        .as_ref()
        .filter(|_| diff.has(difficulty::Flag::WindTurbulence))
        .map(|m| {
            let [dir, speed, gust, turb] = m.wind;
            il2_fm::wind::Wind::for_mission(
                &m.map,
                m.cloud_type,
                m.cloud_height,
                dir,
                speed,
                gust,
                turb,
            )
        });
    if let Some(class) = &args.enemy {
        let fwd = sim.ori * DVec3::X;
        let pos = sim.pos + fwd * 150.0;
        traffic = traffic::Traffic::single(&vfs, &fms, class, pos, pos + fwd, sim.vel.length());
    }
    if let Some(t) = traffic.as_mut() {
        t.set_complex_engines(diff.has(difficulty::Flag::ComplexEManagement));
    }
    let mut ai_specs = traffic.as_ref().map(|t| t.gun_specs()).unwrap_or_default();
    ai_specs.extend(batteries.iter().map(|b| b.spec()));
    let tracers = effects::Tracers::load(
        &vfs,
        guns.iter()
            .flat_map(|g| {
                g.spec
                    .bullets
                    .iter()
                    .filter_map(|b| b.trace_mesh.as_deref())
            })
            .chain(stores.iter().filter_map(|s| s.spec.mesh.as_deref()))
            .chain(
                ai_specs
                    .iter()
                    .flat_map(|g| g.bullets.iter().filter_map(|b| b.trace_mesh.as_deref())),
            ),
    );
    let effects =
        particles::Effects::load(&vfs, particles::known_effects().iter().map(String::as_str));
    let mut view = view::WorldView::new(map_objects, forest, roads, Some(tracers), effects);
    let t0 = std::time::Instant::now();
    view.paras = Some(paratroopers::Paratroopers::load(&vfs));
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!("paratroopers loaded in {:?}", t0.elapsed());
    }
    // Clouds (`Mission.doBegin`): only with the difficulty's Clouds.
    if diff.has(difficulty::Flag::Clouds) {
        if let Some(m) = mission.as_ref() {
            view.clouds = clouds::Clouds::load(&vfs, m.cloud_type, m.cloud_height);
        }
    }
    // The AI sees through them as they are drawn.
    if let (Some(t), Some(c)) = (traffic.as_mut(), view.clouds.as_ref()) {
        t.cloud_sky = Some(c.sky.clone());
    }
    let on_ground_start = matches!(start, Start::Takeoff { .. })
        || (matches!(start, Start::Deck { .. }) && sim.vel.length() < 30.0 && sim.pos.z < 100.0);
    let gear0 = if on_ground_start { 1.0 } else { 0.0 };
    sim.ct.gear = gear0;
    let throttle0 = if on_ground_start { 0.0 } else { 0.8 };
    sim.ct.throttle = throttle0;
    if args.test && on_ground_start {
        let trap = match (&start, &mut columns) {
            (Start::Deck { chief, .. }, Some(_)) if sim.ac.arrestor_hook.is_some() => {
                let mut fresh = ground::Ground::from_mission(
                    &vfs,
                    &fms,
                    mission.as_ref().unwrap(),
                    &field,
                    &objects::season(&vfs, &args.map),
                );
                let s2 = world::spawn_airborne(assets.fm.clone(), &field, 0.0, 0.0);
                let trap = trap_test(s2, &field, &mut fresh, chief, h);
                let mut fresh = ground::Ground::from_mission(
                    &vfs,
                    &fms,
                    mission.as_ref().unwrap(),
                    &field,
                    &objects::season(&vfs, &args.map),
                );
                let ai = carrier_ai_landing_test(assets.fm.clone(), &field, &mut fresh, chief);
                Some(format!("{trap}\n{ai}"))
            }
            _ => None,
        };
        println!("{}", takeoff_test(sim, &field, columns.as_mut()));
        if let Some(t) = trap {
            println!("{t}");
        }
        return None;
    }

    if let Some(out) = &args.screenshot {
        let mut inputs = Inputs {
            throttle: throttle0,
            gear: gear0,
            ..Default::default()
        };
        if let Some(h) = &args.hold {
            let g = |i: usize, d: f64| h.get(i).copied().unwrap_or(d);
            inputs.aileron = g(0, 0.0);
            inputs.elevator = g(1, 0.0);
            inputs.rudder = g(2, 0.0);
            inputs.flaps = g(3, 0.0);
            inputs.gear = g(4, gear0);
            inputs.airbrake = g(5, 0.0);
            inputs.canopy = g(6, 0.0);
            sim.ct = inputs;
            sim.ct.bay_door = g(7, 0.0);
            sim.bay_lever = g(7, 0.0) > 0.5;
        }
        let mut combat = Combat::new(guns, stores);
        let triggers = [args.fire, args.fire, args.fire, args.fire];
        let mut af = new_airframe(&assets);
        let mut trails = smoke::Trails::default();
        for c in args.damage.iter().flatten() {
            // `#tank0=5`, `#engine1=4`, `#oil0`: system states (diagnostics).
            if let Some(sys) = c.strip_prefix('#') {
                let (what, n) = sys.split_once('=').unwrap_or((sys, "1"));
                let n: u8 = n.parse().unwrap_or(1);
                let idx = |p: &str| what[p.len()..].parse::<usize>().unwrap_or(0);
                if what.starts_with("tank") {
                    sim.set_tank(idx("tank"), n);
                } else if what.starts_with("engine") {
                    sim.set_engine(idx("engine"), n);
                } else if what.starts_with("oil") {
                    sim.hit_oil(idx("oil"));
                }
                continue;
            }
            // `Chunk_D0=n`: n damage levels; plain `Chunk_D0`: a collision (four).
            match c.split_once('=') {
                Some((chunk, n)) => af.next_dmg_levels(&mut sim, n.parse().unwrap_or(1), chunk),
                None => af.collision(&mut sim, c),
            }
        }
        if let Some(b) = args.blast.as_deref().filter(|b| b.len() >= 4) {
            let at = DVec3::new(b[0], b[1], b[2]);
            for _ in 0..b.get(4).copied().unwrap_or(1.0) as usize {
                let n = view.objects.explode(at, b[3], 150.0, &mut combat.rng);
                eprintln!("blast at {at:.0?}: {n} destroyed");
            }
        }
        let mut tracker = objectives::Tracker::new(
            mission
                .as_ref()
                .map(|m| m.objectives.clone())
                .unwrap_or_default(),
            &view.objects,
        );
        let mut max_g = (0.0f64, 0.0f64);
        for _ in 0..(args.seconds / TICK) as usize {
            sim.tick(&inputs, &ground::Surface(&field, columns.as_ref()));
            let targets =
                build_targets(&sim, &assets, &af, traffic.as_ref(), columns.as_ref(), None);
            combat.step(&mut sim, &triggers, &field, &mut view, &targets);
            let jams = apply_aircraft_hits(&combat, &mut sim, &mut af, &assets, traffic.as_mut());
            weapons::jam(&mut combat.guns, &jams);
            aircraft_blasts(
                &mut combat,
                &targets,
                &mut sim,
                &mut af,
                &assets,
                traffic.as_mut(),
            );
            {
                let mut flying = traffic.as_ref().map(|t| t.contacts()).unwrap_or_default();
                if !sim.structure.destroyed {
                    flying.push((sim.pos, sim.vel, player_army));
                }
                if let Some(g) = columns.as_ref() {
                    flak::follow(&mut batteries, g);
                }
                let contacts = columns.as_ref().map(|g| g.contacts()).unwrap_or_default();
                let engaged = flak::step(
                    &mut batteries,
                    &flying,
                    &contacts,
                    &field,
                    TICK,
                    &mut combat.rng,
                    &mut combat.bullets,
                );
                if let Some(g) = columns.as_mut() {
                    for u in engaged {
                        g.alert(u);
                    }
                }
                let enemies: Vec<(DVec3, DVec3)> = flying
                    .iter()
                    .filter(|c| c.2 != player_army)
                    .map(|c| (c.0, c.1))
                    .collect();
                if !sim.structure.destroyed {
                    gunners::fire(
                        &mut combat.guns,
                        &[],
                        assets.turret_arcs.as_deref(),
                        sim.pos,
                        sim.ori,
                        sim.vel,
                        &enemies,
                        2,
                        TICK,
                        &mut combat.rng,
                        0,
                        &mut combat.bullets,
                    );
                }
            }
            airframe_step(&mut af, &mut sim, &field, &mut combat, &mut view);
            systems_step(
                &mut af,
                &mut sim,
                &assets,
                &mut view,
                &mut combat,
                &mut trails,
            );
            let army = traffic.as_ref().map_or(1, |t| t.player_army);
            credit_deaths(&mut combat.tally, traffic.as_mut(), columns.as_mut(), army);
            combat.count_impacts(columns.as_ref());
            if let Some(g) = columns.as_mut() {
                ground_hits(&mut combat, g, &mut view);
                g.step(&field, Some(&view.objects), TICK);
            }
            if let Some(t) = traffic.as_mut() {
                let firing = combat.guns.iter().any(|g| g.firing && g.trigger < 2);
                let (c, b) = traffic::looks(&sim.systems, firing);
                t.player_look = (c, b, firing);
                let pl = (sim.pos, sim.vel, t.player_army, !sim.structure.destroyed);
                t.step(
                    &field,
                    columns.as_ref(),
                    TICK,
                    pl,
                    &mut combat.rng,
                    &mut combat.bullets,
                    &mut combat.projectiles,
                );
                t.update_trails(&mut view.effects);
            }
            tracker.update(&sim, TICK);
            max_g = (max_g.0.max(sim.overload), max_g.1.min(sim.overload));
        }
        eprintln!(
            "load factor {:+.1} .. {:+.1} g (limit {:.1}, ultimate {:.1})",
            max_g.1, max_g.0, sim.structure.limit_load, sim.structure.ultimate_load
        );
        for m in af.messages.drain(..) {
            eprintln!("{m}");
        }
        if let Some(path) = &args.result {
            let army = traffic.as_ref().map_or(1, |t| t.player_army);
            credit_deaths(&mut combat.tally, traffic.as_mut(), columns.as_mut(), army);
            let met = tracker.judge(traffic.as_ref(), columns.as_ref(), &view.objects);
            let _ = std::fs::write(
                path,
                objectives::report(
                    &tracker,
                    &met,
                    sim.structure.destroyed,
                    args.seconds / 60.0,
                    !diff.has(difficulty::Flag::NoInstantSuccess),
                ) + &objectives::score_report(&tracker, &met, &combat.tally, &sim)
                    + &shots_report(&combat.shots, &sim)
                    + &flight_report(
                        traffic.as_ref(),
                        &combat.tally,
                        &sim,
                        args.mission.as_deref(),
                    )
                    + &bridges_report(&view.objects)
                    + &sides_report(traffic.as_ref(), columns.as_ref(), &sim),
            );
        }
        if let (Some(t), true) = (traffic.as_ref(), std::env::var_os("IL2_TRACE").is_some()) {
            eprint!("{}", t.report(&field));
        }
        let (w, h) = (1280, 720);
        let mut r = Renderer::headless(w, h);
        r.env = env;
        let (mut terrain, plane) = (r.upload_terrain(&terrain), r.upload(&plane_mesh));
        view.upload(&r);
        let (mut vp, mut eye) = chase_camera(&sim, &field, w as f32 / h as f32);
        if let Some(o) = &args.orbit {
            let fwd = sim.ori * DVec3::X;
            let heading = fwd.y.atan2(fwd.x);
            let (yaw, pitch, dist) = (
                heading + o[0].to_radians(),
                o.get(1).copied().unwrap_or(15.0).to_radians(),
                o.get(2).copied().unwrap_or(12.0),
            );
            eye = sim.pos
                + DVec3::new(
                    yaw.cos() * pitch.cos(),
                    yaw.sin() * pitch.cos(),
                    pitch.sin(),
                ) * dist;
            let view = DMat4::look_at_rh(DVec3::ZERO, sim.pos - eye, DVec3::Z);
            vp = Mat4::perspective_rh(45f32.to_radians(), w as f32 / h as f32, 0.2, 150_000.0)
                * view.as_mat4();
        }
        if let (Some(e), Some(t)) = (&args.eye, &args.target) {
            eye = DVec3::new(e[0], e[1], e[2]);
            let target = DVec3::new(t[0], t[1], t[2]);
            let view = DMat4::look_at_rh(DVec3::ZERO, target - eye, DVec3::Z);
            vp = Mat4::perspective_rh(45f32.to_radians(), w as f32 / h as f32, 0.2, 150_000.0)
                * view.as_mat4();
        }
        let mut fg_vp = None;
        let station = args.station.filter(|&n| n > 0);
        let station_info = station.and_then(|n| assets.stations.get(n - 1).map(|s| s.0.clone()));
        let chosen = match station {
            Some(n) => assets.stations.get_mut(n - 1).map(|s| &mut s.1),
            None => assets.cockpit.as_mut(),
        };
        let cockpit_gpu = match (&args.cockpit, chosen) {
            (Some(head), Some(cp)) => {
                let g = |i: usize| head.get(i).copied().unwrap_or(0.0).to_radians();
                if let Some(info) = station_info {
                    let a = args.gun_aim.clone().unwrap_or_default();
                    let a = (
                        a.first().copied().unwrap_or(0.0),
                        a.get(1).copied().unwrap_or(0.0),
                    );
                    let mut sight = bombsight::BombSight::default();
                    let ground = field.height_at(sim.pos.x, sim.pos.y);
                    sight.measure(sim.pos.z - ground, sim.vel.length() * 3.6);
                    sight.forward = args.sight_angle.map_or(sight.needed, f64::from);
                    cp.extra = sight.table();
                    let kept = if is_auxiliary(&info) {
                        a
                    } else {
                        cp.aim(a.0, a.1)
                    };
                    eprintln!("gun aim kept: {kept:?}");
                    for _ in 0..3 {
                        cp.pose(&sim, &gun_readings(&combat.guns), time_of_day, TICK);
                    }
                    if args.bomb_sight {
                        cp.set_sighting(true);
                        eprintln!(
                            "bomb sight: needed {:.1}° at {:.0} m, {:.0} km/h",
                            sight.needed, sight.altitude, sight.speed
                        );
                    }
                    cp.pose(&sim, &gun_readings(&combat.guns), time_of_day, TICK);
                    cp.pose(&sim, &gun_readings(&combat.guns), time_of_day, TICK);
                    let (frame, fov) = station_view(&info, cp, kept);
                    if std::env::var_os("IL2_TRACE").is_some() {
                        eprintln!(
                            "station {:?}: sight hook {}, sighting {}, fov {fov}, view {:?}",
                            info.kind,
                            cp.has_sight(),
                            cp.sighting,
                            frame.x_axis.truncate()
                        );
                    }
                    let (world, near, e) = station_camera(&sim, frame, w as f32 / h as f32, fov);
                    (vp, eye, fg_vp) = (world, e, Some(near));
                } else {
                    let (world, near, e) =
                        cockpit_camera(&sim, cp.eye, (g(0), g(1)), w as f32 / h as f32, None, 90.0);
                    (vp, eye, fg_vp) = (world, e, Some(near));
                }
                let c = r.upload(&cp.mesh.take().unwrap_or_default());
                r.set_transform(
                    &c,
                    DMat4::from_rotation_translation(sim.ori, sim.pos - eye).as_mat4(),
                );
                cp.reflect_airframe(af.chunk_states());
                // Let the needles settle.
                for _ in 0..60 {
                    cp.pose(&sim, &gun_readings(&combat.guns), time_of_day, TICK);
                }
                let nodes = cp.pose(&sim, &gun_readings(&combat.guns), time_of_day, TICK);
                let xf = DMat4::from_rotation_translation(sim.ori, sim.pos - eye).as_mat4();
                r.set_mirror(
                    cp.mirror
                        .as_ref()
                        .and_then(|m| m.view_proj(xf, &nodes, 150_000.0)),
                );
                r.set_nodes(&c, &nodes);
                if std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!("cockpit reads without values: {:?}", cp.missing());
                    eprintln!("cockpit soft error: {:?}", cp.soft_error());
                }
                Some(c)
            }
            (Some(_), None) => fail("this aircraft has no cockpit"),
            _ => None,
        };
        r.place_sea(&mut terrain, eye);
        place(&r, &terrain, &plane, &sim, eye);
        let mut posed = world::pose(&assets, &sim);
        af.apply(&mut posed, &sim);
        if fg_vp.is_some() {
            hide_crew(&mut posed, &assets.rig.names);
        }
        if std::env::var_os("IL2_TRACE").is_some() {
            let rest = assets.rig.pose(&[]);
            for (i, (a, b)) in posed.iter().zip(&rest).enumerate() {
                if !a.abs_diff_eq(*b, 1e-4) {
                    eprintln!("animated node {}", assets.rig.names[i]);
                }
            }
            eprintln!("ct: {:?}", sim.ct);
        }
        plane.set_cull(fg_vp.is_some() || std::env::var_os("IL2_CULL").is_some());
        r.set_nodes(&plane, &posed);
        eprintln!(
            "{} bullets in flight, {} effect particles",
            combat.bullets.len(),
            view.effects.count()
        );
        let mut hud = hud::Hud::new(&args.root.join("lib/fonts/LucidaSansRegular.ttf"));
        if let Some(a) = &hud.atlas {
            r.set_overlay_atlas(a);
        }
        r.set_overlay(hud.build(
            w as f32,
            h as f32,
            &hud_lines(&sim, &field),
            args.orbit.is_none() && args.eye.is_none() && args.cockpit.is_none(),
            0.0,
        ));
        if args.mark_enemies {
            let marks = enemy_marks(traffic.as_ref(), vp, eye, sim.pos, w as f32, h as f32);
            hud.enemy_markers(w as f32, h as f32, &marks);
            r.set_overlay(hud.finish());
        }
        let cockpit: Vec<&GpuMesh> = cockpit_gpu.iter().collect();
        let mut outside: Vec<&GpuMesh> = traffic
            .as_mut()
            .map(|t| t.prepare(&r, eye))
            .unwrap_or_default();
        if let Some(g) = columns.as_mut() {
            outside.extend(g.prepare(&r, eye));
        }
        outside.push(&plane);
        let fg = fg_vp.map(|m| (m, cockpit.as_slice()));
        let px = view
            .draw(
                &mut r,
                &field,
                &terrain,
                vp,
                eye,
                &outside,
                &combat.bullets,
                &combat.projectiles,
                fg,
                true,
            )
            .unwrap_or_default();
        image::save_buffer(out, &px, w, h, image::ExtendedColorType::Rgba8)
            .unwrap_or_else(|e| fail(e));
        return None;
    }
    let cockpit = assets.cockpit.take();
    let station_count = assets.stations.len();
    sim.structure.twin_fin = assets.twin_fin;
    let airframe = new_airframe(&assets);
    if let Some(t) = traffic.as_mut() {
        t.wind = wind.clone();
    }
    if let Ok(mut b) = weapons::BALLISTICS.write() {
        b.realistic = diff.has(difficulty::Flag::RealisticGunnery);
        b.fuzes = diff.has(difficulty::Flag::BombFuzes);
        b.fragile = diff.has(difficulty::Flag::FragileTorps);
        b.wind = wind.clone().filter(|_| b.realistic);
    }
    let mut game = Game {
        trails: smoke::Trails::default(),
        airframe,
        traffic,
        ground: columns,
        flak: batteries,
        player_army,
        mission: mission.clone(),
        wind: wind.clone(),
        wind_rng: weapons::Rng::new(0x3157),
        start_hour: time_of_day,
        hud_log: menu::properties_vfs(&vfs, "i18n/hud_log", &menu::language()),
        hud_log_on: video_setup.misc[setup::HUD_LOG],
        kill_info: video_setup.misc[setup::KILL_INFO],
        show_morse: video_setup.misc[setup::SHOW_MORSE],
        mission_info: video_setup.misc[setup::MISSION_INFO],
        mission_info_at: 0.0,
        orders_menu: None,
        order_set: Vec::new(),
        order_freq_enemy: false,
        drop_with_me: false,
        player_reg: None,
        radio_later: Vec::new(),
        deviate_next: 0.0,
        il2_family: il2_data::Classes::new(&vfs, &fms.keys)
            .lineage(&assets.class)
            .iter()
            .any(|c| c == "IL_2"),
        call_news: Default::default(),
        radio: radio::Radio::new(video_setup.misc[0]),
        hud_order: menu::properties_vfs(&vfs, "i18n/hud_order", &menu::language()),
        head_motion: head_shake::Head::default(),
        padlock: None,
        curves: curves::Curves::load(&pilots::pilot_dir()),
        curve_last: [0.0; 4],
        head_shake_on: diff.has(difficulty::Flag::HeadShake)
            || diff.has(difficulty::Flag::WindTurbulence),
        devicelink: devicelink::DeviceLink::open(&args.root, args.devicelink),
        recorder: args.record.as_ref().and_then(|p| {
            let options = record_options();
            track::Recorder::create(p, &options)
                .map_err(|e| eprintln!("record {}: {e}", p.display()))
                .ok()
        }),
        playback: playback_track.take().map(|track| Playback {
            track,
            idx: 0,
            t: 0.0,
            deaths: None,
            ship_msgs: Vec::new(),
            paths: Vec::new(),
        }),
        refly: net_conn
            .is_some()
            .then(|| Box::new((sim.clone(), guns.clone(), stores.clone()))),
        net: net_conn.take(),
        fms: il2_data::FlightModels::open(&vfs).unwrap_or_else(|e| fail(e)),
        ordnance_specs: std::collections::HashMap::new(),
        gun_specs: {
            let mut m = std::collections::HashMap::new();
            for g in guns
                .iter()
                .map(|g| g.spec.clone())
                .chain(ai_specs.iter().cloned())
            {
                m.insert(g.name.clone(), g);
            }
            m
        },
        clock: 0.0,
        time_scale: args.time_scale,
        captures: {
            let mut c = args.capture_at.clone();
            c.sort_by(f64::total_cmp);
            c
        },
        capture_prefix: args.capture_prefix.clone(),
        quit_after: args.quit_after,
        launched: Instant::now(),
        coop_start: args.coop_start,
        objectives: objectives::Tracker::new(
            mission
                .as_ref()
                .map(|m| m.objectives.clone())
                .unwrap_or_default(),
            &view.objects,
        ),
        dl_axes: [None; 3],
        dl_fire: [false; 4],
        plane_name: args.aircraft.clone(),
        inputs: Inputs {
            throttle: throttle0,
            gear: gear0,
            ..Default::default()
        },
        assets,
        sim,
        field,
        terrain_data: Some(terrain),
        plane_data: Some(plane_mesh),
        renderer: None,
        terrain: None,
        plane: None,
        cockpit_state: cockpit,
        time_of_day,
        cockpit: None,
        station: 0,
        station_aim: vec![(0.0, 0.0); station_count],
        station_gpu: Vec::new(),
        station_course: None,
        sight: bombsight::BombSight::default(),
        sight_release: false,
        autopilot: None,
        autopilot_on: false,
        player_out: false,
        own_manned: None,
        own_turret_rest: Vec::new(),
        next_mission: false,
        gunner_seat: args
            .coop_gunner
            .and_then(|c| Some((args.coop_wing.clone()?, args.coop_slot?, c))),
        gunner_turret: 0,
        ride_ids: Vec::new(),
        stabilizer: false,
        course_ap: false,
        heading_bug: 0.0,
        norden_turn: 0.0,
        norden_clutch: false,
        norden_clutched: 0.0,
        ap_rudder: 0.0,
        held_cmds: Vec::new(),
        padlock_forward: false,
        cockpit_hidden: false,
        muted: false,
        mouse_sens: setup::Setup::load(&menu::data_dir()).mouse_factor(),
        fov: 90.0,
        fly_cam: None,
        ord_view: false,
        static_cams: Vec::new(),
        static_view: None,
        setup_icon_types: setup::Setup::load(&menu::data_dir()).icon_types,
        draw_speed: 1,
        view_mirror: 2,
        head_up: false,
        pan_view: true,
        snaps: (0, 0, 0, 0),
        head_to: None,
        head_keys: [false; 6],
        net_stat: None,
        houses_seen: 0,
        remote_houses: Default::default(),
        rudder_full: 0,
        grab: false,
        last_grab: None,
        screenshot_type: setup::Setup::load(&menu::data_dir()).screenshot_type,
        stat_names: None,
        lean: [LEAN_DEFAULT, 0.0, 0.0],
        lean_to: [LEAN_DEFAULT, 0.0, 0.0],
        auto_autopilot: setup::Setup::load(&menu::data_dir()).auto_autopilot,
        status_panel: args.status_panel,
        g_blink: (0, 0.0),
        look: None,
        cockpit_dim: false,
        cockpit_light: false,
        reticle_brightness: 1.0,
        nav: radio_nav::Radio::default(),
        music: music::Player::new(setup::Setup::load(&menu::data_dir()).music_settings()),
        music_date: mission.as_ref().map_or((1940, 6, 15), |m| {
            let (mo, d) = m.date.unwrap_or((6, 15));
            (m.year as u32, mo, d)
        }),
        music_station: None,
        music_level: 1.0,
        music_air: 0,
        music_crashed: false,
        nav_decoys: Vec::new(),
        nav_tables: radio_nav::Tables::load(&il2_data::Classes::new(&vfs, &fms.keys)),
        nav_zb,
        nav_single,
        time_speed: 1.0,
        skip: None,
        player_para: None,
        in_cockpit: args.view_plane == 0,
        view_target: args.view_plane,
        exit_at_end: args.exit_at_end,
        head: (0.0, 0.0),
        view,
        env,
        combat: {
            let mut c = Combat::new(guns.clone(), stores.clone());
            c.arcade = !diff.has(difficulty::Flag::RealisticGunnery);
            c.tally.no_shared = !diff.has(difficulty::Flag::SharedKills);
            c.tally.historical = diff.has(difficulty::Flag::SharedKillsHistorical);
            c.tally.player_country = mission
                .as_ref()
                .and_then(|m| m.player())
                .and_then(|w| {
                    il2_data::markings::Regiment::load(
                        &vfs,
                        &w.name[..w.name.len().saturating_sub(2)],
                    )
                })
                .map(|r| r.country)
                .unwrap_or_default();
            c
        },
        collisions: Default::default(),
        audio: {
            let mut a = audio::Audio::start();
            let setup = setup::Setup::load(&menu::data_dir());
            a.volume = setup.volume();
            a.voice = setup.voice_volume();
            a.set_max_voices(setup.max_voices());
            a
        },
        hud: hud::Hud::new(&args.root.join("lib/fonts/LucidaSansRegular.ttf")),
        vfs: Arc::new(vfs),
        keys: HashSet::new(),
        subtitles: args
            .subtitles
            .as_deref()
            .filter(|_| video_setup.misc[setup::SUBTITLES])
            .and_then(|p| std::fs::read(p).ok())
            .map(|d| training::parse_msg(&d))
            .unwrap_or_default(),
        subtitle_next: 0,
        subtitle: None,
        bind: bindings::Bindings::load(&pilots::pilot_dir()),
        #[cfg(feature = "gamepad")]
        gilrs: Gilrs::new().ok(),
        joystick: {
            // `--joy-map` stands in for the saved axes.
            let over = args
                .joy_map
                .as_deref()
                .map(joystick::AxisMap::parse)
                .transpose()
                .unwrap_or_else(|e| fail(e))
                .map(|m| m.binds());
            joystick::Joystick::open().map(|(j, path)| {
                eprintln!("joystick: {path}");
                (j, over)
            })
        },
        axis_last: HashMap::new(),
        pad_mode: false,
        install: args.root.clone(),
        settings: None,
        settings_open: false,
        settings_input: Default::default(),
        settings_atlas: false,
        pending_page: None,
        settings_closed: false,
        map_pad: pad::Pad::new((1.0, 1.0), (0, 0), Vec::new()),
        right_down: false,
        pad_held: Vec::new(),
        mods: 0,
        combo_held: HashMap::new(),
        joy_buttons: [false; 32],
        joy_pov: None,
        trig_held: HashMap::new(),
        pad_fire: false,
        weapon: WeaponGroup::AllGuns,
        last: Instant::now(),
        acc: 0.0,
        orbit: args
            .orbit
            .as_ref()
            .filter(|o| o.len() >= 3)
            .map(|o| (o[0].to_radians(), o[1].to_radians(), o[2])),
        dragging: false,
        cursor: None,
        mouse_aim: false,
        aim: mouse_aim::Aim::new(DQuat::IDENTITY),
        assist: assist::Assist::new(!args.no_assist),
        // Icons over aircraft unless the difficulty forbids them; the dogfight always marks.
        mark_enemies: args.mark_enemies,
        aim_pilot: mouse_aim::AimPilot::new(
            mouse_aim::Params::default()
                .with_overrides(&std::env::var("IL2_AIM").unwrap_or_default()),
        ),
        aim_dist: 18.0,
        free_look: None,
        pad_free_look: false,
        manual: [false; 3],
        aim_script: args
            .aim_script
            .chunks_exact(3)
            .map(|c| (c[0], c[1].to_radians(), c[2].to_radians()))
            .collect(),
        focused: true,
        paused: false,
        pause_click: false,
        pause_labels: None,
        quit: false,
        resume: false,
        windowed: args.windowed,
        difficulty: diff,
        full: (0.0, Vec::new(), Vec::new()),
    };
    game.full = (
        game.sim.fuel,
        game.combat.guns.iter().map(|g| g.ammo).collect(),
        game.combat.stores.iter().map(|s| s.count).collect(),
    );
    game.airframe.invulnerable = !diff.has(difficulty::Flag::Vulnerability);
    if let Some(m) = mission.as_ref() {
        game.static_cams = m
            .static_cameras
            .iter()
            .map(|&(x, y, z, a)| (DVec3::new(x, y, z + game.field.height_at(x, y)), a))
            .collect();
    }
    game.hud.add_images(&gui::dialog_art(&game.vfs));
    // The far icons' pointer (`gui/game/hud/pointer.mat`): its grey levels are the alpha.
    if let Some(mut img) = game
        .vfs
        .read("gui/game/hud/pointer.tga")
        .ok()
        .and_then(|d| il2_render::scene::decode_image(&d, "pointer.tga").ok())
    {
        for px in img.rgba.chunks_mut(4) {
            let l = px[0].max(px[1]).max(px[2]);
            px.copy_from_slice(&[255, 255, 255, l.min(px[3])]);
        }
        game.hud.add_images(&[("pointer".to_owned(), img)]);
    }
    // The map pad: the map's picture, the route's icons and the aircraft icon.
    {
        let rel = args
            .map
            .strip_prefix("maps/")
            .or_else(|| args.map.strip_prefix("Maps/"))
            .unwrap_or(&args.map);
        let (world, img) = briefing::map_picture(&game.vfs, rel, 2048);
        let mut art: Vec<(String, il2_render::Image)> = Vec::new();
        let px = img.as_ref().map_or((0, 0), |i| (i.width, i.height));
        if let Some(i) = img {
            art.push(("map2d".into(), i));
        }
        let extra = [
            "plane",
            "runaway",
            "front1",
            "front2",
            "front3",
            "front4",
            "antiaircraft",
            "beacon",
            "beaconYG",
            "ILS",
            "RadioStation",
        ];
        for n in briefing::ICONS.iter().chain(extra.iter()) {
            if let Some(i) = briefing::icon_image(&game.vfs, n) {
                art.push((format!("i_{n}"), i));
            }
        }
        game.hud.add_images(&art);
        let route = mission
            .as_ref()
            .and_then(|m| {
                let w = m.player_wing.as_ref()?;
                m.wings.iter().find(|x| &x.name == w)
            })
            .map(|w| w.waypoints.clone())
            .unwrap_or_default();
        game.map_pad = pad::Pad::new(world, px, route);
        game.player_reg = mission
            .as_ref()
            .and_then(|m| m.player_wing.as_deref())
            .and_then(|w| {
                il2_data::markings::Regiment::load(&game.vfs, &w[..w.len().saturating_sub(2)])
            })
            .map(|r| (r.branch, r.country));
        let mis_path = args.mission.as_ref().map(|m| {
            let p = std::path::Path::new(m);
            if p.is_absolute() {
                m.clone()
            } else {
                args.root.join(p).display().to_string()
            }
        });
        game.map_pad.front = front_markers(mis_path.as_deref());
        game.map_pad.army = game.player_army;
        game.map_pad.targets = mission
            .as_ref()
            .map(|m| {
                briefing::targets(m)
                    .into_iter()
                    .map(|t| (briefing::ICONS[t.icon].to_owned(), t.x, t.y))
                    .collect()
            })
            .unwrap_or_default();
        game.map_pad.wp_labels = video_setup.misc[setup::MAP_WP_LABELS];
        // The radio beacons the player's side can use, with identifiers from the install.
        if let Some(m) = &mission {
            let ids = beacons::ids(&il2_data::Classes::new(&game.vfs, &fms.keys));
            let technics = game
                .vfs
                .read("com/maddox/il2/objects/technics.ini")
                .map(|d| il2_formats::SectFile::parse(&d))
                .unwrap_or_default();
            let classes = il2_data::Classes::new(&game.vfs, &fms.keys);
            game.map_pad.beacons =
                beacons::for_army(m, &technics, &ids, game.player_army, Some(&classes));
            game.nav_decoys = beacons::decoys(m, game.player_army);
        }
        game.hud.log_low = video_setup.misc[setup::LOW_INFO];
        // One airfield per group of runway ends within 3 km.
        let mut fields: Vec<(f64, f64)> = Vec::new();
        for r in world::load_runways(&game.vfs, &args.map) {
            let (x, y) = (r.x as f64, r.y as f64);
            if !fields.iter().any(|f| (f.0 - x).hypot(f.1 - y) < 3000.0) {
                fields.push((x, y));
            }
        }
        game.map_pad.airfields = fields;
    }
    game.pause_labels = Some(pause::Labels::load(&game.vfs));
    game.pad_mode = args.joy_map.is_none()
        && game
            .joystick
            .as_ref()
            .is_some_and(|(j, _)| j.info.kind == joystick::Kind::Gamepad);
    if game.pad_mode {
        eprintln!("gamepad: default scheme (README, \"Gamepad\")");
    }
    game.assist.agility = Some(mouse_aim::Agility::measure(&game.sim.ac));
    game.assist.rudder = args.assist_rudder;
    game.assist.complex_pref = game.sim.complex_engine;
    if args.mouse_aim {
        game.mouse_aim = true;
        game.aim = mouse_aim::Aim::new(game.sim.ori);
        game.aim_pilot.agility = Some(mouse_aim::Agility::measure(&game.sim.ac));
        game.in_cockpit = false;
    }
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
    let el = el.get_or_insert_with(|| EventLoop::new().expect("event loop"));
    el.run_app_on_demand(&mut game).expect("run");
    if let Some(r) = game.recorder.as_mut() {
        r.flush();
    }
    // The server went on to its next mission: we follow on the same connection.
    if game.next_mission {
        if let Some(next) = game
            .net
            .take()
            .and_then(|n| n.into_next(&game.vfs, &game.fms))
        {
            return Some(next);
        }
    }
    if let Some(n) = &mut game.net {
        if std::env::var_os("IL2_TRACE").is_some() {
            for r in &n.remotes {
                eprintln!("remote pilot {} ({}): {:.0?}", r.name, r.id, r.sim.pos);
            }
        }
        n.bye();
    }
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!(
            "end at {:.1} s: player {:.1?}, traffic {:?}",
            game.clock,
            game.sim.pos,
            game.traffic.as_ref().map(|t| t
                .planes
                .iter()
                .map(|p| (
                    p.sim.pos.x.round(),
                    p.sim.pos.y.round(),
                    p.sim.structure.destroyed
                ))
                .collect::<Vec<_>>())
        );
        if let Some(g) = &game.ground {
            for u in g.columns.iter().flat_map(|c| c.units.iter()) {
                eprintln!("  unit at {:.0?} alive {}", u.pos, u.alive);
            }
        }
        if let Some(pb) = &game.playback {
            if let Some(f) = pb.track.frames.iter().rev().find(|f| f.t <= pb.t) {
                eprintln!(
                    "track frame {:.2} s: player {:.1?}",
                    f.t,
                    f.aircraft.first().map(|a| a.pos)
                );
            }
        }
    }
    if let Some(path) = &args.result {
        credit_deaths(
            &mut game.combat.tally,
            game.traffic.as_mut(),
            game.ground.as_mut(),
            game.player_army,
        );
        let met = game.objectives.judge(
            game.traffic.as_ref(),
            game.ground.as_ref(),
            &game.view.objects,
        );
        let report =
            objectives::report(
                &game.objectives,
                &met,
                game.sim.structure.destroyed,
                game.clock / 60.0,
                !game.difficulty.has(difficulty::Flag::NoInstantSuccess),
            ) + &objectives::score_report(&game.objectives, &met, &game.combat.tally, &game.sim)
                + &shots_report(&game.combat.shots, &game.sim)
                + &flight_report(
                    game.traffic.as_ref(),
                    &game.combat.tally,
                    &game.sim,
                    args.mission.as_deref(),
                )
                + &bridges_report(&game.view.objects)
                + &sides_report(game.traffic.as_ref(), game.ground.as_ref(), &game.sim);
        if let Err(e) = std::fs::write(path, report) {
            eprintln!("result {}: {e}", path.display());
        }
    }
    None
}

/// Puts the bridges in the state the mission's `[Bridge]` and `[AddBridge]` sections, and the
/// `[AddBridge]` of `saved`, give, and the houses so by `[House]`/`[AddHouse]`
/// (`Statics.loadStateBridges`, `loadStateHouses`), then makes whole again the bridges
/// the mission is about: ground attack targets, bridges on columns' roads and bridge objectives
/// (`Mission.checkBridgesAndHouses`).
fn load_saved_damage(
    o: &mut objects::MapObjects,
    mis: &il2_formats::SectFile,
    saved: Option<&il2_formats::SectFile>,
) {
    use il2_formats::ascii_bits;
    let mut apply = |f: &il2_formats::SectFile, name: &str, add: bool| {
        if let Some(s) = f.section(name) {
            for (k, v) in &s.entries {
                let i = ascii_bits::decode_int(k) as usize;
                o.set_bridge_state(i, &ascii_bits::decode(v, 6 * v.len()), add);
            }
        }
    };
    apply(mis, "Bridge", false);
    apply(mis, "AddBridge", true);
    if let Some(s) = saved {
        apply(s, "AddBridge", true);
    }
    let mut houses = |f: &il2_formats::SectFile, name: &str, add: bool| {
        if let Some(s) = f.section(name) {
            for (k, v) in &s.entries {
                let key = ascii_bits::decode_int(k);
                o.set_house_state(key, &ascii_bits::decode(v, 6 * v.len()), add);
            }
        }
    };
    houses(mis, "House", false);
    houses(mis, "AddHouse", true);
    if let Some(s) = saved {
        houses(s, "AddHouse", true);
    }
    let named = |n: &str| {
        n.strip_prefix("Bridge")
            .and_then(|i| i.parse::<usize>().ok())
    };
    let mut whole = Vec::new();
    for s in &mis.sections {
        if s.name.ends_with("_Way") {
            for (k, v) in &s.entries {
                if k == "GATTACK" {
                    whole.extend(v.split_whitespace().nth(4).and_then(named));
                }
            }
        } else if s.name.ends_with("_Road") {
            // `x y width`: a negative width is `-(index + 1)` of the bridge the road crosses.
            for (_, v) in &s.entries {
                let w = v
                    .split_whitespace()
                    .nth(1)
                    .and_then(|w| w.parse::<f64>().ok());
                if let Some(w) = w.filter(|&w| w <= -1.0) {
                    whole.push((-w) as usize - 1);
                }
            }
        }
    }
    if let Some(t) = mis.section("Target") {
        for (k, v) in &t.entries {
            let line: Vec<&str> = std::iter::once(k.as_str())
                .chain(v.split_whitespace())
                .collect();
            if matches!(line.first(), Some(&"2" | &"7")) {
                whole.extend(line.get(9).copied().and_then(named));
            }
            // Destroy and defend ground: the houses in the area stand again.
            if matches!(line.first(), Some(&"1" | &"6")) {
                let num = |i: usize| line.get(i).and_then(|v| v.parse::<f64>().ok());
                if let (Some(x), Some(y)) = (num(5), num(6)) {
                    let r = num(7).unwrap_or(1000.0).clamp(50.0, 3000.0);
                    o.restore_houses(x, y, r);
                }
            }
        }
    }
    for i in whole {
        o.revive_bridge(i);
    }
}

/// The bridges with a part down and the house blocks with a house down, for the result:
/// `bridge <index> <segments>` and `house <block> <houses>` in the original's saved form
/// (`Statics.saveStateBridges`, `saveStateHouses`).
fn bridges_report(o: &objects::MapObjects) -> String {
    use il2_formats::ascii_bits;
    let bridges = o.bridge_states().into_iter().map(|(i, bits)| {
        format!(
            "bridge {} {}\n",
            ascii_bits::encode_int(i as u32),
            ascii_bits::encode(&bits)
        )
    });
    let houses = o.house_states().into_iter().map(|(k, bits)| {
        format!(
            "house {} {}\n",
            ascii_bits::encode_int(k),
            ascii_bits::encode(&bits)
        )
    });
    bridges.chain(houses).collect()
}

/// The player's shooting and fate for the Quick Mission Builder's statistics:
/// `shots <fired> <hit> <hit air> <bombs> <bombs hit> <rockets> <rockets hit>` and
/// `fate <dead> <bailed>` (`ScoreCounter.bPlayerDead`, `bPlayerParatrooper`).
fn shots_report(s: &[u32; 7], sim: &Sim) -> String {
    let dead = sim.systems.crew.first().is_some_and(|&w| w >= 100);
    format!(
        "shots {} {} {} {} {} {} {}\nfate {} {}\n",
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], dead as u8, sim.systems.bailing_out as u8
    )
}

/// The tracks a `[batch]` file lists, or `None` when `path` is not one.
fn track_batch(path: &std::path::Path) -> Option<Vec<String>> {
    let text = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&text);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if !lines.next()?.eq_ignore_ascii_case("[batch]") {
        return None;
    }
    Some(lines.map(str::to_owned).collect())
}

/// Plays a batch's tracks one after another, each in its own run of this program with the same
/// options; names resolve next to the batch file, ignoring case.
fn play_batch(batch: &std::path::Path, list: &[String]) {
    let dir = batch.parent().unwrap_or(std::path::Path::new("."));
    let files: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let exe = std::env::current_exe().unwrap_or_else(|_| "openil2".into());
    // This run's options, without the batch itself.
    let mut options = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--play" {
            it.next();
        } else if !a.starts_with("--play=") && a != "--exit-at-end" {
            options.push(a);
        }
    }
    for name in list {
        let Some(track) = files.iter().find(|f| {
            f.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        }) else {
            eprintln!("batch {}: {name} not found", batch.display());
            continue;
        };
        eprintln!("batch: playing {}", track.display());
        let status = std::process::Command::new(&exe)
            .args(&options)
            .arg("--play")
            .arg(track)
            .arg("--exit-at-end")
            .status();
        if let Err(e) = status {
            fail(format!("batch: {e}"));
        }
    }
}

fn bomb_test(
    vfs: &il2_vfs::Vfs,
    fms: &il2_data::FlightModels,
    class: &str,
    loadout: &str,
) -> String {
    use il2_formats::mission::Waypoint;
    let field = HeightField::from_raw(2, 2, &[0; 4]);
    let target = DVec3::new(8000.0, 0.0, 0.0);
    let wp = |kind: &str, x: f64| Waypoint {
        kind: kind.into(),
        x,
        y: 0.0,
        z: 1500.0,
        speed: 330.0,
        target: None,
        extra: Vec::new(),
    };
    let Some(mut t) = traffic::Traffic::with_route(
        vfs,
        fms,
        class,
        loadout,
        DVec3::new(0.0, 0.0, 1500.0),
        90.0,
        vec![wp("GATTACK", target.x), wp("NORMFLY", 30_000.0)],
    ) else {
        return "no aircraft\n".into();
    };
    let bombs: i32 = t.planes[0]
        .stores
        .iter()
        .filter(|s| s.trigger == 3)
        .map(|s| s.count)
        .sum();
    let mut out = format!("{class} with {loadout}: {bombs} bombs\n");
    let mut rng = weapons::Rng::new(7);
    let (mut bullets, mut projectiles) = (Vec::new(), Vec::new());
    let mut objects = objects::Builder::new(vfs, &field, "summer").finish();
    let mut time = 0.0;
    while time < 200.0 {
        t.step(
            &field,
            None,
            TICK,
            (DVec3::new(0.0, 0.0, -1000.0), DVec3::ZERO, 0, false),
            &mut rng,
            &mut bullets,
            &mut projectiles,
        );
        for (at, power, _, _) in
            weapons::fly(&mut projectiles, TICK, &field, &mut objects, &mut rng, None)
        {
            out += &format!(
                "t {time:5.1}  explosion {power:.1} kg at {:.0} {:.0}: {:.0} m from the target\n",
                at.x,
                at.y,
                (at - target).truncate().length()
            );
        }
        time += TICK;
    }
    out
}

/// The AI lands from 8 km out at 600 m, abeam the runway, on flat ground.
fn ai_landing_test(a: &world::AircraftAssets) -> String {
    let flat = |_: f64, _: f64| 0.0;
    let mut sim = Sim::new(
        a.fm.clone(),
        DVec3::new(-8000.0, 2000.0, 600.0),
        glam::DQuat::IDENTITY,
        80.0,
    );
    sim.ai = true;
    sim.ct.gear = 0.0;
    let mut pilot = ai::AiPilot::new(Vec::new(), 0, 0, 2);
    pilot.phase = ai::Phase::Landing {
        at: DVec3::ZERO,
        heading: 0.0,
    };
    let mut out = String::new();
    let mut t = 0.0;
    while t < 400.0 && pilot.phase != ai::Phase::Parked {
        let inputs = pilot.update(&sim, 0.0, &flat, TICK);
        sim.tick(&inputs, &flat);
        pilot.constrain(&mut sim, 0.0);
        t += TICK;
        let every = if std::env::var_os("IL2_TRACE").is_some() {
            2.0
        } else {
            10.0
        };
        if (t / TICK) as usize % (every / TICK) as usize == 0 {
            out += &format!(
                "land vz {:+.1} e {:+.2} thr {:.2} aoa {:+.1} pitch {:+.1}  ",
                sim.vel.z,
                inputs.elevator,
                inputs.throttle,
                sim.aoa,
                (sim.ori * DVec3::X).z.asin().to_degrees()
            );
            out += &format!(
                "land t {t:4.0}  pos {:6.0} {:6.0} {:5.0}  {:4.0} km/h  gear {:.1} flaps {:.1}{}{}\n",
                sim.pos.x, sim.pos.y, sim.pos.z, sim.vel.length() * 3.6, sim.ct.gear, sim.ct.flaps,
                if sim.on_ground { " ground" } else { "" },
                if sim.structure.destroyed { " DESTROYED" } else { "" }
            );
        }
    }
    out + &format!(
        "land: {:?} after {t:.0} s at {:.0} {:.0}{}\n",
        pilot.phase,
        sim.pos.x,
        sim.pos.y,
        if sim.structure.destroyed {
            " DESTROYED"
        } else {
            ""
        }
    )
}

/// The AI takes off from flat ground and climbs towards a waypoint 20 km ahead at 1500 m.
fn ai_takeoff_test(a: &world::AircraftAssets) -> String {
    use il2_formats::mission::Waypoint;
    let flat = |_: f64, _: f64| 0.0;
    let field = HeightField::from_raw(2, 2, &[0; 4]);
    let (h, pitch) = a.parked;
    let mut sim = world::spawn_on_ground(a.fm.clone(), &field, 0.0, 0.0, 0.0, h, pitch);
    sim.ai = true;
    let wp = |kind: &str, x: f64, z: f64| Waypoint {
        kind: kind.into(),
        x,
        y: 0.0,
        z,
        speed: 300.0,
        target: None,
        extra: Vec::new(),
    };
    let mut pilot = ai::AiPilot::new(
        vec![wp("TAKEOFF", 0.0, 0.0), wp("NORMFLY", 20_000.0, 1500.0)],
        0,
        0,
        2,
    );
    // The runtime's takeoff from a cold start: engines, clearance (nobody else here), the run.
    sim.set_engines_cold();
    pilot.phase = ai::Phase::Start;
    pilot.to_line = Some((glam::DVec2::ZERO, 0.0));
    let mut out = String::new();
    let mut t = 0.0;
    while t < 180.0 {
        let inputs = pilot.update(&sim, 0.0, &flat, TICK);
        if let Some(e) = pilot.start_engine.take() {
            sim.toggle_engine(e, true);
        }
        if pilot.to_request {
            pilot.to_cleared = true;
        }
        sim.tick(&inputs, &flat);
        pilot.constrain(&mut sim, 0.0);
        t += TICK;
        if (t / TICK) as usize % (4.0 / TICK) as usize == 0 {
            out += &format!(
                "t {t:4.0}  x {:6.0}  agl {:5.0}  {:4.0} km/h  pitch {:+5.1}  aoa {:+5.1}  elev {:+.2}  {:?}{}\n",
                sim.pos.x,
                sim.pos.z,
                sim.vel.length() * 3.6,
                (sim.ori * DVec3::X).z.asin().to_degrees(),
                sim.aoa,
                inputs.elevator,
                pilot.phase,
                if sim.on_ground { " ground" } else { "" }
            );
        }
    }
    out
}

/// The AI flies a 10 km square at 1500 m and 350 km/h over flat ground.
fn ai_test(ac: il2_fm::Aircraft) -> String {
    use il2_formats::mission::Waypoint;
    let flat = |_: f64, _: f64| 0.0;
    let mut sim = Sim::new(
        ac,
        DVec3::new(0.0, 0.0, 1000.0),
        glam::DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
        90.0,
    );
    sim.ai = true;
    sim.ct.gear = 0.0;
    let wp = |x: f64, y: f64| Waypoint {
        kind: "NORMFLY".into(),
        x,
        y,
        z: 1500.0,
        speed: 350.0,
        target: None,
        extra: Vec::new(),
    };
    let way = vec![
        wp(0.0, 10_000.0),
        wp(10_000.0, 10_000.0),
        wp(10_000.0, 0.0),
        wp(0.0, 0.0),
        wp(0.0, 10_000.0),
    ];
    let mut pilot = ai::AiPilot::new(way, 0, 0, 2);
    let mut out = String::new();
    let mut t = 0.0;
    while t < 400.0 {
        let inputs = pilot.update(&sim, 0.0, &flat, TICK);
        sim.tick(&inputs, &flat);
        pilot.constrain(&mut sim, 0.0);
        t += TICK;
        if (t / TICK) as usize % (20.0 / TICK) as usize == 0 {
            let fwd = sim.ori * DVec3::X;
            out += &format!(
                "t {t:5.0}  pos {:7.0} {:7.0} {:5.0}  {:4.0} km/h  hdg {:3.0}  bank {:+4.0}  wp {}\n",
                sim.pos.x,
                sim.pos.y,
                sim.pos.z,
                sim.vel.length() * 3.6,
                (90.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0),
                sim.bank_deg(),
                pilot.cur
            );
        }
    }
    out
}

/// The runtime's landing circuit on flat ground: the runway end at the origin facing west, so
/// the aircraft lands east; it starts on the downwind leg at the circuit's first point.
fn circuit_test(ac: il2_fm::Aircraft) -> String {
    let flat = |_: f64, _: f64| 0.0;
    let circuit = ai::land_way((0.0, 0.0, std::f64::consts::PI), "LANDING", &ac, &flat);
    let p0 = circuit[1].pos;
    let dir = (circuit[2].pos - p0).normalize();
    let mut sim = Sim::new(
        ac,
        p0,
        glam::DQuat::from_rotation_z(dir.y.atan2(dir.x)),
        circuit[1].speed,
    );
    sim.ai = true;
    sim.ct.gear = 0.0;
    let mut pilot = ai::AiPilot::new(Vec::new(), 0, 0, 2);
    let td = circuit[circuit.len() - 1].pos;
    pilot.circuit = circuit;
    pilot.phase = ai::Phase::Landing {
        at: td,
        heading: 0.0,
    };
    let (mut t, mut first, mut was_ground, mut max_vz, mut last_pt) = (0.0, None, false, 0.0f64, 0);
    while t < 600.0 && pilot.phase != ai::Phase::Parked && !sim.structure.destroyed {
        let inputs = pilot.update(&sim, 0.0, &flat, TICK);
        if std::mem::take(&mut pilot.feedback_due) {
            pilot.ct.gear = 1.0;
        }
        let vz = sim.vel.z;
        if pilot.rail {
            sim.ct = inputs;
            pilot.rail_step(&mut sim, 0.0, TICK);
        } else {
            sim.tick(&inputs, &flat);
        }
        pilot.constrain(&mut sim, 0.0);
        t += TICK;
        if pilot.lcur != last_pt && std::env::var_os("IL2_TRACE").is_some() {
            eprintln!(
                "  circuit t={t:5.1} point {} at {:.0} {:.0} {:.0}, v {:.0} km/h",
                pilot.lcur,
                sim.pos.x,
                sim.pos.y,
                sim.pos.z,
                sim.vel.length() * 3.6
            );
        }
        last_pt = pilot.lcur;
        if std::env::var_os("IL2_TRACE_CIRCUIT").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(33)
        {
            eprintln!(
                "    t={t:5.1} pt {} pos {:.0} {:.0} {:.0} v {:.0} vz {:+.1} pitch {:+.1} bank {:+.0} ct a{:+.2} e{:+.2} thr {:.2} rail {}",
                pilot.lcur, sim.pos.x, sim.pos.y, sim.pos.z, sim.vel.length() * 3.6, sim.vel.z,
                (sim.ori * DVec3::X).z.asin().to_degrees(), sim.bank_deg(),
                inputs.aileron, inputs.elevator, inputs.throttle, pilot.rail
            );
        }
        if sim.on_ground && !was_ground {
            max_vz = max_vz.max(-vz);
            first.get_or_insert((t, sim.pos.x, sim.pos.y, sim.vel.length() * 3.6));
        }
        was_ground = sim.on_ground;
    }
    let (t0, x0, y0, v0) = first.unwrap_or((f64::NAN, f64::NAN, f64::NAN, f64::NAN));
    format!(
        "circuit: touchdown at {x0:.0},{y0:.0} m ({v0:.0} km/h, {t0:.0} s, sink {max_vz:.1} m/s), {} at {:.0},{:.0} m{}",
        if pilot.phase == ai::Phase::Parked { "stopped" } else { "still moving" },
        sim.pos.x,
        sim.pos.y,
        if sim.structure.destroyed { ", DESTROYED" } else { "" }
    )
}

/// AI landing on flat ground: from the gate 5 km before the touchdown point at the origin
/// (landing east), 400 m up at 1.6·v_ref. Reports touchdowns, bounces and where it stopped.
fn land_test(ac: il2_fm::Aircraft) -> String {
    let flat = |_: f64, _: f64| 0.0;
    let vlift = (2.0 * ac.mass_empty * 9.81 / (1.225 * ac.wing_area.max(1.0) * 1.1)).sqrt();
    let vref = (1.25 / 0.87 * ac.vmin_flaps).max(vlift);
    let mut sim = Sim::new(
        ac,
        DVec3::new(-5000.0, 0.0, 400.0),
        glam::DQuat::IDENTITY,
        1.6 * vref,
    );
    sim.ai = true;
    sim.ct.gear = 0.0;
    let mut pilot = ai::AiPilot::new(Vec::new(), 0, 0, 2);
    pilot.phase = ai::Phase::Landing {
        at: DVec3::ZERO,
        heading: 0.0,
    };
    let (mut t, mut touchdowns, mut first, mut was_ground, mut max_bounce, mut max_vz) =
        (0.0, 0, None, false, 0.0f64, 0.0f64);
    let mut ground_h = 0.0;
    while t < 300.0 && pilot.phase != ai::Phase::Parked {
        let inputs = pilot.update(&sim, 0.0, &flat, TICK);
        let vz = sim.vel.z;
        sim.tick(&inputs, &flat);
        pilot.constrain(&mut sim, 0.0);
        t += TICK;
        if sim.on_ground && !was_ground {
            touchdowns += 1;
            max_vz = max_vz.max(-vz);
            first.get_or_insert((t, sim.pos.x, sim.vel.length() * 3.6));
            ground_h = sim.pos.z;
        }
        if first.is_some() && !sim.on_ground {
            max_bounce = max_bounce.max(sim.pos.z - ground_h);
        }
        was_ground = sim.on_ground;
        if std::env::var_os("IL2_TRACE").is_some()
            && ((t / TICK).round() as usize).is_multiple_of(16)
            && sim.pos.x > -800.0
        {
            eprintln!(
                "  land t={t:5.1} x={:6.0} z={:5.1} v={:4.0} vz={:+5.1} pitch={:+5.1} gnd={} el={:+.2} thr={:.2} wheels={} pts={}",
                sim.pos.x,
                sim.pos.z,
                sim.vel.length() * 3.6,
                sim.vel.z,
                (sim.ori * DVec3::X).z.asin().to_degrees(),
                sim.on_ground,
                inputs.elevator,
                inputs.throttle,
                sim.gear.wheels_on_ground,
                sim.gear.points_on_ground
            );
        }
    }
    let (t0, x0, v0) = first.unwrap_or((f64::NAN, f64::NAN, f64::NAN));
    format!(
        "landing: v_ref {:.0} km/h, touchdown at {x0:.0} m ({v0:.0} km/h, {t0:.0} s, sink {max_vz:.1} m/s), {touchdowns} ground contacts, bounced {max_bounce:.1} m, {} at {:.0} m{}",
        vref * 3.6,
        if pilot.phase == ai::Phase::Parked { "stopped" } else { "still moving" },
        sim.pos.x,
        if sim.structure.destroyed { ", DESTROYED" } else { "" }
    )
}

/// Cold start on the ground, then temperatures after 5 minutes of full power at 300 km/h and after
/// 5 minutes at 150 km/h with the radiator closed.
fn engine_test(mut sim: Sim) -> String {
    let flat = |_: f64, _: f64| 0.0;
    sim.set_engines_cold();
    sim.toggle_engines(true);
    let mut inputs = Inputs {
        throttle: 0.3,
        gear: 1.0,
        brakes: 1.0,
        ..Default::default()
    };
    let mut t = 0.0;
    while t < 30.0 && !sim.engines.iter().all(|e| e.running()) {
        sim.tick(&inputs, &flat);
        t += TICK;
    }
    let started = sim.engines.iter().all(|e| e.running());
    let e = &sim.engines[0];
    let mut out = format!(
        "cold start: {} after {t:.1} s, {:.0} rpm, oil {:.0} C",
        if started { "running" } else { "NOT running" },
        e.rpm(),
        e.t_oil_out
    );
    let hold = |sim: &mut Sim, inputs: &Inputs, speed: f64, secs: f64| {
        for _ in 0..(secs / TICK) as usize {
            let fwd = sim.ori * DVec3::X;
            sim.vel = fwd * speed;
            sim.pos.z = 1000.0;
            sim.tick(inputs, &flat);
        }
    };
    if started {
        inputs = Inputs {
            throttle: 1.0,
            ..Default::default()
        };
        sim.ori = glam::DQuat::IDENTITY;
        hold(&mut sim, &inputs, 300.0 / 3.6, 300.0);
        let e = &sim.engines[0];
        out += &format!(
            "; 5 min full power at 300 km/h: oil {:.0} C, water {:.0} C, radiator {:.2}",
            e.t_oil_out, e.t_water, e.radiator
        );
        sim.set_radiator(Some(0.0));
        hold(&mut sim, &inputs, 150.0 / 3.6, 300.0);
        let e = &sim.engines[0];
        out += &format!(
            "; 5 min at 150 km/h, radiator closed: oil {:.0} C, water {:.0} C, events {:?}",
            e.t_oil_out, e.t_water, e.events
        );
    }
    out
}

/// Level-speed check of every aircraft in `air.ini` against its flight model's `Vmax`/`VmaxH`.
fn survey(vfs: &il2_vfs::Vfs, fms: &il2_data::FlightModels) {
    let air = il2_formats::SectFile::parse(
        &vfs.read("com/maddox/il2/objects/air.ini")
            .unwrap_or_else(|e| fail(e)),
    );
    let mut seen = HashSet::new();
    let flat = HeightField::from_raw(2, 2, &[0; 4]);
    println!("class\tfmd\tV500\tVmax\tVH\tVmaxH\tHofVmax\tparked_pitch\tPitch\tafterburner\tboost");
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    for (_, v) in air
        .section_ci("AIR")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        let Some(class) = v.split_whitespace().next() else {
            continue;
        };
        if !seen.insert(class.to_owned()) {
            continue;
        }
        let assets = match world::load_aircraft(vfs, fms, class) {
            Ok(a) => a,
            Err(e) => {
                println!("{class}\tERROR {e}");
                continue;
            }
        };
        let fmd_name = classes
            .aircraft(class)
            .map(|c| c.flight_model)
            .unwrap_or_default();
        let fmd = fms.sect_file(&fmd_name).ok();
        let p = |k: &str| {
            fmd.as_ref()
                .and_then(|f| f.get("Params", k))
                .unwrap_or("?")
                .to_owned()
        };
        let hv: f64 = p("HofVmax").parse().unwrap_or(6000.0);
        let (v0, _) = level_flight_test(
            world::spawn_airborne(assets.fm.clone(), &flat, 0.0, 120.0),
            500.0,
        );
        let (vh, _) = level_flight_test(
            world::spawn_airborne(assets.fm.clone(), &flat, 0.0, 120.0),
            hv,
        );
        let (pitch, _, _) = parked_test(
            world::spawn_airborne(assets.fm.clone(), &flat, 0.0, 0.0),
            assets.parked,
        );
        let g = fmd
            .as_ref()
            .and_then(|f| f.get("Gear", "Pitch"))
            .unwrap_or("?")
            .to_owned();
        let e0 = assets.fm.engines.first();
        if std::env::var_os("IL2_ANIM").is_some() {
            for (ch, r) in classes.animation_report(class) {
                if let Err(why) = r {
                    eprintln!("anim {class} {ch:?}: {why}");
                }
            }
        }
        println!(
            "{class}\t{fmd_name}\t{v0:.0}\t{}\t{vh:.0}\t{}\t{hv:.0}\t{pitch:.1}\t{g}\t{}\t{}",
            p("Vmax"),
            p("VmaxH"),
            e0.map_or(-1, |e| e.afterburner),
            e0.map_or(0.0, |e| e.boost_factor)
        );
    }
}

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1)
}

#[cfg(test)]
mod engine_select_tests {
    use il2_fm::sim::{Inputs, Sim};

    /// A twin: only the selected engine follows the throttle, the sides follow the layout,
    /// and Separate Engine Start refuses to start both stopped engines at once.
    #[test]
    fn selection_and_separate_start() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let ac = crate::world::load_aircraft_with(&vfs, &fms, "air.A_20C", false)
            .unwrap()
            .fm;
        let mut sim = Sim::new(
            ac,
            glam::DVec3::new(0.0, 0.0, 1000.0),
            glam::DQuat::IDENTITY,
            100.0,
        );
        assert!(sim.multi_engine());
        assert_eq!(sim.engine_side(1), &[0]);
        assert_eq!(sim.engine_side(2), &[1]);
        sim.selected = vec![true, false];
        let flat = |_: f64, _: f64| 0.0;
        let i = Inputs {
            throttle: 0.8,
            ..Default::default()
        };
        sim.tick(&i, &flat);
        assert_eq!(sim.engine_throttle, vec![0.8, 0.0]);

        sim.set_engines_cold();
        sim.separate_start = true;
        sim.selected = vec![true, true];
        sim.toggle_engines(true);
        assert!(sim.engines.iter().all(|e| e.stage == 0));
        sim.selected = vec![true, false];
        sim.toggle_engines(true);
        assert!(sim.engines[0].stage > 0 && sim.engines[1].stage == 0);
    }

    /// Reliability: a running engine worked long enough fails one way or another.
    #[test]
    fn worn_engine_fails() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let ac = crate::world::load_aircraft_with(&vfs, &fms, "air.SPITFIRE9C", false)
            .unwrap()
            .fm;
        let mut sim = Sim::new(
            ac,
            glam::DVec3::new(0.0, 0.0, 1000.0),
            glam::DQuat::IDENTITY,
            100.0,
        );
        sim.engine_throttle = vec![1.0];
        let before = format!("{:?}", sim.engines[0].stage);
        let healthy = sim.engines[0].stage == 6;
        sim.wear(1.0e9);
        let e = &sim.engines[0];
        let changed = e.stage != 6
            || e.pitch_frozen
            || e.magnetos_ok.iter().any(|m| !m)
            || !e.events.is_empty()
            || sim.systems.oil.iter().any(|&o| o > 0);
        assert!(healthy && changed, "stage before {before}");
    }
}

#[cfg(test)]
mod coop_credit_tests {
    /// A co-op client's kill of a host AI aircraft goes to that client, the host's own share
    /// halved; a client's ground kill is announced, the host announces all.
    #[test]
    fn client_kills_go_to_the_client() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let pos = glam::DVec3::new(0.0, 0.0, 1000.0);
        let mut t = super::traffic::Traffic::single(
            &vfs,
            &fms,
            "air.LAGG_3SERIES29",
            pos,
            pos + glam::DVec3::X,
            100.0,
        )
        .unwrap();
        t.hit_by(0, 0);
        t.hit_by(0, super::traffic::REMOTE + 3);
        t.planes[0].sim.structure.destroyed = true;
        let mut tally = super::score::Tally::default();
        let news = super::credit_deaths(&mut tally, Some(&mut t), None, 2);
        assert_eq!(news.credits.len(), 1);
        let (to, c) = &news.credits[0];
        assert_eq!((*to, c.killer, c.assist, c.enemy), (3, true, 2, true));
        // The host assisted: half a kill.
        assert_eq!(tally.kills(), (0.5, 0));
        // The client's side of it.
        let mut client = super::score::Tally::default();
        client.credit(Some(c.entry), c.enemy, Some(0), Some(usize::MAX));
        assert_eq!(client.kills(), (0.5, 0));
    }
}

/// A `13`'s rounds loaded into the guns of trigger group `trigger`, in order (`_loadBullets`).
fn load_rounds(guns: &mut [weapons::Gun], trigger: i32, rounds: &[i16]) {
    for (g, &r) in guns.iter_mut().filter(|g| g.trigger == trigger).zip(rounds) {
        g.ammo = i32::from(r);
    }
}
