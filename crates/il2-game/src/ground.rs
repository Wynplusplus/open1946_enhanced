//! Ground and naval columns from a mission's `[Chiefs]` (`docs/behavior/ground.md`): units moving
//! along their road, drawn with shared meshes, destroyed by gunfire and blasts.

use glam::{DMat4, DQuat, DVec2, DVec3, Mat4, Vec3};
use il2_formats::map::HeightField;
use il2_formats::mission::{Mission, RoadPoint};
use il2_formats::ntrk_play::UnitKind;
use il2_formats::SectFile;
use il2_render::scene::Loader;
use il2_render::{GpuMesh, MeshData, Renderer};
use il2_vfs::Vfs;
use std::collections::HashMap;

/// First owner id of ground units in hit tests (`hitbox::Target::id`).
pub const ID_BASE: usize = 1_000_000;

struct UnitClass {
    /// Vehicles: the `technics.ini` section, and whether it is an artillery class (whose guns
    /// fire at aircraft unless its `PanzerType` is `Tank`).
    tech: Option<String>,
    artillery: bool,
    /// Vehicles: `BestSpace` (m) and whether it carries a gun (a `Predator`).
    best_space: f64,
    armed: bool,
    /// A tank (`TankGeneric`; else a car when it is a vehicle): its network pose carries the
    /// gun's angles.
    tank: bool,
    /// A train's wagon or locomotive (`Wagon`).
    train: bool,
    mesh: Option<MeshData>,
    gpu: Option<GpuMesh>,
    nodes: Vec<Mat4>,
    boxes: Vec<Option<(Vec3, Vec3)>>,
    /// Ships: the collision hulls per node (`CollisionObject`), for aircraft striking them.
    hulls: std::sync::Arc<Vec<Vec<crate::world::Hull>>>,
    /// Typical speed, m/s, and spacing in the column, m.
    speed: f64,
    spacing: f64,
    ship: bool,
    /// Armour, m (`PanzerBodyTop`; ships: none, they take blasts only).
    armour: f64,
    /// Proof against rifle-calibre rounds (`HITBY_MASK` −2: the thinnest plate over 15 mm,
    /// and all ships).
    armoured: bool,
    /// Flight deck of airport ships (carriers).
    deck: Option<crate::deck::Deck>,
    /// Ships: the parts of a big ship (`BigshipGeneric`), or the one strength of a small one
    /// (`ShipGeneric`), and the ship's speed (`Speed`, m/s) for the slowing from damage.
    parts: Vec<ShipPart>,
    strength: Option<Strength>,
    ship_speed: f64,
    /// Its score entry (`ScoreRegister`).
    score: Option<(i32, f64, f64)>,
    /// The target kinds it counts as (`TGT_*`: its `TgtTank`, `TgtFlak`, … interfaces).
    tgt: u8,
}

/// The `[RespawnTime]` kind of a static's class (`Mission::respawn` index): big ships 0, small
/// ships 1, balloons 2, guns 3, searchlights 4 (the classes that call `Mission.respawnTime`).
fn respawn_kind(class: &str, big_ship: bool) -> Option<usize> {
    let c = class.to_ascii_lowercase();
    if c.starts_with("ships.") {
        Some(if big_ship { 0 } else { 1 })
    } else if c.starts_with("vehicles.aeronautics.") {
        Some(2)
    } else if c.starts_with("vehicles.artillery.") {
        Some(3)
    } else if c.starts_with("vehicles.lights.") {
        Some(4)
    } else {
        None
    }
}

/// Ground target kinds (the `Tgt*` interfaces) for the radio's Ground Targets orders.
pub const TGT_TANK: u8 = 1;
pub const TGT_FLAK: u8 = 2;
pub const TGT_VEHICLE: u8 = 4;
pub const TGT_TRAIN: u8 = 8;
pub const TGT_SHIP: u8 = 16;

/// The target kinds of a class's interfaces.
pub fn target_kinds(interfaces: &[String]) -> u8 {
    interfaces.iter().fold(0, |k, i| {
        k | match i.as_str() {
            "TgtTank" => TGT_TANK,
            "TgtFlak" => TGT_FLAK,
            "TgtVehicle" => TGT_VEHICLE,
            "TgtTrain" => TGT_TRAIN,
            "TgtShip" => TGT_SHIP,
            _ => 0,
        }
    })
}

/// `StrengthProperties`: a shot's least energy (J) and the energy that does full damage, and the
/// same in kg TNT for a blast on the part and one near it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    pub shot_min: f64,
    pub shot_max: f64,
    pub hit_min: f64,
    pub hit_max: f64,
    pub near_min: f64,
    pub near_max: f64,
}

/// The energy a round of each calibre carries (`caliber2energy`): calibre m, J.
const CALIBER_ENERGY: [(f64, f64); 11] = [
    (0.004, 511.22504),
    (0.00762, 2453.8801),
    (0.0127, 10140.0),
    (0.02, 23400.0),
    (0.03, 75599.99),
    (0.037, 131400.0),
    (0.045, 252000.0),
    (0.05, 369000.0),
    (0.075, 1224000.0),
    (0.1, 3295500.0),
    (0.203, 5120000.0),
];

/// `StrengthProperties.read`: the six numbers from section `sect`, else from `base`
/// (`strengthBasedOnThisSection`); all must be there and the calibre one of the table's.
pub fn read_strength(ini: &SectFile, base: Option<&str>, sect: &str) -> Option<Strength> {
    let keys = [
        "MinShotCaliber",
        "NumShots",
        "MinHitExplTNT",
        "NumHitExpl",
        "MinNearExplTNT",
        "NumNearExpl",
    ];
    let mut v = [None; 6];
    for sec in base.into_iter().chain(std::iter::once(sect)) {
        let Some(sx) = ini.section(sec) else { continue };
        for (i, k) in keys.iter().enumerate() {
            if let Some(x) = sx.get(k).and_then(il2_formats::sectfile::atof) {
                v[i] = Some(x as f64);
            }
        }
    }
    let [cal, n_shots, hit, n_hit, near, n_near] = v.map(|x| x);
    let (cal, n_shots, hit, n_hit, near, n_near) = (cal?, n_shots?, hit?, n_hit?, near?, n_near?);
    let shot_min = CALIBER_ENERGY
        .iter()
        .find(|(c, _)| (c - cal).abs() < 1e-6)?
        .1;
    Some(Strength {
        shot_min,
        shot_max: shot_min * n_shots,
        hit_min: hit,
        hit_max: hit * n_hit,
        near_min: near,
        near_max: near * n_near,
    })
}

/// A part of a big ship (`ShipPartProperties`): its chunks (`BaseChunk`, then any
/// `AdditionalCollisionChunk`), its centre and radius in the ship's frame, strength, and for a
/// vital part (`Vital`) how its loss settles the ship: depth (m), pitch and roll (°) and over
/// how long (s).
#[derive(Clone, Debug)]
struct ShipPart {
    nodes: Vec<usize>,
    hull: bool,
    offs: DVec3,
    r: f64,
    stre: Strength,
    vital: Option<[f64; 4]>,
    gun: Option<PartGun>,
}

/// A gun on a ship part (`gunBasedOnThisSection`): the gun section, its head chunk's place in
/// the ship's frame and the part's own yaw limits, if any. `TrackingOnly` guns (directors)
/// carry none.
#[derive(Clone, Debug)]
pub struct PartGun {
    pub section: String,
    pub head: DVec3,
    pub yaw: Option<(f64, f64)>,
}

/// How a ship lies in the water: sunk by `depth` m, pitched and rolled (°).
#[derive(Clone, Copy, Debug, Default)]
struct Body {
    depth: f64,
    pitch: f64,
    roll: f64,
}

#[derive(Clone, Debug, Default)]
struct ShipState {
    /// Per part: damage (0..1), state (0 whole, 1 damaged, 2 destroyed), hit from the right.
    parts: Vec<(f64, u8, bool)>,
    /// Small ships: life left.
    life: f64,
    /// The settling under way: from `b0` at `t0` to `b1` at `t1` (s of the ground clock),
    /// then on down to `sink_depth` at `t_stop`.
    b0: Body,
    b1: Body,
    t0: f64,
    t1: f64,
    sink_depth: Option<f64>,
    t_stop: f64,
    /// Dying: the sinking still to be worked out (needs the sea depth).
    dying: bool,
    /// The speed it can still make, m/s (`CURRSPEED`).
    speed_cap: Option<f64>,
    /// A network mirror's part damage still to report to the master (`80`): part, damage,
    /// hit from the right. Kept only when `record` is set.
    net_dmg: Vec<(usize, f64, bool)>,
    record: bool,
}

/// A big ship as the network tells it (`BigshipGeneric`, docs/network/relay.md "Big ships").
#[derive(Clone, Debug, PartialEq)]
pub struct BigShipNet {
    /// The speed it is down to, m/s rounded (0…126), or 127 at full speed.
    pub speed: u8,
    /// The parts' states (0 whole, 1 damaged, 2 destroyed), four to a byte.
    pub states: Vec<u8>,
    /// Where it settles to: depth (m), pitch and roll (°); with the settling's start and end
    /// on the ground clock (s).
    pub b1: [f64; 3],
    pub t0: f64,
    pub t1: f64,
    /// Sinking: the depth it goes down to, and when it gets there (s).
    pub dying: bool,
    pub sink: f64,
    pub t_stop: f64,
    /// The ground clock now (s).
    pub clock: f64,
}

pub struct Unit {
    class: usize,
    pub alive: bool,
    pub pos: DVec3,
    pub yaw: f64,
    /// World velocity over the last step, m/s.
    pub vel: DVec3,
    /// Turn rate over the last step, rad/s (counter-clockwise).
    pub yaw_rate: f64,
    gpu: Option<GpuMesh>,
    ship: ShipState,
    /// Who last damaged it (0 the player, 1 + n AI aircraft n), and whether its death has
    /// been credited.
    hit_by: Option<usize>,
    credited: bool,
    /// Dogfights: the ground clock (s) at which it comes back after being destroyed.
    respawn_at: Option<f64>,
}

pub struct Column {
    pub name: String,
    pub army: u8,
    road: Vec<RoadPoint>,
    /// Distance travelled along the road by the head of the column, m.
    s: f64,
    waited: Vec<bool>,
    wait_left: f64,
    pub units: Vec<Unit>,
    /// A mission's `[NStationary]` object: one unit that never moves.
    pub fixed: bool,
    /// Dogfights: seconds before a destroyed static comes back (`Mission.respawnTime` of its
    /// kind); none in other missions and for vehicles that are not guns, lights or balloons.
    respawn: Option<f64>,
    /// Seconds left in the spread-out formation an enemy brought on (`curState` 1), and how
    /// far the units have spread into it (0 single file … 1).
    alert: f64,
    spread: f64,
    /// Making way for another column (`curState` 2): which edge of the road it keeps to, the
    /// seconds left, and whether it then stops (`curState` 3) for the seconds in `halt`.
    pass: Option<Pass>,
    halt: f64,
    /// How far the units have moved to a road edge: −1 right … 1 left.
    edge: f64,
    /// Bridges on the road: road distance of the first and last bridge point, the bridge the
    /// road names and the points themselves; the map bridge it resolves to (`None` until known,
    /// `Some(None)` if no bridge lies there).
    bridges: Vec<RoadBridge>,
}

#[derive(Clone, Copy, Debug)]
struct Pass {
    right: bool,
    left: f64,
    brake: bool,
}

#[derive(Clone, Debug)]
struct RoadBridge {
    a: f64,
    e: f64,
    named: usize,
    pa: DVec2,
    pe: DVec2,
    map: Option<Option<usize>>,
}

/// The map's bridges as columns use them (`objects::MapObjects`).
pub trait Bridges {
    /// The deck of bridge `b` at `p`: its height, and whether that part of it is down.
    fn deck(&self, b: usize, p: DVec2) -> Option<(f64, bool)>;
    /// Whether some part of bridge `b` is down.
    fn down(&self, b: usize) -> bool;
    /// The bridge whose ends lie within `r` m of `p` and `q`, `prefer` first.
    fn between(&self, p: DVec2, q: DVec2, r: f64, prefer: usize) -> Option<usize>;
}

/// Bridge crossings of a road (`RoadPath`): two points in a row whose width is negative,
/// `-(index + 1)` of the map's bridge.
fn road_bridges(road: &[RoadPoint]) -> Vec<RoadBridge> {
    let mut out = Vec::new();
    let mut acc = 0.0;
    let mut open: Option<(f64, usize, DVec2)> = None;
    for k in 0..road.len() {
        if k > 0 {
            acc += dist(&road[k - 1], &road[k]);
        }
        let w = road[k].width;
        let p = DVec2::new(road[k].x, road[k].y);
        if w < 0.0 && w == w.trunc() {
            let idx = (-w) as usize - 1;
            match open.take() {
                Some((a, named, pa)) => out.push(RoadBridge {
                    a,
                    e: acc,
                    named,
                    pa,
                    pe: p,
                    map: None,
                }),
                None => open = Some((acc, idx, p)),
            }
        }
    }
    out
}

