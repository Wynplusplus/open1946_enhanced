//! The mission's other aircraft: AI flights spawned from `[Wing]` sections, flown by `ai::AiPilot`
//! with the AI flight model, drawn with shared meshes.

use crate::ai::{AiPilot, Phase};
use crate::airframe::Airframe;
use crate::weapons::{self, Bullet, Gun, Projectile, Rng, Store};
use crate::world::{self, AircraftAssets};
use glam::{DMat3, DMat4, DVec3};
use il2_fm::Sim;
use il2_formats::map::HeightField;
use il2_formats::mission::{Mission, Wing};
use il2_render::{GpuMesh, MeshData, Renderer};
use il2_vfs::Vfs;
use std::collections::HashMap;

struct ClassAssets {
    assets: AircraftAssets,
    /// Its visibility sphere (`hier.him` `VisibilitySphere`) and short name
    /// (`iconFar_shortClassName`), for the far icons.
    vis_r: f64,
    short: String,
    mesh: Option<MeshData>,
    gpu: Option<GpuMesh>,
    /// Its score entry (`ScoreRegister`).
    score: Option<(i32, f64, f64)>,
}

/// A radio order the player gave (`game.order`): what the wingman does until the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioOrder {
    /// `Target_All`, `Attack_Fighters`, `Attack_Bombers`: the nearest enemy aircraft of the kind.
    AttackAll,
    AttackFighters,
    AttackBombers,
    /// `Attack_My_Target`: that aircraft (`others` id).
    AttackTarget(usize),
    /// `Cover_Me`: enemies near the player, else formation on the player.
    CoverMe,
    /// `Rejoin`: back into formation, no attacks.
    Rejoin,
    /// `Break`: leave formation and fight at will.
    Break,
    /// `Aborting` (Technical): turn for home.
    ReturnHome,
}

/// A turret of an AI aircraft that a remote pilot mans (co-op, `NetGunner`).
#[derive(Clone, Debug)]
pub struct MannedTurret {
    /// The remote gunner (its network id).
    pub gunner: u32,
    /// The turret (0 for `Turret1`) and the trigger group it fires.
    pub turret: usize,
    pub trigger: i32,
    /// Its angles (degrees: yaw right positive, pitch up) and trigger as last told.
    pub yaw: f64,
    pub pitch: f64,
    pub fire: bool,
    /// Seconds since the last update: the guns fall silent after 2 s without one.
    pub age: f64,
}

pub struct AiPlane {
    /// What `decide` has the pilot say this pass (`setPriorities`' "clear my tail").
    shout: Option<Shout>,
    pub name: String,
    /// Its number as painted (`typedName`).
    pub typed: String,
    /// The class chain (formation shapes and spacing) and the current formation and spacing.
    lineage: Vec<String>,
    formation: (u8, f64),
    /// The player's last radio order to this aircraft.
    pub radio: Option<RadioOrder>,
    pub army: u8,
    /// Its regiment's branch (`Regiment.branch`: `de`, `un`, `in`, …), for the debriefing's
    /// kill marks.
    pub branch: String,
    /// Its regiment's country (`Regiment.country`: Shared Kills Historical).
    pub country: String,
    class: usize,
    pub sim: Sim,
    pub pilot: AiPilot,
    pub airframe: Airframe,
    gpu: Option<GpuMesh>,
    trace_t: f64,
    pub guns: Vec<Gun>,
    /// Bombs and rockets.
    pub stores: Vec<Store>,
    /// Its flight and whether the player leads that flight.
    pub wing: String,
    player_leads: bool,
    think: f64,
    /// The runtime's maneuvers (`maneuver.rs`) flying combat; the autopilot flies the route.
    pub man: crate::maneuver::Maneuver,
    /// Ticks since the last task decision (`Pilot.update` decides every 8).
    decide: u32,
    /// Tick counter for looking around (every 32 ticks).
    look: u32,
    /// Its place in the flight (0 leads).
    pub slot: usize,
    /// Engine positions (body axes, from the `_Engine<n>Smoke` hooks): where attackers aim.
    engines_pos: Vec<DVec3>,
    /// An attack aircraft (`TypeStormovik`), a bomber (`TypeBomber`), and how many gunner
    /// positions it has.
    stormovik: bool,
    bomber: bool,
    /// A transport (`TypeTransport`).
    transport: bool,
    gunners: usize,
    /// The ground target this pilot attacks (`target_ground`), by object name: it stays
    /// after the flight's waypoint moves on.
    /// Taken off the map: a landed aircraft whose engines stopped (`MsgDestroy` after 12 s),
    /// or one of a wing that has not appeared yet (`starts_at`).
    pub removed: bool,
    /// A delayed wing's aircraft (`StartTime`): the clock time it appears at.
    starts_at: Option<f64>,
    /// Seconds since it came to a stop after landing.
    parked_t: f64,
    /// An F4U (`ground_attack_kind`: Tiny Tim attacks).
    f4u: bool,
    /// A D3A, Ju 87 or MXY-7: classes that look for ground targets at a `GATTACK` waypoint
    /// whatever they carry.
    ga_class: bool,
    /// Who damaged it last and before that (0 the player, 1 + n AI aircraft n), and whether
    /// its death has been credited.
    pub damagers: [Option<usize>; 2],
    credited: bool,
    /// Its loss has been reported to the player (Kill Info), and its bail-out on the radio.
    kill_logged: bool,
    bail_said: bool,
    /// The leader's calls (`Maneuver`): it has fought (`WeWereInAttack`/`WeWereInGAttack`);
    /// "5 minutes", "1 minute" and "mission accomplished" said.
    fought: bool,
    said: [bool; 3],
    /// Whether its giving up (`setReadyToDie`) has been seen, for the mayday.
    dying_seen: bool,
    /// When a bomber leader next looks about for its calls (`AIFlightModel`, every 44 ticks).
    chat_next: f64,
    /// Co-op: the aircraft is flown by pilot `id` on another machine (or by the host): no AI
    /// and no physics here, its pose follows that pilot's states; not drawn or hit here (the
    /// pilot's own aircraft is).
    pub human: Option<u32>,
    /// The player's Drop Bombs On My Command (`CT.dropWithPlayer`): the bombs go when the
    /// player's do.
    pub drop_with_player: bool,
    /// The class can angle its torpedoes' gyros (`TypeHasToKG`).
    tokg: bool,
    /// A boom-and-zoom fighter (`TypeBNZFighter`).
    bnz: bool,
    /// Left its flight to go home (`setReadyToReturn`: a flight of its own).
    alone: bool,
    /// Turned to defend with no bombs aboard as an attack aircraft: asks the next of its
    /// flight to cover it (`Pilot.setPriorities`; done in `cover_requests`).
    ask_cover: bool,
    /// Control runs seen cut (aileron, elevator, rudder), for the one-off damage rolls.
    cut_seen: [bool; 3],
    /// `PILOT_DEAD` (44): the stick where the dead pilot left it (elevator, aileron).
    dead_stick: Option<(f64, f64)>,
    /// Enemies the gunners have picked up (`visCheckTurret`), and when they look again.
    gun_seen: Vec<usize>,
    gun_look: f64,
    /// Co-op: a turret a remote pilot mans (`NetGunner`), steered and fired by its updates.
    pub manned: Option<MannedTurret>,
    /// The ground unit this pilot attacks (`target_ground`, a `ground.rs` id).
    ground_unit: Option<usize>,
    /// Smoke and fire of its damaged systems.
    trails: crate::smoke::Trails,
}

impl Traffic {
    /// AI aircraft `n`'s class (`air.IL_2_1940Early`).
    pub fn plane_class(&self, n: usize) -> Option<&str> {
        let p = self.planes.get(n)?;
        Some(&self.classes.get(p.class)?.assets.class)
    }

    /// Plane `i`'s visibility sphere and short class name (the far icons).
    pub fn icon_info(&self, i: usize) -> (f64, &str) {
        let c = &self.classes[self.planes[i].class];
        (c.vis_r, &c.short)
    }
}

/// Damage owners from `REMOTE` on are co-op client pilots (`REMOTE` + their pilot number).
pub const REMOTE: usize = 2_000_000;

pub struct Traffic {
    classes: Vec<ClassAssets>,
    /// Per class: each turret's watch side (`obsDir`), turret 1 first.
    obs: HashMap<usize, Vec<u8>>,
    /// Per class: each turret's rest frame (chunk `Turret<k>A` at rest), turret 1 first.
    turret_rest: HashMap<usize, Vec<DMat3>>,
    pub planes: Vec<AiPlane>,
    /// The player's side.
    pub player_army: u8,
    /// Crew members who bailed out this tick: position, orientation, velocity, side.
    pub paras_new: Vec<(DVec3, glam::DQuat, DVec3, u8)>,
    /// The mission's year (formation shapes).
    year: u32,
    /// The world's wind with Wind & Turbulence on: AI aircraft in the air fly in its steady
    /// part (`AIFlightModel`, `getVectorAI`).
    pub wind: Option<il2_fm::wind::Wind>,
    /// Enemy flights know where the player is from the start (the menu's 1-on-1 dogfight,
    /// an arranged duel; OpenIL2).
    pub reveal_player: bool,
    /// Co-op client: the AI aircraft are the host's, posed from its states (`coop_apply`).
    pub puppet: bool,
    /// Simulation time (s), for the pilots' aim error.
    clock: f64,
    /// The player's flight and place in it.
    pub player_wing: Option<String>,
    player_slot: Option<usize>,
    /// Enemy flights each flight has seen (`AirGroup.enemies`), by flight.
    known: HashMap<String, std::collections::HashSet<String>>,
    /// Explosions of aircraft flown into their targets this step (point, kg TNT).
    pub booms: Vec<(DVec3, f64)>,
    /// AI aircraft that broke off a ground attack out of ammunition this step, for the radio
    /// (`speakEndOfAmmo`).
    pub out_of_ammo: Vec<usize>,
    /// Ground-attack calls waiting for `leader_calls`.
    ground_calls: Vec<LeaderCall>,
    /// Answers to cover requests (`requestCoverFor`): the helper, the pilot asking (AI
    /// indices) and the answer: 0 unable, 1 coming, 2 all clear (`speakHelpFromAir`), 3 cover
    /// provided (`speakCoverProvided`).
    pub cover_calls: Vec<(usize, usize, u8)>,
    /// AI aircraft that just started pulling up low (`Maneuver` 2, `speakPullUp`).
    pub pull_ups: Vec<usize>,
    /// AI aircraft shot at this step that call out: index, shooter (0 the player, 1 + m) and
    /// what they say.
    pub shouts: Vec<(usize, usize, Shout)>,
    /// AI aircraft that turned on their leader's attacker this step: index, the leader (0 the
    /// player, 1 + m) and the clock word placing the attacker.
    pub check_six: Vec<(usize, usize, String)>,
    /// The opening-attack network (from the install's `DT.dll`), the flights that have made
    /// their opening attack (`bInitAttack` cleared), and the cloud type and base.
    love: Option<std::sync::Arc<crate::group_love::LoveNet>>,
    opened: std::collections::HashSet<String>,
    clouds: (i32, f64),
    /// Local time at the start, date and latitude, and the light they give (`vis`), worked
    /// out again every minute.
    sky: (f64, (u32, u32, u32), f64),
    pub light: crate::vis::Light,
    /// The clouds, when drawn (the difficulty's Clouds), for sight.
    pub cloud_sky: Option<std::sync::Arc<crate::clouds::Sky>>,
    light_t: f64,
    /// What the player's aircraft shows: smoke or fire, fire or gunfire, gunfire.
    pub player_look: (bool, bool, bool),
    /// The player's own danger: the attacker felt most (an `Other` id), the danger felt
    /// (0..1) and the last coefficient (`RealFlightModel` keeps them as any `Pilot`).
    player_danger: (Option<usize>, f64, f64),
    /// Enemies the player's gunners have picked up (`visCheckTurret`), and when they look
    /// again.
    player_gun_seen: Vec<usize>,
    /// The player's gunners picked up an enemy with none in sight before (`tMode` 0 → 1):
    /// the nearest one (`Voice.speakRearGunEA`).
    pub gunner_spotted: Option<usize>,
    /// A fighter newly threatens the player (`Pilot.setAsDanger` → `speakDanger(4)`).
    pub player_attacked: bool,
    player_gun_look: f64,
    /// Per flight: `outNum` after a failed search, and where its pilots last saw each enemy
    /// (`convPoint`).
    out_num: HashMap<String, i32>,
    conv: HashMap<String, HashMap<usize, (DVec3, usize, u64)>>,
    /// Per flight: its enemy flights in the order they became known (`enemies`), whether the
    /// first fighter flight among them is set (`enemyFighters`), the flight it was sent
    /// after (`targetGroup`), whether it is in an air attack (task 3), and how long it holds
    /// off a new one (`timeOutForTaskSwitch`, s).
    enemy_order: HashMap<String, Vec<String>>,
    enemy_fighters: std::collections::HashSet<String>,
    target_group: HashMap<String, String>,
    air_attack: std::collections::HashSet<String>,
    hold: HashMap<String, f64>,
    /// Flights in a ground attack (`AirGroup` task `ATTACK_GROUND`) and how they find targets.
    gtarg: HashMap<String, GTarg>,
    /// Airfields holding their runway for an aircraft cleared to land (`landingRequest`,
    /// seconds left), keyed by the touchdown point.
    landing_hold: HashMap<(i64, i64), f64>,
    /// `Airport.takeoffRequest`: seconds a runway (keyed by its takeoff point) stays held after a
    /// clearance (300 ticks).
    takeoff_hold: HashMap<(i64, i64), f64>,
    /// Flight patterns being flown, by flight (`AirGroup.setCAP`).
    caps: HashMap<String, Cap>,
    /// `AirportCarrier.landingRequest` per ship: seconds the deck stays held after a clearance.
    carrier_hold: HashMap<(String, usize), f64>,
    /// Runway ends, for how soon a force-landed aircraft is taken away (near one: 30 s).
    airfields: Vec<glam::DVec2>,
    /// The player's place in the takeoff queue: metres down the runway from its start.
    pub player_queue_shift: Option<f64>,
}

/// The airfield a landing pilot uses (`landingRequest` is per airport; OpenIL2 keys it by the
/// touchdown point).
fn airfield_key(p: &crate::ai::AiPilot) -> Option<(i64, i64)> {
    let t = p.circuit.last()?.pos;
    Some(((t.x / 100.0).round() as i64, (t.y / 100.0).round() as i64))
}

/// `AirGroup.gTargMode`: a column or ship (each pilot takes a random live unit of it) or a
/// point with a radius (any enemy unit near it).
#[derive(Clone)]
enum GMode {
    Chief(String),
    Point(DVec3, f64),
}

#[derive(Clone)]
/// A flight pattern in flight: its waypoints `first..=last` (the last over the first), the
/// rounds still to fly, the climb per round (m), the timer (s, 0 for none) and when it runs out.
struct Cap {
    first: usize,
    last: usize,
    cycles: u32,
    alt: f64,
    delay: f64,
    until: Option<f64>,
}

struct GTarg {
    mode: GMode,
    found: bool,
    destroyed: bool,
    /// Target kinds only (`ground::TGT_*`; 0 any): the radio's Ground Targets orders.
    kinds: u8,
}

impl GTarg {
    fn new(mode: GMode) -> GTarg {
        GTarg {
            mode,
            found: false,
            destroyed: false,
            kinds: 0,
        }
    }

    /// `AirGroup.setGAttackObject`.
    fn pick(&mut self, g: &crate::ground::Ground, army: u8, rng: &mut Rng) -> Option<usize> {
        let t = match &self.mode {
            GMode::Chief(name) => g.random_from_chief(name, rng),
            GMode::Point(p, r) => g.nearest_enemy_of(*p, *r, army, self.kinds, rng),
        };
        if t.is_some() {
            self.found = true;
            self.destroyed = false;
        } else if self.found {
            self.destroyed = true;
            self.found = false;
        }
        t
    }
}

/// Regiment name -> army (1 red, 2 blue) from `PaintSchemes/regiments.ini`.
pub fn armies(vfs: &Vfs) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let Ok(d) = vfs.read("PaintSchemes/regiments.ini") else {
        return out;
    };
    let f = il2_formats::SectFile::parse(&d);
    for (sect, army) in [("Red", 1u8), ("Blue", 2u8)] {
        if let Some(s) = f.section_ci(sect) {
            for (k, _) in &s.entries {
                out.insert(k.to_ascii_lowercase(), army);
            }
        }
    }
    out
}

/// A wing's army: its name without the squadron and flight digits names the regiment.
pub fn wing_army(armies: &HashMap<String, u8>, wing: &str) -> u8 {
    let reg = &wing[..wing.len().saturating_sub(2)];
    armies.get(&reg.to_ascii_lowercase()).copied().unwrap_or(1)
}

impl Traffic {
    /// Spawns every AI aircraft of the mission (the player's wingmen included).
    pub fn from_mission(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        m: &Mission,
        field: &HeightField,
        runways: &[il2_formats::statics::Placed],
        ships: Option<&crate::ground::Ground>,
    ) -> Traffic {
        let slots = deck_slots(m);
        let armies = armies(vfs);
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let score_db = crate::score::ScoreDb::new(&classes_db);
        let mut armoury = weapons::Armoury::default();
        let player_army = m
            .player_wing
            .as_deref()
            .map_or(1, |w| wing_army(&armies, w));
        let mut t = Traffic {
            obs: HashMap::new(),
            turret_rest: HashMap::new(),
            classes: Vec::new(),
            planes: Vec::new(),
            player_army,
            paras_new: Vec::new(),
            reveal_player: false,
            puppet: false,
            year: 1943,
            wind: None,
            clock: 0.0,
            player_wing: m.player_wing.clone(),
            player_slot: Some(m.player_num as usize),
            known: HashMap::new(),
            booms: Vec::new(),
            out_of_ammo: Vec::new(),
            ground_calls: Vec::new(),
            cover_calls: Vec::new(),
            pull_ups: Vec::new(),
            shouts: Vec::new(),
            check_six: Vec::new(),
            love: None,
            opened: Default::default(),
            clouds: (0, 1000.0),
            sky: (12.0, (1943, 6, 15), 50.0),
            cloud_sky: None,
            light: crate::vis::Light::new(12.0, (1943, 6, 15), 50.0, 0, 1000.0),
            light_t: 0.0,
            out_num: HashMap::new(),
            conv: HashMap::new(),
            enemy_order: HashMap::new(),
            enemy_fighters: Default::default(),
            target_group: HashMap::new(),
            air_attack: Default::default(),
            hold: HashMap::new(),
            player_look: (false, false, false),
            player_danger: (None, 0.0, 0.0),
            player_gun_seen: Vec::new(),
            gunner_spotted: None,
            player_attacked: false,
            player_gun_look: 0.0,
            gtarg: HashMap::new(),
            landing_hold: HashMap::new(),
            takeoff_hold: HashMap::new(),
            caps: HashMap::new(),
            carrier_hold: HashMap::new(),
            player_queue_shift: None,
            airfields: Vec::new(),
        };
        t.love = vfs
            .read("DT.dll")
            .ok()
            .and_then(|d| crate::group_love::LoveNet::from_dll(&d))
            .map(std::sync::Arc::new);
        t.clouds = (m.cloud_type, m.cloud_height);
        t.year = m.year;
        let (month, day) = m.date.unwrap_or((6, 15));
        t.sky = (m.time_hours, (m.year.max(1900), month, day), 50.0);
        t.light = crate::vis::Light::new(t.sky.0, t.sky.1, t.sky.2, m.cloud_type, m.cloud_height);
        let mut by_class: HashMap<String, usize> = HashMap::new();
        for wing in &m.wings {
            let is_player = m.player_wing.as_deref() == Some(&wing.name);
            // One model per class, regiment and skin: the regiment decides the markings, the
            // mission's `skin<k>` the colours.
            let mut per_plane: [Option<usize>; 4] = [None; 4];
            for (k, slot) in per_plane.iter_mut().enumerate() {
                if k >= wing.planes as usize {
                    break;
                }
                let skin = wing.skins[k].clone();
                let key = format!(
                    "{}|{}|{}",
                    wing.class,
                    &wing.name[..wing.name.len().saturating_sub(2)],
                    skin.as_deref().unwrap_or("")
                );
                if let Some(&c) = by_class.get(&key) {
                    *slot = Some(c);
                    continue;
                }
                let image = skin.as_deref().and_then(|f| {
                    let air = crate::skins::key_of(vfs, &wing.class)?;
                    crate::skins::load(vfs.root(), &air, f)
                });
                match world::load_aircraft_painted(
                    vfs,
                    fms,
                    &wing.class,
                    false,
                    &world::markings(vfs, fms, &wing.class, &wing.name, 0, false),
                    image.as_ref(),
                    world::country_of(vfs, &wing.name).as_deref(),
                ) {
                    Ok(mut assets) => {
                        let mesh = std::mem::take(&mut assets.mesh);
                        let vis_r = vfs
                            .read(&assets.him)
                            .ok()
                            .and_then(|d| il2_formats::him::Hier::parse(&d).ok())
                            .and_then(|h| h.visibility_radius)
                            .map_or(8.0, f64::from);
                        let full = format!("com.maddox.il2.objects.{}", wing.class);
                        let short = match classes_db
                            .class_properties(&full)
                            .get("iconFar_shortClassName")
                        {
                            Some(il2_data::anim::Value::Str(s)) => s.clone(),
                            _ => wing.class.rsplit('.').next().unwrap_or("").to_owned(),
                        };
                        t.classes.push(ClassAssets {
                            vis_r,
                            short,
                            assets,
                            mesh: Some(mesh),
                            gpu: None,
                            score: score_db.lookup(&classes_db, &wing.class),
                        });
                        by_class.insert(key, t.classes.len() - 1);
                        *slot = Some(t.classes.len() - 1);
                    }
                    Err(e) => {
                        eprintln!("AI flight {}: {e}", wing.name);
                        break;
                    }
                }
            }
            for i in 0..wing.planes as usize {
                if is_player && i == m.player_num as usize {
                    continue;
                }
                let Some(class) = per_plane[i.min(3)] else {
                    continue;
                };
                let a = &t.classes[class].assets;
                let deck = ships.zip(slots.get(&(wing.name.clone(), i)));
                let (mut sim, mut pilot) = match deck.and_then(|(g, &(ref chief, unit, slot))| {
                    spawn_on_deck(a, wing, i, g, chief, unit, slot)
                }) {
                    Some(sp) => sp,
                    None => spawn(a, wing, i, field, runways),
                };
                sim.systems.parachutes = wing.parachute;
                if let Some(l) = wing
                    .waypoints
                    .iter()
                    .find(|w| w.kind.starts_with("LANDING"))
                {
                    pilot.landing_ship = l
                        .target
                        .clone()
                        .filter(|(t, _)| t.ends_with("_Chief"))
                        .map(|(t, u)| (t, u as usize));
                    if pilot.landing_ship.is_none() {
                        // `Airport.makeLandWay`: the circuit of the runway end nearest the
                        // waypoint, touching down into the runway.
                        if let Some(end) = world::nearest_runway_end(runways, l.x, l.y) {
                            let ground = |x: f64, y: f64| field.height_at(x, y);
                            pilot.circuit = crate::ai::land_way(end, &l.kind, &sim.ac, &ground);
                            pilot.straight_in = l.kind.ends_with("_104");
                            let td = pilot.circuit[pilot.circuit.len() - 1].pos;
                            let td = DVec3::new(td.x, td.y, field.height_at(td.x, td.y));
                            pilot.landing_runway = Some((td, end.2 + std::f64::consts::PI));
                        }
                    } else if let Some((o, x, v)) = pilot
                        .landing_ship
                        .as_ref()
                        .zip(ships)
                        .and_then(|((c, u), g)| g.carrier_frame(c, *u, true))
                    {
                        // `AirportCarrier.landWay`, rebuilt on the moving ship every step.
                        pilot.circuit = crate::ai::carrier_way(o, x, &sim.ac);
                        pilot.ship_speed = Some(v.length());
                    } else if let Some((x, y, heading)) = world::takeoff_spot(runways, l.x, l.y) {
                        let (fx, fy) = (heading.cos(), heading.sin());
                        let (tx, ty) = (x + fx * 300.0, y + fy * 300.0);
                        pilot.landing_runway =
                            Some((DVec3::new(tx, ty, field.height_at(tx, ty)), heading));
                    }
                }
                let mut sim = sim;
                sim.ai = true;
                sim.structure.twin_fin = a.twin_fin;
                sim.fuel *= (wing.fuel_percent / 100.0).clamp(0.0, 1.0);
                let airframe = Airframe::new(
                    a.rig.names.clone(),
                    a.rig.parents.clone(),
                    &a.hidden,
                    a.gear_chunks.clone(),
                );
                let reg = il2_data::markings::Regiment::load(
                    vfs,
                    &wing.name[..wing.name.len().saturating_sub(2)],
                );
                // The number its paint scheme gives it (`typedName`), for the far icons.
                let digits: Vec<i32> = wing
                    .name
                    .chars()
                    .rev()
                    .take(2)
                    .filter_map(|c| c.to_digit(10).map(|d| d as i32))
                    .collect();
                let typed = match (&reg, &digits[..]) {
                    (Some(r), &[flight, squadron]) => classes_db
                        .typed_name(&wing.class, r, squadron, flight, i as i32)
                        .unwrap_or_default(),
                    _ => String::new(),
                };
                t.planes.push(AiPlane {
                    shout: None,
                    typed,
                    name: format!("{}{}", wing.name, i),
                    army: wing_army(&armies, &wing.name),
                    branch: reg.as_ref().map(|r| r.branch.clone()).unwrap_or_default(),
                    country: reg.map(|r| r.country).unwrap_or_default(),
                    class,
                    sim,
                    pilot,
                    airframe,
                    gpu: None,
                    trace_t: 0.0,
                    guns: Self::guns(&mut armoury, &classes_db, &wing.class, &wing.weapons, a),
                    stores: {
                        let w = classes_db.aircraft_weapons(&wing.class).unwrap_or_default();
                        weapons::mount_stores(&classes_db, &w, &wing.weapons, &a.hook_frames)
                    },
                    wing: wing.name.clone(),
                    player_leads: is_player && m.player_num == 0,
                    think: 0.0,
                    man: crate::maneuver::Maneuver::new(
                        wing.skills.get(i).copied().unwrap_or(1),
                        (t.planes.len() as u64 + 1) * 7919,
                    ),
                    decide: 0,
                    look: 0,
                    slot: i,
                    engines_pos: a
                        .hook_frames
                        .iter()
                        .filter(|(h, _)| {
                            let h = h.to_ascii_lowercase();
                            h.starts_with("_engine") && h.ends_with("smoke")
                        })
                        .map(|(_, m)| m.w_axis.truncate().as_dvec3())
                        .collect(),
                    stormovik: a.stormovik,
                    bomber: a.bomber,
                    transport: a.transport,
                    gunners: a.turret_arcs.as_ref().map_or(0, |t| t.len()),
                    ground_unit: None,
                    // A delayed wing waits off the map (`Mission.loadWings`: not the player's).
                    removed: !is_player && wing.start_time > 0.0,
                    starts_at: (!is_player && wing.start_time > 0.0)
                        .then_some(wing.start_time * 60.0),
                    parked_t: 0.0,
                    alone: false,
                    ask_cover: false,
                    f4u: classes_db.lineage(&wing.class).iter().any(|c| c == "F4U"),
                    damagers: [None; 2],
                    credited: false,
                    kill_logged: false,
                    radio: None,
                    bail_said: false,
                    fought: false,
                    said: [false; 3],
                    dying_seen: false,
                    chat_next: 0.0,
                    human: None,
                    drop_with_player: false,
                    lineage: Vec::new(),
                    formation: (0, 0.0),
                    ga_class: classes_db
                        .lineage(&wing.class)
                        .iter()
                        .any(|c| matches!(c.as_str(), "D3A" | "JU_87" | "MXY_7")),
                    tokg: classes_db
                        .interfaces(&wing.class)
                        .iter()
                        .any(|i| i == "TypeHasToKG"),
                    bnz: classes_db
                        .interfaces(&wing.class)
                        .iter()
                        .any(|i| i == "TypeBNZFighter"),
                    cut_seen: [false; 3],
                    dead_stick: None,
                    gun_seen: Vec::new(),
                    gun_look: 0.0,
                    manned: None,
                    trails: Default::default(),
                });
                let (fighter, stormovik, dive) = {
                    let a = &t.classes[class].assets;
                    (a.fighter, a.stormovik, a.dive_bomber)
                };
                if let Some(q) = t.planes.last_mut() {
                    q.man.fighter = fighter;
                    q.man.stormovik = stormovik;
                    q.man.dive_bomber = dive;
                    q.lineage = classes_db.lineage(&wing.class);
                    q.formation = (0, formation_spacing(&q.lineage));
                    q.man.follow_offset = formation_offset(&q.lineage, 0, i, m.year);
                }
            }
        }
        t.queue_takeoffs(m, field, runways);
        t.airfields = runways
            .iter()
            .map(|r| glam::DVec2::new(r.x as f64, r.y as f64))
            .collect();
        eprintln!(
            "AI: {} aircraft in {} classes",
            t.planes.len(),
            t.classes.len()
        );
        t
    }