/// A ground unit a track destroys: a known unit, or the vehicle nearest a place.
#[derive(Clone, Copy, Debug)]
pub enum Victim {
    Unit(usize, usize),
    Near(DVec3),
}

pub struct Ground {
    classes: Vec<UnitClass>,
    pub columns: Vec<Column>,
    /// Seconds since the start (ships settling and sinking).
    clock: f64,
    /// `MAIN ShipHP`: big ships' hit points scale (`bigShipHpDiv` = 1/ShipHP).
    hp_div: f64,
    /// The units the original makes for the mission's chiefs and `[NStationary]`, in creation
    /// order (`Mission.actors` after the aircraft): kind, and this column and unit if made.
    pub actors: Vec<(UnitKind, Option<(usize, usize)>)>,
    /// Units on recorded paths (track playback): column, unit, (clock s, x, y) points.
    paths: Vec<(usize, usize, Vec<(f64, glam::DVec2)>)>,
    /// The mission's `CloudType`: how far big ships rock.
    cloud_type: i32,
    /// The arrestor cable (`3DO/Arms/ArrestorCable/mono.sim`, one metre along x), its GPU
    /// copy and the instances drawn.
    cable: Option<MeshData>,
    cable_gpu: Option<GpuMesh>,
    cable_inst: Vec<GpuMesh>,
    cable_nodes: Vec<Mat4>,
    /// Wires caught this frame: wire ends and the hook holding it.
    pub caught: Vec<(DVec3, DVec3, DVec3)>,
}

/// The terrain as the flight model feels it: heights, open water and the ships' decks.
pub struct Surface<'a>(pub &'a HeightField, pub Option<&'a Ground>);

impl il2_fm::gear::Ground for Surface<'_> {
    fn height(&self, x: f64, y: f64) -> f64 {
        self.0.height_at(x, y)
    }
    fn is_water(&self, x: f64, y: f64) -> bool {
        self.0.is_water(x, y)
    }
    fn deck(&self, x: f64, y: f64, z: f64) -> Option<(f64, DVec3)> {
        self.1?.deck_at(DVec3::new(x, y, z))
    }
    fn wires(&self, x: f64, y: f64) -> Vec<(DVec3, DVec3)> {
        self.1.map_or_else(Vec::new, |g| {
            g.wires_near(DVec3::new(x, y, 0.0))
                .into_iter()
                .map(|(a, b, _)| (a, b))
                .collect()
        })
    }
}

/// `[NStationary]` classes that become fixed ground units (vehicles, guns, ships).
/// What a track's messages would show a mission unit of `class` to be.
fn actor_kind(class: &str) -> UnitKind {
    let c = class.trim_start_matches("com.maddox.il2.objects.");
    if c.starts_with("ships.") {
        UnitKind::Ship
    } else if c.starts_with("vehicles.artillery.") {
        UnitKind::Gun
    } else if c.starts_with("vehicles.cars.") || c.starts_with("vehicles.tanks.") {
        UnitKind::Vehicle
    } else if c.starts_with("vehicles.stationary.") || c.starts_with("vehicles.planes.") {
        UnitKind::Static
    } else {
        UnitKind::Unknown
    }
}

pub fn stationary_unit(class: &str) -> bool {
    matches!(
        class.split('$').next().unwrap_or(""),
        "vehicles.stationary.Stationary" | "vehicles.artillery.Artillery" | "ships.Ship"
    )
}

/// Whether a mission places any fixed ground units.
pub fn has_stationary_units(m: &Mission) -> bool {
    m.stationary.iter().any(|s| stationary_unit(&s.class))
}

fn ini(vfs: &Vfs, p: &str) -> SectFile {
    vfs.read(p).map(|d| SectFile::parse(&d)).unwrap_or_default()
}

impl Ground {
    pub fn from_mission(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        m: &Mission,
        field: &HeightField,
        season: &str,
    ) -> Ground {
        let chief_ini = ini(vfs, "com/maddox/il2/objects/chief.ini");
        let technics = ini(vfs, "com/maddox/il2/objects/technics.ini");
        let ships = ini(vfs, "com/maddox/il2/objects/ships.ini");
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let score_db = crate::score::ScoreDb::new(&classes_db);
        let mesh_key = match season {
            "winter" => "MeshWinter",
            "desert" => "MeshDesert",
            _ => "MeshSummer",
        };
        let mut g = Ground {
            classes: Vec::new(),
            columns: Vec::new(),
            clock: 0.0,
            hp_div: 1.0 / m.ship_hp,
            actors: Vec::new(),
            paths: Vec::new(),
            cloud_type: m.cloud_type,
            cable: None,
            cable_gpu: None,
            cable_inst: Vec::new(),
            cable_nodes: Vec::new(),
            caught: Vec::new(),
        };
        let mut by_name: HashMap<String, Option<usize>> = HashMap::new();
        let mut skipped = 0;
        for c in &m.chiefs {
            let Some(sect) = chief_ini.section(&c.kind) else {
                skipped += 1;
                continue;
            };
            let mut units = Vec::new();
            let first = g.actors.len();
            for (class, _) in &sect.entries {
                let class = class.trim().to_owned();
                g.actors.push((actor_kind(&class), None));
                let idx = *by_name.entry(class.clone()).or_insert_with(|| {
                    let uc = unit_class(vfs, &classes_db, &technics, &ships, &class, mesh_key)
                        .map(|uc| UnitClass {
                            score: score_db.lookup(&classes_db, &class),
                            ..uc
                        })?;
                    g.classes.push(uc);
                    Some(g.classes.len() - 1)
                });
                if let Some(i) = idx {
                    let k = g.actors.len() - 1;
                    g.actors[k].1 = Some((g.columns.len(), units.len()));
                    units.push(Unit {
                        class: i,
                        alive: true,
                        pos: DVec3::ZERO,
                        yaw: 0.0,
                        vel: DVec3::ZERO,
                        yaw_rate: 0.0,
                        gpu: None,
                        ship: ShipState::default(),
                        hit_by: None,
                        credited: false,
                        respawn_at: None,
                    });
                }
            }
            if units.is_empty() || c.road.len() < 2 {
                for a in &mut g.actors[first..] {
                    a.1 = None;
                }
                skipped += 1;
                continue;
            }
            let mut col = Column {
                name: c.name.clone(),
                army: c.army,
                waited: vec![false; c.road.len()],
                road: c.road.clone(),
                s: 0.0,
                wait_left: 0.0,
                units,
                fixed: false,
                respawn: None,
                alert: 0.0,
                spread: 0.0,
                pass: None,
                halt: 0.0,
                edge: 0.0,
                bridges: road_bridges(&c.road),
            };
            // A column starts drawn out behind its first point; a ship starts on it
            // (`BigshipGeneric.setMovablePosition` at mission time 0).
            let lead = &g.classes[col.units[0].class];
            col.s = if lead.ship {
                0.0
            } else {
                let head = col.units.len() as f64 * lead.best_space;
                head.min(road_length(&col.road) * 0.5)
            };
            g.columns.push(col);
        }
        // `[NStationary]` vehicles, guns and ships: single fixed units.
        for st in &m.stationary {
            g.actors.push((actor_kind(&st.class), None));
            if !stationary_unit(&st.class) {
                continue;
            }
            let class = format!("com.maddox.il2.objects.{}", st.class);
            let idx = *by_name.entry(class.clone()).or_insert_with(|| {
                let uc = unit_class(vfs, &classes_db, &technics, &ships, &class, mesh_key).map(
                    |uc| UnitClass {
                        score: score_db.lookup(&classes_db, &class),
                        ..uc
                    },
                )?;
                g.classes.push(uc);
                Some(g.classes.len() - 1)
            });
            let Some(i) = idx else {
                continue;
            };
            let k = g.actors.len() - 1;
            g.actors[k].1 = Some((g.columns.len(), 0));
            // Mission yaw is clockwise.
            let yaw = (-st.yaw).to_radians();
            g.columns.push(Column {
                name: st.name.clone(),
                army: st.flag.clamp(0, 255) as u8,
                road: vec![RoadPoint {
                    x: st.x,
                    y: st.y,
                    width: 0.0,
                    wait: 0.0,
                    speed: None,
                }],
                s: 0.0,
                waited: vec![false],
                wait_left: 0.0,
                units: vec![Unit {
                    class: i,
                    alive: true,
                    pos: DVec3::new(st.x, st.y, 0.0),
                    yaw,
                    vel: DVec3::ZERO,
                    yaw_rate: 0.0,
                    gpu: None,
                    ship: ShipState::default(),
                    hit_by: None,
                    credited: false,
                    respawn_at: None,
                }],
                fixed: true,
                respawn: m
                    .dogfight
                    .then(|| respawn_kind(&st.class, !g.classes[i].parts.is_empty()))
                    .flatten()
                    .map(|k| m.respawn[k]),
                alert: 0.0,
                spread: 0.0,
                pass: None,
                halt: 0.0,
                edge: 0.0,
                bridges: Vec::new(),
            });
        }
        let n: usize = g.columns.iter().map(|c| c.units.len()).sum();
        eprintln!(
            "ground: {} columns, {n} units, {} classes ({skipped} columns skipped)",
            g.columns.len(),
            g.classes.len()
        );
        for col in &mut g.columns {
            for u in &mut col.units {
                let c = &g.classes[u.class];
                u.ship.parts = vec![(0.0, 0, false); c.parts.len()];
                u.ship.life = 1.0;
            }
        }
        if g.classes
            .iter()
            .any(|c| c.deck.as_ref().is_some_and(|d| !d.wires.is_empty()))
        {
            let mut loader = Loader::new(vfs);
            let res = loader.load_hier("3DO/Arms/ArrestorCable/mono.sim", false);
            if let Ok(mut m) = res {
                m.textures = loader.take_images();
                g.cable_nodes = loader
                    .hier_rig("3DO/Arms/ArrestorCable/mono.sim")
                    .map(|r| r.pose(&[]))
                    .unwrap_or_default();
                g.cable = Some(m);
            }
        }
        g.place_all(field, None);
        // Moving from the start (ships carry the aircraft on their decks).
        for col in g.columns.iter_mut().filter(|c| !c.fixed) {
            let (i, _) = segment_at(&col.road, col.s);
            let lead = &g.classes[col.units[0].class];
            let speed = col.road[i].speed.unwrap_or(lead.speed).max(0.5);
            let moving = col.s < road_length(&col.road) && col.road[0].wait <= 0.0;
            for u in &mut col.units {
                u.vel = if moving {
                    DVec3::new(u.yaw.cos(), u.yaw.sin(), 0.0) * speed
                } else {
                    DVec3::ZERO
                };
            }
        }
        if std::env::var_os("IL2_TRACE").is_some() {
            for c in &g.columns {
                let u = &c.units[0];
                eprintln!(
                    "column {} army {}: {} units at {:.0} {:.0} {:.0}",
                    c.name,
                    c.army,
                    c.units.len(),
                    u.pos.x,
                    u.pos.y,
                    u.pos.z
                );
            }
        }
        g
    }