    /// One AI aircraft flying straight from `pos` towards `toward` (tests and gunnery practice).
    pub fn single(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        class: &str,
        pos: DVec3,
        toward: DVec3,
        speed: f64,
    ) -> Option<Traffic> {
        let mut assets = world::load_aircraft_with(vfs, fms, class, false)
            .map_err(|e| eprintln!("target {class}: {e}"))
            .ok()?;
        let mesh = std::mem::take(&mut assets.mesh);
        let mut sim = world::spawn_at(assets.fm.clone(), pos, toward, speed);
        sim.ai = true;
        sim.structure.twin_fin = assets.twin_fin;
        let d = toward - pos;
        let far = pos + d.normalize() * 200_000.0;
        let wp = il2_formats::mission::Waypoint {
            kind: "NORMFLY".into(),
            x: far.x,
            y: far.y,
            z: pos.z,
            speed: speed * 3.6,
            target: None,
            extra: Vec::new(),
        };
        let mut pilot = AiPilot::new(vec![wp], 0, 0, 2);
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let guns = Self::guns(
            &mut weapons::Armoury::default(),
            &classes_db,
            class,
            "default",
            &assets,
        );
        pilot.ct.gear = 0.0;
        let airframe = Airframe::new(
            assets.rig.names.clone(),
            assets.rig.parents.clone(),
            &assets.hidden,
            assets.gear_chunks.clone(),
        );
        Some(Traffic {
            obs: HashMap::new(),
            turret_rest: HashMap::new(),
            classes: vec![ClassAssets {
                vis_r: 8.0,
                short: String::new(),
                assets,
                mesh: Some(mesh),
                gpu: None,
                score: crate::score::ScoreDb::new(&classes_db).lookup(&classes_db, class),
            }],
            player_army: 2,
            paras_new: Vec::new(),
            reveal_player: false,
            puppet: false,
            year: 1943,
            wind: None,
            clock: 0.0,
            player_wing: None,
            player_slot: None,
            known: HashMap::new(),
            booms: Vec::new(),
            out_of_ammo: Vec::new(),
            ground_calls: Vec::new(),
            cover_calls: Vec::new(),
            pull_ups: Vec::new(),
            shouts: Vec::new(),
            check_six: Vec::new(),
            love: None,
            opened: Default::default(),
            clouds: (0, 1000.0),
            sky: (12.0, (1943, 6, 15), 50.0),
            cloud_sky: None,
            light: crate::vis::Light::new(12.0, (1943, 6, 15), 50.0, 0, 1000.0),
            light_t: 0.0,
            out_num: HashMap::new(),
            conv: HashMap::new(),
            enemy_order: HashMap::new(),
            enemy_fighters: Default::default(),
            target_group: HashMap::new(),
            air_attack: Default::default(),
            hold: HashMap::new(),
            player_look: (false, false, false),
            player_danger: (None, 0.0, 0.0),
            player_gun_seen: Vec::new(),
            gunner_spotted: None,
            player_attacked: false,
            player_gun_look: 0.0,
            gtarg: HashMap::new(),
            landing_hold: HashMap::new(),
            takeoff_hold: HashMap::new(),
            caps: HashMap::new(),
            carrier_hold: HashMap::new(),
            player_queue_shift: None,
            airfields: Vec::new(),
            planes: vec![AiPlane {
                shout: None,
                name: "target".into(),
                typed: String::new(),
                army: 1,
                branch: String::new(),
                country: String::new(),
                class: 0,
                sim,
                pilot,
                airframe,
                gpu: None,
                trace_t: 0.0,
                guns,
                stores: Vec::new(),
                wing: "target".into(),
                player_leads: false,
                think: 0.0,
                man: crate::maneuver::Maneuver::new(1, 1),
                decide: 0,
                look: 0,
                slot: 0,
                engines_pos: Vec::new(),
                stormovik: false,
                bomber: false,
                transport: false,
                gunners: 0,
                ground_unit: None,
                removed: false,
                starts_at: None,
                parked_t: 0.0,
                alone: false,
                ask_cover: false,
                f4u: false,
                ga_class: false,
                damagers: [None; 2],
                credited: false,
                kill_logged: false,
                radio: None,
                bail_said: false,
                fought: false,
                said: [false; 3],
                dying_seen: false,
                chat_next: 0.0,
                human: None,
                drop_with_player: false,
                lineage: Vec::new(),
                formation: (0, 0.0),
                tokg: false,
                bnz: false,
                cut_seen: [false; 3],
                dead_stick: None,
                gun_seen: Vec::new(),
                gun_look: 0.0,
                manned: None,
                trails: Default::default(),
            }],
        })
    }

    fn guns(
        armoury: &mut weapons::Armoury,
        classes: &il2_data::Classes,
        class: &str,
        loadout: &str,
        a: &AircraftAssets,
    ) -> Vec<Gun> {
        let w = classes.aircraft_weapons(class).unwrap_or_default();
        weapons::mount(armoury, classes, &w, loadout, &a.hook_frames)
    }

    /// The tracer and bullet types the AI guns use, for `effects::Tracers`.
    pub fn gun_specs(&self) -> Vec<std::sync::Arc<weapons::GunSpec>> {
        self.planes
            .iter()
            .flat_map(|p| p.guns.iter().map(|g| g.spec.clone()))
            .collect()
    }

    /// One AI aircraft with a loadout flying a route from `pos` (tests).
    pub fn with_route(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        class: &str,
        loadout: &str,
        pos: DVec3,
        speed: f64,
        way: Vec<il2_formats::mission::Waypoint>,
    ) -> Option<Traffic> {
        let toward = way
            .first()
            .map_or(pos + DVec3::X, |w| DVec3::new(w.x, w.y, pos.z));
        let mut t = Self::single(vfs, fms, class, pos, toward, speed)?;
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let w = classes_db.aircraft_weapons(class).unwrap_or_default();
        let a = &t.classes[0].assets;
        let p = &mut t.planes[0];
        p.stores = weapons::mount_stores(&classes_db, &w, loadout, &a.hook_frames);
        p.pilot.way = way;
        p.pilot.cur = 0;
        p.name = "test".into();
        Some(t)
    }

    /// One line per aircraft: where it is and what it does (diagnostics).
    pub fn report(&self, field: &HeightField) -> String {
        let mut out = String::new();
        for p in &self.planes {
            let s = &p.sim;
            out += &format!(
                "{:10} army {} {:?} wp {} pos {:.0} {:.0} agl {:.0} {:.0} km/h{}\n",
                p.name,
                p.army,
                p.pilot.phase,
                p.pilot.cur,
                s.pos.x,
                s.pos.y,
                s.pos.z - field.height_at(s.pos.x, s.pos.y),
                s.vel.length() * 3.6,
                if s.structure.destroyed {
                    " DESTROYED"
                } else if p.starts_at.is_some() {
                    " WAITING"
                } else {
                    ""
                }
            );
        }
        out
    }

    /// Position, velocity and army of every AI aircraft still flying.
    /// `AirGroup.update`, air task: the attack ends once nobody in the flight can fight on
    /// (`somebodyAttacks`: a leader or lone pilot, fit, with ammunition), and the flight then
    /// holds off a new attack for 90 group updates (one flight is updated per tick).
    fn air_attack_end(&mut self, others: &[crate::maneuver::Other], flights: f64, dt: f64) {
        for h in self.hold.values_mut() {
            *h -= dt;
        }
        let wings: Vec<String> = self.air_attack.iter().cloned().collect();
        for w in wings {
            let mates: Vec<(usize, &AiPlane)> = self
                .planes
                .iter()
                .enumerate()
                .filter(|(_, q)| q.wing == w && !q.removed)
                .collect();
            let fighting = mates
                .iter()
                .any(|(_, q)| q.man.task == crate::maneuver::TASK_ATTACK_AIR);
            let wingman = |q: &AiPlane| {
                q.slot % 2 == 1
                    && self.enemy_fighters.contains(&w)
                    && mates
                        .iter()
                        .any(|(_, l)| l.slot + 1 == q.slot && !l.sim.structure.destroyed)
            };
            let able = mates.iter().any(|&(k, q)| {
                !wingman(q)
                    && others.iter().any(|o| o.id == 1 + k && o.ok)
                    && q.guns.iter().any(|g| g.trigger < 2 && g.ammo > 0)
            });
            if !able {
                self.hold.insert(w.clone(), 90.0 * (flights + 2.0) * dt);
                self.air_attack.remove(&w);
            } else if !fighting {
                self.air_attack.remove(&w);
            }
        }
    }

    /// `AirGroup.update`, ground task: the attack ends when nobody is at it any more, someone
    /// has made 7 passes or the targets are all gone; the flight returns to its route past the
    /// attack waypoint.
    fn ground_attack_end(&mut self, mut ended: Vec<String>) {
        use crate::maneuver::{TASK_ATTACK_GROUND, TASK_FLY_WAYPOINT, TASK_WAIT};
        for (wing, st) in &self.gtarg {
            let mine = self.planes.iter().filter(|q| &q.wing == wing);
            let busy = mine.clone().any(|q| {
                !q.sim.structure.destroyed
                    && q.pilot.phase == Phase::Cruise
                    && q.man.task != TASK_WAIT
            });
            let passes = mine.clone().any(|q| q.man.gattack_counter >= 7);
            if !busy || passes || st.destroyed {
                ended.push(wing.clone());
            }
        }
        for wing in ended {
            if self.gtarg.remove(&wing).is_none() {
                continue;
            }
            for q in self.planes.iter_mut().filter(|q| q.wing == wing) {
                q.man.gattack_counter = 0;
                q.ground_unit = None;
                if matches!(q.man.task, TASK_ATTACK_GROUND | TASK_WAIT) {
                    q.man.set_task(TASK_FLY_WAYPOINT);
                    q.man.clear_stack();
                    q.man.set_maneuver(crate::maneuver::NONE);
                }
                let at_gattack = q
                    .pilot
                    .way
                    .get(q.pilot.cur)
                    .is_some_and(|w| w.kind.starts_with("GATTACK"));
                if at_gattack && q.pilot.cur + 1 < q.pilot.way.len() {
                    q.pilot.cur += 1;
                }
            }
        }
    }

    pub fn contacts(&self) -> Vec<(DVec3, DVec3, u8)> {
        self.planes
            .iter()
            .filter(|p| !p.sim.structure.destroyed && !p.removed)
            .map(|p| (p.sim.pos, p.sim.vel, p.army))
            .collect()
    }