    fn place_all(&mut self, field: &HeightField, bridges: Option<&dyn Bridges>) {
        for col in &mut self.columns {
            if col.fixed {
                for u in &mut col.units {
                    if !self.classes[u.class].ship {
                        u.pos.z = field.height_at(u.pos.x, u.pos.y);
                    }
                }
                continue;
            }
            // Columns emptied for multiplayer (`statics_only`) have nothing to place.
            if col.units.is_empty() {
                continue;
            }
            let classes = &self.classes;
            let ship = classes[col.units[0].class].ship;
            // Vehicles keep the column's formation (`ChiefGround`): single file at the widest
            // `BestSpace`, or spread across the road while alerted. Ships keep their own
            // spacing.
            let space = col
                .units
                .iter()
                .filter(|u| u.alive)
                .map(|u| classes[u.class].best_space)
                .fold(0.1, f64::max);
            let n = col.units.len();
            let slots: Vec<(f64, f64)> = if ship {
                let mut back = 0.0;
                col.units
                    .iter()
                    .map(|u| {
                        let b = back;
                        back += classes[u.class].spacing;
                        (b, 0.0)
                    })
                    .collect()
            } else {
                let single = formation_slots(false, n, space, 0.0);
                if col.spread > 0.0 {
                    let width = road_width(&col.road, col.s - n as f64 * space, col.s);
                    let wide = formation_slots(true, n, space, width);
                    single
                        .iter()
                        .zip(&wide)
                        .map(|(a, b)| {
                            (
                                a.0 + (b.0 - a.0) * col.spread,
                                a.1 + (b.1 - a.1) * col.spread,
                            )
                        })
                        .collect()
                } else {
                    single
                }
            };
            for (u, &(back, side)) in col.units.iter_mut().zip(&slots) {
                let c = &classes[u.class];
                // Wrecks stay where they were lost.
                if !u.alive && u.pos != DVec3::ZERO {
                    continue;
                }
                let at = (col.s - back).max(0.0);
                let (p0, dir) = point_at(&col.road, at);
                // Making way: towards the road edge, short of it by the unit's size
                // (`computePos_Fit`).
                let side = if col.edge != 0.0 && !c.ship {
                    let half = road_width(&col.road, at, at) / 2.0;
                    side + col.edge
                        * (half
                            - Self::footprint(c).map_or(5.0, |(lo, hi)| (hi - lo).length() * 0.5))
                        .max(0.0)
                } else {
                    side
                };
                let p = p0 + DVec2::new(-dir.y, dir.x) * side;
                let mut z = if c.ship {
                    0.0
                } else {
                    field.height_at(p.x, p.y)
                };
                // On a bridge: on its deck, or lost with the part that went down under it
                // (`BridgeSegmentDestroyed`).
                if let (Some(br), Some(b)) = (
                    bridges,
                    col.bridges
                        .iter()
                        .find(|rb| at > rb.a && at < rb.e)
                        .and_then(|rb| rb.map.flatten()),
                ) {
                    if let Some((deck, down)) = br.deck(b, p) {
                        if down {
                            if u.alive && std::env::var_os("IL2_TRACE").is_some() {
                                eprintln!("ground unit lost with bridge {b} at {p:.0?}");
                            }
                            u.alive = false;
                        } else {
                            z = z.max(deck);
                        }
                    }
                }
                u.pos = DVec3::new(p.x, p.y, z);
                u.yaw = dir.y.atan2(dir.x);
            }
        }
    }

    /// An enemy came within reach of unit `id`'s guns (`GetNearestEnemy`): a column of armed
    /// units only spreads out across the road for 50–90 s, renewed while enemies keep coming.
    pub fn alert(&mut self, id: usize) {
        let Some(mut k) = id.checked_sub(ID_BASE) else {
            return;
        };
        let clock = self.clock;
        for col in &mut self.columns {
            if k >= col.units.len() {
                k -= col.units.len();
                continue;
            }
            if col.fixed || self.classes[col.units[0].class].ship {
                return;
            }
            let with_preys = col
                .units
                .iter()
                .any(|u| u.alive && !self.classes[u.class].armed);
            // A column making way for another keeps to it (`curState` 2 and 3).
            if col.pass.is_some() || col.halt > 0.0 {
                return;
            }
            if col.alert > 0.0 || !with_preys {
                if col.alert <= 0.0 && std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!("column {} spreads out", col.name);
                }
                let mut rng = crate::weapons::Rng::new(clock.to_bits() ^ id as u64);
                col.alert = rng.range(50.0, 90.0);
            }
            return;
        }
    }

    /// Moves every column along its road.
    pub fn step(&mut self, field: &HeightField, bridges: Option<&dyn Bridges>, dt: f64) {
        self.respawn_statics();
        self.step_routes(field, bridges, dt);
        // Track playback: units on recorded paths go where the recording sent them.
        let clock = self.clock;
        for (c, k, path) in &self.paths {
            let Some(u) = self.columns.get_mut(*c).and_then(|c| c.units.get_mut(*k)) else {
                continue;
            };
            let Some(&(t0, _)) = path.first() else {
                continue;
            };
            if clock < t0 {
                continue;
            }
            let j = path.partition_point(|p| p.0 <= clock);
            let (p, dir) = if j >= path.len() {
                let n = path.len();
                let d = if n > 1 {
                    path[n - 1].1 - path[n - 2].1
                } else {
                    glam::DVec2::ZERO
                };
                (path[n - 1].1, d)
            } else {
                let (ta, a) = path[j - 1];
                let (tb, b) = path[j];
                let f = ((clock - ta) / (tb - ta).max(1e-3)).clamp(0.0, 1.0);
                (a.lerp(b, f), b - a)
            };
            u.pos = DVec3::new(p.x, p.y, field.height_at(p.x, p.y));
            if dir.length() > 0.05 {
                u.yaw = dir.y.atan2(dir.x);
            }
        }
    }

    /// A big ship's state for the network (`None` for anything else).
    pub fn big_ship_net(&self, col: usize, unit: usize) -> Option<BigShipNet> {
        let u = self.columns.get(col)?.units.get(unit)?;
        let c = &self.classes[u.class];
        if !c.ship || c.parts.is_empty() {
            return None;
        }
        let mut states = vec![0u8; c.parts.len().div_ceil(4)];
        for (k, p) in u.ship.parts.iter().enumerate() {
            states[k / 4] |= (p.1 & 3) << (2 * (k % 4));
        }
        Some(BigShipNet {
            speed: u
                .ship
                .speed_cap
                .filter(|&v| v < 2.0 * c.ship_speed)
                .map_or(127, |v| v.round().clamp(0.0, 126.0) as u8),
            states,
            b1: [u.ship.b1.depth, u.ship.b1.pitch, u.ship.b1.roll],
            t0: u.ship.t0,
            t1: u.ship.t1,
            dying: u.ship.dying || !u.alive,
            sink: u.ship.sink_depth.unwrap_or(u.ship.b1.depth),
            t_stop: u.ship.t_stop.max(u.ship.t1),
            clock: self.clock,
        })
    }

    /// A big ship's first vital part (tests).
    pub fn vital_part(&self, col: usize, unit: usize) -> Option<usize> {
        let u = self.columns.get(col)?.units.get(unit)?;
        let c = &self.classes[u.class];
        (0..c.parts.len()).find(|&k| c.parts[k].vital.is_some())
    }

    /// A network mirror keeps its big ships' part damage for the master (`80`).
    pub fn record_ship_damage(&mut self, on: bool) {
        for col in &mut self.columns {
            for u in &mut col.units {
                u.ship.record = on;
            }
        }
    }

    /// The part damage done to big ships since the last call: column, unit, part, damage
    /// (0…1) and whether from the right.
    pub fn take_ship_damage(&mut self) -> Vec<(usize, usize, usize, f64, bool)> {
        let mut out = Vec::new();
        for (ci, col) in self.columns.iter_mut().enumerate() {
            for (ui, u) in col.units.iter_mut().enumerate() {
                for (k, d, r) in u.ship.net_dmg.drain(..) {
                    out.push((ci, ui, k, d, r));
                }
            }
        }
        out
    }

    /// The master takes a mirror's report (`80`): part `k` of a big ship takes `dmg` from
    /// the right or left, as its own hit would (`InjurePart`). Returns the ship's position
    /// if this sank it.
    pub fn ship_part_damage(
        &mut self,
        col: usize,
        unit: usize,
        k: usize,
        dmg: f64,
        right: bool,
        by: Option<usize>,
        rng: &mut crate::weapons::Rng,
    ) -> Option<DVec3> {
        let clock = self.clock;
        let u = self.columns.get_mut(col)?.units.get_mut(unit)?;
        let c = &self.classes[u.class];
        if !u.alive || u.ship.dying || k >= c.parts.len() || u.ship.parts[k].1 == 2 {
            return None;
        }
        if by.is_some() {
            u.hit_by = by;
        }
        u.ship.parts[k].0 += dmg;
        u.ship.parts[k].2 = right;
        injure(u, c, k, clock, rng)
    }

    /// Whether unit (`col`, `unit`) is a small ship (`ShipGeneric`: no parts).
    pub fn is_small_ship(&self, col: usize, unit: usize) -> bool {
        self.columns
            .get(col)
            .and_then(|c| c.units.get(unit))
            .is_some_and(|u| self.classes[u.class].ship && self.classes[u.class].parts.is_empty())
    }

    /// Whether unit (`col`, `unit`) is a train's wagon or locomotive.
    pub fn is_train(&self, col: usize, unit: usize) -> bool {
        self.columns
            .get(col)
            .and_then(|c| c.units.get(unit))
            .is_some_and(|u| self.classes[u.class].train)
    }

    /// Whether unit (`col`, `unit`) is a tank.
    pub fn is_tank(&self, col: usize, unit: usize) -> bool {
        self.columns
            .get(col)
            .and_then(|c| c.units.get(unit))
            .is_some_and(|u| self.classes[u.class].tank)
    }

    /// A network mirror's order: head from where the unit is now to `dst`, arriving in `secs`
    /// (`docs/network/relay.md`, "Columns"); `secs` 0 stops it where it is.
    pub fn steer(&mut self, col: usize, unit: usize, dst: glam::DVec2, secs: f64) {
        let Some(u) = self.columns.get(col).and_then(|c| c.units.get(unit)) else {
            return;
        };
        let now = (self.clock, u.pos.truncate());
        let mut path = vec![now];
        if secs > 0.0 {
            path.push((self.clock + secs, dst));
        }
        match self.paths.iter_mut().find(|p| p.0 == col && p.1 == unit) {
            Some(p) => p.2 = path,
            None => self.paths.push((col, unit, path)),
        }
    }

    /// Follows a recorded path from `t` (this clock) on: (clock s, x, y) points.
    pub fn follow(&mut self, col: usize, unit: usize, path: Vec<(f64, glam::DVec2)>) {
        self.paths.push((col, unit, path));
    }

    /// The live vehicle nearest `p` within `r` m not yet on a recorded path.
    pub fn nearest_vehicle(&self, p: DVec3, r: f64) -> Option<(usize, usize)> {
        let mut best = None;
        let mut r = r;
        for (ci, c) in self.columns.iter().enumerate() {
            for (ui, u) in c.units.iter().enumerate() {
                let d = ((p.x - u.pos.x).powi(2) + (p.y - u.pos.y).powi(2)).sqrt();
                if u.alive
                    && !c.fixed
                    && !self.classes[u.class].ship
                    && d < r
                    && !self.paths.iter().any(|q| q.0 == ci && q.1 == ui)
                {
                    r = d;
                    best = Some((ci, ui));
                }
            }
        }
        best
    }

    /// The clock: seconds since the mission began.
    pub fn clock(&self) -> f64 {
        self.clock
    }

    fn step_routes(&mut self, field: &HeightField, bridges: Option<&dyn Bridges>, dt: f64) {
        self.clock += dt;
        // Formations: alerted columns spread out over 10 s, and close up again after. Columns
        // making way keep single file at a road edge, then stop if they are to let the other
        // by.
        let mut rng = crate::weapons::Rng::new(self.clock.to_bits() ^ 0x9e37);
        for col in &mut self.columns {
            col.alert = (col.alert - dt).max(0.0);
            if let Some(p) = &mut col.pass {
                p.left -= dt;
                if p.left <= 0.0 {
                    if p.brake {
                        col.halt = rng.range(38.0, 65.0);
                    }
                    col.pass = None;
                }
            } else if col.halt > 0.0 {
                col.halt = (col.halt - dt).max(0.0);
            }
            let side = match col.pass {
                Some(p) => {
                    if p.right {
                        -1.0
                    } else {
                        1.0
                    }
                }
                None if col.halt > 0.0 => col.edge.signum(),
                None => 0.0,
            };
            let shifted = side != 0.0;
            let target = if col.alert > 0.0 && !shifted {
                1.0
            } else {
                0.0
            };
            col.spread += (target - col.spread).clamp(-0.1 * dt, 0.1 * dt);
            col.edge += (side - col.edge).clamp(-0.1 * dt, 0.1 * dt);
        }
        self.make_way(&mut rng);
        // Dead ships start going down (`computeSinkingParams` needs the sea depth).
        let mut rng = crate::weapons::Rng::new(self.clock.to_bits());
        for col in &mut self.columns {
            for u in &mut col.units {
                if u.ship.dying {
                    let c = &self.classes[u.class];
                    start_sinking(u, c, field, self.clock, &mut rng);
                }
            }
        }
        for col in &mut self.columns {
            if col.units.iter().all(|u| !u.alive) {
                continue;
            }
            if col.wait_left > 0.0 {
                col.wait_left -= dt;
                continue;
            }
            if col.halt > 0.0 && col.pass.is_none() {
                continue;
            }
            let len = road_length(&col.road);
            if col.s >= len {
                continue;
            }
            let (i, _) = segment_at(&col.road, col.s);
            let lead = &self.classes[col.units[0].class];
            // The slowest unit's `SpeedAverage` (`groupSpeed`); ships keep the lead's.
            let group = if lead.ship {
                lead.speed
            } else {
                col.units
                    .iter()
                    .filter(|u| u.alive)
                    .map(|u| self.classes[u.class].speed)
                    .fold(f64::MAX, f64::min)
            };
            let mut speed = col.road[i].speed.unwrap_or(group).max(0.5);
            // A ship slowed by damage holds the column back (the cap is in the runtime's
            // `Speed`; the column's speed scale may differ).
            if let Some(cap) = col
                .units
                .iter()
                .filter(|u| u.alive)
                .filter_map(|u| u.ship.speed_cap.map(|c| (c, &self.classes[u.class])))
                .map(|(c, uc)| c.max(0.0) / uc.ship_speed.max(0.1) * uc.speed)
                .reduce(f64::min)
            {
                speed = speed.min(cap);
            }
            let before = col.s;
            col.s = (col.s + speed * dt).min(len);
            // A column halts short of a bridge that is down (`cantEnterIntoSegment`): the head
            // waits 10 m before it.
            if let Some(br) = bridges {
                for rb in &mut col.bridges {
                    // Which map bridge the crossing is: the named one if its ends lie at the
                    // road's bridge points, else whichever does (some shipped missions name
                    // another index).
                    let b = *rb
                        .map
                        .get_or_insert_with(|| br.between(rb.pa, rb.pe, 200.0, rb.named));
                    if let Some(b) = b {
                        if before < rb.e && col.s > rb.a - 10.0 && br.down(b) {
                            if before < rb.a - 10.0 && std::env::var_os("IL2_TRACE").is_some() {
                                eprintln!("column {} halts at bridge {b}", col.name);
                            }
                            col.s = col.s.min(before.max(rb.a - 10.0));
                        }
                    }
                }
            }
            // Waits at points passed.
            let mut acc = 0.0;
            for k in 0..col.road.len() {
                if k > 0 {
                    acc += dist(&col.road[k - 1], &col.road[k]);
                }
                if acc > before && acc <= col.s && col.road[k].wait > 0.0 && !col.waited[k] {
                    col.waited[k] = true;
                    col.wait_left = col.road[k].wait * 60.0;
                    col.s = acc;
                }
            }
        }
        let before: Vec<(DVec3, f64)> = self
            .columns
            .iter()
            .flat_map(|c| c.units.iter().map(|u| (u.pos, u.yaw)))
            .collect();
        self.place_all(field, bridges);
        let mut k = 0;
        for col in &mut self.columns {
            for u in &mut col.units {
                let (pos, yaw) = before[k];
                (u.vel, u.yaw_rate) = if dt > 0.0 {
                    let turn = (u.yaw - yaw + std::f64::consts::PI)
                        .rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI;
                    ((u.pos - pos) / dt, turn / dt)
                } else {
                    (DVec3::ZERO, 0.0)
                };
                k += 1;
            }
        }
    }

    /// `ChiefGround.CollisionOccured`: units of two columns run into each other. Both make way
    /// (`curState` 2) for U(47, 72) s. Meeting head on, both keep right. Going the same way,
    /// one keeps right and then stops; the other keeps left and goes on. The one that stops is
    /// the one whose rival waits less, or is faster, or, alike in both, has the lower name. Its
    /// time runs out U(18, 25) s before the other's. Only friendly columns, or a column
    /// meeting a wreck, do this; a column already making way doesn't start again.
    fn make_way(&mut self, rng: &mut crate::weapons::Rng) {
        let n = self.columns.len();
        let moving = |c: &Column, cl: &[UnitClass]| {
            !c.fixed && !c.units.is_empty() && !cl[c.units[0].class].ship
        };
        for i in 0..n {
            for j in i + 1..n {
                let (a, b) = (&self.columns[i], &self.columns[j]);
                if !moving(a, &self.classes) || !moving(b, &self.classes) {
                    continue;
                }
                if a.pass.is_some() || b.pass.is_some() {
                    continue;
                }
                // Units that touch: friendly, or one of them a wreck.
                let touch = a.units.iter().any(|ua| {
                    b.units.iter().any(|ub| {
                        (a.army == b.army || !ua.alive || !ub.alive || a.army == 0 || b.army == 0)
                            && (ua.alive || ub.alive)
                            && {
                                let (ra, _) = self.unit_size(ua);
                                let (rb, _) = self.unit_size(ub);
                                (ua.pos - ub.pos).truncate().length() < ra + rb
                            }
                    })
                });
                if !touch {
                    continue;
                }
                let speed = |c: &Column| {
                    c.units
                        .iter()
                        .filter(|u| u.alive)
                        .map(|u| self.classes[u.class].speed)
                        .fold(f64::MAX, f64::min)
                };
                let (_, da) = point_at(&a.road, a.s);
                let (_, db) = point_at(&b.road, b.s);
                let head_on = da.dot(db) < 0.0;
                // Whether `a` is the one to stop.
                let a_stops = b.wait_left < a.wait_left
                    || (b.wait_left == a.wait_left
                        && (speed(b) > speed(a) || (speed(b) == speed(a) && b.name < a.name)));
                let t1 = rng.range(47.0, 72.0);
                let t2 = rng.range(47.0, 72.0);
                let (pa, pb) = if head_on {
                    (
                        Pass {
                            right: true,
                            left: t1,
                            brake: false,
                        },
                        Pass {
                            right: true,
                            left: t2,
                            brake: false,
                        },
                    )
                } else {
                    let lag = rng.range(18.0, 25.0);
                    let (ta, tb) = if a_stops {
                        (t1 - lag, t1)
                    } else {
                        (t1, t1 - lag)
                    };
                    (
                        Pass {
                            right: a_stops,
                            left: ta,
                            brake: a_stops,
                        },
                        Pass {
                            right: !a_stops,
                            left: tb,
                            brake: !a_stops,
                        },
                    )
                };
                if std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!(
                        "columns {} and {} make way ({})",
                        a.name,
                        b.name,
                        if head_on { "head on" } else { "overtaking" }
                    );
                }
                self.columns[i].pass = Some(pa);
                self.columns[i].halt = 0.0;
                self.columns[j].pass = Some(pb);
                self.columns[j].halt = 0.0;
            }
        }
    }

    /// The carrier deck under `p` (within 20 m below it): its height and velocity there
    /// (the ship's, plus its turn and rocking).
    pub fn deck_at(&self, p: DVec3) -> Option<(f64, DVec3)> {
        let mut best: Option<(f64, DVec3)> = None;
        for col in &self.columns {
            for u in &col.units {
                let Some(deck) = &self.classes[u.class].deck else {
                    continue;
                };
                if !u.alive || (p - u.pos).truncate().length() > deck.radius() as f64 {
                    continue;
                }
                let (o, rot, spin) = self.ship_pose(u);
                let local = rot.inverse() * (p - o);
                if let Some(h) = deck.surface(local.x as f32, local.y as f32, local.z as f32) {
                    let at = o + rot * DVec3::new(local.x, local.y, h as f64);
                    if best.is_none_or(|(b, _)| at.z > b) {
                        best = Some((at.z, u.vel + spin.cross(at - o)));
                    }
                }
            }
        }
        best
    }

    /// A ship's pose: its origin, attitude (heading, then settling plus rocking) and world
    /// rotation rate. `BigshipGeneric.setPosition` rocks big ships by the mission's cloud
    /// type: roll `0.7·type`° over 12.345 s and pitch `0.1·type`° over 23.456 s, both scaled
    /// by `0.05·(20 − |settled pitch|)` (none beyond 20°).
    fn ship_pose(&self, u: &Unit) -> (DVec3, DQuat, DVec3) {
        let b = current_body(&u.ship, self.clock);
        let c = &self.classes[u.class];
        let (mut roll, mut pitch, mut wx, mut wy) = (b.roll, b.pitch, 0.0, 0.0);
        if c.ship && !c.parts.is_empty() && self.cloud_type > 0 {
            use std::f64::consts::TAU;
            let k = (0.05 * (20.0 - b.pitch.abs())).max(0.0);
            let ct = self.cloud_type as f64;
            let ms = self.clock * 1000.0;
            for (amp, period, angle, rate) in [
                (0.7 * ct, 12_345.0, &mut roll, &mut wx),
                (0.1 * ct, 23_456.0, &mut pitch, &mut wy),
            ] {
                let ph = TAU * (ms % period) / period;
                *angle += amp * k * ph.sin();
                *rate = (amp * k).to_radians() * ph.cos() * TAU * 1000.0 / period;
            }
        }
        let yaw = DQuat::from_rotation_z(u.yaw);
        let rot = yaw
            * DQuat::from_rotation_y(pitch.to_radians())
            * DQuat::from_rotation_x(roll.to_radians());
        let spin = yaw * DVec3::new(wx, wy, 0.0) + DVec3::new(0.0, 0.0, u.yaw_rate);
        (u.pos - DVec3::new(0.0, 0.0, b.depth), rot, spin)
    }

    /// Where aircraft `slot` (`length` × `span` m) of a flight taking off from unit `unit` of
    /// column `chief` starts: world position on the deck, heading (radians, counter-clockwise from
    /// east) and the ship's velocity.
    pub fn carrier_takeoff(
        &self,
        chief: &str,
        unit: usize,
        slot: usize,
        length: f64,
        span: f64,
    ) -> Option<(DVec3, f64, DVec3)> {
        let col = self.columns.iter().find(|c| c.name == chief)?;
        let u = col.units.get(unit).or(col.units.first())?;
        let deck = self.classes[u.class].deck.as_ref()?;
        let (p, heading) = deck.takeoff_slot(slot, length as f32, span as f32)?;
        let at = u.pos + DQuat::from_rotation_z(u.yaw) * p.as_dvec3();
        Some((at, u.yaw + heading as f64, u.vel))
    }

    /// The frame of a carrier's runway hook (`_RWY_LDG` for `landing`, else `_RWY_TO`) in world
    /// coordinates, as `AirportCarrier` uses it: origin, the hook's x axis (horizontal, unit),
    /// and the ship's velocity. Heave and pitching are left out (the runtime's `initLoc`).
    pub fn carrier_frame(
        &self,
        chief: &str,
        unit: usize,
        landing: bool,
    ) -> Option<(DVec3, glam::DVec2, DVec3)> {
        let col = self.columns.iter().find(|c| c.name == chief)?;
        let u = col.units.get(unit).or(col.units.first())?;
        if !u.alive {
            return None;
        }
        let deck = self.classes[u.class].deck.as_ref()?;
        let f = if landing {
            deck.landing.or(deck.takeoff)
        } else {
            deck.takeoff.or(deck.landing)
        }?;
        let (o, rot, _) = self.ship_pose(u);
        let at = o + rot * f.w_axis.truncate().as_dvec3();
        let x = (rot * f.x_axis.truncate().as_dvec3())
            .truncate()
            .normalize_or(glam::DVec2::X);
        Some((at, x, u.vel))
    }

    /// Where aircraft landing on unit `unit` of column `chief` aim: the deck's landing spot
    /// (`_RWY_LDG`) in world coordinates on the deck, and the ship's heading.
    /// A class's hull seen from above: the extents of its mesh boxes in its own frame.
    fn footprint(c: &UnitClass) -> Option<(glam::DVec2, glam::DVec2)> {
        let (mut lo, mut hi) = (glam::DVec2::splat(f64::MAX), glam::DVec2::splat(f64::MIN));
        for (b, m) in c.boxes.iter().zip(&c.nodes) {
            let Some((a, z)) = b else { continue };
            for k in 0..8 {
                let v = Vec3::new(
                    if k & 1 == 0 { a.x } else { z.x },
                    if k & 2 == 0 { a.y } else { z.y },
                    if k & 4 == 0 { a.z } else { z.z },
                );
                let w = m.transform_point3(v).as_dvec3().truncate();
                lo = lo.min(w);
                hi = hi.max(w);
            }
        }
        (lo.x <= hi.x).then_some((lo, hi))
    }

    /// Where a torpedo at `p` meets a live ship: inside its hull footprint (2 m wider).
    pub fn ship_at(&self, p: DVec3) -> Option<DVec3> {
        for u in self.columns.iter().flat_map(|c| c.units.iter()) {
            let c = &self.classes[u.class];
            if !u.alive || !c.ship {
                continue;
            }
            let q = (DQuat::from_rotation_z(-u.yaw) * (p - u.pos)).truncate();
            if let Some((lo, hi)) = Self::footprint(c) {
                if q.cmpge(lo - 2.0).all() && q.cmple(hi + 2.0).all() {
                    // The torpedo bursts on the hull where it meets it, at the waterline
                    // (3 m in from the footprint's edge: a hit on that hull chunk).
                    let inward = (u.pos - p).truncate().normalize_or_zero() * 3.0;
                    return Some(DVec3::new(p.x + inward.x, p.y + inward.y, 0.0));
                }
            }
        }
        None
    }

    /// Every unit with its id: (id, column, unit).
    pub fn units(&self) -> impl Iterator<Item = (usize, &Column, &Unit)> {
        self.columns
            .iter()
            .flat_map(|c| c.units.iter().map(move |u| (c, u)))
            .enumerate()
            .map(|(k, (c, u))| (ID_BASE + k, c, u))
    }

    /// Live unit `id` as a target for the AI.
    /// A unit's target kinds (`TGT_*`), alive or not.
    pub fn target_kinds_of(&self, id: usize) -> u8 {
        self.units()
            .nth(id.saturating_sub(ID_BASE))
            .filter(|_| id >= ID_BASE)
            .map_or(0, |(_, _, u)| self.classes[u.class].tgt)
    }

    pub fn target(&self, id: usize) -> Option<crate::maneuver::GroundTarget> {
        let (_, col, u) = self.units().nth(id.checked_sub(ID_BASE)?)?;
        if !u.alive {
            return None;
        }
        let (radius, ship) = self.unit_size(u);
        Some(crate::maneuver::GroundTarget {
            pos: u.pos,
            vel: u.vel,
            yaw: u.yaw,
            radius,
            ship,
            fixed: col.fixed,
        })
    }

    /// Whether unit `id` is proof against rifle-calibre rounds (`HitbyMask() & 1 == 0`).
    pub fn armoured(&self, id: usize) -> bool {
        self.units()
            .nth(id.wrapping_sub(ID_BASE))
            .is_some_and(|(_, _, u)| self.classes[u.class].armoured)
    }

    /// The column called `name`.
    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }

    /// `War.GetRandomFromChief`: a random live unit of column `name` (after a few random tries,
    /// the first live one).
    pub fn random_from_chief(&self, name: &str, rng: &mut crate::weapons::Rng) -> Option<usize> {
        let first = self.units().position(|(_, c, _)| c.name == name)?;
        let col = &self.columns.iter().find(|c| c.name == name)?;
        let n = col.units.len();
        for _ in 0..n {
            let k = ((rng.uniform() * n as f64) as usize).min(n - 1);
            if col.units[k].alive {
                return Some(ID_BASE + first + k);
            }
        }
        col.units
            .iter()
            .position(|u| u.alive)
            .map(|k| ID_BASE + first + k)
    }

    /// As `nearest_enemy`, of the target kinds `kinds` only (`TGT_*`; 0 any).
    pub fn nearest_enemy_of(
        &self,
        p: DVec3,
        radius: f64,
        army: u8,
        kinds: u8,
        rng: &mut crate::weapons::Rng,
    ) -> Option<usize> {
        let mut near: Vec<(f64, usize)> = self
            .units()
            .filter(|(_, c, u)| u.alive && c.army != 0 && c.army != army)
            .filter(|(_, _, u)| kinds == 0 || self.classes[u.class].tgt & kinds != 0)
            .map(|(id, _, u)| ((u.pos - p).length_squared(), id))
            .filter(|&(d, _)| d <= radius * radius)
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(32);
        if near.is_empty() {
            return None;
        }
        let k = ((rng.uniform() * near.len() as f64) as usize).min(near.len() - 1);
        Some(near[k].1)
    }

    /// Whether column `name`'s unit still lives (stationary guns).
    pub fn alive(&self, name: &str) -> bool {
        self.column(name)
            .is_some_and(|c| c.units.iter().any(|u| u.alive))
    }

    /// Ships under way (living ships of columns that move): column, unit, position and
    /// collision radius, for ramming bridges.
    pub fn moving_ships(&self) -> Vec<(usize, usize, DVec3, f64)> {
        let mut out = Vec::new();
        for (ci, c) in self.columns.iter().enumerate() {
            if c.fixed {
                continue;
            }
            for (ui, u) in c.units.iter().enumerate() {
                let (r, ship) = self.unit_size(u);
                if ship && u.alive && !u.ship.dying {
                    out.push((ci, ui, u.pos, r));
                }
            }
        }
        out
    }

    /// A ship that ran into a bridge sinks (`ShipGeneric.msgCollision`: `Die`).
    pub fn ram(&mut self, col: usize, unit: usize) {
        let clock = self.clock;
        if let Some(u) = self
            .columns
            .get_mut(col)
            .and_then(|c| c.units.get_mut(unit))
        {
            if std::env::var_os("IL2_TRACE").is_some() {
                eprintln!("ground: ship {col}/{unit} rammed a bridge");
            }
            kill_ship(u, clock);
        }
    }

    /// A unit's collision radius (half its footprint's diagonal) and whether it is a ship.
    pub fn unit_size(&self, u: &Unit) -> (f64, bool) {
        let c = &self.classes[u.class];
        let r = Self::footprint(c).map_or(5.0, |(lo, hi)| (hi - lo).length() * 0.5);
        (r, c.ship)
    }

    pub fn carrier_landing(&self, chief: &str, unit: usize) -> Option<(DVec3, f64)> {
        let col = self.columns.iter().find(|c| c.name == chief)?;
        let u = col.units.get(unit).or(col.units.first())?;
        if !u.alive {
            return None;
        }
        let deck = self.classes[u.class].deck.as_ref()?;
        let f = deck.landing.or(deck.takeoff)?;
        let p = f.w_axis.truncate();
        let z = deck.surface(p.x, p.y, p.z + 1.0).unwrap_or(p.z);
        let at =
            u.pos + DQuat::from_rotation_z(u.yaw) * DVec3::new(p.x as f64, p.y as f64, z as f64);
        Some((at, u.yaw))
    }

    /// Arrestor wires of the carriers near `p` in world coordinates, with the ship's velocity.
    pub fn wires_near(&self, p: DVec3) -> Vec<(DVec3, DVec3, DVec3)> {
        let mut out = Vec::new();
        for col in &self.columns {
            for u in &col.units {
                let Some(deck) = &self.classes[u.class].deck else {
                    continue;
                };
                if !u.alive || (p - u.pos).truncate().length() > deck.radius() as f64 + 50.0 {
                    continue;
                }
                let (o, rot, spin) = self.ship_pose(u);
                for (a, b) in &deck.wires {
                    let (a, b) = (o + rot * a.as_dvec3(), o + rot * b.as_dvec3());
                    out.push((a, b, u.vel + spin.cross(a.lerp(b, 0.5) - o)));
                }
            }
        }
        out
    }

    /// The living units: index (in `targets` order), position, side.
    pub fn living(&self) -> Vec<(usize, DVec3, u8)> {
        let mut out = Vec::new();
        let mut i = 0;
        for col in &self.columns {
            for u in &col.units {
                if u.alive {
                    out.push((i, u.pos, col.army));
                }
                i += 1;
            }
        }
        out
    }

    /// Hit targets for the living units.
    pub fn targets(&self, out: &mut Vec<crate::hitbox::Target>) {
        let mut id = ID_BASE;
        for col in &self.columns {
            for u in &col.units {
                if u.alive {
                    let c = &self.classes[u.class];
                    out.push(crate::hitbox::Target::new(
                        id,
                        u.pos,
                        DQuat::from_rotation_z(u.yaw),
                        &c.nodes,
                        &c.boxes,
                    ));
                }
                id += 1;
            }
        }
    }

    /// Collision bodies for the ships (ids as in `targets`): their hulls, posed.
    pub fn ship_bodies(&self) -> Vec<crate::hitbox::Target> {
        let mut out = Vec::new();
        let mut id = ID_BASE;
        for col in &self.columns {
            for u in &col.units {
                let c = &self.classes[u.class];
                if c.ship && !c.hulls.is_empty() {
                    let (o, rot, _) = self.ship_pose(u);
                    out.push(
                        crate::hitbox::Target::new(id, o, rot, &c.nodes, &c.boxes)
                            .with_hulls(&c.hulls),
                    );
                }
                id += 1;
            }
        }
        out
    }

    /// The guns of every ship: (unit id, part, army, gun).
    pub fn ship_guns(&self) -> Vec<(usize, usize, u8, PartGun)> {
        let mut out = Vec::new();
        let mut id = ID_BASE;
        for col in &self.columns {
            for u in &col.units {
                for (k, p) in self.classes[u.class].parts.iter().enumerate() {
                    if let Some(g) = &p.gun {
                        out.push((id, k, col.army, g.clone()));
                    }
                }
                id += 1;
            }
        }
        out
    }

    /// The live ground units and ships as targets for guns.
    pub fn contacts(&self) -> Vec<crate::flak::Contact> {
        let mut out = Vec::new();
        let mut id = ID_BASE;
        for col in &self.columns {
            for u in &col.units {
                let c = &self.classes[u.class];
                if u.alive {
                    out.push(crate::flak::Contact {
                        id,
                        pos: u.pos,
                        vel: u.vel,
                        army: col.army,
                        armour: if c.armoured { c.armour } else { 0.0 },
                        ship: c.ship,
                    });
                }
                id += 1;
            }
        }
        out
    }

    /// Every vehicle with a `technics.ini` section: (unit id, army, section, artillery class).
    pub fn vehicles(&self) -> Vec<(usize, u8, String, bool)> {
        let mut out = Vec::new();
        let mut id = ID_BASE;
        for col in &self.columns {
            for u in &col.units {
                let c = &self.classes[u.class];
                if let Some(t) = &c.tech {
                    out.push((id, col.army, t.clone(), c.artillery));
                }
                id += 1;
            }
        }
        out
    }

    /// Where a gun on unit `id` stands: the unit's position and heading (rad), and whether the
    /// gun is still there (unit alive, and on a ship its part not destroyed).
    pub fn gun_at(&self, id: usize, part: Option<usize>) -> Option<(DVec3, f64, bool)> {
        let mut k = id.checked_sub(ID_BASE)?;
        for col in &self.columns {
            if k < col.units.len() {
                let u = &col.units[k];
                let ok =
                    u.alive && part.is_none_or(|p| u.ship.parts.get(p).is_some_and(|p| p.1 != 2));
                return Some((u.pos, u.yaw, ok));
            }
            k -= col.units.len();
        }
        None
    }

    fn unit_mut(&mut self, id: usize) -> Option<(&mut Unit, &UnitClass)> {
        let mut k = id.checked_sub(ID_BASE)?;
        for col in &mut self.columns {
            if k < col.units.len() {
                let u = &mut col.units[k];
                let c = &self.classes[u.class];
                return Some((u, c));
            }
            k -= col.units.len();
        }
        None
    }

    /// A round of kinetic energy `e` (J) hit unit `id` in node `node`, travelling along `dir`.
    /// Returns where the unit was destroyed.
    pub fn shot(
        &mut self,
        id: usize,
        node: usize,
        dir: DVec3,
        e: f64,
        owner: usize,
        rng: &mut crate::weapons::Rng,
    ) -> Option<DVec3> {
        let clock = self.clock;
        let hp_div = self.hp_div;
        let (u, c) = self.unit_mut(id)?;
        if !u.alive {
            return None;
        }
        u.hit_by = Some(owner);
        if !c.ship {
            // OpenIL2: a round that can pierce the top armour kills one time in four.
            if e > 1.5e8 * c.armour * c.armour && rng.uniform() < 0.25 {
                u.alive = false;
                return Some(u.pos);
            }
            return None;
        }
        let _ = hp_div;
        let got = e * rng.range(1.0, 1.1);
        if let Some(st) = c.strength {
            // `ShipGeneric.msgShot`.
            if got >= st.shot_min {
                u.ship.life -= got / st.shot_max;
                if u.ship.life <= 0.0 {
                    return kill_ship(u, clock);
                }
            }
            return None;
        }
        // `BigshipGeneric.msgShot`: the part the round struck.
        let k = (0..c.parts.len())
            .find(|&k| u.ship.parts[k].1 != 2 && c.parts[k].nodes.contains(&node))?;
        let st = c.parts[k].stre;
        if got < st.shot_min {
            return None;
        }
        let right = (DQuat::from_rotation_z(-u.yaw) * dir).y > 0.0;
        u.ship.parts[k].2 = right;
        u.ship.parts[k].0 += got / st.shot_max;
        if u.ship.record {
            u.ship.net_dmg.push((k, got / st.shot_max, right));
        }
        injure(u, c, k, clock, rng)
    }

    /// Destroys a unit as a track recorded it; a ship goes down.
    pub fn destroy(&mut self, v: Victim) {
        let clock = self.clock;
        let (col, unit) = match v {
            Victim::Unit(c, u) => (c, u),
            Victim::Near(p) => {
                // The nearest live vehicle within 500 m.
                let mut best = None;
                let mut r = 500.0;
                for (ci, c) in self.columns.iter().enumerate() {
                    for (ui, u) in c.units.iter().enumerate() {
                        let d = ((p.x - u.pos.x).powi(2) + (p.y - u.pos.y).powi(2)).sqrt();
                        if u.alive && !c.fixed && !self.classes[u.class].ship && d < r {
                            r = d;
                            best = Some((ci, ui));
                        }
                    }
                }
                if std::env::var_os("IL2_TRACE").is_some() {
                    eprintln!("track: vehicle destroyed {r:.0} m from the recorded place");
                }
                let Some(b) = best else { return };
                b
            }
        };
        let ship = self
            .columns
            .get(col)
            .and_then(|c| c.units.get(unit))
            .map(|u| self.classes[u.class].ship);
        let Some(ship) = ship else { return };
        if std::env::var_os("IL2_TRACE").is_some() {
            eprintln!("track: destroys {} unit {unit}", self.columns[col].name);
        }
        let u = &mut self.columns[col].units[unit];
        if ship {
            kill_ship(u, clock);
        } else {
            u.alive = false;
        }
    }

    /// A big ship's message from an original track (`BigshipGeneric` mirror): 83 sets the
    /// speed it slowed to and raises its parts' states; 100 sets where it settles to (depth,
    /// pitch, roll) and in how long. Messages that don't fit the ship are skipped.
    pub fn ship_message(&mut self, col: usize, unit: usize, m: &[u8]) {
        let clock = self.clock;
        let Some(u) = self
            .columns
            .get_mut(col)
            .and_then(|c| c.units.get_mut(unit))
        else {
            return;
        };
        let c = &self.classes[u.class];
        if !c.ship || m.is_empty() {
            return;
        }
        if std::env::var_os("IL2_TRACE").is_some() {
            eprintln!(
                "track: ship {col}/{unit} message {m:?} ({} parts)",
                c.parts.len()
            );
        }
        match m[0] {
            83 => {
                let n = c.parts.len();
                let bytes = n.div_ceil(4);
                let states = match m.len() - 1 {
                    l if n > 0 && l == bytes + 1 => {
                        if m[1] != 127 {
                            let v = m[1] as f64;
                            u.ship.speed_cap = Some(u.ship.speed_cap.map_or(v, |c| c.min(v)));
                        }
                        &m[2..]
                    }
                    l if n > 0 && l == bytes => &m[1..],
                    _ => return,
                };
                for k in 0..n {
                    let s = (states[k / 4] >> (2 * (k % 4))) & 3;
                    if s > u.ship.parts[k].1 {
                        u.ship.parts[k].1 = s;
                        if s == 2 {
                            u.ship.parts[k].0 = 1.0;
                        }
                    }
                }
            }
            100 if m.len() == 9 && !u.ship.dying => {
                let w = |i: usize| u16::from_be_bytes([m[1 + 2 * i], m[2 + 2 * i]]);
                u.ship.b0 = current_body(&u.ship, clock);
                u.ship.b1 = Body {
                    depth: 1000.0 * (w(0) & 0x7fff) as f64 / 32767.0,
                    pitch: 90.0 * w(1) as i16 as f64 / 32767.0,
                    roll: 90.0 * w(2) as i16 as f64 / 32767.0,
                };
                u.ship.t0 = clock;
                u.ship.t1 = clock + 1200.0 * (w(3) & 0x7fff) as f64 / 32767.0;
            }
            _ => {}
        }
    }

    /// A blast of `power` kg TNT at `at`; returns the units it destroyed.
    pub fn explode(
        &mut self,
        at: DVec3,
        power: f64,
        owner: usize,
        rng: &mut crate::weapons::Rng,
    ) -> Vec<DVec3> {
        let mut out = Vec::new();
        let clock = self.clock;
        let hp_div = self.hp_div;
        for col in &mut self.columns {
            for u in &mut col.units {
                if !u.alive {
                    continue;
                }
                let c = &self.classes[u.class];
                let d = (u.pos - at).length();
                if c.ship {
                    if d > 1000.0 {
                        continue;
                    }
                    let before = ship_health(u);
                    let k = ship_blast(u, c, at, power, hp_div, clock, rng);
                    if ship_health(u) != before {
                        u.hit_by = Some(owner);
                    }
                    out.extend(k);
                    continue;
                }
                if d > 200.0 {
                    continue;
                }
                let got = crate::damage::received_power_realistic(power, d, 3.0);
                if got > (40.0 * c.armour).max(0.08) {
                    u.hit_by = Some(owner);
                    u.alive = false;
                    out.push(u.pos);
                }
            }
        }
        out
    }

    /// Units destroyed since the last call: army, score entry (`ScoreRegister`) and who
    /// destroyed it.
    pub fn take_deaths(
        &mut self,
    ) -> Vec<(u8, Option<(i32, f64, f64)>, Option<usize>, usize, usize)> {
        let mut out = Vec::new();
        for (ci, col) in self.columns.iter_mut().enumerate() {
            for (ui, u) in col.units.iter_mut().enumerate() {
                if !u.alive && !u.credited {
                    u.credited = true;
                    out.push((col.army, self.classes[u.class].score, u.hit_by, ci, ui));
                }
            }
        }
        out
    }

    /// Multiplayer over the original protocol: only the `[NStationary]` objects stay; the
    /// moving columns are emptied (each machine would move its own; their units keep their
    /// places in `actors`, which then name nothing).
    pub fn statics_only(&mut self) {
        for c in &mut self.columns {
            if !c.fixed {
                c.units.clear();
            }
        }
        for a in &mut self.actors {
            if a.1.is_some_and(|(c, _)| !self.columns[c].fixed) {
                a.1 = None;
            }
        }
    }

    /// No static comes back (track playback).
    pub fn no_respawn(&mut self) {
        for c in &mut self.columns {
            c.respawn = None;
        }
    }

    /// Dogfights: a destroyed gun, light, balloon or ship static comes back, whole, after its
    /// kind's respawn time × 1…1.2 (`send_DeathCommand`, the respawn in `Move.tick`).
    fn respawn_statics(&mut self) {
        let clock = self.clock;
        for (ci, col) in self.columns.iter_mut().enumerate() {
            let Some(t) = col.respawn else { continue };
            for u in &mut col.units {
                if u.alive {
                    continue;
                }
                match u.respawn_at {
                    None => {
                        let mut rng = crate::weapons::Rng::new(clock.to_bits() ^ ci as u64);
                        u.respawn_at = Some(clock + rng.range(t, t * 1.2));
                    }
                    Some(at) if clock >= at && u.credited => {
                        u.alive = true;
                        u.ship = ShipState::default();
                        u.hit_by = None;
                        u.credited = false;
                        u.respawn_at = None;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Co-op: another machine destroyed unit (column, unit), `by` whom (see `hit_by`); a unit
    /// already dead stays as it is.
    pub fn destroy_remote(&mut self, col: usize, unit: usize, by: Option<usize>) {
        let alive = self
            .columns
            .get(col)
            .and_then(|c| c.units.get(unit))
            .is_some_and(|u| u.alive);
        if !alive {
            return;
        }
        self.columns[col].units[unit].hit_by = by;
        self.destroy(Victim::Unit(col, unit));
    }

    /// Places the units relative to the camera and returns the meshes to draw.
    pub fn prepare(&mut self, r: &Renderer, eye: DVec3) -> Vec<&GpuMesh> {
        for c in &mut self.classes {
            if c.gpu.is_none() {
                if let Some(m) = c.mesh.take() {
                    c.gpu = Some(r.upload(&m));
                }
            }
        }
        if self.cable_gpu.is_none() {
            if let Some(m) = self.cable.take() {
                self.cable_gpu = Some(r.upload(&m));
            }
        }
        // `TowStringMeshDraw`: every deck wire end to end; a caught one from each end to the
        // hook.
        let mut segments: Vec<(DVec3, DVec3)> = Vec::new();
        if self.cable_gpu.is_some() {
            for col in &self.columns {
                for u in &col.units {
                    let Some(deck) = &self.classes[u.class].deck else {
                        continue;
                    };
                    if !u.alive || (u.pos - eye).length() > 3000.0 {
                        continue;
                    }
                    let (o, rot, _) = self.ship_pose(u);
                    for (a, b) in &deck.wires {
                        let (a, b) = (o + rot * a.as_dvec3(), o + rot * b.as_dvec3());
                        match self
                            .caught
                            .iter()
                            .find(|c| (c.0 - a).length() < 1.0 && (c.1 - b).length() < 1.0)
                        {
                            Some(&(_, _, hook)) => segments.extend([(a, hook), (b, hook)]),
                            None => segments.push((a, b)),
                        }
                    }
                }
            }
        }
        if let Some(base) = &self.cable_gpu {
            while self.cable_inst.len() < segments.len() {
                self.cable_inst.push(r.instance_of(base));
            }
        }
        for (g, (a, b)) in self.cable_inst.iter().zip(&segments) {
            let d = *b - *a;
            let rot = DQuat::from_rotation_arc(DVec3::X, d.normalize_or(DVec3::X));
            r.set_transform(
                g,
                DMat4::from_scale_rotation_translation(
                    DVec3::new(d.length(), 1.0, 1.0),
                    rot,
                    *a - eye,
                )
                .as_mat4(),
            );
            r.set_nodes(g, &self.cable_nodes);
        }
        // Ships settle, sink and rock; wrecked vehicles sink a little and lean.
        let poses: Vec<(DVec3, DQuat)> = self
            .columns
            .iter()
            .flat_map(|c| c.units.iter())
            .map(|u| {
                if self.classes[u.class].ship {
                    let (o, rot, _) = self.ship_pose(u);
                    (o, rot)
                } else if u.alive {
                    (u.pos, DQuat::from_rotation_z(u.yaw))
                } else {
                    (
                        u.pos - DVec3::new(0.0, 0.0, 0.3),
                        DQuat::from_rotation_z(u.yaw) * DQuat::from_rotation_x(0.15),
                    )
                }
            })
            .collect();
        let mut k = 0;
        for col in &mut self.columns {
            for u in &mut col.units {
                let (at, rot) = poses[k];
                k += 1;
                let c = &self.classes[u.class];
                let Some(base) = &c.gpu else { continue };
                if (u.pos - eye).length() > 12_000.0 {
                    continue;
                }
                let g = u.gpu.get_or_insert_with(|| r.instance_of(base));
                r.set_transform(g, DMat4::from_rotation_translation(rot, at - eye).as_mat4());
                r.set_nodes(g, &c.nodes);
            }
        }
        self.columns
            .iter()
            .flat_map(|c| c.units.iter())
            .filter(|u| (u.pos - eye).length() <= 12_000.0)
            .filter_map(|u| u.gpu.as_ref())
            .chain(self.cable_inst.iter().take(segments.len()))
            .collect()
    }
}

fn dist(a: &RoadPoint, b: &RoadPoint) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn road_length(r: &[RoadPoint]) -> f64 {
    r.windows(2).map(|w| dist(&w[0], &w[1])).sum()
}

/// The segment `s` metres along the road lies in, and how far into it.
fn segment_at(r: &[RoadPoint], s: f64) -> (usize, f64) {
    let mut left = s;
    for i in 0..r.len() - 1 {
        let d = dist(&r[i], &r[i + 1]);
        if left <= d || i == r.len() - 2 {
            return (i, left.min(d));
        }
        left -= d;
    }
    (0, 0.0)
}

/// Position and direction `s` metres along the road.
fn point_at(r: &[RoadPoint], s: f64) -> (DVec2, DVec2) {
    let (i, t) = segment_at(r, s);
    let (a, b) = (
        DVec2::new(r[i].x, r[i].y),
        DVec2::new(r[i + 1].x, r[i + 1].y),
    );
    let dir = (b - a).normalize_or(DVec2::X);
    (a + dir * t, dir)
}

/// A unit class's model and motion data: `technics.ini` and `ships.ini` by the class's short name
/// (`Tank$BT5` → `[BT5]`), else the first `3do/…` model its code names (trains).
fn unit_class(
    vfs: &Vfs,
    classes: &il2_data::Classes,
    technics: &SectFile,
    ships: &SectFile,
    class: &str,
    mesh_key: &str,
) -> Option<UnitClass> {
    let short = class.rsplit('$').next().unwrap_or(class);
    let num = |s: &il2_formats::sectfile::Section, k: &str| {
        s.get(k)
            .and_then(il2_formats::sectfile::atof)
            .map(f64::from)
    };
    let mut airport = false;
    let mut armoured = true;
    let (him, speed, spacing, ship, armour) = if class.contains(".ships.") {
        let s = ships.section(short)?;
        airport = num(s, "IsAirport").is_some_and(|v| v != 0.0);
        (
            s.get("Mesh")?.trim().to_owned(),
            num(s, "Speed").map_or(5.0, |v| v / 3.6 * 2.0),
            250.0,
            true,
            0.0,
        )
    } else if let Some(s) = technics.section(short).filter(|_| class.contains('$')) {
        let mesh = s
            .get(mesh_key)
            .or_else(|| s.get("MeshSummer"))?
            .trim()
            .to_owned();
        armoured = [
            "PanzerBodyBack",
            "PanzerBodyTop",
            "PanzerBodySide",
            "PanzerHeadTop",
        ]
        .iter()
        .map(|k| num(s, k).unwrap_or(0.001))
        .fold(f64::MAX, f64::min)
            > 0.015;
        (
            mesh,
            num(s, "SpeedAverage").map_or(20.0, |v| v / 3.6),
            num(s, "BestSpace").map_or(15.0, |v| v.max(8.0) * 1.6),
            false,
            num(s, "PanzerBodyTop").unwrap_or(0.002),
        )
    } else {
        let full = class.replace('/', ".");
        let mesh = classes.class_strings(&full).into_iter().find(|s| {
            let l = s.to_ascii_lowercase();
            l.starts_with("3do/") && (l.ends_with(".him") || l.ends_with(".sim"))
        })?;
        armoured = false;
        (mesh, 40.0 / 3.6, 18.0, false, 0.008)
    };
    let hulls = std::sync::Arc::new(if ship {
        crate::world::load_hulls(vfs, &him)
    } else {
        Vec::new()
    });
    if ship && std::env::var_os("IL2_TRACE").is_some() {
        eprintln!(
            "ship {short}: {} collision hulls",
            hulls.iter().map(Vec::len).sum::<usize>()
        );
    }
    let mut loader = Loader::new(vfs);
    let mut mesh = loader.load_hier(&him, false).ok()?;
    mesh.textures = loader.take_images();
    let rig = loader.hier_rig(&him);
    let names: Vec<String> = rig.as_ref().map(|r| r.names.clone()).unwrap_or_default();
    let nodes = rig.map(|r| r.pose(&[])).unwrap_or_default();
    let mut boxes: Vec<Option<(Vec3, Vec3)>> = vec![None; nodes.len().max(1)];
    for v in &mesh.vertices {
        let Some(b) = boxes.get_mut(v.node as usize) else {
            continue;
        };
        let p = Vec3::from(v.pos);
        *b = Some(b.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))));
    }
    let nodes = if nodes.is_empty() {
        vec![Mat4::IDENTITY]
    } else {
        nodes
    };
    let deck = if airport {
        let hooks = loader.hier_hook_frames(&him, &nodes).unwrap_or_default();
        let d = crate::deck::Deck::build(&mesh, &nodes, &hooks);
        if d.is_none() {
            eprintln!("warning: carrier {short}: no deck surface");
        }
        d
    } else {
        None
    };
    // The ship's parts and strengths (`ships.ini` `[Type:PartN]`, or the type's own section).
    let (parts, strength, ship_speed) = if ship {
        let mut parts = Vec::new();
        for k in 0.. {
            let sect = format!("{short}:Part{k}");
            let Some(sx) = ships.section(&sect) else {
                break;
            };
            let get = |key: &str| sx.get(key).map(|v| v.trim().to_owned());
            let numk = |key: &str| {
                sx.get(key)
                    .and_then(il2_formats::sectfile::atof)
                    .map(f64::from)
            };
            let find = |n: &str| names.iter().position(|x| x.eq_ignore_ascii_case(n));
            let Some(base) = get("BaseChunk") else {
                continue;
            };
            let Some(bi) = find(&base) else { continue };
            let mut chunk_nodes = vec![bi];
            for a in 0..4 {
                if let Some(i) = get(&format!("AdditionalCollisionChunk{a}")).and_then(|n| find(&n))
                {
                    chunk_nodes.push(i);
                }
            }
            let based = get("strengthBasedOnThisSection");
            let Some(stre) = read_strength(ships, based.as_deref(), &sect) else {
                continue;
            };
            let vital = sx.get("Vital").is_some().then(|| {
                [
                    numk("damageDepth").unwrap_or(0.0),
                    numk("damagePitch").unwrap_or(0.0),
                    numk("damageRoll").unwrap_or(0.0),
                    numk("damageTime").unwrap_or(1.0),
                ]
            });
            let m = nodes.get(bi).copied().unwrap_or(Mat4::IDENTITY);
            let offs = m.w_axis.truncate().as_dvec3();
            // `getChunkVisibilityR`: how far the chunk's geometry reaches from its origin.
            let r = boxes_r(&mesh, bi).unwrap_or(1.0);
            let gun = get("gunBasedOnThisSection")
                .filter(|_| sx.get("TrackingOnly").is_none())
                .map(|section| {
                    let head = get("GunHeadChunk")
                        .and_then(|n| find(&n))
                        .and_then(|i| nodes.get(i))
                        .map_or(offs, |m| m.w_axis.truncate().as_dvec3());
                    let yaw = numk("HeadMinYaw").zip(numk("HeadMaxYaw"));
                    PartGun { section, head, yaw }
                });
            parts.push(ShipPart {
                nodes: chunk_nodes,
                hull: base.to_ascii_lowercase().starts_with("hull"),
                offs,
                r,
                stre,
                vital,
                gun,
            });
        }
        let strength = parts
            .is_empty()
            .then(|| read_strength(ships, None, short))
            .flatten();
        let sp = ships
            .section(short)
            .and_then(|s| s.get("Speed"))
            .and_then(il2_formats::sectfile::atof)
            .map_or(5.0, |v| v as f64 / 3.6);
        (parts, strength, sp)
    } else {
        (Vec::new(), None, 0.0)
    };
    let tech = (!ship && technics.section(short).is_some() && class.contains('$'))
        .then(|| short.to_owned());
    let tsec = tech.as_deref().and_then(|t| technics.section(t));
    let best_space = tsec
        .and_then(|s| num(s, "BestSpace"))
        .map_or(15.0, |v| v.clamp(0.1, 100.0));
    let armed = tsec.is_some_and(|s| s.get("Gun").is_some());
    Some(UnitClass {
        tgt: target_kinds(&classes.interfaces(class)),
        tech,
        best_space,
        armed,
        tank: class
            .trim_start_matches("com.maddox.il2.objects.")
            .starts_with("vehicles.tanks."),
        train: class
            .trim_start_matches("com.maddox.il2.objects.")
            .starts_with("trains."),
        artillery: class.contains(".artillery."),
        parts,
        strength,
        ship_speed,
        mesh: Some(mesh),
        gpu: None,
        nodes,
        boxes,
        hulls,
        speed,
        spacing,
        ship,
        armour,
        armoured,
        deck,
        score: None,
    })
}

/// The farthest vertex of node `node` from the node's origin (`getChunkVisibilityR`).
fn boxes_r(mesh: &MeshData, node: usize) -> Option<f64> {
    mesh.vertices
        .iter()
        .filter(|v| v.node as usize == node)
        .map(|v| Vec3::from(v.pos).length() as f64)
        .reduce(f64::max)
}

/// `Explosion.receivedTNT_1meter`: the TNT reaching something `d` m from a burst (no cut-off
/// radius in OpenIL2).
fn tnt_1m(power: f64, d: f64) -> f64 {
    if d < 1.0 {
        power
    } else {
        power / (d * d)
    }
}

/// `Explosion.receivedTNT_1meterWater`: the same through water, from a burst `depth` m down
/// (at most 15).
fn tnt_1m_water(power: f64, d: f64, depth: f64) -> f64 {
    let depth = depth.min(15.0);
    let k = 6.2 + depth * 1.75;
    if d < 1.0 {
        power
    } else {
        (power * k / (d * d * d).sqrt()).min(power)
    }
}

/// Whether ship-frame point `q` lies in node `node`'s geometry box (1 m margin): a burst on
/// that chunk.
fn in_chunk(c: &UnitClass, node: usize, q: Vec3) -> bool {
    let (Some(Some((lo, hi))), Some(m)) = (c.boxes.get(node), c.nodes.get(node)) else {
        return false;
    };
    let l = m.inverse().transform_point3(q);
    l.cmpge(*lo - Vec3::ONE).all() && l.cmple(*hi + Vec3::ONE).all()
}

/// A blast on a ship (`msgExplosion`): a burst on a part's chunk hits that part, and every
/// other part takes what reaches it. Returns the ship's position if this sank it.
fn ship_blast(
    u: &mut Unit,
    c: &UnitClass,
    at: DVec3,
    power: f64,
    hp_div: f64,
    clock: f64,
    rng: &mut crate::weapons::Rng,
) -> Option<DVec3> {
    let rot = DQuat::from_rotation_z(u.yaw);
    let q = (rot.inverse() * (at - u.pos)).as_vec3();
    if let Some(st) = c.strength {
        // `ShipGeneric`: one life.
        let on = (0..c.nodes.len()).any(|n| in_chunk(c, n, q));
        let hurt = if on {
            let v = power * rng.range(0.5, 1.6);
            (v >= st.hit_min).then(|| (v - st.hit_min) / st.hit_max)
        } else {
            let r = Ground::footprint(c).map_or(10.0, |(lo, hi)| (hi - lo).length() / 2.0);
            let d = (at - u.pos).length() - r;
            let v = tnt_1m_water(power, d, -at.z) * rng.range(0.5, 1.6);
            // The runtime takes the hit threshold off here too.
            (v >= st.near_min).then(|| (v - st.hit_min) / st.near_max)
        };
        if let Some(h) = hurt {
            u.ship.life -= h;
            if u.ship.life <= 0.0 {
                return kill_ship(u, clock);
            }
        }
        return None;
    }
    let right = q.y < 0.0;
    let direct = (0..c.parts.len())
        .find(|&k| u.ship.parts[k].1 != 2 && c.parts[k].nodes.iter().any(|&n| in_chunk(c, n, q)));
    let mut sunk = None;
    if let Some(k) = direct {
        let st = c.parts[k].stre;
        let v = power * rng.range(0.5, 1.6) * hp_div;
        if v >= st.hit_min {
            u.ship.parts[k].2 = right;
            u.ship.parts[k].0 += (v - st.hit_min) / st.hit_max;
            if u.ship.record {
                u.ship
                    .net_dmg
                    .push((k, (v - st.hit_min) / st.hit_max, right));
            }
            sunk = sunk.or(injure(u, c, k, clock, rng));
        }
    }
    for k in 0..c.parts.len() {
        if Some(k) == direct || u.ship.parts[k].1 == 2 || !u.alive {
            continue;
        }
        let part = &c.parts[k];
        let centre = u.pos + rot * part.offs;
        let d = (centre - at).length() - part.r;
        let v = if at.z < 0.0 && part.hull && power > 2.0 {
            tnt_1m_water(power, d, -at.z)
        } else {
            tnt_1m(power, d)
        } * rng.range(1.0, 1.1)
            * hp_div;
        if v >= part.stre.near_min {
            u.ship.parts[k].2 = right;
            u.ship.parts[k].0 += v / part.stre.near_max;
            if u.ship.record {
                u.ship.net_dmg.push((k, v / part.stre.near_max, right));
            }
            sunk = sunk.or(injure(u, c, k, clock, rng));
        }
    }
    sunk
}

/// `InjurePart` and `visualsInjurePart`: part `k` damaged (from 2/3 for a vital part) or
/// destroyed (damage 1). A vital part's damage settles the ship deeper, pitched and rolled
/// (towards the side hit), and over 0.2 slows it (`computeSpeedReduction`). The ship sinks when
/// a vital part is destroyed.
fn injure(
    u: &mut Unit,
    c: &UnitClass,
    k: usize,
    clock: f64,
    rng: &mut crate::weapons::Rng,
) -> Option<DVec3> {
    let part = &c.parts[k];
    let (dmg, state, right) = u.ship.parts[k];
    if let Some(v) = part.vital {
        if dmg > 0.2 {
            let q = (((dmg * 128.0) as i32 - 1).clamp(0, 127)) as f64 / 128.0;
            let sp = c.ship_speed;
            let cap = (0.4 * sp + (1.0 - q) * 2.0 * sp).round();
            u.ship.speed_cap = Some(u.ship.speed_cap.map_or(cap, |c| c.min(cap)));
        }
        let black = 2.0 / 3.0;
        if dmg < black {
            return None;
        }
        let _ = v;
    } else if dmg < 1.0 {
        return None;
    }
    if dmg < 1.0 {
        if state == 1 {
            return None;
        }
        u.ship.parts[k].1 = 1;
    } else {
        u.ship.parts[k] = (1.0, 2, right);
    }
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!(
            "ship part {k} {} at {:.0?}{}",
            if dmg < 1.0 { "damaged" } else { "destroyed" },
            u.pos,
            if part.vital.is_some() { " (vital)" } else { "" }
        );
    }
    if let Some([depth, pitch, roll, time]) = part.vital {
        let b = current_body(&u.ship, clock);
        let side = if right { -1.0 } else { 1.0 };
        let t = (rng.range(0.7, 1.3) * time).min(1200.0);
        u.ship.b0 = b;
        u.ship.b1 = Body {
            depth: u.ship.b1.depth + rng.range(0.8, 1.0) * depth,
            pitch: u.ship.b1.pitch + rng.range(0.8, 1.0) * pitch,
            roll: u.ship.b1.roll + rng.range(0.8, 1.0) * roll * side,
        };
        u.ship.t0 = clock;
        u.ship.t1 = clock + t;
    }
    let lost = (0..c.parts.len()).any(|j| c.parts[j].vital.is_some() && u.ship.parts[j].1 == 2);
    if lost {
        return kill_ship(u, clock);
    }
    None
}