    /// Hit targets for the AI aircraft (ids 1 + index).
    pub fn targets(&self, out: &mut Vec<crate::hitbox::Target>) {
        for (n, p) in self
            .planes
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.removed && p.human.is_none())
        {
            let c = &self.classes[p.class].assets;
            let mut nodes = world::pose(c, &p.sim);
            p.airframe.apply(&mut nodes, &p.sim);
            let mut t = crate::hitbox::Target::new(1 + n, p.sim.pos, p.sim.ori, &nodes, &c.boxes)
                .with_hulls(&c.hulls);
            t.foe = p.army != self.player_army;
            out.push(t);
        }
    }

    /// The player's flight mates: AI index, place in the flight, lost, pilot dead, bailed out.
    /// The player's flight: index, place, lost, pilot dead, bailed out, pilot wounded, and where
    /// it ended (x, y).
    #[allow(clippy::type_complexity)]
    pub fn player_flight(&self) -> Vec<(usize, usize, bool, bool, bool, bool, (f64, f64))> {
        let Some(wing) = self.player_wing.as_deref() else {
            return Vec::new();
        };
        self.planes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.wing == wing)
            .map(|(n, p)| {
                let s = &p.sim.systems;
                (
                    n,
                    p.slot,
                    p.sim.structure.destroyed || p.removed && s.bailing_out,
                    s.crew.first().is_some_and(|&w| w >= 100),
                    s.bailing_out,
                    s.crew.first().is_some_and(|&w| w > 0 && w < 100),
                    (p.sim.pos.x, p.sim.pos.y),
                )
            })
            .collect()
    }

    /// The AI aircraft lost and the AI pilots killed, per army (red, blue).
    pub fn losses(&self) -> ([u32; 2], [u32; 2]) {
        let (mut planes, mut crew) = ([0; 2], [0; 2]);
        for p in &self.planes {
            let side = (p.army.clamp(1, 2) - 1) as usize;
            if p.sim.structure.destroyed || p.removed && p.sim.systems.bailing_out {
                planes[side] += 1;
            }
            if p.sim.systems.crew.first().is_some_and(|&w| w >= 100) {
                crew[side] += 1;
            }
        }
        (planes, crew)
    }

    /// The player's place in the flight.
    pub fn player_slot(&self) -> Option<usize> {
        self.player_slot
    }

    /// AI aircraft `n` was damaged by `owner` (0 the player, 1 + m AI aircraft m, `REMOTE` + id
    /// a co-op client pilot).
    pub fn hit_by(&mut self, n: usize, owner: usize) {
        let Some(p) = self.planes.get_mut(n) else {
            return;
        };
        if owner == 1 + n || owner == usize::MAX || p.sim.structure.destroyed {
            return;
        }
        if p.damagers[0] != Some(owner) {
            p.damagers = [Some(owner), p.damagers[0]];
        }
    }

    /// Aircraft destroyed since the last call: index, army, score entry (`ScoreRegister`),
    /// who gets the kill (the last to damage it), who shares it (the one before) and the
    /// regiment's branch.
    #[allow(clippy::type_complexity)]
    pub fn take_deaths(
        &mut self,
    ) -> Vec<(
        usize,
        u8,
        Option<(i32, f64, f64)>,
        Option<usize>,
        Option<usize>,
        String,
    )> {
        let mut out = Vec::new();
        for (n, p) in self.planes.iter_mut().enumerate() {
            if p.sim.structure.destroyed && !p.credited {
                p.credited = true;
                out.push((
                    n,
                    p.army,
                    self.classes[p.class].score,
                    p.damagers[0],
                    p.damagers[1],
                    p.branch.clone(),
                ));
            }
        }
        out
    }

    /// Enemy aircraft newly destroyed by the player, for the HUD (`ScoreCounter.enemyDestroyed`):
    /// whether each kill is shared (with `shared` kills allowed).
    pub fn new_player_kills(&mut self, shared: bool) -> Vec<bool> {
        let army = self.player_army;
        let mut out = Vec::new();
        for p in self.planes.iter_mut() {
            if !p.sim.structure.destroyed || p.kill_logged || p.army == army || p.army == 0 {
                continue;
            }
            p.kill_logged = true;
            let [killer, assist] = p.damagers;
            let assist = if shared { assist } else { None };
            if killer == Some(0) {
                out.push(assist.is_some());
            } else if assist == Some(0) {
                out.push(true);
            }
        }
        out
    }

    /// The player's place for the radio menu (`orders::Role`): its place in its flight, the
    /// flight's size, the flight's place in the squadron and the squadron's flights present.
    pub fn order_role(&self, player_index: usize) -> Option<crate::orders::Role> {
        let w = self.player_wing.as_deref()?;
        let (sq, k) = w.split_at(w.len().saturating_sub(1));
        let flight = k.parse::<usize>().unwrap_or(0).min(3);
        let mut flights = [false; 4];
        flights[flight] = true;
        for p in &self.planes {
            if p.wing.len() == w.len() && p.wing.starts_with(sq) {
                if let Ok(f) = p.wing[sq.len()..].parse::<usize>() {
                    if f < 4 {
                        flights[f] = true;
                    }
                }
            }
        }
        let planes = 1 + self.planes.iter().filter(|p| p.wing == w).count();
        Some(crate::orders::Role {
            index: player_index,
            planes,
            flight,
            flights,
            transport: false,
        })
    }

    /// The AI aircraft an order goes to (`cset`), alive and not flown by a pilot.
    pub fn command_set(&self, set: crate::orders::Set, player_index: usize) -> Vec<usize> {
        use crate::orders::Set;
        let Some(w) = self.player_wing.as_deref() else {
            return Vec::new();
        };
        let sq = &w[..w.len().saturating_sub(1)];
        let ok = |p: &AiPlane| !p.removed && !p.sim.structure.destroyed && p.human.is_none();
        let in_wing = |p: &AiPlane, name: &str| p.wing == name;
        let mut out: Vec<usize> = self
            .planes
            .iter()
            .enumerate()
            .filter(|(_, p)| ok(p))
            .filter(|(_, p)| match set {
                Set::Wingman => in_wing(p, w) && player_index < 3 && p.slot == player_index + 1,
                Set::Section => in_wing(p, w) && (p.slot == 2 || p.slot == 3),
                Set::OwnFlight => in_wing(p, w),
                Set::Flight(k) => in_wing(p, &format!("{sq}{k}")),
                Set::Squadron => {
                    p.wing.len() == w.len()
                        && p.wing.starts_with(sq)
                        && p.wing[sq.len()..].parse::<usize>().is_ok_and(|f| f < 4)
                }
            })
            .map(|(i, _)| i)
            .collect();
        out.sort_by_key(|&i| (self.planes[i].wing.clone(), self.planes[i].slot));
        out
    }

    /// A radio order to the aircraft `set` (the flight's own choices give way to it).
    pub fn radio_set(&mut self, order: RadioOrder, set: &[usize]) -> usize {
        let mut n = 0;
        for &i in set {
            let Some(p) = self.planes.get_mut(i) else {
                continue;
            };
            p.radio = Some(order);
            p.man.target = None;
            p.man.clear_stack();
            p.man.set_task(crate::maneuver::TASK_NONE);
            n += 1;
        }
        n
    }

    /// Formation orders to the flights of `set` (`setFormationAndScale` on each flight).
    pub fn formation_set(&mut self, set: &[usize], kind: Option<u8>, k: f64) -> usize {
        let wings: std::collections::BTreeSet<String> = set
            .iter()
            .filter_map(|&i| self.planes.get(i))
            .map(|p| p.wing.clone())
            .collect();
        let year = self.year;
        let mut n = 0;
        for p in self
            .planes
            .iter_mut()
            .filter(|p| wings.contains(&p.wing) && !p.removed)
        {
            let (f, sc) = p.formation;
            let f = kind.unwrap_or(f);
            let sc = (sc * k).clamp(0.9, 20.0);
            p.formation = (f, sc);
            let base = formation_spacing(&p.lineage).max(1e-6);
            p.man.follow_offset = formation_offset(&p.lineage, f, p.slot, year) * (sc / base);
            n += 1;
        }
        n
    }

    /// `OrderGT`: the flights of `set` attack ground targets of kind `kind` (0 all, 1 tanks,
    /// 2 flak, 3 vehicles, 4 trains, 5 bridges, 6 ships) within 4 km of the flight (9 km for
    /// bridges and ships). Per aircraft: whether it found a target.
    pub fn ground_order(
        &mut self,
        set: &[usize],
        kind: u8,
        ground: Option<&crate::ground::Ground>,
        rng: &mut Rng,
    ) -> Vec<(usize, bool)> {
        use crate::ground as gr;
        let kinds = match kind {
            1 => gr::TGT_TANK,
            2 => gr::TGT_FLAK,
            3 => gr::TGT_VEHICLE,
            4 => gr::TGT_TRAIN,
            6 => gr::TGT_SHIP,
            _ => 0,
        };
        let radius = if matches!(kind, 5 | 6) {
            9000.0
        } else {
            4000.0
        };
        let mut out = Vec::new();
        for &i in set {
            let Some(p) = self.planes.get(i) else {
                continue;
            };
            let (wing, army) = (p.wing.clone(), p.army);
            // The flight's place: its leader's.
            let at = self
                .planes
                .iter()
                .filter(|q| q.wing == wing && !q.removed && !q.sim.structure.destroyed)
                .min_by_key(|q| q.slot)
                .map_or(p.sim.pos, |q| q.sim.pos);
            // Bridges are map objects, not units: no bridge target here.
            let found = match (ground, kind) {
                (Some(g), 0..=4 | 6) => {
                    let mut st = GTarg::new(GMode::Point(at, radius));
                    st.kinds = kinds;
                    let t = st.pick(g, army, rng);
                    if let Some(t) = t {
                        self.gtarg.insert(wing.clone(), st);
                        let p = &mut self.planes[i];
                        p.ground_unit = Some(t);
                        p.radio = None;
                        p.man.target = None;
                    }
                    t.is_some()
                }
                _ => false,
            };
            out.push((i, found));
        }
        out
    }

    /// Drop Bombs On My Command (`on`) or At Will for the aircraft of `set` that carry bombs.
    pub fn drop_with_player_set(&mut self, set: &[usize], on: bool) -> usize {
        let mut n = 0;
        for &i in set {
            if let Some(p) = self.planes.get_mut(i) {
                p.drop_with_player = on;
                p.man.drop_with_player = on;
                n += 1;
            }
        }
        n
    }

    /// The player released bombs: those holding theirs for it let them go (`bDropWithMe`),
    /// once. Returns them.
    pub fn player_bombs_away(&mut self) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, p) in self.planes.iter_mut().enumerate() {
            if p.drop_with_player && !p.removed && !p.sim.structure.destroyed {
                p.drop_with_player = false;
                p.man.drop_with_player = false;
                p.man.bombs_out = true;
                out.push(i);
            }
        }
        out
    }

    /// Keep Ordnance (`on`) or Drop Ordnance At Will (`bKeepOrdnance`).
    pub fn keep_ordnance_set(&mut self, set: &[usize], on: bool) {
        for &i in set {
            if let Some(p) = self.planes.get_mut(i) {
                p.man.keep_ordnance = on;
            }
        }
    }

    /// Next / previous waypoint for the aircraft of `set` not landing (`way.next`, `way.prev`).
    pub fn checkpoint_set(&mut self, set: &[usize], forward: bool) -> usize {
        let mut n = 0;
        for &i in set {
            let Some(p) = self.planes.get_mut(i) else {
                continue;
            };
            if matches!(p.pilot.phase, Phase::Landing { .. } | Phase::Parked) {
                continue;
            }
            let last = p.pilot.way.len().saturating_sub(1);
            p.pilot.cur = if forward {
                (p.pilot.cur + 1).min(last)
            } else {
                p.pilot.cur.saturating_sub(1)
            };
            n += 1;
        }
        n
    }

    /// Loiter Here (`Hang_On_Here`): the flights' leaders, and the aircraft the player leads,
    /// circle for two minutes (maneuver 45 twice).
    pub fn hang_on_set(&mut self, set: &[usize]) -> usize {
        let mut n = 0;
        for &i in set {
            let Some(p) = self.planes.get_mut(i) else {
                continue;
            };
            if p.man.leader.is_some() && !p.player_leads || p.man.is_busy() {
                continue;
            }
            p.radio = None;
            p.man.clear_stack();
            p.man.push(45);
            p.man.set_maneuver(45);
            n += 1;
        }
        n
    }

    /// Aborting Mission: the player leaves its flight, which flies on without it.
    pub fn player_leaves_flight(&mut self) {
        for p in self.planes.iter_mut().filter(|p| p.player_leads) {
            p.player_leads = false;
            p.man.leader = None;
        }
    }

    /// Anyone Help Me: the squadron's aircraft go for the enemy attacking the player (one
    /// whose target it is), else the nearest enemy within 10 km of it. Whether any was found.
    pub fn help_player(&mut self, set: &[usize], player: DVec3, army: u8) -> bool {
        let attacker = self
            .planes
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.army != army
                    && !p.removed
                    && !p.sim.structure.destroyed
                    && p.man.target == Some(0)
            })
            .min_by(|a, b| {
                (a.1.sim.pos - player)
                    .length()
                    .total_cmp(&(b.1.sim.pos - player).length())
            })
            .map(|(i, _)| 1 + i);
        let near = self.nearest_enemy(player, 10_000.0).is_some();
        let order = match attacker {
            Some(id) => RadioOrder::AttackTarget(id),
            None if near => RadioOrder::AttackAll,
            None => return false,
        };
        self.radio_set(order, set);
        true
    }

    /// Request Assistance: friendly fighter flights on their route (not fighting, not the
    /// player's squadron) within 31.6 km of the player escort it. Whether any came.
    pub fn request_assistance(&mut self, player: DVec3, army: u8) -> bool {
        let own = self
            .player_wing
            .as_deref()
            .map(|w| w[..w.len().saturating_sub(1)].to_owned())
            .unwrap_or_default();
        let fighter: Vec<bool> = self
            .planes
            .iter()
            .map(|p| self.classes[p.class].assets.fighter)
            .collect();
        let mut any = false;
        for (i, p) in self.planes.iter_mut().enumerate() {
            if p.army != army
                || !fighter[i]
                || p.removed
                || p.sim.structure.destroyed
                || p.human.is_some()
                || (!own.is_empty() && p.wing.starts_with(&own))
                || p.man.target.is_some()
                || p.pilot.phase != Phase::Cruise
                || (p.sim.pos - player).length_squared() >= 1.0e9
            {
                continue;
            }
            p.man.air_client = Some(0);
            p.man.set_task(crate::maneuver::TASK_DEFENDING);
            p.man.clear_stack();
            p.man.set_maneuver(59);
            any = true;
        }
        any
    }

    /// Request For Landing at `wp` (`Airport.landingFeedback`): 0 cleared (also with the gear
    /// down), 1 denied (an aircraft on final past point 5 within 800 m), 2 wave off (one
    /// taking off there).
    pub fn landing_request(&self, wp: DVec3, gear_down: bool) -> u8 {
        if gear_down {
            return 0;
        }
        let mut code = 0;
        for p in self
            .planes
            .iter()
            .filter(|p| !p.removed && !p.sim.structure.destroyed)
        {
            if (p.sim.pos - wp).length_squared() >= 640_000.0 {
                continue;
            }
            match p.pilot.phase {
                Phase::Takeoff { .. } => return 2,
                Phase::Landing { .. } if p.pilot.lcur > 5 => code = 1,
                _ => {}
            }
        }
        code
    }

    /// Request Take-Off Clearance (`canITakeoff`): no other aircraft within 70 m of the point
    /// 69 m ahead of the player.
    pub fn takeoff_request(&self, ahead: DVec3) -> bool {
        !self
            .planes
            .iter()
            .any(|p| !p.removed && (p.sim.pos - ahead).length() < 70.0)
    }

    /// Complex Engine Management on or off: whether the AI's radiators work themselves
    /// (`isSelectionAllowsAutoRadiator`). Without it every radiator is automatic; with it those
    /// with a thermostat, a type 7 governor, or a type 8 one on an inline engine.
    pub fn set_complex_engines(&mut self, cem: bool) {
        use il2_fm::engine::RadiatorMode as R;
        for p in &mut self.planes {
            p.man.auto_radiator = !cem
                || p.sim.ac.engines.iter().any(|e| {
                    matches!(e.radiator_mode, R::OilThermostat | R::WaterThermostat)
                        || e.governor == 7
                        || (e.governor == 8 && !e.radial)
                });
        }
    }

    /// Drop Tanks: the aircraft of `set` let their external fuel tanks go. Per aircraft:
    /// whether it had any.
    pub fn drop_tanks_set(&mut self, set: &[usize]) -> Vec<(usize, bool)> {
        set.iter()
            .filter_map(|&i| {
                let p = self.planes.get_mut(i)?;
                let mut had = false;
                for st in p.stores.iter_mut() {
                    if st.count > 0 && st.spec.name.contains("FuelTank") {
                        st.count = 0;
                        had = true;
                    }
                }
                Some((i, had))
            })
            .collect()
    }

    /// AI aircraft `i`'s voice: its branch, side and speaker (`actorVoice`).
    pub fn voice_of(&self, i: usize) -> Option<(String, u8, usize)> {
        let p = self.planes.get(i)?;
        Some((
            p.branch.clone(),
            p.army,
            crate::radio::pilot_actor(Self::wing_index(&p.wing), p.slot),
        ))
    }

    /// Co-op host: the place for a new pilot, the first aircraft of the player's flight not
    /// yet flown by anyone (the host's own is not in the list); it becomes that pilot's.
    pub fn coop_take_slot(&mut self, pilot: u32) -> Option<usize> {
        let w = self.player_wing.clone()?;
        let n = self.planes.iter().position(|p| {
            p.wing == w && p.human.is_none() && !p.removed && !p.sim.structure.destroyed
        })?;
        let slot = self.planes[n].slot;
        self.coop_human(n, pilot);
        Some(slot)
    }

    /// Marks AI aircraft `n` as flown by pilot `pilot` (`AiPlane::human`).
    pub fn coop_human(&mut self, n: usize, pilot: u32) {
        if let Some(p) = self.planes.get_mut(n) {
            p.human = Some(pilot);
            p.pilot.phase = Phase::Cruise;
        }
    }

    /// The AI aircraft at place `slot` of the player's flight.
    pub fn coop_slot_index(&self, slot: usize) -> Option<usize> {
        let w = self.player_wing.clone()?;
        self.coop_place_index(&w, slot)
    }

    /// The AI aircraft at place `slot` of flight `wing`.
    pub fn coop_place_index(&self, wing: &str, slot: usize) -> Option<usize> {
        self.planes
            .iter()
            .position(|p| p.wing == wing && p.slot == slot)
    }

    /// A pilot left: its aircraft is taken away.
    pub fn coop_left(&mut self, pilot: u32) {
        for p in self.planes.iter_mut().filter(|p| p.human == Some(pilot)) {
            p.removed = true;
        }
    }

    /// Co-op: aircraft flown by pilot `pilot` stand where the pilot's aircraft is.
    pub fn coop_pose(&mut self, pilot: u32, pos: DVec3, ori: glam::DQuat, vel: DVec3) {
        for p in self.planes.iter_mut().filter(|p| p.human == Some(pilot)) {
            p.sim.pos = pos;
            p.sim.ori = ori;
            p.sim.vel = vel;
        }
    }

    /// Co-op host: the AI aircraft's states for the clients (id 1 + index; triggers from the
    /// fixed guns firing).
    pub fn coop_states(&self) -> Vec<crate::track::AircraftState> {
        self.planes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.human.is_none() && !p.removed)
            .map(|(n, p)| {
                let s = &p.sim;
                let mut triggers = 0u8;
                for g in p
                    .guns
                    .iter()
                    .filter(|g| g.firing && (0..4).contains(&g.trigger))
                {
                    triggers |= 1 << g.trigger;
                }
                crate::track::AircraftState {
                    id: 1 + n as u32,
                    pos: s.pos,
                    ori: s.ori.as_quat(),
                    vel: s.vel.as_vec3(),
                    ct: [
                        s.ct.aileron as f32,
                        s.ct.elevator as f32,
                        s.ct.rudder as f32,
                        s.ct.flaps as f32,
                        s.ct.gear as f32,
                        s.ct.throttle as f32,
                        s.airbrake as f32,
                    ],
                    destroyed: s.structure.destroyed,
                    triggers,
                }
            })
            .collect()
    }

    /// Co-op client: the AI aircraft the host no longer lists are gone.
    pub fn coop_present(&mut self, ids: &[u32]) {
        for (n, p) in self.planes.iter_mut().enumerate() {
            if p.human.is_none() && !ids.contains(&(1 + n as u32)) {
                p.removed = true;
            }
        }
    }

    /// Whether the player's flight is led by the AI (its first aircraft alive and not the
    /// player): then the leader's voice (actor 1) calls enemies (`actorVoice`, mode 3).
    pub fn ai_leader_voice(&self) -> Option<(String, u8)> {
        let w = self.player_wing.as_deref()?;
        self.planes
            .iter()
            .find(|p| p.wing == w && p.slot == 0 && !p.removed && !p.sim.structure.destroyed)
            .map(|p| (p.branch.clone(), p.army))
    }

    /// Who speaks for `who` (0 the player, 1 + m AI aircraft m) as `actorVoice(a, 0)`: an AI
    /// aircraft flying, its pilot not badly hurt, with at least two aircraft of its squadron
    /// about; its branch, side and voice.
    pub fn own_voice(&self, who: usize, player_alive: bool) -> Option<(String, u8, usize)> {
        let p = self.planes.get(who.checked_sub(1)?)?;
        if p.removed
            || p.sim.structure.destroyed
            || p.sim.systems.bailing_out
            || p.human.is_some()
            || p.sim.systems.crew[0] > 50
        {
            return None;
        }
        let sq = &p.wing[..p.wing.len().saturating_sub(1)];
        let mut ready = self
            .planes
            .iter()
            .filter(|q| {
                q.wing.len() == p.wing.len()
                    && q.wing.starts_with(sq)
                    && !q.removed
                    && !q.sim.structure.destroyed
            })
            .count();
        if player_alive
            && self
                .player_wing
                .as_deref()
                .is_some_and(|w| w.starts_with(sq))
        {
            ready += 1;
        }
        (ready >= 2).then(|| {
            (
                p.branch.clone(),
                p.army,
                crate::radio::pilot_actor(Self::wing_index(&p.wing), p.slot),
            )
        })
    }

    /// An AI aircraft's mayday as it gives up (any aircraft), and the calls of the AI flight
    /// leaders of the player's regiment while on their route
    /// (`Maneuver`, flying waypoints): "5 minutes to target" between 22 and 30 km from an attack
    /// waypoint (the current one, or the next), "1 minute" within 10 km; once they have fought
    /// and been 5 s on their way with no attack or target waypoint left, "mission
    /// accomplished". Each once per leader; after a fight with targets still ahead, the
    /// distance calls may come again.
    pub fn leader_calls(&mut self) -> Vec<LeaderCall> {
        use crate::maneuver::{TASK_ATTACK_AIR, TASK_ATTACK_GROUND, TASK_FLY_WAYPOINT};
        let Some(pw) = self.player_wing.clone() else {
            return Vec::new();
        };
        let regiment = pw[..pw.len().saturating_sub(2)].to_owned();
        let lost = self
            .planes
            .iter()
            .filter(|q| q.wing.starts_with(&regiment) && q.sim.structure.destroyed)
            .count();
        let mut out = std::mem::take(&mut self.ground_calls);
        // Who is about: position, side, fighter, attack aircraft.
        let about: Vec<(DVec3, u8, bool, bool)> = self
            .planes
            .iter()
            .filter(|q| !q.removed && !q.sim.structure.destroyed)
            .map(|q| (q.sim.pos, q.army, q.man.fighter, q.stormovik))
            .collect();
        let clock = self.clock;
        for (n, p) in self.planes.iter_mut().enumerate() {
            if p.removed || p.sim.structure.destroyed || p.human.is_some() {
                continue;
            }
            if matches!(p.man.task, TASK_ATTACK_AIR | TASK_ATTACK_GROUND) {
                p.fought = true;
            }
            // `AIFlightModel`: every 44 ticks, a time in four, a bomber leader with an enemy
            // fighter or attack aircraft within 6 km calls for help; with a friendly fighter
            // within 4 km, it greets its escort.
            if p.slot == 0 && !p.man.fighter && clock >= p.chat_next {
                p.chat_next = clock + 0.44;
                if p.man.rnd.range(0.0, 1.0) < 0.25 {
                    let near = |r: f64, f: &dyn Fn(&(DVec3, u8, bool, bool)) -> bool| {
                        about
                            .iter()
                            .any(|q| f(q) && (q.0 - p.sim.pos).length() <= r && q.0 != p.sim.pos)
                    };
                    let army = p.army;
                    if near(6000.0, &|q| q.1 != army && q.1 != 0 && (q.2 || q.3)) {
                        let on_target = p.pilot.way.get(p.pilot.cur).is_some_and(|w| {
                            w.kind.starts_with("GATTACK")
                                && (DVec3::new(w.x, w.y, w.z) - p.sim.pos).length() < 20_000.0
                        });
                        out.push(LeaderCall::UnderAttack { n, on_target });
                    }
                    if near(4000.0, &|q| q.1 == army && q.2) {
                        out.push(LeaderCall::Escort(n));
                    }
                }
            }
            // `setReadyToDie`: three times in four, a mayday.
            if p.man.ready_to_die && !p.dying_seen {
                p.dying_seen = true;
                if p.man.rnd.range(0.0, 1.0) < 0.75 {
                    out.push(LeaderCall::Mayday(n));
                }
            }
            if p.slot != 0
                || !p.wing.starts_with(&regiment)
                || p.man.ready_to_return
                || p.pilot.phase != Phase::Cruise
                || p.man.task != TASK_FLY_WAYPOINT
            {
                continue;
            }
            let way = &p.pilot.way;
            let cur = p.pilot.cur;
            let attack = |k: usize| way.get(k).is_some_and(|w| w.kind.starts_with("GATTACK"));
            let at = |k: usize| {
                way.get(k)
                    .map(|w| (DVec3::new(w.x, w.y, w.z) - p.sim.pos).truncate().length())
            };
            let d = if attack(cur) {
                at(cur)
            } else if attack(cur + 1) {
                at(cur + 1)
            } else {
                None
            }
            .unwrap_or(f64::INFINITY);
            if !p.said[0] && d > 22_000.0 && d < 30_000.0 {
                p.said[0] = true;
                out.push(LeaderCall::FiveMinutes(n));
            }
            if !p.said[1] && d < 10_000.0 {
                p.said[0] = true;
                p.said[1] = true;
                out.push(LeaderCall::OneMinute(n));
            }
            if p.fought && p.man.mn_time > 5.0 && !p.said[2] {
                let target = |k: usize| way.get(k).is_some_and(|w| w.target.is_some());
                if attack(cur) || target(cur) {
                    continue;
                }
                if (cur + 1..way.len()).any(|k| attack(k) || target(k)) {
                    p.said[0] = false;
                    p.said[1] = false;
                } else {
                    p.said[2] = true;
                    out.push(LeaderCall::Accomplished {
                        n,
                        clean: lost == 0,
                    });
                }
            }
        }
        out
    }

    /// The regiment's bombers lost (`diedBombers`), for a bomber leader's thanks to its escort.
    pub fn bombers_lost(&self, i: usize) -> usize {
        let Some(p) = self.planes.get(i) else {
            return 0;
        };
        let regiment = &p.wing[..p.wing.len().saturating_sub(2)];
        self.planes
            .iter()
            .filter(|q| q.wing.starts_with(regiment) && q.sim.structure.destroyed && !q.man.fighter)
            .count()
    }

    /// Whether a friendly fighter other than `i` flies within `reach` of AI aircraft `i`
    /// (`War.getNearestFriendlyFighter`), and whether `i` is a fighter.
    pub fn escorted(&self, i: usize, reach: f64) -> (bool, bool) {
        let Some(p) = self.planes.get(i) else {
            return (false, true);
        };
        let near = self.planes.iter().enumerate().any(|(m, q)| {
            m != i
                && !q.removed
                && !q.sim.structure.destroyed
                && q.army == p.army
                && q.man.fighter
                && (q.sim.pos - p.sim.pos).length() <= reach
        });
        (near, p.man.fighter)
    }

    /// Whether `who` (0 the player, whose aircraft counts as one; 1 + m AI aircraft m) is a
    /// fighter.
    pub fn is_fighter(&self, who: usize) -> bool {
        match who.checked_sub(1) {
            None => true,
            Some(m) => self.planes.get(m).is_some_and(|p| p.man.fighter),
        }
    }

    /// The player flying as a wingman of an AI leader too far off (`RealFlightModel`): the
    /// leader (an AI index) and whether beyond 3 km (else beyond 1.7 km); the leader then
    /// holds its throttle down for the rest of the flight (`bSlowDown`). The leader is the
    /// place before an odd place, else the flight's first.
    pub fn player_straggles(&mut self, pos: DVec3) -> Option<(usize, bool)> {
        let (w, slot) = (self.player_wing.clone()?, self.player_slot?);
        if slot == 0 {
            return None;
        }
        let want = if slot % 2 == 1 { slot - 1 } else { 0 };
        let lead = self.planes.iter().position(|q| {
            q.wing == w && q.slot == want && !q.removed && !q.sim.structure.destroyed
        })?;
        let d = (self.planes[lead].sim.pos - pos).length();
        if d <= 1700.0 {
            return None;
        }
        self.planes[lead].man.slow_down = true;
        Some((lead, d > 3000.0))
    }

    /// Whether speaker `who` (1 + AI aircraft) flies a bomber (`TypeBomber`).
    pub fn is_bomber(&self, who: usize) -> bool {
        who.checked_sub(1)
            .and_then(|m| self.planes.get(m))
            .is_some_and(|p| p.bomber)
    }

    /// Whether AI aircraft `i` is on its way to an attack waypoint within 20 km.
    pub fn on_target(&self, i: usize) -> bool {
        self.planes.get(i).is_some_and(|p| {
            p.pilot.way.get(p.pilot.cur).is_some_and(|w| {
                w.kind.starts_with("GATTACK")
                    && (DVec3::new(w.x, w.y, w.z) - p.sim.pos).length() < 20_000.0
            })
        })
    }

    /// AI aircraft `i`'s ground track (degrees from north) and height.
    pub fn track(&self, i: usize) -> Option<(f64, f64)> {
        let p = self.planes.get(i)?;
        let v = p.sim.vel;
        Some((v.x.atan2(v.y).to_degrees(), p.sim.pos.z))
    }

    /// `who`'s place in its squadron (4 × the flight's place + its place in the flight).
    pub fn squadron_place(&self, who: usize) -> Option<usize> {
        let (wing, slot) = match who.checked_sub(1) {
            None => (self.player_wing.clone()?, self.player_slot?),
            Some(m) => {
                let p = self.planes.get(m)?;
                (p.wing.clone(), p.slot)
            }
        };
        Some(Self::wing_index(&wing) * 4 + slot)
    }

    /// The number of aircraft in AI aircraft `i`'s flight (`aircNumber`), the player's own
    /// included when it flies in it.
    pub fn flight_size(&self, i: usize) -> usize {
        let Some(p) = self.planes.get(i) else {
            return 0;
        };
        let ai = self
            .planes
            .iter()
            .filter(|q| q.wing == p.wing && !q.removed && !q.sim.structure.destroyed)
            .count();
        ai + usize::from(self.player_wing.as_deref() == Some(p.wing.as_str()))
    }

    /// `who`'s side and branch (the player's: `player_army` and its flight's branch).
    pub fn side_of(&self, who: usize) -> Option<(u8, String)> {
        match who.checked_sub(1) {
            None => {
                let w = self.player_wing.as_deref()?;
                let b = self
                    .planes
                    .iter()
                    .find(|p| p.wing == w)
                    .map(|p| p.branch.clone())
                    .unwrap_or_default();
                Some((self.player_army, b))
            }
            Some(m) => self.planes.get(m).map(|p| (p.army, p.branch.clone())),
        }
    }

    /// The nearest living friendly aircraft to `who` (`War.getNearestFriend`), as `who` is
    /// coded; the player at `player` counts when alive.
    pub fn nearest_friend(&self, who: usize, player: Option<DVec3>) -> Option<usize> {
        let (army, _) = self.side_of(who)?;
        let at = match who.checked_sub(1) {
            None => player?,
            Some(m) => self.planes.get(m)?.sim.pos,
        };
        let mut best: Option<(f64, usize)> = None;
        for (m, q) in self.planes.iter().enumerate() {
            if 1 + m == who || q.removed || q.sim.structure.destroyed || q.army != army {
                continue;
            }
            let d = (q.sim.pos - at).length();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, 1 + m));
            }
        }
        if let (Some(p), true) = (player, who != 0 && self.player_army == army) {
            let d = (p - at).length();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, 0));
            }
        }
        best.map(|b| b.1)
    }

    /// The voice of AI aircraft `who` (its pilot's, by its place), while it flies.
    pub fn voice_of_pilot(&self, who: usize) -> Option<usize> {
        let p = self.planes.get(who.checked_sub(1)?)?;
        if p.removed || p.sim.structure.destroyed || p.human.is_some() {
            return None;
        }
        Some(crate::radio::pilot_actor(Self::wing_index(&p.wing), p.slot))
    }

    /// A wing's place in its squadron: the last digit of its name (`r0102` → 2).
    fn wing_index(w: &str) -> usize {
        w.chars()
            .last()
            .and_then(|c| c.to_digit(10))
            .map_or(0, |d| d as usize)
    }

    /// Aircraft of the player's flight that have just begun to bail out: (branch, side, place).
    pub fn new_flight_bailouts(&mut self) -> Vec<(String, u8, usize)> {
        let Some(w) = self.player_wing.clone() else {
            return Vec::new();
        };
        let wing = Self::wing_index(&w);
        let mut out = Vec::new();
        for p in self
            .planes
            .iter_mut()
            .filter(|p| p.wing == w && !p.bail_said)
        {
            if p.sim.systems.bailing_out {
                p.bail_said = true;
                out.push((
                    p.branch.clone(),
                    p.army,
                    crate::radio::pilot_actor(wing, p.slot),
                ));
            }
        }
        out
    }

    /// The nearest enemy aircraft within `reach` of `at`: position and whether a fighter, a
    /// bomber (else other).
    pub fn nearest_enemy(&self, at: DVec3, reach: f64) -> Option<(DVec3, bool, bool)> {
        self.planes
            .iter()
            .filter(|p| {
                !p.removed
                    && !p.sim.structure.destroyed
                    && p.army != self.player_army
                    && p.army != 0
                    && (p.sim.pos - at).length() <= reach
            })
            .min_by(|a, b| {
                (a.sim.pos - at)
                    .length()
                    .total_cmp(&(b.sim.pos - at).length())
            })
            .map(|p| (p.sim.pos, p.man.fighter, !p.man.fighter && !p.man.stormovik))
    }

    /// Whether AI aircraft `n` is on the ground (or a deck).
    pub fn grounded(&self, n: usize) -> bool {
        self.planes.get(n).is_some_and(|p| p.sim.on_ground)
    }

    /// AI aircraft `n`'s node names.
    pub fn node_names(&self, n: usize) -> Option<&[String]> {
        let p = self.planes.get(n).filter(|p| !p.removed)?;
        Some(&self.classes[p.class].assets.rig.names)
    }

    /// AI aircraft `n` struck something with chunk `name` at `at` (`collide.rs`).
    pub fn struck(&mut self, n: usize, name: &str, at: DVec3) {
        if let Some(p) = self.planes.get_mut(n) {
            crate::collide::struck(&mut p.airframe, &mut p.sim, name, at);
        }
    }

    /// Damage to AI aircraft `n` (its index) in chunk `node`.
    pub fn shot(&mut self, n: usize, node: usize, tnt: f64) {
        let Some(p) = self.planes.get_mut(n) else {
            return;
        };
        let toughness = self.classes[p.class].assets.toughness;
        p.airframe.shot(&mut p.sim, node, tnt, &toughness);
    }

    /// Whether any damage state of AI aircraft `n`'s part is still shown.
    pub fn part_visible(&self, n: usize, part: &str) -> bool {
        self.planes
            .get(n)
            .is_some_and(|p| p.airframe.visible_level(part).is_some())
    }

    /// `n` damage levels on AI aircraft `n`'s chunk.
    pub fn dmg_levels(&mut self, n: usize, levels: usize, chunk: &str) {
        if let Some(p) = self.planes.get_mut(n) {
            p.airframe.next_dmg_levels(&mut p.sim, levels, chunk);
        }
    }

    /// Flight patterns (`NORMFLY_401` … `_405`, `AirGroup.setCAP`; docs/behavior/ai.md "Flight
    /// patterns"): when a flight's leader makes for one, a polygon of waypoints is laid out
    /// around it for every aircraft of the flight; it is flown again `cycles` times, each time
    /// higher by the altitude difference, and left when its timer runs out.
    fn patterns(&mut self, field: &HeightField, rng: &mut Rng) {
        // Each flight's leader: its lowest place still following waypoints.
        let mut leads: HashMap<String, usize> = HashMap::new();
        for (k, p) in self.planes.iter().enumerate() {
            if p.removed || p.pilot.phase != Phase::Cruise {
                continue;
            }
            let e = leads.entry(p.wing.clone()).or_insert(k);
            if self.planes[*e].slot > p.slot {
                *e = k;
            }
        }
        for (wing, k) in leads {
            let cur = self.planes[k].pilot.cur;
            let Some(w) = self.planes[k].pilot.way.get(cur).cloned() else {
                continue;
            };
            let kind = w.subtype();
            if (401..=405).contains(&kind) && !self.caps.contains_key(&wing) {
                let mut size = w.extra(3);
                let mut orient = w.extra(2).to_radians();
                let mut n = (kind - 401 + 3) as usize;
                if kind == 405 {
                    // A triangle turned at random, of a whole number of kilometres between
                    // half the size and the size (the runtime's other random polygons fail).
                    n = 3;
                    orient = rng.range(0.0, 360.0);
                    size = rng.range(size / 2.0, size).trunc();
                }
                let side = 1000.0 * size;
                let radius = side / (2.0 * (std::f64::consts::PI / n as f64).sin());
                let alt = w.extra(4);
                let pts: Vec<il2_formats::mission::Waypoint> = (0..=n)
                    .map(|j| {
                        let a = orient + std::f64::consts::TAU * (j % n) as f64 / n as f64;
                        let (x, y) = (w.x + radius * a.cos(), w.y + radius * a.sin());
                        let ground = field.height_at(x, y);
                        il2_formats::mission::Waypoint {
                            kind: "NORMFLY".into(),
                            x,
                            y,
                            z: (w.z + alt / n as f64 * j as f64).max(100.0 - ground),
                            speed: w.speed,
                            target: None,
                            extra: Vec::new(),
                        }
                    })
                    .collect();
                let len = self.planes[k].pilot.way.len();
                for p in self.planes.iter_mut().filter(|p| p.wing == wing) {
                    if p.pilot.way.len() != len {
                        continue;
                    }
                    p.pilot.way[cur].kind = "NORMFLY".into();
                    for (j, q) in pts.iter().enumerate() {
                        p.pilot.way.insert(cur + 1 + j, q.clone());
                    }
                }
                self.caps.insert(
                    wing.clone(),
                    Cap {
                        first: cur + 1,
                        last: cur + 1 + n,
                        cycles: w.extra(0).max(0.0) as u32,
                        alt,
                        delay: 60.0 * w.extra(1),
                        until: None,
                    },
                );
                continue;
            }
            let Some(c) = self.caps.get_mut(&wing) else {
                continue;
            };
            let inside = (c.first..=c.last).contains(&cur);
            if c.delay > 0.0 && c.until.is_none() && inside {
                c.until = Some(self.clock + c.delay);
            }
            let jump = if c.until.is_some_and(|u| self.clock >= u) && inside {
                // The timer is out: on past the pattern.
                let to = c.last + 1;
                self.caps.remove(&wing);
                Some((to, None))
            } else if cur == c.last && c.cycles > 0 {
                c.cycles -= 1;
                let (first, last, alt) = (c.first, c.last, c.alt);
                if c.cycles == 0 && c.delay <= 0.0 {
                    self.caps.remove(&wing);
                }
                Some((first, Some((first, last, alt))))
            } else {
                if cur > c.last {
                    self.caps.remove(&wing);
                }
                None
            };
            if let Some((to, climb)) = jump {
                for p in self.planes.iter_mut().filter(|p| p.wing == wing) {
                    if let Some((first, last, alt)) = climb {
                        for q in p.pilot.way.iter_mut().take(last + 1).skip(first) {
                            let ground = field.height_at(q.x, q.y);
                            q.z = (q.z + alt).max(100.0 - ground);
                        }
                    }
                    if p.pilot.phase == Phase::Cruise && to < p.pilot.way.len() {
                        p.pilot.cur = to;
                    }
                }
            }
        }
    }

    /// Each aircraft keeps formation on the nearest flying aircraft ahead of it in its flight
    /// (`AirGroup.formationUpdate`): the leader chain re-forms as aircraft are lost. Wingmen
    /// keep their leader's waypoint.
    fn chain_leaders(&mut self, others: &[crate::maneuver::Other]) {
        let player_slot = self.player_slot;
        let player_wing = self.player_wing.clone();
        let mut cur_of: HashMap<(String, usize), usize> = HashMap::new();
        for p in &self.planes {
            cur_of.insert((p.wing.clone(), p.slot), p.pilot.cur);
        }
        let n = self.planes.len();
        for k in 0..n {
            let (wing, slot) = (self.planes[k].wing.clone(), self.planes[k].slot);
            let mut leader = None;
            for s in (0..slot).rev() {
                if player_wing.as_deref() == Some(wing.as_str()) && Some(s) == player_slot {
                    if others.iter().any(|o| o.id == 0 && o.ok) {
                        leader = Some((0usize, s));
                        break;
                    }
                    continue;
                }
                if let Some(j) = self
                    .planes
                    .iter()
                    .position(|q| q.wing == wing && q.slot == s)
                {
                    // `FOLLOW` lets go of a leader on its way down (`isLanding`): the wingman
                    // flies its own route to its own landing.
                    let landing = matches!(
                        self.planes[j].pilot.phase,
                        Phase::Landing { .. } | Phase::Parked
                    ) || self.planes[j].alone
                        || self.planes[k].alone;
                    if !landing && others.iter().any(|o| o.id == 1 + j && o.ok) {
                        leader = Some((1 + j, s));
                        break;
                    }
                }
            }
            let p = &mut self.planes[k];
            p.man.leader = leader.map(|(id, _)| id);
            if let Some((_, s)) = leader {
                if p.pilot.phase == Phase::Cruise {
                    if let Some(&c) = cur_of.get(&(wing.clone(), s)) {
                        if c < p.pilot.way.len() {
                            p.pilot.cur = c.max(p.pilot.cur.min(c));
                        }
                    }
                }
            }
        }
    }

    /// `Pilot.setManeuverByTask`, defence: a pilot with an enemy fighter within 300 m behind
    /// it, and no wingman already on that fighter, asks for cover: a leader (of fighters, the
    /// even places; of attack aircraft of skill 2+ flying a plain waypoint) its wingman, then
    /// the wingman's wingman, else at skill 2+ the nearest friendly fighter within 8 km; others
    /// of skill 2+ that fighter (`requestCoverFor`).
    fn cover_requests(&mut self, others: &[crate::maneuver::Other]) {
        use crate::maneuver::*;
        let wingman_of = |planes: &[AiPlane], n: usize| {
            planes.iter().position(|q| {
                q.wing == planes[n].wing
                    && !q.removed
                    && !q.sim.structure.destroyed
                    && q.human.is_none()
                    && q.man.leader == Some(1 + n)
            })
        };
        // An attack aircraft without bombs, just turned to defend, has the next of its flight
        // (two or more after it) take its attacker on.
        for n in 0..self.planes.len() {
            if !std::mem::take(&mut self.planes[n].ask_cover) {
                continue;
            }
            let p = &self.planes[n];
            let Some(d) = p
                .man
                .danger
                .and_then(|i| others.iter().find(|o| o.id == i && o.ok))
            else {
                continue;
            };
            let size = self
                .planes
                .iter()
                .filter(|q| q.wing == p.wing && !q.removed && !q.sim.structure.destroyed)
                .count();
            let d_slot =
                d.id.checked_sub(1)
                    .and_then(|i| self.planes.get(i))
                    .map_or(0, |q| q.slot);
            if d_slot >= size || size < p.slot + 2 {
                continue;
            }
            let Some(h) = self.planes.iter().position(|q| {
                q.wing == p.wing
                    && q.slot == p.slot + 1
                    && !q.removed
                    && !q.sim.structure.destroyed
                    && q.human.is_none()
            }) else {
                continue;
            };
            let clock = crate::radio::your_clock(p.sim.ori, p.sim.pos, d.pos);
            let did = d.id;
            let q = &mut self.planes[h];
            q.man.air_client = Some(1 + n);
            q.man.target = Some(did);
            let p = &mut self.planes[n];
            p.man.set_task(TASK_ATTACK_AIR);
            p.man.clear_stack();
            p.man.set_maneuver(ATTACK);
            p.man.set_busy(true);
            self.check_six.push((h, 1 + n, clock));
        }
        for n in 0..self.planes.len() {
            let p = &self.planes[n];
            if p.removed
                || p.sim.structure.destroyed
                || p.human.is_some()
                || p.man.task != TASK_DEFENCE
                || p.decide != 0
            {
                continue;
            }
            let Some(d) = p
                .man
                .danger
                .and_then(|i| others.iter().find(|o| o.id == i && o.ok))
            else {
                continue;
            };
            let rel = d.pos - p.sim.pos;
            let fwd = p.sim.ori * DVec3::X;
            let flat = DVec3::new(fwd.x, fwd.y, 0.0).normalize_or_zero();
            let (dist, behind) = (rel.length(), rel.dot(flat) < 0.0);
            if !(behind && dist < 300.0 && d.fighter) {
                continue;
            }
            let wingman = wingman_of(&self.planes, n);
            if wingman.is_some_and(|w| self.planes[w].man.target == Some(d.id)) {
                continue;
            }
            let fighter = self.classes[p.class].assets.fighter;
            let leader = if fighter {
                p.slot % 2 == 0
            } else {
                p.man.leader.is_none()
            };
            let skill = p.man.skill;
            let plain = p
                .pilot
                .way
                .get(p.pilot.cur)
                .is_some_and(|w| w.kind == "NORMFLY");
            let nearest_fighter = |planes: &[AiPlane], classes: &[ClassAssets]| {
                let me = &planes[n];
                planes
                    .iter()
                    .enumerate()
                    .filter(|(k, q)| {
                        *k != n
                            && q.army == me.army
                            && !q.removed
                            && !q.sim.structure.destroyed
                            && q.human.is_none()
                            && classes[q.class].assets.fighter
                    })
                    .map(|(k, q)| ((q.sim.pos - me.sim.pos).length(), k))
                    .filter(|&(d, _)| d <= 8000.0)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, k)| k)
            };
            if leader {
                if !(fighter || (p.stormovik && skill > 1 && plain)) {
                    continue;
                }
                let Some(w) = wingman else { continue };
                if !self.request_cover(w, n, others) {
                    if let Some(ww) = wingman_of(&self.planes, w) {
                        self.request_cover(ww, n, others);
                    } else if skill >= 2 {
                        if let Some(f) = nearest_fighter(&self.planes, &self.classes) {
                            self.request_cover(f, n, others);
                        }
                    }
                }
            } else if skill >= 2 {
                if let Some(f) = nearest_fighter(&self.planes, &self.classes) {
                    self.request_cover(f, n, others);
                }
            }
        }
    }

    /// `Pilot.requestCoverFor`: AI pilot `h` is asked to cover AI pilot `r`. Busy with its own
    /// attacker (an enemy fighter on it within 600 + 200·skill m), it declines; otherwise it goes
    /// for the attacker of `r` (within 3 km of it) or answers that `r` is clear.
    fn request_cover(&mut self, h: usize, r: usize, others: &[crate::maneuver::Other]) -> bool {
        use crate::maneuver::*;
        let ok = |id: Option<usize>| id.and_then(|i| others.iter().find(|o| o.id == i && o.ok));
        let hp = &self.planes[h];
        // A transport has nothing to cover with.
        if hp.transport {
            self.cover_calls.push((h, r, 0));
            return false;
        }
        if let Some(hd) = ok(hp.man.danger) {
            let on_me = hd.id >= 1
                && self
                    .planes
                    .get(hd.id - 1)
                    .is_some_and(|q| q.man.target == Some(1 + h));
            if on_me
                && (hd.pos - hp.sim.pos).length() <= 600.0 + 200.0 * hp.man.skill as f64
                && !hd.stormovik
                && !hd.bomber
            {
                self.cover_calls.push((h, r, 0));
                return false;
            }
        }
        let rp = &self.planes[r];
        if let Some(rd) =
            ok(rp.man.danger).filter(|d| !d.transport && (d.pos - rp.sim.pos).length() <= 3000.0)
        {
            let id = rd.id;
            let hp = &mut self.planes[h];
            hp.man.set_task(TASK_ATTACK_AIR);
            if hp.man.get_maneuver() != ATTACK {
                hp.man.set_maneuver(ATTACK);
            }
            hp.man.target = Some(id);
            let kind = if hp.man.rnd.int(0, 1) == 0 { 3 } else { 1 };
            self.cover_calls.push((h, r, kind));
            return true;
        }
        self.cover_calls.push((h, r, 2));
        true
    }

    /// `AirGroupList.addAirGroup(enemies)` and `setEnemyFighters`.
    fn know(&mut self, mine: &str, theirs: &str, others: &[crate::maneuver::Other]) {
        if self
            .known
            .entry(mine.to_owned())
            .or_default()
            .insert(theirs.to_owned())
        {
            self.enemy_order
                .entry(mine.to_owned())
                .or_default()
                .push(theirs.to_owned());
        }
        self.set_enemy_fighters(mine, others);
    }

    /// `AirGroupList.delAirGroup(enemies)` and `setEnemyFighters`.
    fn forget(&mut self, mine: &str, theirs: &str, others: &[crate::maneuver::Other]) {
        if let Some(k) = self.known.get_mut(mine) {
            k.remove(theirs);
        }
        if let Some(o) = self.enemy_order.get_mut(mine) {
            o.retain(|w| w != theirs);
        }
        if self.target_group.get(mine).is_some_and(|w| w == theirs) {
            self.target_group.remove(mine);
        }
        self.set_enemy_fighters(mine, others);
    }

    /// `AirGroup.setEnemyFighters`: the first known enemy flight of fighters, and how many
    /// more they are than we (`outNum`).
    fn set_enemy_fighters(&mut self, mine: &str, others: &[crate::maneuver::Other]) {
        let size = |w: &str| others.iter().filter(|o| o.wing == w && o.ok).count() as i32;
        let first = self.enemy_order.get(mine).and_then(|ws| {
            ws.iter()
                .find(|w| {
                    others
                        .iter()
                        .find(|o| &o.wing == *w && o.ok)
                        .is_some_and(|o| o.fighter)
                })
                .cloned()
        });
        match first {
            Some(w) => {
                self.out_num.insert(mine.to_owned(), size(&w) - size(mine));
                self.enemy_fighters.insert(mine.to_owned());
            }
            None => {
                self.out_num.insert(mine.to_owned(), 0);
                self.enemy_fighters.remove(mine);
            }
        }
    }

    /// The map's latitude (`WORLDPOS DECLIN`), for the sun and moon.
    pub fn set_latitude(&mut self, lat: f64) {
        self.sky.2 = lat;
        self.light_t = -1.0;
    }

    fn update_light(&mut self) {
        if self.light_t >= 0.0 && self.clock - self.light_t < 60.0 {
            return;
        }
        self.light_t = self.clock;
        let hours = (self.sky.0 + self.clock / 3600.0).rem_euclid(24.0);
        self.light =
            crate::vis::Light::new(hours, self.sky.1, self.sky.2, self.clouds.0, self.clouds.1);
    }

    /// `checkIfOwnPlaneBlocksVisibility`: whether AI aircraft `n`'s own airframe hides `t`
    /// from its pilot (and from each gunner not firing). `defense`: only the wingtips count
    /// (`checkDefense`).
    fn own_blocks(&mut self, n: usize, t: &crate::maneuver::Other, defense: bool) -> bool {
        let p = &mut self.planes[n];
        let c = &self.classes[p.class].assets;
        let find = |name: &str| {
            c.rig
                .names
                .iter()
                .position(|s| s.eq_ignore_ascii_case(name))
        };
        let Some(head) = find("Head1_D0") else {
            return false;
        };
        let skill = p.man.skill as f64;
        let spread = if p.man.rnd.range(0.0, 1.0) < (skill + 2.0) / 10.0 {
            0.1 + 0.05 * skill
        } else {
            0.0
        };
        let lean = p.man.rnd.range(-spread, spread);
        let mut nodes = world::pose(c, &p.sim);
        p.airframe.apply(&mut nodes, &p.sim);
        let me = crate::hitbox::Target::new(1 + n, p.sim.pos, p.sim.ori, &nodes, &c.boxes)
            .with_hulls(&c.hulls);
        let (pos, ori) = (p.sim.pos, p.sim.ori);
        let eye =
            |node: usize, off: DVec3| pos + ori * (nodes[node].w_axis.truncate().as_dvec3() + off);
        let dist = (t.pos - pos).length();
        let clear_from = |e: DVec3| {
            let mut points = Vec::new();
            if !defense {
                points.push(t.pos);
                if t.conspicuous && !t.bright {
                    points.push(t.pos + t.ori * DVec3::new(-250.0, 0.0, 0.0));
                }
                if t.firing {
                    points.push(t.pos + t.ori * DVec3::new(250.0, 0.0, 0.0));
                }
            }
            if dist < 2000.0 || defense {
                for y in [1.0, -1.0] {
                    points.push(t.pos + t.ori * DVec3::new(0.0, y * t.half_span, 0.0));
                }
            }
            points.iter().any(|&q| {
                let start = e + (q - e).normalize_or_zero();
                !me.line_blocked(start, q)
            })
        };
        if clear_from(eye(head, DVec3::new(0.2, lean, 0.1))) {
            return false;
        }
        // Gunners of turrets not firing.
        let mut turrets: Vec<i32> = p
            .guns
            .iter()
            .filter(|g| g.trigger >= 10 && !g.firing)
            .map(|g| g.trigger - 10)
            .collect();
        turrets.sort();
        turrets.dedup();
        !turrets.iter().any(|&k| {
            find(&format!("Turret{}B_D0", k + 1))
                .is_some_and(|b| clear_from(eye(b, DVec3::new(0.3, 0.0, 0.2))))
        })
    }

    /// Group detection (`War.checkGroupsContact`, `VisCheck.checkGroup`): every 32 ticks each
    /// AI pilot looks at a random aircraft of each enemy flight within 20 km; a sighting is
    /// shared with friendly flights within 12 km. Flights beyond 20 km are forgotten.
    fn detect(&mut self, others: &[crate::maneuver::Other], field: &HeightField) {
        use std::collections::HashSet;
        let lead_pos = |wing: &str| {
            others
                .iter()
                .find(|o| o.wing == wing && o.ok)
                .map(|o| o.pos)
        };
        let wings: HashSet<&str> = others.iter().map(|o| o.wing.as_str()).collect();
        let mut drop = Vec::new();
        for (w, set) in self.known.iter() {
            if let Some(me) = lead_pos(w) {
                for e in set {
                    if !lead_pos(e).is_some_and(|p| (p - me).length_squared() < 4.0e8) {
                        drop.push((w.clone(), e.clone()));
                    }
                }
            }
        }
        for (w, e) in drop {
            self.forget(&w, &e, others);
        }
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut candidates: Vec<(usize, crate::maneuver::Other, String)> = Vec::new();
        // Each class's turrets and the side their guns watch at rest.
        for p in &self.planes {
            let c = &self.classes[p.class].assets;
            self.obs.entry(p.class).or_insert_with(|| {
                let names = &c.rig.names;
                let find = |n: &str| names.iter().position(|s| s.eq_ignore_ascii_case(n));
                let rest = c.rig.pose(&[]);
                (1..=9)
                    .map_while(|k| {
                        find(&format!("Turret{k}A_D0"))?;
                        let b = find(&format!("Turret{k}B_D0"))?;
                        let m = rest.get(b)?;
                        Some(crate::vis::obs_dir(m.x_axis.truncate().as_dvec3()))
                    })
                    .collect::<Vec<u8>>()
            });
        }
        for p in &self.planes {
            let c = &self.classes[p.class].assets;
            self.turret_rest.entry(p.class).or_insert_with(|| {
                let names = &c.rig.names;
                let find = |n: &str| names.iter().position(|s| s.eq_ignore_ascii_case(n));
                let rest = c.rig.pose(&[]);
                (1..=9)
                    .map_while(|k| {
                        let a = find(&format!("Turret{k}A_D0"))?;
                        find(&format!("Turret{k}B_D0"))?;
                        let m = rest.get(a)?.as_dmat4();
                        Some(DMat3::from_mat4(m))
                    })
                    .collect()
            });
        }
        let obs = &self.obs;
        for (n, p) in self.planes.iter_mut().enumerate() {
            p.look += 1;
            if (p.look + n as u32) % 32 != 0 || p.sim.structure.destroyed {
                continue;
            }
            for &w in &wings {
                let members: Vec<&crate::maneuver::Other> = others
                    .iter()
                    .filter(|o| o.wing == w && o.ok && o.army != p.army)
                    .collect();
                if members.is_empty()
                    || self.known.get(&p.wing).is_some_and(|k| k.contains(w))
                    || (members[0].pos - p.sim.pos).length_squared() > 4.0e8
                {
                    continue;
                }
                let t = members[p.man.rnd.int(0, members.len() as i32 - 1) as usize];
                let roll = p.man.rnd.range(0.0, 100.0);
                let m = p.man.get_maneuver();
                // Gunners of turrets still able to fight keep watch (`bIsOperable`: its guns
                // have rounds).
                let dirs = obs.get(&p.class).map_or(&[][..], |v| &v[..]);
                let look = crate::vis::Look::group(m).with_gunners(
                    dirs.iter()
                        .enumerate()
                        .filter(|(k, _)| {
                            p.guns
                                .iter()
                                .any(|g| g.trigger == 10 + *k as i32 && g.ammo > 0)
                        })
                        .map(|(_, &d)| d),
                );
                let seen_t = crate::vis::Seen {
                    pos: t.pos,
                    half_span: t.half_span,
                    conspicuous: t.conspicuous,
                    bright: t.bright,
                };
                if crate::vis::notices(
                    p.sim.pos,
                    p.sim.ori,
                    m,
                    p.man.sk.sight,
                    look,
                    &seen_t,
                    roll,
                    &self.light,
                    self.cloud_sky.as_deref(),
                ) && !ray_hits(field, p.sim.pos, t.pos)
                {
                    candidates.push((n, (*t).clone(), w.to_owned()));
                }
            }
        }
        // The last test, the costliest: our own airframe in the way.
        for (n, t, w) in candidates {
            let b = self.own_blocks(n, &t, false);
            if !b {
                seen.push((self.planes[n].wing.clone(), w));
            }
        }
        for (mine, enemy) in seen {
            if self.known.get(&mine).is_some_and(|k| k.contains(&enemy)) {
                continue;
            }
            let me = lead_pos(&mine);
            let army = others.iter().find(|o| o.wing == mine).map(|o| o.army);
            // `informOtherGroupsNearBy`: our escorts are sent after it without an opening
            // attack; other friendly flights within 12 km learn of it.
            let mut friends: Vec<String> = others
                .iter()
                .filter(|o| Some(o.army) == army && o.wing != mine)
                .map(|o| o.wing.clone())
                .collect();
            friends.sort();
            friends.dedup();
            for f in friends {
                let escort = self.planes.iter().any(|q| {
                    q.wing == f
                        && q.man
                            .air_client
                            .is_some_and(|c| others.iter().any(|o| o.id == c && o.wing == mine))
                });
                let near = matches!((me, lead_pos(&f)), (Some(a), Some(b)) if (b - a).length_squared() < 1.44e8);
                if escort {
                    self.know(&f, &enemy, others);
                    self.target_group.insert(f.clone(), enemy.clone());
                    self.opened.insert(f);
                } else if near {
                    self.know(&f, &enemy, others);
                }
            }
            self.know(&mine, &enemy, others);
            // `bInitAttack`: a new sighting brings a fresh opening attack.
            self.opened.remove(&mine);
        }
    }

    /// Smoke and fire trails of the AI aircraft's damaged systems.
    pub fn update_trails(&mut self, fx: &mut crate::particles::Effects) {
        // `turnOnChristmasTree`/`turnOnCloudShine`: after dark (the sun more than 0.22 below
        // the horizon) the navigation lights burn taking off and landing, the landing lights
        // landing; they go off otherwise.
        let night = self.light.to_sun.z < -0.22;
        for p in &mut self.planes {
            use crate::ai::Phase;
            let (nav, land) = match p.pilot.phase {
                Phase::Start | Phase::Takeoff { .. } => (true, false),
                Phase::Landing { .. } => (true, true),
                _ => (false, false),
            };
            let alive = !p.sim.structure.destroyed && !p.removed;
            p.trails.nav_lights = nav && night && alive;
            p.trails.landing_light = land && night && alive;
            let a = &self.classes[p.class].assets;
            let wing: [bool; 4] = std::array::from_fn(|t| {
                a.tank_chunks[t]
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().starts_with("wing"))
            });
            p.trails.update(fx, &p.sim, &a.hook_frames, &wing);
        }
    }

    /// A round through AI aircraft `n`'s collision `parts`; `vel` is the round's world velocity.
    pub fn bullet(
        &mut self,
        n: usize,
        parts: &[crate::hitbox::PartHit],
        vel: DVec3,
        mass: f64,
        power_type: i32,
    ) {
        let Some(p) = self.planes.get_mut(n) else {
            return;
        };
        let a = &self.classes[p.class].assets;
        let mut shot = crate::airframe::Shot::new(vel, p.sim.vel, p.sim.ori, mass, power_type);
        let mut jams = Vec::new();
        crate::hitbone::bullet(&mut p.airframe, &mut p.sim, a, parts, &mut shot, &mut jams);
        weapons::jam(&mut p.guns, &jams);
    }

    /// One simulation tick for every AI aircraft: choose whom to fight, fly, shoot.
    /// `player` is the player's aircraft (position, velocity, army, still flying).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        field: &HeightField,
        ships: Option<&crate::ground::Ground>,
        dt: f64,
        player: (DVec3, DVec3, u8, bool),
        rng: &mut Rng,
        bullets: &mut Vec<Bullet>,
        projectiles: &mut Vec<Projectile>,
    ) {
        let ground = |x: f64, y: f64| field.height_at(x, y);
        // Guided bombs are steered only while their owner is fit to; they burst once it is
        // gone.
        for q in projectiles.iter_mut() {
            if let Some(g) = &mut q.guide {
                g.owner_ok = false;
                g.here = g.owner >= 1 && self.planes.get(g.owner - 1).is_some_and(|p| !p.removed);
            }
        }
        // Everyone the pilots can see: id, position, velocity, army.
        let mut contacts: Vec<(usize, DVec3, DVec3, u8)> = Vec::new();
        if player.3 {
            contacts.push((0, player.0, player.1, player.2));
        }
        for (n, p) in self.planes.iter().enumerate() {
            if !p.sim.structure.destroyed && !p.removed && !matches!(p.pilot.phase, Phase::Start) {
                contacts.push((1 + n, p.sim.pos, p.sim.vel, p.army));
            }
        }
        // Flight leaders: the lowest-numbered aircraft of each flight still flying its route.
        let leaders: Vec<Option<(DVec3, DVec3)>> = self
            .planes
            .iter()
            .map(|p| {
                if p.pilot.index == 0 {
                    return None;
                }
                if p.player_leads {
                    return player.3.then_some((player.0, player.1));
                }
                self.planes
                    .iter()
                    .filter(|q| {
                        q.wing == p.wing
                            && q.pilot.index < p.pilot.index
                            && !q.sim.structure.destroyed
                            && q.pilot.phase == Phase::Cruise
                    })
                    .min_by_key(|q| q.pilot.index)
                    .map(|q| (q.sim.pos, q.sim.vel))
            })
            .collect();
        // What the maneuvers see of everyone (the player's attitude from its velocity; OpenIL2).
        let mut others: Vec<crate::maneuver::Other> = Vec::new();
        // `decDangerAggressiveness`, every tick of the player's flight model.
        self.player_danger.1 = (self.player_danger.1 - 0.01).max(0.0);
        self.player_danger.2 = (self.player_danger.2 - 0.005).max(0.0);
        if player.3 {
            others.push(crate::maneuver::Other {
                id: 0,
                pos: player.0,
                vel: player.1,
                ori: glam::DQuat::from_rotation_arc(DVec3::X, player.1.normalize_or(DVec3::X)),
                w: DVec3::ZERO,
                army: player.2,
                ok: true,
                fighter: true,
                energy: 9.81 * player.0.z + 0.5 * player.1.length_squared(),
                t_turn: 20.0,
                vmax_allowed: 200.0,
                wing: self.player_wing.clone().unwrap_or_else(|| "player".into()),
                busy: false,
                aoa: 0.0,
                engines: Vec::new(),
                radius: 6.0,
                crew: 1,
                stormovik: false,
                bomber: false,
                transport: false,
                bombs_out: false,
                danger: self.player_danger.0,
                danger_aggr: self.player_danger.1,
                half_span: 5.5,
                conspicuous: self.player_look.0,
                bright: self.player_look.1,
                firing: self.player_look.2,
                overload: 1.0,
                vmax_h: 160.0,
            });
        }
        for (n, p) in self.planes.iter().enumerate() {
            let flown = p.sim.systems.crew[0] < 100 && !p.sim.systems.bailing_out;
            others.push(crate::maneuver::Other {
                id: 1 + n,
                pos: p.sim.pos,
                vel: p.sim.vel,
                ori: p.sim.ori,
                w: p.sim.w + p.sim.wtrue,
                army: p.army,
                ok: !p.sim.structure.destroyed && !p.removed && flown && !p.sim.systems.mortal,
                fighter: self.classes[p.class].assets.fighter,
                energy: 9.81 * p.sim.pos.z + 0.5 * p.sim.vel.length_squared(),
                t_turn: p.sim.ac.t_turn,
                vmax_allowed: p.sim.ac.vmax_allowed,
                wing: p.wing.clone(),
                busy: p.man.is_busy(),
                aoa: p.sim.aoa,
                engines: p.engines_pos.clone(),
                radius: 0.5 * p.sim.ac.wingspan.max(p.sim.ac.length),
                crew: p.sim.systems.crew.len(),
                stormovik: p.stormovik,
                bomber: p.bomber,
                transport: p.transport,
                bombs_out: p.man.bombs_out,
                danger: p.man.danger,
                danger_aggr: p.man.danger_aggressiveness,
                half_span: p.sim.ac.wingspan * 0.5,
                conspicuous: looks(
                    &p.sim.systems,
                    p.guns.iter().any(|g| g.firing && g.trigger < 2),
                )
                .0,
                bright: looks(&p.sim.systems, p.guns.iter().any(|g| g.firing)).1,
                firing: p.guns.iter().any(|g| g.firing && g.trigger < 2),
                overload: p.sim.overload,
                vmax_h: p.sim.ac.vmax_h,
            });
        }
        self.update_light();
        if self.reveal_player && player.3 {
            if let Some(pw) = self.player_wing.clone() {
                let mut enemies: Vec<String> = self
                    .planes
                    .iter()
                    .filter(|p| p.army != player.2 && !p.removed)
                    .map(|p| p.wing.clone())
                    .collect();
                enemies.sort();
                enemies.dedup();
                for w in enemies {
                    if !self.known.get(&w).is_some_and(|k| k.contains(&pw)) {
                        self.know(&w, &pw, &others);
                    }
                }
            }
        }
        self.detect(&others, field);
        self.patterns(field, rng);
        self.chain_leaders(&others);
        let mut messages: Vec<crate::maneuver::Message> = Vec::new();
        let time_ms = (self.clock * 1000.0) as u64;
        self.clock += dt;
        // Delayed wings appear at their time, as placed at the mission's start
        // (`Mission.TimeOutWing`).
        for p in &mut self.planes {
            if p.starts_at.is_some_and(|t| self.clock >= t) {
                p.starts_at = None;
                p.removed = false;
            }
        }
        // Flight strength for the opening attack: aircraft and summed sub-skills by flight.
        let mut flights: HashMap<String, (i32, i32)> = HashMap::new();
        for q in self.planes.iter().filter(|q| !q.sim.structure.destroyed) {
            let e = flights.entry(q.wing.clone()).or_default();
            e.0 += 1;
            e.1 = (e.1 + q.man.sk.sub_skill).min(60);
        }
        let mut orders: Vec<(String, crate::group_love::Cover, usize)> = Vec::new();
        // Each flight's aircraft (place, id, task, fit to fly) for `waitGroup`.
        let mut members: HashMap<String, Vec<(usize, usize, i32, bool)>> = HashMap::new();
        for (n, q) in self.planes.iter().enumerate() {
            members.entry(q.wing.clone()).or_default().push((
                q.slot,
                1 + n,
                q.man.task,
                !q.sim.structure.destroyed && q.pilot.phase == Phase::Cruise,
            ));
        }
        let mut group_end: Vec<String> = Vec::new();
        // Who is landing (past point 5) or taking off, for `landingFeedback`.
        let runway_users: Vec<(usize, DVec3, bool, bool)> = self
            .planes
            .iter()
            .enumerate()
            .filter(|(_, q)| !q.sim.structure.destroyed)
            .map(|(k, q)| {
                (
                    k,
                    q.sim.pos,
                    matches!(q.pilot.phase, Phase::Landing { .. }) && q.pilot.lcur > 5,
                    matches!(q.pilot.phase, Phase::Start | Phase::Takeoff { .. }),
                )
            })
            .collect();
        for h in self
            .landing_hold
            .values_mut()
            .chain(self.takeoff_hold.values_mut())
            .chain(self.carrier_hold.values_mut())
        {
            *h -= dt;
        }
        // Friendly aircraft for the takeoff clearance: the player too.
        let mut friends: Vec<(usize, DVec3, u8)> = self
            .planes
            .iter()
            .enumerate()
            .filter(|(_, q)| !q.removed)
            .map(|(k, q)| (1 + k, q.sim.pos, q.army))
            .collect();
        if player.3 {
            friends.push((0, player.0, player.2));
        }
        // Taxiing out: held while someone stands in the way ahead, and a wingman not yet off
        // its first point waits for the aircraft before it to be ahead and rolling (maneuver
        // 102).
        let snapshot: Vec<(DVec3, DVec3, f64, String, usize, bool)> = self
            .planes
            .iter()
            .map(|q| {
                (
                    q.sim.pos,
                    q.sim.vel,
                    q.pilot.taxi_r,
                    q.wing.clone(),
                    q.slot,
                    q.removed,
                )
            })
            .collect();
        for (k, p) in self.planes.iter_mut().enumerate() {
            if p.pilot.taxi_state != 2 {
                continue;
            }
            let me = p.sim.pos;
            let fwd = (p.sim.ori * DVec3::X).truncate().normalize_or_zero();
            // In the way: in a lane as wide as the two wings, up to 20 m past touching.
            let r = p.pilot.taxi_r;
            let blocks = |d: glam::DVec2, or: f64| {
                let along = fwd.dot(d);
                along > 0.0 && along < r + or + 20.0 && fwd.perp_dot(d).abs() < 0.6 * (r + or)
            };
            let mut hold = snapshot
                .iter()
                .enumerate()
                .any(|(j, o)| j != k && !o.5 && blocks((o.0 - me).truncate(), o.2))
                || player.3 && blocks((player.0 - me).truncate(), 6.0);
            if p.pilot.index > 0 && p.pilot.taxi_leg() == 0 {
                let ahead = snapshot
                    .iter()
                    .filter(|o| o.3 == p.wing && o.4 < p.slot && !o.5)
                    .max_by_key(|o| o.4);
                if let Some(o) = ahead {
                    let d = (o.0 - me).truncate();
                    if (fwd.dot(d.normalize_or_zero()) < 0.7 && d.length() < 80.0)
                        || o.1.length_squared() < 25.0
                    {
                        hold = true;
                    }
                }
            }
            p.pilot.taxi_hold = hold;
        }
        let mut know_later: Vec<(String, String)> = Vec::new();
        let flights_n = members.len().max(1) as f64;
        for (n, p) in self.planes.iter_mut().enumerate() {
            if p.removed || p.human.is_some() {
                continue;
            }
            // `LANDING`: stopped with the engines off, an AI aircraft is taken away after 12 s
            // (25 s on a carrier).
            // Force-landed and stopped: taken away after 30 s near an airfield (900 m), else 60 s.
            if p.man.stationed && p.sim.vel.length() < 0.3 {
                p.parked_t += dt;
                let near = self
                    .airfields
                    .iter()
                    .any(|a| (*a - p.sim.pos.truncate()).length() < 900.0);
                if p.parked_t > if near { 30.0 } else { 60.0 } {
                    p.removed = true;
                    p.trails = Default::default();
                    continue;
                }
            }
            if p.pilot.phase == Phase::Parked {
                p.parked_t += dt;
                let wait = if p.pilot.landing_ship.is_some() {
                    25.0
                } else {
                    12.0
                };
                if p.parked_t > wait {
                    p.removed = true;
                    p.trails = Default::default();
                    continue;
                }
            }
            let g = field.height_at(p.sim.pos.x, p.sim.pos.y);
            let fighter = self.classes[p.class].assets.fighter;
            let mut fire = false;
            // A dead pilot or a crew bailing out leaves the aircraft to itself.
            let flown = p.sim.systems.crew[0] < 100 && !p.sim.systems.bailing_out;
            let alive = !p.sim.structure.destroyed && flown;
            // The runtime's `Pilot` decides every 8 ticks: defend when the danger felt is high,
            // fighters attack the target they picked, otherwise the route (`ai.md`).
            p.decide += 1;
            let bullet_speed = p
                .guns
                .iter()
                .find(|g| g.ammo > 0)
                .and_then(|g| g.spec.bullets.first())
                .map(|b| b.speed);
            let has_bombs = p.stores.iter().any(|s| s.trigger == 3 && s.count > 0);
            let small_bombs = p
                .stores
                .iter()
                .find(|s| s.trigger == 3 && s.count > 0)
                .is_some_and(|s| s.spec.mass < 10.0 && s.spec.torpedo.is_none());
            let has_rockets = p.stores.iter().any(|s| s.trigger == 2 && s.count > 0);
            // The ground target: the unit the flight's ground attack gave this pilot.
            let w = p.pilot.way.get(p.pilot.cur).cloned();
            let gattack = w.as_ref().filter(|w| w.kind.starts_with("GATTACK"));
            let in_gattack = self.gtarg.contains_key(&p.wing);
            if !in_gattack {
                p.ground_unit = None;
            }
            let ground_target = p.ground_unit.and_then(|id| ships?.target(id)).map(|mut t| {
                t.pos.z = t.pos.z.max(field.height_at(t.pos.x, t.pos.y));
                t
            });
            let torpedo = p
                .stores
                .iter()
                .find(|s| s.trigger == 3 && s.count > 0)
                .and_then(|s| s.spec.torpedo.clone());
            let bomb_point = gattack
                .filter(|_| ground_target.is_none() && !in_gattack)
                .map(|w| (DVec3::new(w.x, w.y, 0.0) - p.sim.pos).truncate().length());
            if alive
                && p.pilot.phase == Phase::Cruise
                && (p.decide >= 8 || p.man.get_maneuver() == 0)
            {
                p.decide = 0;
                // A waypoint naming another flight (`AirGroup.update`, route task): within
                // 12 km an enemy flight becomes known (fighters and attack aircraft go for it),
                // a friendly one is escorted by fighters without bombs.
                if p.man.leader.is_none() {
                    if let Some((wing, _)) =
                        p.pilot.way.get(p.pilot.cur).and_then(|w| w.target.clone())
                    {
                        let lead = others
                            .iter()
                            .filter(|o| o.wing == wing && o.ok)
                            .min_by_key(|o| o.id);
                        if let Some(o) = lead {
                            if (o.pos - p.sim.pos).length_squared() < 1.44e8 {
                                if o.army != p.army {
                                    if fighter || p.stormovik {
                                        let mine = p.wing.clone();
                                        self.target_group.insert(mine.clone(), wing.clone());
                                        know_later.push((mine, wing.clone()));
                                    }
                                } else if fighter
                                    && !p.stores.iter().any(|s| s.count > 0)
                                    && p.pilot.cur + 2 < p.pilot.way.len()
                                    && p.man.delegate()
                                {
                                    p.man.air_client = Some(o.id);
                                    p.man.set_task(crate::maneuver::TASK_DEFENDING);
                                    p.man.clear_stack();
                                    p.man.set_maneuver(59);
                                }
                            }
                        }
                    }
                }
                // `AirGroup.update`, route task at a `GATTACK` waypoint: within 5 km the leader
                // looks for the target; found, the flight goes over to the ground attack. Only
                // for a named target, fighters, attack aircraft (bombers among them below
                // 2.5 km), and the D3A, Ju 87 and MXY-7; other bombers bomb the waypoint.
                let seeks = gattack.is_some_and(|w| {
                    w.target.is_some()
                        || fighter
                        || (p.stormovik && (!p.bomber || p.sim.pos.z < 2500.0))
                        || p.ga_class
                });
                if let (Some(w), Some(gd), true) = (
                    gattack,
                    ships,
                    seeks && p.slot == 0 && p.man.leader.is_none() && !in_gattack,
                ) {
                    let wp = DVec3::new(w.x, w.y, field.height_at(w.x, w.y));
                    let wd = (wp - p.sim.pos).truncate().length();
                    if wd < 5000.0 {
                        let mut start: Option<(GTarg, usize)> = None;
                        let mut point = true;
                        let named = w.target.as_ref().and_then(|(n, _)| {
                            let c = gd.column(n)?;
                            let u = c.units.iter().find(|u| u.alive)?;
                            Some((n.clone(), c.fixed && !gd.unit_size(u).1, u.pos))
                        });
                        if let Some((name, fixed, at)) = named {
                            // `setGTargMode(Actor)`: a stationary vehicle means anything within
                            // 200 m of it; a column or ship, its units.
                            let mut st = GTarg::new(if fixed {
                                GMode::Point(at, 200.0)
                            } else {
                                GMode::Chief(name)
                            });
                            match st.pick(gd, p.army, rng) {
                                Some(t)
                                    if gd.target(t).is_some_and(|t| {
                                        (t.pos - p.sim.pos).length() < 12000.0
                                    }) =>
                                {
                                    start = Some((st, t));
                                    point = false;
                                }
                                _ => point = wd < 1500.0,
                            }
                        }
                        if point {
                            // No target, or none found: any enemy within 800 m of the waypoint.
                            let mut st = GTarg::new(GMode::Point(wp, 800.0));
                            if let Some(t) = st.pick(gd, p.army, rng) {
                                start = Some((st, t));
                            }
                        }
                        if let Some((st, t)) = start {
                            self.gtarg.insert(p.wing.clone(), st);
                            p.ground_unit = Some(t);
                            let kinds = ships.map_or(0, |g| g.target_kinds_of(t));
                            self.ground_calls.push(LeaderCall::GroundBegin { n, kinds });
                        }
                    }
                }
                // `setTaskAndManeuver`, ground task: each free pilot of the flight takes a target
                // (a new one when its own is gone or over 4 km away) and the attack its
                // weapons allow.
                if let (Some(st), Some(gd)) = (self.gtarg.get_mut(&p.wing), ships) {
                    let m = p.man.get_maneuver();
                    let free = p.man.delegate()
                        || m == crate::maneuver::FOLLOW
                        || (m == crate::maneuver::NONE
                            && p.man.task != crate::maneuver::TASK_FLY_WAYPOINT)
                        || (m == 59 && p.man.task == crate::maneuver::TASK_WAIT);
                    if free {
                        let gone = p
                            .ground_unit
                            .and_then(|id| gd.target(id))
                            .is_none_or(|t| (t.pos - p.sim.pos).length() > 4000.0);
                        if gone {
                            p.ground_unit = st.pick(gd, p.army, rng);
                        }
                        let target = p.ground_unit.and_then(|id| gd.target(id).map(|t| (id, t)));
                        let mates = members.get(&p.wing).map_or(&[][..], |v| &v[..]);
                        match target {
                            None => {
                                if !wait_group(p, mates) && p.slot == 0 {
                                    group_end.push(p.wing.clone());
                                }
                            }
                            Some((id, gt)) => {
                                let last =
                                    p.pilot.cur + 1 >= p.pilot.way.len() && gattack.is_some();
                                // `AirGroup`: a skilled ToKG crew angles its torpedo at a
                                // big ship under way.
                                let tokg = p.tokg
                                    && p.man.skill >= 2
                                    && gt.ship
                                    && !gt.fixed
                                    && gt.radius > 45.0;
                                match ground_attack_kind(
                                    p,
                                    gt.ship,
                                    tokg,
                                    gd.armoured(id),
                                    last,
                                    p.sim.pos.z - g,
                                ) {
                                    GroundOrder::Attack(m) => {
                                        p.man.set_task(crate::maneuver::TASK_ATTACK_GROUND);
                                        p.man.clear_stack();
                                        p.man.set_maneuver(m);
                                    }
                                    GroundOrder::Route => {
                                        if p.man.task != crate::maneuver::TASK_FLY_WAYPOINT {
                                            p.man.set_task(crate::maneuver::TASK_FLY_WAYPOINT);
                                            p.man.clear_stack();
                                            p.man.set_maneuver(crate::maneuver::NONE);
                                        }
                                        p.ground_unit = None;
                                    }
                                    GroundOrder::Skip => {
                                        if p.pilot.cur + 1 < p.pilot.way.len() {
                                            p.pilot.cur += 1;
                                        }
                                        p.man.set_task(crate::maneuver::TASK_FLY_WAYPOINT);
                                        p.man.clear_stack();
                                        p.man.set_maneuver(crate::maneuver::NONE);
                                        p.ground_unit = None;
                                    }
                                    GroundOrder::OutOfAmmo => {
                                        p.ground_unit = None;
                                        if !wait_group(p, mates) && p.slot == 0 {
                                            group_end.push(p.wing.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let known = self.known.get(&p.wing).cloned().unwrap_or_default();
                let before = p.man.target;
                let ctx = AttackCtx {
                    order: self.enemy_order.get(&p.wing).cloned().unwrap_or_default(),
                    target_group: self.target_group.get(&p.wing).cloned(),
                    hold: self.hold.get(&p.wing).is_some_and(|&h| h > 0.0),
                    opening: !self.opened.contains(&p.wing),
                    enemy_fighters: self.enemy_fighters.contains(&p.wing),
                };
                decide(p, fighter, bullet_speed.is_some(), &others, &known, &ctx);
                if let (Some(sh), Some(d)) = (p.shout.take(), p.man.danger) {
                    self.shouts.push((n, d, sh));
                }
                if p.man.task == crate::maneuver::TASK_ATTACK_AIR {
                    self.air_attack.insert(p.wing.clone());
                }
                // `AirGroup.setTaskAndManeuver`, first attack on fighters (`bInitAttack`): the
                // leader's opening move and the flight's cover come from `groupLove`.
                if let (Some(net), Some(t)) = (self.love.as_deref(), p.man.target) {
                    let t = others.iter().find(|o| o.id == t).cloned();
                    let opening = p.man.leader.is_none()
                        && p.slot == 0
                        && p.man.task == crate::maneuver::TASK_ATTACK_AIR
                        && p.man.get_maneuver() == crate::maneuver::ATTACK
                        && before != p.man.target
                        && !self.opened.contains(&p.wing);
                    if let (true, Some(t)) = (opening, t.filter(|t| t.fighter)) {
                        self.opened.insert(p.wing.clone());
                        let cover = opening_attack(p, &t, net, &flights, self.clouds, &ground);
                        orders.push((p.wing.clone(), cover, 1 + n));
                    }
                }
            }
            let in_cruise = alive && p.pilot.phase == Phase::Cruise;
            let fly_maneuver = in_cruise && !p.man.delegate();
            let mut man_fire = [false; 4];
            if in_cruise {
                let water = |x: f64, y: f64| field.is_water(x, y);
                let world = crate::maneuver::World {
                    is_water: &water,
                    last_way: p.pilot.way.last().map(|w| DVec3::new(w.x, w.y, w.z)),
                    flight_size: members
                        .get(&p.wing)
                        .map_or(1, |v| v.iter().filter(|m| m.3).count()),
                    last_in_flight: members.get(&p.wing).is_some_and(|v| {
                        v.iter().filter(|m| m.3).map(|m| m.0).max() == Some(p.slot)
                    }),
                    way_dist: w
                        .as_ref()
                        .map_or(0.0, |w| (DVec3::new(w.x, w.y, w.z) - p.sim.pos).length()),
                    light: &self.light,
                    sky: self.cloud_sky.as_deref(),
                    out_num: self.out_num.get(&p.wing).copied().unwrap_or(0),
                    conv_points: self.conv.get(&p.wing),
                    others: &others,
                    height: &ground,
                    way_speed: w.as_ref().map_or(0.0, |w| w.speed / 3.6),
                    way_z: w.as_ref().map_or(p.sim.pos.z, |w| w.z),
                    bullet_speed,
                    army: p.army,
                    my_id: 1 + n,
                    time_ms,
                    // Read again: the flight may have just handed out targets.
                    ground_target: p.ground_unit.and_then(|id| ships?.target(id)).map(|mut t| {
                        t.pos.z = t.pos.z.max(field.height_at(t.pos.x, t.pos.y));
                        t
                    }),
                    torpedo: torpedo.clone(),
                    over_water: field.is_water(p.sim.pos.x, p.sim.pos.y),
                    cloud_height: self.clouds.1,
                    attack_object: {
                        let order = self.enemy_order.get(&p.wing).cloned().unwrap_or_default();
                        let tg = self.target_group.get(&p.wing).cloned();
                        attack_object(p, &others, &order, tg.as_ref())
                    },
                    has_bombs,
                    small_bombs,
                    guiding: projectiles.iter().any(|q| q.guided_by(1 + n)),
                    has_rockets,
                    bomb_point,
                };
                // The maneuvers run always (bomb release on the route, timers); their controls
                // fly only when the autopilot doesn't.
                // Steer our guided bombs at the target (`RocketHS_293`, `RocketFritzX`): only
                // while the pilot is fit to fly and fight. The dead band narrows with skill and
                // health: from 10 m at none to 2 m (Hs 293) or 0 (Fritz X) at 3.
                let fit = p.sim.systems.crew[0] < 100
                    && !p.sim.systems.bailing_out
                    && !p.man.ready_to_die
                    && !p.sim.structure.destroyed;
                let health = 1.0 - p.sim.systems.crew[0] as f64 / 100.0;
                let sh = (p.man.skill as f64 * health).clamp(0.0, 3.0);
                for q in projectiles.iter_mut().filter(|q| q.guided_by(1 + n)) {
                    let g = q.guide.as_mut().expect("guided");
                    g.owner_ok = fit;
                    g.target = g.unit.and_then(|id| ships?.target(id)).map(|t| t.pos);
                    let narrow = if q.spec.fritz { 10.0 } else { 8.0 };
                    g.dead_band = 10.0 - narrow * sh / 3.0;
                }
                let mut ct = p.pilot.ct;
                let bombs_were_out = p.man.bombs_out;
                let man_before = p.man.get_maneuver();
                messages.extend(p.man.update(&mut p.sim, &mut ct, &world, dt));
                // Radio calls on the ground attack (`Voice.speakAttackByBombs`, `…Rockets`,
                // `…EndGattack`).
                if !bombs_were_out
                    && p.man.bombs_out
                    && p.man.task == crate::maneuver::TASK_ATTACK_GROUND
                    && p.stores.iter().any(|s| s.trigger == 3 && s.count != 0)
                {
                    self.ground_calls.push(LeaderCall::BombsAway(n));
                }
                if p.man.triggers[2] {
                    self.ground_calls.push(LeaderCall::Rockets(n));
                }
                // `Maneuver` 2 (pull up), on entering it: one time in ten below 80 m.
                if man_before != crate::maneuver::PULL_UP
                    && p.man.get_maneuver() == crate::maneuver::PULL_UP
                    && p.sim.pos.z - g < 80.0
                    && p.man.rnd.int(0, 99) < 10
                {
                    self.pull_ups.push(n);
                }
                if std::mem::take(&mut p.man.end_gattack) {
                    let destroyed = p.ground_unit.and_then(|id| ships?.target(id)).is_none();
                    self.ground_calls
                        .push(LeaderCall::GroundEnd { n, destroyed });
                }
                if std::mem::take(&mut p.man.bail_out) {
                    p.sim.bail_out();
                }
                if fly_maneuver {
                    ct.gear = 0.0;
                    p.pilot.ct = ct;
                }
                man_fire = p.man.triggers;
                if let Some((client, word)) = p.man.check_six.take() {
                    self.check_six.push((n, client, word));
                }
                // `Pilot` task 7: out of ammunition (the first gun of the first trigger without
                // cannon rounds and under 15 kg aboard, or under 1 kg) the attack is over: on
                // along the route, past the waypoint unless it is the landing.
                if p.man.task == crate::maneuver::TASK_ATTACK_GROUND {
                    let cannon = p.guns.iter().find(|g| g.trigger == 0).is_some_and(|g| {
                        g.ammo > 0 && g.spec.bullets.first().is_some_and(|b| b.mass > 0.05)
                    });
                    let left = weapon_mass(p);
                    if (!cannon && left < 15.0) || left < 1.0 {
                        if p.man.fighter || p.stormovik {
                            self.out_of_ammo.push(n);
                        }
                        p.man.set_task(crate::maneuver::TASK_FLY_WAYPOINT);
                        p.man.set_maneuver(crate::maneuver::NONE);
                        let landing = p
                            .pilot
                            .way
                            .get(p.pilot.cur)
                            .is_some_and(|w| w.kind.starts_with("LANDING"));
                        if !landing && p.pilot.cur + 1 < p.pilot.way.len() {
                            p.pilot.cur += 1;
                        }
                    }
                }
                // Done with a ground-attack or bombing waypoint: on to the next one.
                if std::mem::take(&mut p.man.next_waypoint) {
                    if p.pilot.cur + 1 < p.pilot.way.len() {
                        p.pilot.cur += 1;
                    }
                    if p.man.task == crate::maneuver::TASK_ATTACK_GROUND {
                        p.man.set_task(crate::maneuver::TASK_FLY_WAYPOINT);
                    }
                }
            }
            let inputs = match alive {
                _ if fly_maneuver => {
                    fire = man_fire[0] || man_fire[1];
                    p.pilot.ct
                }
                _ => {
                    match leaders[n].filter(|_| p.pilot.phase == Phase::Cruise) {
                        // Echelon right, 40 m back and 40 m out per place.
                        Some((lp, lv)) => {
                            let k = p.pilot.index as f64;
                            p.pilot.follow(
                                &p.sim,
                                lp,
                                lv,
                                DVec3::new(-40.0 * k, -40.0 * k, 0.0),
                                g,
                                &ground,
                                dt,
                            )
                        }
                        None if !flown => {
                            // `PILOT_DEAD` (44): the controls stay where they fell.
                            let (e, a) = *p.dead_stick.get_or_insert_with(|| {
                                (p.man.rnd.range(-0.07, 0.4), p.man.rnd.range(-0.15, 0.15))
                            });
                            il2_fm::Inputs {
                                gear: p.sim.ct.gear,
                                elevator: e,
                                aileron: a,
                                throttle: p.sim.ct.throttle,
                                ..Default::default()
                            }
                        }
                        None => p.pilot.update(&p.sim, g, &ground, dt),
                    }
                }
            };
            // A carrier's landing spot moves with the ship.
            // The deck under a carrier takeoff moves: so does the takeoff line.
            if let (Some((chief, unit)), Some(g)) = (&p.pilot.takeoff_ship, ships) {
                if matches!(p.pilot.phase, Phase::Start | Phase::Takeoff { .. }) {
                    if let Some((o, x, _)) = g.carrier_frame(chief, *unit, false) {
                        let h = x.y.atan2(x.x);
                        p.pilot.to_line = Some((o.truncate(), h));
                        p.pilot.deck_h = o.z;
                        if let Phase::Takeoff { .. } = p.pilot.phase {
                            p.pilot.phase = Phase::Takeoff { heading: h };
                        }
                    }
                }
            }
            if let (Some((chief, unit)), Some(g)) = (&p.pilot.landing_ship, ships) {
                if p.pilot.ship_speed.is_some() {
                    match g.carrier_frame(chief, *unit, true) {
                        Some((o, x, v)) => {
                            p.pilot.circuit = crate::ai::carrier_way(o, x, &p.sim.ac);
                            p.pilot.ship_speed = Some(v.length());
                        }
                        // The ship is gone: no landing there (`rebuildLandWay`).
                        None => {}
                    }
                }
                if let Some((at, heading)) = g.carrier_landing(chief, *unit) {
                    p.pilot.landing_runway = Some((at, heading));
                    if matches!(p.pilot.phase, Phase::Landing { .. }) {
                        p.pilot.phase = Phase::Landing { at, heading };
                    }
                }
            }
            // `Airport.landingFeedback` at points 6 and 7: cleared, the gear goes down; another
            // aircraft on final (or a held runway) or taking off within 800 m: go around.
            if p.pilot.ship_speed.is_some() && std::mem::take(&mut p.pilot.feedback_due) {
                // `AirportCarrier.landingFeedback`: anyone of ours within 50 m of the landing
                // hook, go around; gear down already, go on; else the deck is held 3000 ticks.
                // The hook point, from the two deck points 10 and 20 m (scaled) ahead of it.
                let c = &p.pilot.circuit;
                let hook = c[c.len() - 3].pos * 2.0 - c[c.len() - 2].pos;
                let crowded = friends
                    .iter()
                    .any(|f| f.0 != 1 + n && f.2 == p.army && (f.1 - hook).length() < 50.0);
                let key = p.pilot.landing_ship.clone().unwrap_or_default();
                let held = self.carrier_hold.get(&key).is_some_and(|&h| h > 0.0);
                if !crowded && (p.pilot.ct.gear > 0.0 || !held) {
                    if p.pilot.ct.gear <= 0.0 {
                        self.carrier_hold.insert(key, 3000.0 * il2_fm::sim::TICK);
                    }
                    p.pilot.ct.gear = 1.0;
                } else {
                    p.pilot.lcur = 0;
                    p.pilot.ct.flaps = 0.4;
                    p.pilot.ct.gear = 0.0;
                }
            }
            if std::mem::take(&mut p.pilot.feedback_due) && p.pilot.ct.gear <= 0.0 {
                let pt = p.pilot.circuit[p.pilot.lcur].pos;
                let key = airfield_key(&p.pilot);
                let held = key
                    .and_then(|k| self.landing_hold.get(&k))
                    .is_some_and(|&h| h > 0.0);
                let near = runway_users
                    .iter()
                    .filter(|u| u.0 != n && (u.1 - pt).length() < 800.0);
                let code = if held || near.clone().any(|u| u.2) {
                    1
                } else if near.clone().any(|u| u.3) {
                    2
                } else {
                    if let Some(k) = key {
                        let hold = if p.pilot.straight_in {
                            0.0
                        } else {
                            2000.0 * il2_fm::sim::TICK
                        };
                        self.landing_hold.insert(k, hold);
                    }
                    0
                };
                if code == 0 {
                    p.pilot.ct.gear = 1.0;
                } else {
                    p.pilot.lcur = 0;
                    p.pilot.ct.flaps = 0.4;
                    p.pilot.ct.gear = 0.0;
                }
            }
            // `canTakeoff`: nobody of ours closer than we are to a point 60 m ahead (within 70 m),
            // and the runway not held; the clearance holds it 300 ticks.
            if p.pilot.to_request && !p.pilot.to_cleared {
                let ahead = p.sim.pos + p.sim.ori * DVec3::new(60.0, 0.0, 0.0);
                let mine = (p.sim.pos - ahead).length();
                let blocked = friends.iter().any(|f| {
                    f.0 != 1 + n && f.2 == p.army && {
                        let d = (f.1 - ahead).length();
                        d < 70.0 && d < mine
                    }
                });
                let key = p
                    .pilot
                    .to_line
                    .map(|(o, _)| ((o.x / 100.0).round() as i64, (o.y / 100.0).round() as i64));
                // Pair and line take-offs don't use the runway's queue.
                let key = key.filter(|_| !p.pilot.formed);
                let held = key
                    .and_then(|k| self.takeoff_hold.get(&k))
                    .is_some_and(|&h| h > 0.0);
                if !blocked && !held {
                    p.pilot.to_cleared = true;
                    if let Some(k) = key {
                        self.takeoff_hold.insert(k, 300.0 * il2_fm::sim::TICK);
                    }
                }
            }
            if let Some(e) = p.pilot.start_engine.take() {
                p.sim.toggle_engine(e, true);
            }
            if p.pilot.rail && alive {
                // The runtime's final on rails: the flight model is skipped.
                let g = field.height_at(p.sim.pos.x, p.sim.pos.y);
                p.sim.ct = inputs;
                p.pilot.rail_step(&mut p.sim, g, dt);
            } else {
                p.sim.wind = match &self.wind {
                    Some(w) if !p.sim.on_ground => {
                        w.steady_at(p.sim.pos, field.height_at(p.sim.pos.x, p.sim.pos.y))
                    }
                    _ => glam::DVec3::ZERO,
                };
                // Overheating harms only the player's engines (`Motor.updateRadiator`).
                p.sim.engine_overheat = false;
                p.sim.tick(&inputs, &crate::ground::Surface(field, ships));
            }
            // A kamikaze explodes with its load on the ship it reaches, or where it strikes
            // within 40 m of its target.
            if alive && p.man.kamikaze {
                let gnd = field.height_at(p.sim.pos.x, p.sim.pos.y);
                let on_ship = ships
                    .and_then(|g| g.ship_at(p.sim.pos))
                    .filter(|c| p.sim.pos.z - c.z < 30.0);
                let near = ground_target.is_some_and(|t| {
                    (t.pos - p.sim.pos).length() < 40.0 && p.sim.pos.z - gnd < 3.0
                });
                if on_ship.is_some() || near {
                    let load: f64 = p
                        .stores
                        .iter()
                        .map(|s| s.spec.power * s.count.max(0) as f64)
                        .sum();
                    self.booms.push((p.sim.pos, load + 10.0));
                    p.sim.cut_part(il2_fm::damage::CF);
                }
            }
            let a = &self.classes[p.class].assets;
            for ev in std::mem::take(&mut p.sim.systems.events) {
                crate::system_event(&mut p.airframe, &mut p.sim, a, &ev);
            }
            for seat in std::mem::take(&mut p.airframe.bailed) {
                let (at, ori) = crate::bail_place(&p.sim, a, seat, p.man.rnd.range(0.0, 1.0));
                self.paras_new.push((at, ori, p.sim.vel, p.army));
            }
            let g = field.height_at(p.sim.pos.x, p.sim.pos.y);
            // A wreck stops at the ground (one without its wings has no contact points left).
            if p.sim.structure.destroyed && p.sim.pos.z < g {
                p.sim.pos.z = g;
                p.sim.vel = DVec3::ZERO;
                p.sim.w = DVec3::ZERO;
            }
            p.pilot.constrain(&mut p.sim, g);
            if alive {
                // The gunners look about once a second (`visCheckTurret`): a new enemy within
                // 6.8 km is picked up with a draw, one already held is kept while in view.
                p.gun_look -= dt;
                if p.gun_look <= 0.0 {
                    p.gun_look += 1.0;
                    let known = self.known.get(&p.wing);
                    let skill = p.pilot.skill as f64;
                    let mut keep = Vec::new();
                    for o in others.iter().filter(|o| {
                        o.id != 1 + n
                            && o.ok
                            && o.army != p.army
                            && (o.pos - p.sim.pos).length_squared() < 6822.0 * 6822.0
                    }) {
                        let acquire = (!p.gun_seen.contains(&o.id))
                            .then(|| (rng.uniform(), known.is_some_and(|k| k.contains(&o.wing))));
                        if crate::vis::gunner_sees(
                            &self.light,
                            p.sim.pos,
                            o.pos,
                            o.bright,
                            skill,
                            acquire,
                            self.cloud_sky.as_deref(),
                        ) {
                            keep.push(o.id);
                        }
                    }
                    p.gun_seen = keep;
                }
                let enemies: Vec<(DVec3, DVec3)> = contacts
                    .iter()
                    .filter(|c| c.0 != 1 + n && c.3 != p.army && p.gun_seen.contains(&c.0))
                    .map(|c| (c.1, c.2))
                    .collect();
                let arcs = self.classes[p.class].assets.turret_arcs.as_deref();
                // A turret a remote pilot mans fires where it is told, for show: the gunner's
                // own game decides its hits (`NetAircraft.netCockpitAuto`).
                if let Some(m) = p.manned.as_mut() {
                    m.age += dt;
                    let rest = self.turret_rest.get(&p.class).and_then(|v| v.get(m.turret));
                    let (y, q) = (m.yaw.to_radians(), m.pitch.to_radians());
                    let local = DVec3::new(q.cos() * y.cos(), -q.cos() * y.sin(), q.sin());
                    let dir = rest.map_or(local, |r| *r * local);
                    crate::gunners::fire_manned(
                        &mut p.guns,
                        m.trigger,
                        p.sim.pos,
                        p.sim.ori,
                        p.sim.vel,
                        p.sim.ori * dir,
                        m.fire && m.age < 2.0,
                        dt,
                        usize::MAX,
                        bullets,
                    );
                }
                let skip: Vec<i32> = p.manned.as_ref().map(|m| m.trigger).into_iter().collect();
                crate::gunners::fire(
                    &mut p.guns,
                    &skip,
                    arcs,
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    &enemies,
                    p.pilot.skill,
                    dt,
                    rng,
                    1 + n,
                    bullets,
                );
                // Level bombing at a ground-attack waypoint: release when the bombs' fall carries them onto
                // the target.
                // Bombs go when the maneuvers release them (`bombsOut`).
                let bomb = man_fire[3];
                let before = projectiles.len();
                p.sim.bay_lever |= weapons::release(
                    &mut p.stores,
                    &[false, false, man_fire[2], bomb],
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    dt,
                    rng,
                    projectiles,
                );
                // The attack is over: the crew closes the bay (`Maneuver`, with `bombsOut`).
                if p.man.bombs_out && !bomb {
                    p.sim.bay_lever = false;
                }
                // Guided bombs it launched are steered from here on.
                for q in &mut projectiles[before..] {
                    q.owner = 1 + n;
                    // A torpedo takes the gyro angle the crew set (`TypeHasToKG`).
                    if q.spec.torpedo.is_some() && p.tokg {
                        q.gyro_set = p.man.torpedo_gyro;
                        if std::env::var_os("IL2_TRACE").is_some() {
                            eprintln!(
                                "torpedo dropped at {:.0?} with gyro {:.1}°",
                                p.sim.pos, q.gyro_set
                            );
                        }
                    }
                    if q.spec.guided {
                        if std::env::var_os("IL2_TRACE").is_some() {
                            let t = p
                                .ground_unit
                                .and_then(|id| ships?.target(id))
                                .map(|t| t.pos);
                            eprintln!(
                                "guided bomb launched at {:.0?} {:.0} m/s, target {t:.0?}",
                                p.sim.pos,
                                p.sim.vel.length()
                            );
                        }
                        q.guide = Some(weapons::Guide {
                            owner: 1 + n,
                            unit: p.ground_unit,
                            owner_ok: true,
                            here: true,
                            ..Default::default()
                        });
                    }
                }
                let t = [fire, fire, false, false];
                let recoil = weapons::fire(
                    &mut p.guns,
                    &t,
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    dt,
                    rng,
                    1 + n,
                    bullets,
                );
                if recoil != DVec3::ZERO {
                    let m = p.sim.mass();
                    p.sim.vel += p.sim.ori * recoil / m;
                }
            }
            p.airframe.update(&mut p.sim, field, dt);
            if !std::env::var("IL2_TRACE_AI")
                .is_ok_and(|n| n.split(',').any(|n| n == p.name || n == "*"))
            {
                p.airframe.messages.clear();
            }
            if std::env::var("IL2_TRACE_AI")
                .is_ok_and(|n| n.split(',').any(|n| n == p.name || n == "*"))
            {
                p.trace_t += dt;
                if p.trace_t >= 2.0 {
                    p.trace_t = 0.0;
                    let s = &p.sim;
                    eprintln!(
                        "{} {:?} man {}/{:.0}s {:?} task {} lead {:?} tgt {:?} dng {:?}/{:.2} wp {} pos {:.0} {:.0} {:.0} agl {:.0} {:.0} km/h pitch {:+.1} bank {:+.0} aoa {:+.1} ct a{:+.2} e{:+.2} r{:+.2} t{:.2} fire {fire} oil {:.0} water {:.0} rad {:.2} player {:.0} m {} {} taxi {}/{}/{}",
                        p.name, p.pilot.phase, p.man.get_maneuver(), p.man.mn_time, p.man.stack(), p.man.task, p.man.leader, p.man.target, p.man.danger, p.man.danger_aggressiveness, p.pilot.cur, s.pos.x, s.pos.y, s.pos.z, s.pos.z - g, s.vel.length() * 3.6,
                        (s.ori * DVec3::X).z.asin().to_degrees(), s.bank_deg(), s.aoa,
                        s.ct.aileron, s.ct.elevator, s.ct.rudder, s.ct.throttle,
                        s.engines.first().map_or(0.0, |e| e.t_oil_out),
                        s.engines.first().map_or(0.0, |e| e.t_water),
                        s.engines.first().map_or(0.0, |e| e.radiator),
                        (player.0 - s.pos).length(), if player.3 { "flying" } else { "down" },
                        p.airframe.messages.join(", "),
                        p.pilot.taxi_state, p.pilot.taxi_leg(), p.pilot.taxi_hold
                    );
                }
            }
        }
        for (mine, theirs) in know_later {
            self.know(&mine, &theirs, &others);
        }
        self.air_attack_end(&others, flights_n, dt);
        self.ground_attack_end(group_end);
        // The flights' cover orders (`coverClose` …), applied to the other aircraft in place
        // order.
        for (wing, cover, lead) in orders {
            apply_cover(&mut self.planes, &wing, cover, lead, &others);
        }
        self.cover_requests(&others);
        // What the pilots' maneuvers did to others: danger felt, being shot at.
        for m in messages {
            match m {
                crate::maneuver::Message::Danger {
                    target,
                    a,
                    dist,
                    from,
                    de,
                } if target >= 1 => {
                    let k = target - 1;
                    let Some(q) = self.planes.get(k) else {
                        continue;
                    };
                    // `checkDefense`: a fighter coming at us unescorted out of the sun, or
                    // hidden by our own airframe, goes unnoticed.
                    let attacker = others.iter().find(|o| o.id == from && o.fighter).cloned();
                    if let Some(att) = attacker.filter(|_| q.man.new_danger(a, dist, from, de)) {
                        let escorted = self.planes.iter().any(|e| {
                            e.wing == q.wing && !e.removed && e.man.air_client == Some(target)
                        });
                        if !escorted {
                            let dir = (att.pos - q.sim.pos).normalize_or_zero();
                            if self.light.glare(dir) || self.own_blocks(k, &att, true) {
                                continue;
                            }
                        }
                    }
                    self.planes[k].man.inc_danger(a, dist, from, de);
                }
                crate::maneuver::Message::Danger {
                    target: 0,
                    a,
                    dist,
                    from,
                    de,
                } => {
                    // The player's flight model feels danger as any pilot's
                    // (`incDangerAggressiveness`), a fighter out of the sun unnoticed unless
                    // escorted. (The check of the player's own airframe hiding it is not made.)
                    let k = crate::maneuver::danger_coeff(de, a, dist);
                    let pd = &mut self.player_danger;
                    if pd.0.is_none() || k > pd.2 {
                        let att = others.iter().find(|o| o.id == from && o.fighter);
                        let escorted = self.planes.iter().any(|e| {
                            Some(&e.wing) == self.player_wing.as_ref()
                                && !e.removed
                                && e.man.air_client == Some(0)
                        });
                        let hidden = att.is_some_and(|att| {
                            pd.0 != Some(from)
                                && !escorted
                                && self.light.glare((att.pos - player.0).normalize_or_zero())
                        });
                        if hidden {
                            continue;
                        }
                        if pd.0 != Some(from) && std::env::var_os("IL2_TRACE").is_some() {
                            eprintln!("player danger: Actor{from} at {dist:.0} m");
                        }
                        if pd.0 != Some(from) && att.is_some() {
                            self.player_attacked = true;
                        }
                        pd.0 = Some(from);
                    }
                    pd.2 = k;
                    pd.1 = (pd.1 + k).min(1.0);
                }
                crate::maneuver::Message::ConvPoint { me, target, pos } if me >= 1 => {
                    if let Some(w) = self.planes.get(me - 1).map(|p| p.wing.clone()) {
                        let now = (self.clock * 1000.0) as u64;
                        let m = self.conv.entry(w).or_default();
                        m.retain(|_, c| now.saturating_sub(c.2) <= 60_000);
                        m.insert(target, (pos, me, now));
                    }
                }
                crate::maneuver::Message::LostFlight { me, target } if me >= 1 => {
                    let mine = self.planes.get(me - 1).map(|p| p.wing.clone());
                    let theirs = others
                        .iter()
                        .find(|o| o.id == target)
                        .map(|o| o.wing.clone());
                    if let (Some(m), Some(t)) = (mine, theirs) {
                        self.forget(&m, &t, &others);
                    }
                }
                crate::maneuver::Message::ShotAt { target, from } if target >= 1 => {
                    let army_from = if from == 0 {
                        Some(player.2)
                    } else {
                        self.planes.get(from - 1).map(|q| q.army)
                    };
                    // The player's aircraft counts as a fighter.
                    let from_fighter = from == 0
                        || self
                            .planes
                            .get(from - 1)
                            .is_some_and(|q| self.classes[q.class].assets.fighter);
                    if let (Some(q), Some(army)) = (self.planes.get_mut(target - 1), army_from) {
                        let fighter = self.classes[q.class].assets.fighter;
                        if let Some(s) = set_as_danger(q, from, army, fighter, from_fighter) {
                            self.shouts.push((target - 1, from, s));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Places every AI aircraft relative to the camera `eye` and returns the meshes to draw.
    pub fn prepare(&mut self, r: &Renderer, eye: DVec3) -> Vec<&GpuMesh> {
        for c in &mut self.classes {
            if c.gpu.is_none() {
                if let Some(m) = c.mesh.take() {
                    c.gpu = Some(r.upload(&m));
                }
            }
        }
        for p in &mut self.planes {
            if p.removed || p.human.is_some() {
                p.gpu = None;
                continue;
            }
            let c = &self.classes[p.class];
            let Some(base) = &c.gpu else { continue };
            let g = p.gpu.get_or_insert_with(|| r.instance_of(base));
            r.set_transform(
                g,
                DMat4::from_rotation_translation(p.sim.ori, p.sim.pos - eye).as_mat4(),
            );
            let mut nodes = world::pose(&c.assets, &p.sim);
            p.airframe.apply(&mut nodes, &p.sim);
            r.set_nodes(g, &nodes);
        }
        self.planes.iter().filter_map(|p| p.gpu.as_ref()).collect()
    }
}

/// Whom to fight (OpenIL2's own rules, `docs/behavior/ai.md`, "Air combat"): an enemy close
/// behind is evaded; fighters attack the nearest enemy they see; others keep to their route.
/// The task layer (`Pilot.setPriorities` / `setManeuverByTask`), until `AirGroup` and the
/// native defence tables are ported: defend when the danger felt passes the skill threshold,
/// fighters with ammunition attack the nearest enemy they see, otherwise fly the route.
/// The flight's side of an aircraft's air-attack decision (`AirGroup`).
struct AttackCtx {
    order: Vec<String>,
    target_group: Option<String>,
    /// `timeOutForTaskSwitch` running: no new attack.
    hold: bool,
    /// `bInitAttack`: the opening attack is still to come.
    opening: bool,
    enemy_fighters: bool,
}

fn decide(
    p: &mut AiPlane,
    fighter: bool,
    has_guns: bool,
    others: &[crate::maneuver::Other],
    known: &std::collections::HashSet<String>,
    ctx: &AttackCtx,
) {
    use crate::maneuver::*;
    let n = p.man.task;
    let ok = |id: Option<usize>| {
        id.and_then(|i| others.iter().find(|o| o.id == i))
            .filter(|o| o.ok)
    };
    if ok(p.man.target).is_none() {
        p.man.target = None;
    }
    if ok(p.man.danger).is_none() {
        p.man.danger = None;
    }
    // `Pilot.setPriorities`: worn engines, fuel and damage send the pilot home, or down.
    if !p.man.ready_to_die {
        let n_eng = p.sim.engines.len();
        if n_eng > 0 {
            let ready = p.sim.engines.iter().map(|e| e.readyness).sum::<f64>() / n_eng as f64;
            if ready < 0.7 + p.man.rnd.range(0.0, 0.15) {
                p.man.ready_to_return = true;
            }
            if ready < 0.3 + p.man.rnd.range(0.0, 0.2) {
                p.man.ready_to_die = true;
            }
        }
        let ac = &p.sim.ac;
        if p.sim.fuel < 0.3 * ac.fuel_max {
            if let Some(w) = p.pilot.way.last() {
                let d = (DVec3::new(w.x, w.y, w.z) - p.sim.pos).length();
                let reach = 1000.0 * ac.range * p.sim.fuel / ac.fuel_max.max(0.001);
                if reach < 2.0 * d {
                    p.man.ready_to_return = true;
                }
            }
        }
        if p.sim.fuel < 0.01 || p.sim.systems.mortal {
            p.man.ready_to_die = true;
        }
        // A control run shot through: the better the pilot, the likelier he turns back
        // (`nextInt(−1, 8) < skill`) or puts down (`nextInt(−1, 16) < skill`).
        for i in 0..3 {
            if p.sim.systems.controls_cut[i] && !p.cut_seen[i] {
                p.cut_seen[i] = true;
                let skill = p.man.skill as i32;
                if p.man.rnd.int(-1, 8) < skill {
                    p.man.ready_to_return = true;
                }
                if p.man.rnd.int(-1, 16) < skill {
                    p.man.ready_to_die = true;
                }
            }
        }
    }
    if p.man.ready_to_die {
        p.man.bombs_out = true;
        p.man.set_task(0);
        if !matches!(p.man.get_maneuver(), 49 | 12 | 54 | PILOT_DEAD) {
            p.man.clear_stack();
            p.man.set_maneuver(49);
        }
        p.man.set_busy(true);
        return;
    }
    let busy_maneuvers = [
        PILOT_DEAD,
        49,
        TAKEOFF,
        64,
        102,
        PULL_UP,
        PULL_UP_EMERGENCY,
        GAIN,
        60,
        61,
    ];
    if busy_maneuvers.contains(&p.man.get_maneuver()) {
        p.man.set_busy(true);
        return;
    }
    // `setPriorities` clears the flag; fighting and defending set it again.
    p.man.set_busy(
        matches!(p.man.task, TASK_DEFENCE | TASK_DEFENDING | TASK_ATTACK_AIR) && !p.man.delegate(),
    );
    let skill = p.man.skill as f64;
    let thr = (1.0 - 0.12 * skill) * p.man.rnd.range(0.95, 1.01);
    let danger = ok(p.man.danger)
        .filter(|d| d.fighter || d.stormovik)
        .cloned();
    if let (Some(d), true) = (danger, p.man.danger_aggressiveness > thr) {
        // A timid pilot may take to the silk instead (2 − courage in 30001 a pass).
        let courage = p.man.sk.courage;
        if courage <= 1 && (p.man.rnd.int(0, 30000) as i32) < 2 - courage {
            p.man.set_busy(true);
            p.man.bail_out = true;
            p.man.set_task(0);
            p.alone = true;
        }
        // "Clear my tail" on its own clock (`speakClearTail`, 37 s), not `speakDanger`'s.
        p.shout = Some(Shout::Defending);
        if n != TASK_DEFENCE {
            p.man.set_task(TASK_DEFENCE);
            p.man.clear_stack();
            p.man.set_maneuver(NONE);
            let bombs = p.stores.iter().any(|s| s.trigger == 3 && s.count > 0);
            if p.stormovik && !bombs {
                p.ask_cover = true;
            }
        }
        if p.man.get_maneuver() == NONE {
            defence(p, &d, fighter);
        }
        return;
    }
    // Going home: out of the flight, on to the waypoint before the landing, bombs gone.
    if p.radio == Some(RadioOrder::ReturnHome) {
        p.man.ready_to_return = true;
    }
    if p.man.ready_to_return
        && !p.alone
        && !matches!(p.pilot.phase, Phase::Landing { .. } | Phase::Parked)
    {
        p.alone = true;
        p.man.leader = None;
        p.man.bombs_out = true;
        let back = p.pilot.way.len().saturating_sub(2);
        p.pilot.cur = p.pilot.cur.max(back);
        p.man.set_task(TASK_FLY_WAYPOINT);
        p.man.clear_stack();
        p.man.set_maneuver(NONE);
        p.man.target = None;
        return;
    }
    // A flight the player leads switches to the attack as any once it knows enemies
    // (`AirGroup.somebodyAttacks` counts the player leading): its wingmen leave formation.
    let player_led = p.man.leader == Some(0)
        && !known.is_empty()
        && matches!(p.man.get_maneuver(), FOLLOW | 53)
        && p.radio != Some(RadioOrder::Rejoin);
    if p.man.get_maneuver() != NONE && !p.man.delegate() && !player_led {
        // A maneuver under way finishes before the next task.
        return;
    }
    // `AirGroup.update`, route task: fighters fit to fight and not loaded over 220 kg go for
    // the flights they know; attack aircraft without bombs go for flights other than fighters;
    // bombers don't. A pilot keeps its target while it flies and is within 4 km, else the
    // flight hands out another (`setAAttackObject`).
    let has_bombs = p.stores.iter().any(|s| s.trigger == 3 && s.count > 0);
    let wants = if fighter {
        has_guns && weapon_mass(p) <= 220.0
    } else {
        p.stormovik && has_guns && !has_bombs
    };
    let keep = p.man.target.filter(|t| {
        others.iter().any(|o| {
            o.id == *t && o.ok && known.contains(&o.wing) && (o.pos - p.sim.pos).length() <= 4000.0
        })
    });
    let mut pick = if !wants || ctx.hold {
        None
    } else {
        keep.or_else(|| attack_object(p, others, &ctx.order, ctx.target_group.as_ref()))
            .map(|t| (t, true))
    };
    // The player's radio orders (`OrdersTree`) override the flight's own choice.
    let me = p.sim.pos;
    let nearest = |f: &dyn Fn(&crate::maneuver::Other) -> bool, from: DVec3, reach: f64| {
        others
            .iter()
            .filter(|o| o.ok && o.army != p.army && o.army != 0 && f(o))
            .map(|o| ((o.pos - from).length(), o.id))
            .filter(|&(d, _)| d <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, id)| id)
    };
    let ordered = match p.radio {
        Some(RadioOrder::AttackAll | RadioOrder::Break) if has_guns => {
            Some(keep.or_else(|| nearest(&|_| true, me, 10_000.0)))
        }
        Some(RadioOrder::AttackFighters) if has_guns => {
            Some(keep.or_else(|| nearest(&|o| o.fighter, me, 10_000.0)))
        }
        Some(RadioOrder::AttackBombers) if has_guns => {
            Some(keep.or_else(|| nearest(&|o| o.bomber || o.stormovik, me, 10_000.0)))
        }
        Some(RadioOrder::AttackTarget(t)) => Some(
            others
                .iter()
                .find(|o| o.id == t && o.ok)
                .map(|o| o.id)
                .or_else(|| keep.or_else(|| nearest(&|_| true, me, 10_000.0))),
        ),
        Some(RadioOrder::CoverMe) => {
            let player = others.iter().find(|o| o.id == 0).map(|o| o.pos);
            Some(player.and_then(|pp| nearest(&|_| true, pp, 1500.0)))
        }
        Some(RadioOrder::Rejoin) => Some(None),
        _ => None,
    };
    if let Some(o) = ordered {
        pick = o.map(|t| (t, true));
    }
    // Out of the route's corridor (or far off it towards a landing) the flight keeps to the
    // route.
    let pick = pick.filter(|&(t, _)| {
        if p.radio.is_some() {
            return true;
        }
        let far = others
            .iter()
            .find(|o| o.id == t)
            .is_some_and(|o| (o.pos - p.sim.pos).length() > 2500.0);
        in_corridor(p)
            && !(far
                && p.pilot
                    .way
                    .get(p.pilot.cur)
                    .is_some_and(|w| w.kind == "LANDING"))
    });
    match pick {
        // `AirGroup.isWingman`: an odd-numbered aircraft whose leader just ahead still flies
        // covers it while enemy fighters are about (`wingmanAttacks(1)`).
        Some((_, _))
            if p.radio.is_none()
                && fighter
                && has_guns
                && p.slot % 2 == 1
                && p.man
                    .leader
                    .is_some_and(|l| others.iter().any(|o| o.id == l && o.ok))
                && ctx.enemy_fighters =>
        {
            // Already covering (53 is also its catch-up, but formation flying's too).
            let covering = matches!(p.man.get_maneuver(), 65 | 74 | 76)
                || (p.man.get_maneuver() == 53 && p.man.task == TASK_DEFENDING);
            if !covering {
                p.man.set_task(TASK_DEFENDING);
                p.man.clear_stack();
                p.man.wingman_attacks();
            }
        }
        Some((id, _)) => {
            // Fighters drop their load to fight, unless told to keep it (`bKeepOrdnance`).
            if !p.man.keep_ordnance {
                p.man.bombs_out = true;
            }
            p.man.target = Some(id);
            p.man.set_task(TASK_ATTACK_AIR);
            p.man.clear_stack();
            // `AirGroup.setTaskAndManeuver`, attack task: fighters dogfight, attack aircraft and
            // bombers are attacked with the bomber passes.
            let t = others.iter().find(|o| o.id == id).cloned();
            match t {
                Some(t) if !t.fighter => {
                    let cannon = p
                        .guns
                        .iter()
                        .find(|g| g.trigger == 1 && g.ammo > 0)
                        .and_then(|g| g.spec.bullets.first())
                        .map_or(0.0, |b| b.mass);
                    let speed = p
                        .guns
                        .iter()
                        .find(|g| g.ammo > 0)
                        .and_then(|g| g.spec.bullets.first())
                        .map(|b| b.speed);
                    if t.stormovik {
                        p.man.attack_stormoviks(&t, speed);
                    } else {
                        p.man.attack_bombers(&t, cannon, speed);
                    }
                }
                // The opening attack on fighters is the leader's (`groupLove`, below); after
                // it a faster fighter with room to spare (or the speed) goes for an energy
                // attack (62), else a dogfight.
                Some(t) if !(p.slot == 0 && ctx.opening) => {
                    let d = (t.pos - p.sim.pos).length();
                    let energy = p.sim.ac.vmax_h * 0.94 > t.vmax_h
                        && (d > 1000.0 || p.sim.vel.length() > t.vel.length() + 10.0);
                    p.man
                        .set_maneuver(if energy { ENERGY_ATTACK } else { ATTACK });
                }
                _ => p.man.set_maneuver(ATTACK),
            }
        }
        _ => {
            // `setManeuverByTask`: wingmen keep formation, leaders fly the route.
            // A busy leader leaves the route to the next aircraft (`AirGroup`, task 1).
            let leader_free = p
                .man
                .leader
                .is_some_and(|l| others.iter().any(|o| o.id == l && o.ok && !o.busy));
            if leader_free {
                if p.man.get_maneuver() != FOLLOW && p.man.get_maneuver() != 53 {
                    p.man.set_task(TASK_STAY_FORMATION);
                    p.man.clear_stack();
                    p.man.set_maneuver(FOLLOW);
                }
            } else if p.man.task != TASK_FLY_WAYPOINT || !p.man.delegate() {
                p.man.set_task(TASK_FLY_WAYPOINT);
                p.man.clear_stack();
                p.man.set_maneuver(WAYPOINT);
            }
        }
    }
}

/// What a pilot does about its ground target (`setTaskAndManeuver`, ground task).
enum GroundOrder {
    Attack(i32),
    /// Not armed for it: back on the route.
    Route,
    /// The target is proof against our weapons: on to the next waypoint.
    Skip,
    OutOfAmmo,
}

/// The runtime's choice of ground attack by weapons and target (`AirGroup.setTaskAndManeuver`,
/// task `ATTACK_GROUND`).
fn ground_attack_kind(
    p: &AiPlane,
    ship: bool,
    tokg: bool,
    armoured: bool,
    last: bool,
    agl: f64,
) -> GroundOrder {
    // A ground attack on the last waypoint is a one-way trip.
    if last {
        return GroundOrder::Attack(46);
    }
    let stores = || p.stores.iter().filter(|s| s.count != 0);
    let guns = || p.guns.iter().filter(|g| g.ammo > 0);
    let rockets = stores().any(|s| s.trigger == 2);
    let cannon = guns().any(|g| g.spec.bullets.first().is_some_and(|b| b.mass > 0.05));
    // `getWeaponMass`: everything left aboard.
    let mass: f64 = stores()
        .map(|s| s.spec.mass * s.count.max(1) as f64)
        .sum::<f64>()
        + guns()
            .map(|g| g.spec.bullets.first().map_or(0.0, |b| b.mass) * g.ammo as f64)
            .sum::<f64>();
    if mass < 1.0 || (!rockets && !cannon && mass < 7.0) {
        return GroundOrder::OutOfAmmo;
    }
    if armoured {
        let heaviest = stores()
            .map(|s| s.spec.mass)
            .chain(guns().filter_map(|g| g.spec.bullets.first().map(|b| b.mass)))
            .fold(0.0, f64::max);
        if heaviest < 0.08 || (ship && heaviest < 0.55) {
            return GroundOrder::Skip;
        }
    }
    if let Some(b) = stores().find(|s| s.trigger == 3) {
        // A guided-bomb carrier (`TypeGuidedBombCarrier`): the Hs 293 or the Fritz X.
        if b.spec.guided {
            return GroundOrder::Attack(if b.spec.fritz { 72 } else { 71 });
        }
        return GroundOrder::Attack(if b.spec.torpedo.is_some() {
            if tokg {
                73
            } else if ship {
                51
            } else {
                43
            }
        } else if b.spec.mass < 10.0 {
            52
        } else if p.man.dive_bomber && agl > 1200.0 {
            50
        } else {
            43
        });
    }
    // The F4U with a heavy rocket on its first rail (Tiny Tim) flies its own attack.
    if p.f4u
        && stores()
            .find(|s| s.trigger == 2)
            .is_some_and(|s| s.spec.mass > 100.0)
    {
        return GroundOrder::Attack(47);
    }
    if p.man.fighter || p.stormovik {
        GroundOrder::Attack(43)
    } else {
        GroundOrder::Route
    }
}

/// `AirGroup.waitGroup`: with another aircraft of the flight still fighting (not the one
/// following us), circle it (`BE_NEAR`, task `WAIT`); otherwise back to the route. Returns
/// whether someone was found.
fn wait_group(p: &mut AiPlane, mates: &[(usize, usize, i32, bool)]) -> bool {
    use crate::maneuver::{TASK_ATTACK_AIR, TASK_ATTACK_GROUND, TASK_DEFENCE};
    let mut sorted = mates.to_vec();
    sorted.sort_by_key(|m| m.0);
    let other = sorted.iter().find(|&&(slot, _, task, ok)| {
        slot != p.slot
            && slot != p.slot + 1
            && ok
            && matches!(task, TASK_ATTACK_GROUND | TASK_ATTACK_AIR | TASK_DEFENCE)
    });
    p.man.clear_stack();
    if let Some(&(_, id, _, _)) = other {
        p.man.air_client = Some(id);
        p.man.set_task(crate::maneuver::TASK_WAIT);
        p.man.set_maneuver(59);
        true
    } else {
        p.man.set_task(crate::maneuver::TASK_FLY_WAYPOINT);
        p.man.set_maneuver(crate::maneuver::NONE);
        false
    }
}

/// `AirGroup.setAAttackObject`: the flight's target flight (`targetGroup`), else the nearest
/// known enemy flight with an aircraft still fit to fight (`chooseTargetGroup`, preference "any";
/// stormoviks only take non-fighters), then a random aircraft of it (`chooseTarget`).
fn attack_object(
    p: &mut AiPlane,
    others: &[crate::maneuver::Other],
    order: &[String],
    target_group: Option<&String>,
) -> Option<usize> {
    let alive = |w: &str| {
        others
            .iter()
            .any(|o| o.wing == w && o.ok && o.army != p.army)
    };
    let fighters = |w: &str| others.iter().any(|o| o.wing == w && o.fighter);
    let group = target_group.filter(|w| alive(w)).cloned().or_else(|| {
        order
            .iter()
            .filter(|w| alive(w) && !(p.stormovik && !p.man.fighter && fighters(w)))
            .min_by(|a, b| {
                let d = |w: &str| {
                    others
                        .iter()
                        .filter(|o| o.wing == w)
                        .min_by_key(|o| o.id)
                        .map_or(f64::MAX, |o| (o.pos - p.sim.pos).length_squared())
                };
                d(a).total_cmp(&d(b))
            })
            .cloned()
    })?;
    let members: Vec<usize> = others
        .iter()
        .filter(|o| o.wing == group && o.ok)
        .map(|o| o.id)
        .collect();
    let k = p.man.rnd.int(0, members.len() as i32 - 1) as usize;
    members.get(k).copied()
}

/// `AirGroup.inCorridor`: within 25 km (3 km towards a landing) of the current route leg.
fn in_corridor(p: &AiPlane) -> bool {
    let cur = p.pilot.cur;
    if cur == 0 || cur >= p.pilot.way.len() {
        return true;
    }
    let (a, b) = (&p.pilot.way[cur - 1], &p.pilot.way[cur]);
    let r = if b.kind == "LANDING" { 3000.0 } else { 25000.0 };
    let (pa, pb) = (glam::DVec2::new(a.x, a.y), glam::DVec2::new(b.x, b.y));
    let d = (pb - pa).try_normalize().unwrap_or(glam::DVec2::X);
    let me = p.sim.pos.truncate();
    let rel = me - pa;
    if d.dot(rel) < -r {
        return false;
    }
    let side = glam::DVec2::new(-d.y, d.x).dot(rel);
    side.abs() <= r && d.dot(me - pb) <= r
}

/// A flight leader's route call (`Traffic::leader_calls`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LeaderCall {
    FiveMinutes(usize),
    OneMinute(usize),
    /// Mission accomplished, without losses in the regiment when `clean`.
    Accomplished {
        n: usize,
        clean: bool,
    },
    /// Any AI aircraft giving up, hit (`speakMayday`).
    Mayday(usize),
    /// A bomber leader under attack by fighters (`speakBombersUnderAttack`), on its way in to the
    /// target (within 20 km of its attack waypoint) or not.
    UnderAttack {
        n: usize,
        on_target: bool,
    },
    /// A bomber leader greets its escort (`speakNearBombers`).
    Escort(usize),
    /// The flight starts its ground attack at an attack waypoint (`speakBeginGattack`), on a
    /// unit of these target kinds (0: none named).
    GroundBegin {
        n: usize,
        kinds: u8,
    },
    /// Bombs released in a ground attack (`speakAttackByBombs`).
    BombsAway(usize),
    /// Rockets fired (`speakAttackByRockets`).
    Rockets(usize),
    /// The leader's attack pass ended (`speakEndGattack`): its target gone or not.
    GroundEnd {
        n: usize,
        destroyed: bool,
    },
}

/// `CT.getWeaponMass`: what is left on the racks and in the guns, kg.
fn weapon_mass(p: &AiPlane) -> f64 {
    p.stores
        .iter()
        .filter(|s| s.count != 0)
        .map(|s| s.spec.mass * s.count.max(1) as f64)
        .sum::<f64>()
        + p.guns
            .iter()
            .filter(|g| g.ammo > 0)
            .map(|g| g.spec.bullets.first().map_or(0.0, |b| b.mass) * g.ammo as f64)
            .sum::<f64>()
}

/// The leader's opening move on enemy fighter `t` (`groupLove`). Returns what the flight's
/// other aircraft do.
fn opening_attack(
    p: &mut AiPlane,
    t: &crate::maneuver::Other,
    net: &crate::group_love::LoveNet,
    flights: &HashMap<String, (i32, i32)>,
    clouds: (i32, f64),
    ground: &dyn Fn(f64, f64) -> f64,
) -> crate::group_love::Cover {
    use crate::group_love::{decide, Cover, Situation};
    p.man.clear_stack();
    let t_agl = t.pos.z - ground(t.pos.x, t.pos.y);
    if t.vel.length() <= 30.0 || t_agl <= 50.0 {
        p.man.set_maneuver(crate::maneuver::ATTACK);
        return Cover::Free;
    }
    // The direction to the target in our frame, flattened; then the same vector read in the
    // target's frame, as the runtime does.
    let mut a = p.sim.ori.inverse() * (t.pos - p.sim.pos);
    a.z = 0.0;
    let a = a.normalize_or_zero();
    let mut b = t.ori.inverse() * a;
    b.z = 0.0;
    let b = b.normalize_or_zero();
    let (mine, skill) = flights.get(&p.wing).copied().unwrap_or((1, 0));
    let theirs = flights.get(&t.wing).copied().map_or(1, |f| f.0);
    let s = Situation {
        bearing: a.x as f32,
        aspect: b.y as f32,
        speed: p.sim.vel.length() as f32,
        target_speed: t.vel.length() as f32,
        alt: p.sim.pos.z as f32,
        target_alt: t.pos.z as f32,
        dist: (t.pos - p.sim.pos).length() as f32,
        out_num: theirs - mine,
        sub_skill: skill,
        cloud_type: clouds.0,
        cloud_height: clouds.1 as f32,
        planes: mine,
    };
    let (plan, cover) = decide(net, &s, &mut p.man.rnd);
    p.man.set_maneuver(plan[0]);
    for &m in &plan[1..] {
        p.man.push(m);
    }
    if std::env::var("IL2_TRACE_AI").is_ok_and(|n| n.split(',').any(|n| n == p.name || n == "*")) {
        eprintln!("{} opening {plan:?} {cover:?}", p.name);
    }
    cover
}

/// `coverClose`, `coverStd`, `coverFree`, `attackLine`, `attackBox`, `attackFluid(m)` on the
/// flight's aircraft after the leader (`lead`, its id).
fn apply_cover(
    planes: &mut [AiPlane],
    wing: &str,
    cover: crate::group_love::Cover,
    lead: usize,
    others: &[crate::maneuver::Other],
) {
    use crate::group_love::Cover;
    use crate::maneuver::TASK_ATTACK_AIR;
    let mut idx: Vec<usize> = (0..planes.len())
        .filter(|&i| planes[i].wing == wing && !planes[i].sim.structure.destroyed)
        .collect();
    idx.sort_by_key(|&i| planes[i].slot);
    let (lead_bracket, target) = planes
        .get(lead - 1)
        .map_or((0, None), |q| (q.man.bracket_side, q.man.target));
    for k in 1..idx.len() {
        let prev = 1 + idx[k - 1];
        let p = &mut planes[idx[k]];
        let place = p.slot as i32;
        p.man.index = place;
        p.man.clear_stack();
        match cover {
            Cover::Close => {
                p.man.leader = Some(prev);
                p.man.air_client = Some(prev);
                p.man.set_maneuver(65);
            }
            Cover::Std => {
                if place % 2 == 0 {
                    p.man.air_client = Some(lead);
                    p.man.wingman_attacks_mode(3, lead_bracket);
                } else {
                    p.man.leader = Some(prev);
                    p.man.air_client = Some(prev);
                    p.man.wingman_attacks_mode(1, 0);
                }
            }
            Cover::Free => p.man.wingman_attacks_mode(0, 0),
            Cover::Line | Cover::Box => {
                let me = p.sim.pos;
                let army = p.army;
                p.man.target = target.or_else(|| {
                    others
                        .iter()
                        .filter(|o| o.ok && o.army != army)
                        .min_by(|a, b| {
                            (a.pos - me)
                                .length_squared()
                                .total_cmp(&(b.pos - me).length_squared())
                        })
                        .map(|o| o.id)
                });
                p.man.set_task(TASK_ATTACK_AIR);
                p.man
                    .set_maneuver(if cover == Cover::Line { 92 } else { 93 });
            }
            Cover::Fluid(m) => {
                if place % 2 != 0 {
                    p.man.leader = Some(prev);
                    p.man.air_client = Some(prev);
                    p.man.wingman_attacks_mode(1, 0);
                } else {
                    p.man.air_client = Some(lead);
                    p.man.target = target;
                    p.man.set_task(TASK_ATTACK_AIR);
                    p.man.push(crate::maneuver::ATTACK);
                    p.man.set_maneuver(m);
                }
            }
        }
    }
}

/// `Pilot.setManeuverByTask` for `DEFENCE`: the situation against the attacker `d`, then the
/// runtime's fighter defence table (`defence_table.rs`). Bombers and transports (whose native
/// tables are not ported yet) turn hard, or break when the attacker is close behind.
fn defence(p: &mut AiPlane, d: &crate::maneuver::Other, fighter: bool) {
    use crate::maneuver::*;
    let fwd = p.sim.ori * DVec3::X;
    let mine = glam::DQuat::from_rotation_z(fwd.y.atan2(fwd.x));
    let rel = d.pos - p.sim.pos;
    let dist = rel.length();
    let vec_danger = (mine.inverse() * rel).normalize_or_zero();
    let on_me = (d.ori.inverse() * -rel).normalize_or_zero();
    let closing = (mine.inverse() * (d.vel - p.sim.vel)).length();
    let energy = 9.81 * p.sim.pos.z + 0.5 * p.sim.vel.length_squared();
    let de = (energy - d.energy) * 0.1019;
    let alt = p.man.alt();
    if !fighter {
        let stormovik = p.stormovik;
        let turrets = p.gunners;
        let rnd = &mut p.man.rnd;
        let mut draw = |k: u32| rnd.int(0, k as i32 - 1) as u32;
        // `visible`: the attacker in front of our main look direction.
        let m = if stormovik {
            crate::defence_table::stormovik_defence(
                vec_danger.x,
                dist,
                p.man.skill,
                vec_danger.x > 0.0,
                &mut draw,
            )
        } else {
            crate::defence_table::transport_defence(dist, p.man.skill, turrets, &mut draw)
        };
        if m == ATTACK {
            p.man.target = Some(d.id);
        }
        p.man.set_maneuver(m);
        return;
    }
    let speed_kmh = p.sim.vel.length() * 3.6;
    let s = crate::defence_table::Situation {
        de,
        danger_x: vec_danger.x,
        on_me_x: on_me.x,
        dist,
        closing,
        alt,
        skill: p.man.skill,
        courage: p.man.sk.courage,
        flying: p.man.sk.flying,
        // The runtime compares the speed in km/h with `V_turn` in m/s (as is).
        turn_better: p.sim.ac.t_turn < d.t_turn && (speed_kmh - p.sim.ac.v_turn).abs() < 100.0,
        // `Pilot.isDiveBetter`: a boom-and-zoom fighter over 2 km allowed 10 m/s more than
        // the attacker.
        dive_better: alt > 2000.0 && p.bnz && p.sim.ac.vmax_allowed > d.vmax_allowed + 10.0,
    };
    let rnd = &mut p.man.rnd;
    let (n, ms) =
        crate::defence_table::fighter_defence(&s, &mut |k| rnd.int(0, k as i32 - 1) as u32);
    if ms[0] == ATTACK || ms[..n].contains(&ATTACK) || ms[..n].contains(&ATTACK_HARD) {
        p.man.target = Some(d.id);
    }
    p.man.set_maneuver(ms[0]);
    for &m in &ms[1..n] {
        p.man.push(m);
    }
}

/// `Pilot.setAsDanger`: being shot at by `from`. Skill decides whether the pilot notices.
/// Returns what the pilot says: a friend's fire (`speakCheckFire`), or an enemy fighter on its
/// tail (`speakDanger`).
fn set_as_danger(
    p: &mut AiPlane,
    from: usize,
    army: u8,
    fighter: bool,
    from_fighter: bool,
) -> Option<Shout> {
    use crate::maneuver::*;
    let m = &mut p.man;
    if m.get_maneuver() == PILOT_DEAD || m.get_maneuver() == TAKEOFF {
        return None;
    }
    if army == p.army {
        m.set_maneuver(8);
        return Some(Shout::CheckFire);
    }
    match m.skill {
        0 if m.rnd.int(0, 99) < 98 => return None,
        1 if m.rnd.int(0, 99) < 97 => return None,
        2 | 3 if m.mn_time < 1.0 => return None,
        _ => {}
    }
    if m.task == TASK_STAY_FORMATION {
        m.set_task(TASK_FLY_WAYPOINT);
        m.set_maneuver(NONE);
    }
    m.danger = Some(from);
    if fighter && m.task != TASK_DEFENCE {
        m.target = Some(from);
        m.set_task(TASK_DEFENCE);
        m.set_maneuver(NONE);
        m.clear_stack();
    }
    from_fighter.then_some(Shout::ClearTail)
}

/// What an AI pilot shot at says (`set_as_danger`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shout {
    /// A friend hit it: it names the shooter.
    CheckFire,
    /// An enemy fighter: "clear my tail".
    ClearTail,
    /// Turning to defend against a pressing attacker (`setPriorities`): "clear my tail",
    /// without `speakDanger`'s clock.
    Defending,
}

/// What an aircraft shows to the eye (`VisCheck`): (conspicuous, bright). Bright is fire on
/// board or gunfire; conspicuous adds smoke, which OpenIL2 takes from a damaged engine.
pub fn looks(s: &il2_fm::systems::Systems, firing: bool) -> (bool, bool) {
    let bright = firing || s.tanks.iter().any(|&t| t > 4) || s.engines.iter().any(|&e| e > 3);
    (bright || s.engines.iter().any(|&e| e > 0), bright)
}

/// `Landscape.rayHitHQ`: the ground between `a` and `b` (sampled every 100 m at most).
fn ray_hits(field: &HeightField, a: DVec3, b: DVec3) -> bool {
    let n = ((b - a).length() / 100.0).ceil().clamp(1.0, 200.0) as usize;
    (1..n).any(|i| {
        let p = a.lerp(b, i as f64 / n as f64);
        p.z < field.height_at(p.x, p.y)
    })
}

/// `Formation.gather`: plane `k`'s slot behind the aircraft ahead of it (back, right, down;
/// metres) for formation `f` (0 = the type's default), scaled by the type's spacing.
pub fn formation_offset(lineage: &[String], f: u8, k: usize, year: u32) -> DVec3 {
    let is = |n: &str| lineage.iter().any(|c| c.eq_ignore_ascii_case(n));
    let any = |ns: &[&str]| ns.iter().any(|n| is(n));
    let f = if f == 0 {
        if any(&[
            "BF_109", "BF_110", "FW_190", "P_38", "P_47", "P_51", "TEMPEST",
        ]) || (is("SPITFIRE") && year > 1941)
            || (is("Hurricane") && year > 1941)
        {
            7
        } else if any(&["IL_2", "YAK", "PE_2", "TU_2"]) {
            6
        } else if any(&[
            "A6M", "B5N", "D3A", "G4M", "KI_43", "KI_46", "KI_84", "N1K", "H8K", "KI_61",
        ]) {
            6
        } else if any(&["JU_88", "HE_111H2", "ME_323"]) {
            8
        } else if any(&["PE_8xyz", "B_17", "B_25", "B_29"]) {
            6
        } else {
            2
        }
    } else {
        f
    };
    let k = k.min(3);
    let pick = |t: [[f64; 3]; 4]| DVec3::from_array(t[k]);
    let mut o = match f {
        3 => DVec3::new(25.0, -25.0, 0.0),
        4 => {
            if k == 0 {
                DVec3::new(25.0, 75.0, 0.0)
            } else {
                DVec3::new(1.0, 33.0, 0.0)
            }
        }
        5 => {
            // Line astern: no type spacing.
            return if k == 0 {
                DVec3::new(120.0, 0.0, 15.0)
            } else {
                DVec3::new(80.0, 0.0, 10.0)
            };
        }
        6 => pick([
            [55.0, 55.0, 0.0],
            [25.0, 25.0, 0.0],
            [0.0, -50.0, 0.0],
            [25.0, -25.0, 0.0],
        ]),
        7 => pick([
            [25.0, 25.0, 0.0],
            [15.0, 30.0, 0.0],
            [25.0, -60.0, 0.0],
            [15.0, -20.0, 0.0],
        ]),
        8 => pick([
            [75.0, 30.0, 0.0],
            [25.0, 25.0, 0.0],
            [0.0, -50.0, 0.0],
            [25.0, 25.0, 0.0],
        ]),
        9 => pick([
            [75.0, 30.0, 0.0],
            [25.0, 25.0, -10.0],
            [0.0, -50.0, 20.0],
            [25.0, 25.0, -10.0],
        ]),
        10 => {
            return if k == 0 {
                DVec3::new(120.0, 0.0, 0.0)
            } else {
                DVec3::new(80.0, 0.0, 0.0)
            };
        }
        11 => {
            return pick([
                [-360.0, 0.0, 0.0],
                [240.0, 0.0, 0.0],
                [120.0, 0.0, 0.0],
                [0.0, 0.0, 0.0],
            ]);
        }
        12 => {
            return if k == 0 {
                DVec3::new(120.0, 0.0, -5.0)
            } else {
                DVec3::new(280.0, 0.0, -20.0)
            };
        }
        _ => DVec3::new(25.0, 25.0, 0.0),
    };
    o *= formation_spacing(lineage);
    o
}

/// The type's formation spacing (`formationScale` at the start).
pub fn formation_spacing(lineage: &[String]) -> f64 {
    let is = |n: &str| lineage.iter().any(|c| c.eq_ignore_ascii_case(n));
    let any = |ns: &[&str]| ns.iter().any(|n| is(n));
    if is("ME_323") {
        5.0
    } else if any(&["PE_8xyz", "TB_3", "B_17", "B_29"]) {
        3.5
    } else if is("TA_152H1") {
        2.0
    } else if is("SBD") {
        1.8
    } else if is("TBF") {
        1.9
    } else if is("FW_190") {
        1.4
    } else if is("Scheme1") {
        1.2
    } else {
        2.2
    }
}

/// Deck slots of the flights taking off from carriers (`TAKEOFF … N_Chief unit`): per (wing, plane)
/// the carrier column, unit and slot, numbered per carrier in mission order (OpenIL2).
pub fn deck_slots(m: &Mission) -> HashMap<(String, usize), (String, usize, usize)> {
    let mut next: HashMap<(String, usize), usize> = HashMap::new();
    let mut out = HashMap::new();
    for wing in &m.wings {
        let Some(w0) = wing.waypoints.first() else {
            continue;
        };
        let Some((chief, unit)) = w0
            .target
            .clone()
            .filter(|(t, _)| t.ends_with("_Chief") && w0.kind.starts_with("TAKEOFF"))
        else {
            continue;
        };
        let n = next.entry((chief.clone(), unit as usize)).or_insert(0);
        for i in 0..wing.planes as usize {
            out.insert((wing.name.clone(), i), (chief.clone(), unit as usize, *n));
            *n += 1;
        }
    }
    out
}

/// An aircraft starting on a carrier deck in slot `slot`, waiting its turn to take off.
fn spawn_on_deck(
    a: &AircraftAssets,
    wing: &Wing,
    i: usize,
    ships: &crate::ground::Ground,
    chief: &str,
    unit: usize,
    slot: usize,
) -> Option<(Sim, AiPilot)> {
    let (at, heading, vel) =
        ships.carrier_takeoff(chief, unit, slot, a.fm.length, a.fm.wingspan)?;
    let (h, pitch) = a.parked;
    let ori =
        glam::DQuat::from_rotation_z(heading) * glam::DQuat::from_rotation_y(-pitch.to_radians());
    let mut sim = Sim::new(a.fm.clone(), at + DVec3::new(0.0, 0.0, h), ori, 0.0);
    sim.set_engines_cold();
    sim.vel = vel;
    let skill = wing.skills.get(i).copied().unwrap_or(1);
    let mut p = AiPilot::new(wing.waypoints.clone(), 0, i, skill);
    // The runtime's takeoff (26) from the deck: the line is the takeoff hook's.
    p.phase = Phase::Start;
    let (o, x, _) = ships.carrier_frame(chief, unit, false)?;
    p.to_line = Some((o.truncate(), x.y.atan2(x.x)));
    p.deck_h = o.z;
    p.takeoff_ship = Some((chief.to_owned(), unit));
    let _ = slot;
    Some((sim, p))
}

impl Traffic {
    /// The enemy aircraft the player's gunners see: position and velocity. They look about
    /// once a second, as the AI's gunners do (`visCheckTurret`, veteran skill): a new enemy
    /// within 6.8 km is picked up with a draw, one already held is kept while in view.
    pub fn player_gunner_targets(
        &mut self,
        pos: DVec3,
        army: u8,
        dt: f64,
        rng: &mut Rng,
    ) -> Vec<(DVec3, DVec3)> {
        self.player_gun_look -= dt;
        if self.player_gun_look <= 0.0 {
            self.player_gun_look += 1.0;
            let known = self.player_wing.as_ref().and_then(|w| self.known.get(w));
            let mut keep = Vec::new();
            for (n, p) in self.planes.iter().enumerate() {
                if p.removed
                    || p.sim.structure.destroyed
                    || p.army == army
                    || (p.sim.pos - pos).length_squared() > 6822.0 * 6822.0
                {
                    continue;
                }
                let id = 1 + n;
                let acquire = (!self.player_gun_seen.contains(&id))
                    .then(|| (rng.uniform(), known.is_some_and(|k| k.contains(&p.wing))));
                let bright = looks(&p.sim.systems, p.guns.iter().any(|g| g.firing)).1;
                if crate::vis::gunner_sees(
                    &self.light,
                    pos,
                    p.sim.pos,
                    bright,
                    2.0,
                    acquire,
                    self.cloud_sky.as_deref(),
                ) {
                    keep.push(id);
                }
            }
            if self.player_gun_seen.is_empty() {
                self.gunner_spotted = keep
                    .iter()
                    .copied()
                    .min_by(|&a, &b| {
                        let d = |id: usize| (self.planes[id - 1].sim.pos - pos).length_squared();
                        d(a).total_cmp(&d(b))
                    })
                    .or(self.gunner_spotted);
            }
            self.player_gun_seen = keep;
        }
        self.player_gun_seen
            .iter()
            .filter_map(|&id| self.planes.get(id - 1))
            .filter(|p| !p.sim.structure.destroyed && !p.removed)
            .map(|p| (p.sim.pos, p.sim.vel))
            .collect()
    }

    /// `AirportStatic.setTakeoff`: everyone taking off from a runway stands on its centre line,
    /// in mission order; each newcomer takes the runway's start and moves those already there
    /// `2·radius + 20` m (its own radius) down the runway, so the first listed is in front.
    fn queue_takeoffs(
        &mut self,
        m: &Mission,
        field: &HeightField,
        runways: &[il2_formats::statics::Placed],
    ) {
        let mut queues: HashMap<(i64, i64), (glam::DVec2, f64, Vec<(Option<usize>, f64)>)> =
            HashMap::new();
        for wing in &m.wings {
            let Some(w0) = wing
                .waypoints
                .first()
                .filter(|w| w.kind.starts_with("TAKEOFF") && !(2..=4).contains(&w.subtype()))
            else {
                continue;
            };
            if w0
                .target
                .as_ref()
                .is_some_and(|(t, _)| t.ends_with("_Chief"))
            {
                continue;
            }
            let Some((x, y, heading)) = world::takeoff_spot(runways, w0.x, w0.y) else {
                continue;
            };
            let key = ((x / 100.0).round() as i64, (y / 100.0).round() as i64);
            let q = queues
                .entry(key)
                .or_insert_with(|| (glam::DVec2::new(x, y), heading, Vec::new()));
            let is_player = m.player_wing.as_deref() == Some(&wing.name);
            for i in 0..wing.planes as usize {
                // Started at a parked aircraft's place: not in the queue.
                if world::static_start(wing, i).is_some() {
                    continue;
                }
                let k = self
                    .planes
                    .iter()
                    .position(|p| p.wing == wing.name && p.slot == i);
                let r = match k {
                    Some(k) => {
                        let ac = &self.planes[k].sim.ac;
                        0.5 * ac.wingspan.max(ac.length)
                    }
                    None if is_player && i == m.player_num as usize => self
                        .planes
                        .iter()
                        .find(|p| p.wing == wing.name)
                        .map_or(6.0, |p| 0.5 * p.sim.ac.wingspan.max(p.sim.ac.length)),
                    None => continue,
                };
                if k.is_some_and(|k| self.planes[k].pilot.phase != Phase::Start) {
                    continue;
                }
                q.2.push((k, r));
            }
        }
        for (start, heading, list) in queues.into_values() {
            let f = glam::DVec2::new(heading.cos(), heading.sin());
            let mut shift = 0.0;
            for &(k, r) in list.iter().rev() {
                let at = start + f * shift;
                match k {
                    Some(k) => {
                        let p = &mut self.planes[k];
                        let dz = p.sim.pos.z - field.height_at(p.sim.pos.x, p.sim.pos.y);
                        p.sim.pos = DVec3::new(at.x, at.y, field.height_at(at.x, at.y) + dz);
                        p.pilot.to_heavy = p.stores.iter().any(|s| s.trigger == 3 && s.count > 0);
                    }
                    None => self.player_queue_shift = Some(shift),
                }
                shift += 2.0 * r + 20.0;
            }
        }
    }
}

/// Where and how a wing's `i`-th aircraft starts: lined up on the runway for a `TAKEOFF` waypoint
/// (each one 40 m further back, 15 s later), else in the air at the first waypoint in echelon.
fn spawn(
    a: &AircraftAssets,
    wing: &Wing,
    i: usize,
    field: &HeightField,
    runways: &[il2_formats::statics::Placed],
) -> (Sim, AiPilot) {
    let skill = wing.skills.get(i).copied().unwrap_or(1);
    let way = wing.waypoints.clone();
    let Some(w0) = way.first() else {
        let sim = world::spawn_airborne(a.fm.clone(), field, 1000.0, 100.0);
        return (sim, AiPilot::new(way, 0, i, skill));
    };
    // Taxiing out (`_004`, `_005`): the taxi points are the take-off waypoints of these kinds
    // in a row (from the second for `_004`, which stands on the first), and the aircraft faces
    // the waypoint after them at the end.
    let taxi_kind = w0.subtype();
    let (taxi_way, taxi_face) = if matches!(taxi_kind, 4 | 5) {
        let from = if taxi_kind == 4 { 1 } else { 0 };
        let pts: Vec<glam::DVec2> = way
            .iter()
            .skip(from)
            .take_while(|w| matches!(w.subtype(), 4 | 5))
            .map(|w| glam::DVec2::new(w.x, w.y))
            .collect();
        let face = way
            .get(from + pts.len())
            .map(|w| glam::DVec2::new(w.x, w.y));
        (pts, face)
    } else {
        (Vec::new(), None)
    };
    let taxi_r = 0.5 * a.fm.wingspan.max(a.fm.length);
    // Taxiing out from a parked aircraft's place (`spawnN`): stands there with its engines
    // cold, the static taken away (`mission_objects`).
    if let Some(&(_, x, y, yaw)) = world::static_start(wing, i) {
        let heading = -yaw.to_radians();
        let (h, pitch) = a.parked;
        let mut sim = world::spawn_on_ground(a.fm.clone(), field, x, y, heading, h, pitch);
        sim.set_engines_cold();
        let delay = 60.0 * w0.extra(1);
        let mut p = AiPilot::new(way, 0, i, skill);
        p.phase = Phase::Start;
        p.formed = true;
        p.delay = delay;
        p.taxi_way = taxi_way;
        p.taxi_face = taxi_face;
        p.taxi_r = taxi_r;
        p.to_line = Some((glam::DVec2::new(x, y), heading));
        return (sim, p);
    }
    // Pair and line take-offs stand where the waypoint says, off their own heading.
    if let Some((x, y, heading)) = world::formed_takeoff(&way, i) {
        let (h, pitch) = a.parked;
        let mut sim = world::spawn_on_ground(a.fm.clone(), field, x, y, heading, h, pitch);
        sim.set_engines_cold();
        let delay = 60.0 * w0.extra(1);
        let mut p = AiPilot::new(way, 0, i, skill);
        p.phase = Phase::Start;
        p.formed = true;
        p.delay = delay;
        p.taxi_way = taxi_way;
        p.taxi_face = taxi_face;
        p.taxi_r = taxi_r;
        p.to_line = Some((glam::DVec2::new(x, y), heading));
        return (sim, p);
    }
    if w0.kind.starts_with("TAKEOFF") {
        if let Some((x, y, heading)) = world::takeoff_spot(runways, w0.x, w0.y) {
            let back = 40.0 * i as f64;
            let side = if i % 2 == 1 { 12.0 } else { 0.0 };
            let (fx, fy) = (heading.cos(), heading.sin());
            let (h, pitch) = a.parked;
            let sim = world::spawn_on_ground(
                a.fm.clone(),
                field,
                x - fx * back - fy * side,
                y - fy * back + fx * side,
                heading,
                h,
                pitch,
            );
            let mut sim = sim;
            sim.set_engines_cold();
            let delay = if w0.subtype() > 0 {
                60.0 * w0.extra(1)
            } else {
                0.0
            };
            let mut p = AiPilot::new(way, 0, i, skill);
            p.phase = Phase::Start;
            p.delay = delay;
            p.taxi_way = taxi_way;
            p.taxi_face = taxi_face;
            p.taxi_r = taxi_r;
            p.to_line = Some((glam::DVec2::new(x, y), heading));
            return (sim, p);
        }
    }
    let next = way.get(1).unwrap_or(w0);
    let start = DVec3::new(w0.x, w0.y, w0.z.max(field.height_at(w0.x, w0.y) + 300.0));
    let dir = (DVec3::new(next.x, next.y, start.z) - start).normalize_or(DVec3::Y);
    let right = DVec3::new(dir.y, -dir.x, 0.0);
    let pos = start - dir * (40.0 * i as f64) + right * (30.0 * i as f64);
    let sim = world::spawn_at(a.fm.clone(), pos, pos + dir, (w0.speed / 3.6).max(70.0));
    let first = if w0.kind.starts_with("TAKEOFF") { 1 } else { 0 };
    let mut p = AiPilot::new(way.clone(), first, i, skill);
    p.ct.gear = 0.0;
    (sim, p)
}

#[cfg(test)]
mod score_tests {
    /// A downed aircraft is credited to the last to damage it, the one before sharing it.
    #[test]
    fn deaths_credit_damagers() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let pos = glam::DVec3::new(0.0, 0.0, 1000.0);
        let mut t = super::Traffic::single(
            &vfs,
            &fms,
            "air.LAGG_3SERIES29",
            pos,
            pos + glam::DVec3::X,
            100.0,
        )
        .unwrap();
        t.hit_by(0, 5);
        t.hit_by(0, 0);
        t.hit_by(0, 0);
        assert!(t.take_deaths().is_empty());
        t.planes[0].sim.structure.destroyed = true;
        let d = t.take_deaths();
        assert_eq!(d.len(), 1);
        let (_, army, entry, killer, assist, _) = d[0].clone();
        assert_eq!((army, killer, assist), (1, Some(0), Some(5)));
        assert_eq!(entry.map(|e| e.0), Some(0));
        assert!(t.take_deaths().is_empty());
        let mut tally = crate::score::Tally::default();
        tally.credit(entry, true, killer, assist);
        assert_eq!(tally.kills(), (0.5, 0));
    }

    /// A wing leader of the player's regiment calls the time to target, then the mission
    /// accomplished once it has fought and has no attack waypoint left.
    #[test]
    fn leader_route_calls() {
        use super::LeaderCall as L;
        use crate::maneuver::{TASK_ATTACK_AIR, TASK_FLY_WAYPOINT};
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let pos = glam::DVec3::new(0.0, 0.0, 1000.0);
        let mut t = super::Traffic::single(
            &vfs,
            &fms,
            "air.LAGG_3SERIES29",
            pos,
            pos + glam::DVec3::X,
            100.0,
        )
        .unwrap();
        let wp = |kind: &str, x: f64| il2_formats::mission::Waypoint {
            kind: kind.into(),
            x,
            y: 0.0,
            z: 1000.0,
            speed: 300.0,
            target: None,
            extra: Vec::new(),
        };
        t.player_wing = Some("r0100".into());
        let p = &mut t.planes[0];
        p.wing = "r0101".into();
        p.slot = 0;
        p.pilot.way = vec![
            wp("NORMFLY", 0.0),
            wp("GATTACK", 25_000.0),
            wp("NORMFLY", 0.0),
        ];
        p.pilot.cur = 0;
        p.pilot.phase = super::Phase::Cruise;
        p.man.set_task(TASK_FLY_WAYPOINT);
        assert_eq!(t.leader_calls(), vec![L::FiveMinutes(0)]);
        assert!(t.leader_calls().is_empty());
        t.planes[0].sim.pos.x = 18_000.0;
        assert_eq!(t.leader_calls(), vec![L::OneMinute(0)]);
        // Not before a fight.
        t.planes[0].pilot.cur = 2;
        t.planes[0].man.mn_time = 6.0;
        assert!(t.leader_calls().is_empty());
        t.planes[0].man.set_task(TASK_ATTACK_AIR);
        assert!(t.leader_calls().is_empty());
        t.planes[0].man.set_task(TASK_FLY_WAYPOINT);
        t.planes[0].man.mn_time = 6.0;
        assert_eq!(
            t.leader_calls(),
            vec![L::Accomplished { n: 0, clean: true }]
        );
        assert!(t.leader_calls().is_empty());
        // Another flight of the squadron, not of the player's regiment: silent.
        let mut u = t;
        u.player_wing = Some("g0100".into());
        u.planes[0].said = [false; 3];
        assert!(u.leader_calls().is_empty());
    }
}

#[cfg(test)]
mod defend_tests {
    use glam::DVec3;

    fn attacker(stormovik: bool) -> crate::maneuver::Other {
        crate::maneuver::Other {
            id: 0,
            pos: DVec3::new(-300.0, 0.0, 1000.0),
            vel: DVec3::X * 100.0,
            ori: glam::DQuat::IDENTITY,
            w: DVec3::ZERO,
            army: 2,
            ok: true,
            fighter: !stormovik,
            energy: 9.81 * 1000.0 + 5000.0,
            t_turn: 20.0,
            vmax_allowed: 200.0,
            wing: "g0100".into(),
            busy: false,
            aoa: 0.0,
            engines: Vec::new(),
            radius: 6.0,
            crew: 1,
            stormovik,
            bomber: false,
            transport: false,
            bombs_out: false,
            danger: None,
            danger_aggr: 0.0,
            half_span: 5.5,
            conspicuous: false,
            bright: false,
            firing: false,
            overload: 1.0,
            vmax_h: 160.0,
        }
    }

    /// `setPriorities`: pressed hard by a fighter or an attack aircraft, the pilot turns to
    /// defend and calls "clear my tail"; a mild threat changes nothing.
    #[test]
    fn turning_to_defend_calls_for_help() {
        use crate::maneuver::TASK_DEFENCE;
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let pos = DVec3::new(0.0, 0.0, 1000.0);
        let ctx = super::AttackCtx {
            order: Vec::new(),
            target_group: None,
            hold: false,
            opening: false,
            enemy_fighters: true,
        };
        for (stormovik, aggr, defends) in
            [(false, 1.0, true), (true, 1.0, true), (false, 0.2, false)]
        {
            let mut t = super::Traffic::single(
                &vfs,
                &fms,
                "air.LAGG_3SERIES29",
                pos,
                pos + DVec3::X,
                100.0,
            )
            .unwrap();
            let p = &mut t.planes[0];
            p.man.danger = Some(0);
            p.man.danger_aggressiveness = aggr;
            super::decide(
                p,
                true,
                true,
                &[attacker(stormovik)],
                &Default::default(),
                &ctx,
            );
            assert_eq!(p.man.task == TASK_DEFENCE, defends, "{stormovik} {aggr}");
            assert_eq!(
                p.shout.take() == Some(super::Shout::Defending),
                defends,
                "{stormovik} {aggr}"
            );
        }
    }
}