/// A ship's damage so far (to see whether a blow told).
fn ship_health(u: &Unit) -> (f64, f64) {
    (
        u.ship.life,
        u.ship.parts.iter().map(|p| p.0 + p.1 as f64).sum(),
    )
}

fn kill_ship(u: &mut Unit, _clock: f64) -> Option<DVec3> {
    if !u.alive {
        return None;
    }
    u.alive = false;
    u.ship.dying = true;
    Some(u.pos)
}

/// Where the settling stands at `clock`.
fn current_body(s: &ShipState, clock: f64) -> Body {
    if clock >= s.t1 {
        let mut b = s.b1;
        if let Some(d) = s.sink_depth {
            let k = ((clock - s.t1) / (s.t_stop - s.t1).max(1e-6)).clamp(0.0, 1.0);
            b.depth = s.b1.depth + (d - s.b1.depth) * k;
        }
        return b;
    }
    let k = ((clock - s.t0) / (s.t1 - s.t0).max(1e-6)).clamp(0.0, 1.0);
    Body {
        depth: s.b0.depth + (s.b1.depth - s.b0.depth) * k,
        pitch: s.b0.pitch + (s.b1.pitch - s.b0.pitch) * k,
        roll: s.b0.roll + (s.b1.roll - s.b0.roll) * k,
    }
}

/// `computeSeaDepth`: the first land within 355 m (rings every 10 m, every 30°) makes it
/// shallow (`scale`·r/355 m); none, 1000 m.
fn sea_depth(field: &HeightField, at: DVec3, scale: f64) -> f64 {
    let mut r = 5.0;
    while r <= 355.0 {
        for a in (0..12).map(|i| (i as f64 * 30.0).to_radians()) {
            if !field.is_water(at.x + r * a.cos(), at.y + r * a.sin()) {
                return scale * (r / 355.0);
            }
        }
        r += 10.0;
    }
    1000.0
}

/// `computeSinkingParams`: a dead ship goes down, in deep water bow or stern first and heeled
/// hard, in shallow water settling on the bottom.
fn start_sinking(
    u: &mut Unit,
    c: &UnitClass,
    field: &HeightField,
    clock: f64,
    rng: &mut crate::weapons::Rng,
) {
    u.ship.dying = false;
    let b = current_body(&u.ship, clock);
    if c.strength.is_some() {
        // `ShipGeneric`: 40 s to roll over to ±(30…50)° pitch and up to ±30° roll, sinking at
        // 0.55 m/s to the bottom.
        let mut pitch = 50.0 - rng.range(0.0, 20.0);
        if rng.uniform() < 0.5 {
            pitch = -pitch;
        }
        let roll = 30.0 - rng.range(0.0, 60.0);
        let depth = sea_depth(field, u.pos, 50.0) * (1.0 + rng.range(0.0, 0.2));
        u.ship.b0 = b;
        u.ship.b1 = Body {
            depth: b.depth + 0.55 * 40.0,
            pitch,
            roll,
        };
        u.ship.t0 = clock;
        u.ship.t1 = clock + 40.0;
        u.ship.sink_depth = Some(depth.max(u.ship.b1.depth));
        u.ship.t_stop = u.ship.t1 + (depth - u.ship.b1.depth).max(0.0) / 0.55;
        return;
    }
    let depth = (sea_depth(field, u.pos, 150.0) * rng.range(1.0, 1.25)).min(400.0);
    let mut k = rng.range(0.2, 0.25);
    let (t, pitch, roll);
    if depth >= 200.0 {
        t = rng.range(90.0, 110.0);
        pitch = 50.0 - rng.range(0.0, 20.0);
        roll = rng.range(15.0, 32.0);
    } else {
        t = rng.range(30.0, 40.0);
        pitch = 4.5 - rng.range(0.0, 2.5);
        roll = rng.range(6.0, 13.0);
    }
    let first = t * k;
    if depth >= 200.0 {
        k *= 1.6;
    }
    let rest = ((depth - first) / k).max(1.0);
    let sgn = |x: f64| if x > 0.0 { 1.0 } else { -1.0 };
    let b1 = u.ship.b1;
    u.ship.b0 = b;
    u.ship.b1 = Body {
        depth: b1.depth + first,
        pitch: (b1.pitch + sgn(b1.pitch) * pitch).clamp(-80.0, 80.0),
        roll: (b1.roll + sgn(b1.roll) * roll).clamp(-80.0, 80.0),
    };
    u.ship.t0 = clock;
    u.ship.t1 = clock + t * 10.0;
    u.ship.sink_depth = Some(u.ship.b1.depth + rest * k);
    u.ship.t_stop = u.ship.t1 + rest;
}

/// `AutoChooseFormation`: each unit's distance behind the head and offset from the road's
/// middle. Single file, or (`wide`) as many abreast as the road's `width` takes at `space`
/// apart, rows alternating one fewer and staggered; three or more abreast with too few units to
/// fill two rows halve the rows.
fn formation_slots(wide: bool, n: usize, space: f64, width: f64) -> Vec<(f64, f64)> {
    let mut across = ((width / space) as usize).clamp(1, n.max(1));
    if !wide || across <= 1 {
        return (0..n).map(|i| (i as f64 * space, 0.0)).collect();
    }
    if across >= 3 && n < 2 * (across - 1) {
        across = (across / 2).max(2);
    }
    let mut out = Vec::with_capacity(n);
    let mut row = 0;
    while out.len() < n {
        let in_row = if row % 2 == 0 { across - 1 } else { across };
        let len = (in_row as f64 - 1.0) * space;
        for k in 0..in_row.min(n - out.len()) {
            out.push((row as f64 * space, -len / 2.0 + k as f64 * space));
        }
        row += 1;
    }
    out
}

/// The narrowest road width between road distances `a` and `b` (widths over 100 count as 60,
/// bridge points don't count).
fn road_width(road: &[RoadPoint], a: f64, b: f64) -> f64 {
    let mut acc = 0.0;
    let mut w = f64::MAX;
    for k in 0..road.len() {
        if k > 0 {
            acc += dist(&road[k - 1], &road[k]);
        }
        let next = road.get(k + 1).map_or(acc, |r| acc + dist(&road[k], r));
        if next >= a && acc <= b && road[k].width > 0.0 {
            let rw = if road[k].width > 100.0 {
                60.0
            } else {
                road[k].width
            };
            w = w.min(rw);
        }
    }
    if w == f64::MAX {
        10.0
    } else {
        w
    }
}

#[cfg(test)]
mod formation_tests {
    use super::formation_slots;

    #[test]
    fn single_file_and_staggered() {
        let s = formation_slots(false, 3, 10.0, 60.0);
        assert_eq!(s, vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]);
        // 30 m road, 10 m apart: 3 abreast; 3 units < 2·(3−1) halves to 2 abreast:
        // rows of 1, 2.
        let s = formation_slots(true, 3, 10.0, 30.0);
        assert_eq!(s, vec![(0.0, 0.0), (10.0, -5.0), (10.0, 5.0)]);
        // 4 units stay 3 abreast: rows of 2 and (2 of) 3.
        let s = formation_slots(true, 4, 10.0, 30.0);
        assert_eq!(s, vec![(0.0, -5.0), (0.0, 5.0), (10.0, -10.0), (10.0, 0.0)]);
        // 8 units 3 abreast: rows of 2, 3, 2, 1.
        let s = formation_slots(true, 8, 10.0, 30.0);
        assert_eq!(s.len(), 8);
        assert_eq!(
            &s[..5],
            &[
                (0.0, -5.0),
                (0.0, 5.0),
                (10.0, -10.0),
                (10.0, 0.0),
                (10.0, 10.0)
            ]
        );
    }
}

#[cfg(test)]
mod respawn_tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(
            respawn_kind("vehicles.artillery.Artillery$Flak18_88mm", false),
            Some(3)
        );
        assert_eq!(
            respawn_kind("vehicles.lights.Searchlight$SL_ManualBlue", false),
            Some(4)
        );
        assert_eq!(
            respawn_kind("ships.Ship$Destroyer_USSR_Type7", true),
            Some(0)
        );
        assert_eq!(respawn_kind("ships.Ship$Tral", false), Some(1));
        assert_eq!(respawn_kind("vehicles.cars.Car$GAZ_M1", false), None);
    }

    /// In a dogfight a destroyed gun comes back after its respawn time × 1…1.2; in other
    /// missions it stays down.
    #[test]
    fn gun_comes_back_in_dogfights() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let field = HeightField::from_raw(4, 4, &[0; 16]);
        for dogfight in [true, false] {
            let born = if dogfight {
                "[BornPlace]\n  1 1000 100 100\n"
            } else {
                ""
            };
            let text = format!(
                "[MAIN]\n  MAP Kiev/load.ini\n[NStationary]\n  1_Static vehicles.artillery.\
                 Artillery$Flak18_88mm 1 50 50 0 0 0 1 0\n[RespawnTime]\n  Artillery 30\n{born}"
            );
            let m = Mission::parse(text.as_bytes());
            assert_eq!((m.dogfight, m.respawn[3]), (dogfight, 30.0));
            let mut g = Ground::from_mission(&vfs, &fms, &m, &field, "summer");
            assert_eq!(g.columns.len(), 1);
            g.destroy(Victim::Unit(0, 0));
            g.take_deaths();
            let mut back = None;
            for k in 0..800 {
                g.step(&field, None, 0.1);
                if g.columns[0].units[0].alive {
                    back = Some(k as f64 * 0.1);
                    break;
                }
            }
            match back {
                Some(t) => assert!(dogfight && (29.0..=36.5).contains(&t), "{t}"),
                None => assert!(!dogfight),
            }
        }
    }

    /// A big ship told over the network (`relay.md`, "Big ships"): a mirror given the
    /// master's part states and settling ends where the master is; a mirror records its own
    /// part damage for the master.
    #[test]
    fn big_ship_over_the_network() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let field = HeightField::from_raw(4, 4, &[0; 16]);
        let text = "[MAIN]\n  MAP Kiev/load.ini\n[NStationary]\n  1_Static ships.Ship$\
                    Destroyer_USSR_Type7 1 500 500 0 0 0 1 0\n";
        let m = Mission::parse(text.as_bytes());
        let mut master = Ground::from_mission(&vfs, &fms, &m, &field, "summer");
        let mut mirror = Ground::from_mission(&vfs, &fms, &m, &field, "summer");
        let s0 = master.big_ship_net(0, 0).expect("a big ship");
        assert_eq!(s0.speed, 127);
        assert!(s0.states.iter().all(|&b| b == 0));
        // A vital part badly hurt: damaged, the ship settles and slows.
        let c = &master.classes[master.columns[0].units[0].class];
        let k = (0..c.parts.len())
            .find(|&k| c.parts[k].vital.is_some())
            .expect("a vital part");
        let mut rng = crate::weapons::Rng::new(7);
        assert!(master
            .ship_part_damage(0, 0, k, 0.8, true, Some(3), &mut rng)
            .is_none());
        let s1 = master.big_ship_net(0, 0).unwrap();
        assert_eq!((s1.states[k / 4] >> (2 * (k % 4))) & 3, 1);
        assert!(s1.speed < 127);
        assert!(s1.b1[0] > 0.0 && s1.t1 > s1.t0);
        mirror.ship_message(0, 0, &crate::net_server::big_parts(&s1, false));
        mirror.ship_message(0, 0, &crate::net_server::big_drown(&s1, s1.t1 - s1.clock));
        let s2 = mirror.big_ship_net(0, 0).unwrap();
        assert_eq!((s2.states.clone(), s2.speed), (s1.states.clone(), s1.speed));
        for i in 0..3 {
            assert!((s2.b1[i] - s1.b1[i]).abs() < 0.1, "{:?} {:?}", s2.b1, s1.b1);
        }
        assert!(((s2.t1 - s2.clock) - (s1.t1 - s1.clock)).abs() < 0.1);
        // The death message: time, killer, then the sinking.
        let d = crate::net_server::big_death(&s1, 0x8005, 1234, true);
        assert_eq!(d.len(), 1 + 8 + 2 + 16 + 8);
        assert_eq!(u16::from_be_bytes([d[9], d[10]]), 0x8005);
        // A mirror's own blast is kept for the master.
        mirror.record_ship_damage(true);
        let at = mirror.columns[0].units[0].pos;
        mirror.explode(at, 50.0, 0, &mut rng);
        let dmg = mirror.take_ship_damage();
        assert!(!dmg.is_empty() && dmg.iter().all(|d| d.0 == 0 && d.1 == 0 && d.3 > 0.0));
        assert!(mirror.take_ship_damage().is_empty());
    }
}
