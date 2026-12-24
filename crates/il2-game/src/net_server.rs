//! A server for the original game's network protocol (`docs/network/*.md`): original clients
//! join it, load its mission and fly. `openil2 --serve <port> --mission <file>` runs it alone.

use il2_formats::ntrk_play::UnitKind;
use il2_net::channel::{Channel, Incoming, Msg, OBJ_DESTROY, OBJ_SPAWN};
use il2_net::control::{class_id, ServerControl, ServerEvent, Spawn};
use il2_net::mission::{FingerTables, MissionEvent, MissionServer, SectFile};
use il2_net::objects::{ServerParams, UserSpawn, NET_GUNNER, NET_SERVER_PARAMS, NET_USER};
use il2_net::relay::{ChatMsg, ClientId, Kind, Out, Peer, Relay, CHAT};
use il2_net::stat::UserStat;
use il2_net::{ChannelKey, Event, Listener};
use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::Instant;

/// Our objects' ids: control, user, server parameters, mission, then the mission's actors.
const ID_CONTROL: u16 = 255;
const ID_USER: u16 = 300;
const ID_PARAMS: u16 = 301;
const ID_MISSION: u16 = 302;
const ID_CHAT: u16 = 303;
const ID_ACTORS: u16 = 1000;
/// Objects relayed from clients get ids from here up.
const ID_RELAY: u16 = 0x4000;

/// One joined client.
struct Client {
    id: ClientId,
    addr: SocketAddr,
    ch: Channel,
    ctl: ServerControl,
    /// The client's user object (its id on this channel) and name.
    user: Option<(u16, String)>,
    /// Its chosen born place and the parking spot it was given (`-1`: none).
    born: Option<u8>,
    stay: i32,
    approved: bool,
    /// Its mission is loaded: it can take aircraft.
    loaded: bool,
    /// Its statistics: after its sorties, and running (`NetUser.stat`, `curstat`).
    stat: UserStat,
    cur: UserStat,
}

impl Client {
    fn peer(&self) -> Peer {
        Peer {
            id: self.id,
            users: self.approved,
            aircraft: self.loaded,
        }
    }
}

/// The aircraft classes' network ids (fingerprints of their Java class names, from `air.ini`).
/// Values: the Java class name and the class as missions name it (`air.A_20C`).
pub fn aircraft_classes(vfs: &il2_vfs::Vfs) -> HashMap<i32, (String, String)> {
    let Ok(d) = vfs.read("com/maddox/il2/objects/air.ini") else {
        return HashMap::new();
    };
    let ini = il2_formats::SectFile::parse(&d);
    let mut out = HashMap::new();
    for sec in &ini.sections {
        for (_, v) in &sec.entries {
            if let Some(c) = v.split_whitespace().next() {
                let name = format!("com.maddox.il2.objects.{c}");
                out.insert(class_id(&name), (name, c.to_owned()));
            }
        }
    }
    out
}

/// What the server tells the game it runs in (`--host` with a dogfight mission).
#[derive(Clone, Debug)]
pub enum GameEvent {
    /// A client's aircraft appeared: our id for it, its class (`air.A_20C`), its spawn data.
    Added {
        gid: u16,
        /// The pilot's name.
        pilot: String,
        key: String,
        spawn: il2_net::aircraft::AircraftSpawn,
    },
    /// Its latest state.
    Update {
        gid: u16,
        update: il2_formats::ntrk_play::NetUpdate,
    },
    Gone {
        gid: u16,
    },
    /// A guaranteed message to our own aircraft (hits and the like), references in our
    /// numbering (`relay.md`).
    ToOwn(Vec<u8>),
    /// A client's aircraft's own news (cuts, explosion, death), references in our numbering.
    Remote {
        gid: u16,
        body: Vec<u8>,
    },
    /// A line for the player: chat or a notice.
    Message(String),
    /// A mission actor (static or gun) was destroyed, by aircraft `by` (0: none or unknown).
    /// A shared vehicle's order: head for `dst` to get there in `secs` (0: stop where it is).
    VehicleMove {
        id: u16,
        dst: [f64; 3],
        secs: f64,
    },
    GroundDead {
        id: u16,
        by: u16,
    },
    /// A big ship's news from the master (`83` part states, `100` settling; a client).
    ShipMessage {
        id: u16,
        body: Vec<u8>,
    },
    /// A mirror's damage to a big ship's part (`80`; the server): damage 0…1, from the
    /// right, the one who did it.
    ShipDamage {
        id: u16,
        part: usize,
        dmg: f64,
        right: bool,
        by: u16,
    },
    /// Mission house `n` (`[Buildings]` lines but plates, counted from 0) was destroyed.
    HouseDead {
        n: u32,
        by: u16,
    },
    /// The map's house `n` of block `key` was destroyed.
    MapHouseDead {
        key: i32,
        n: u16,
    },
    /// A map house block's state (`25`): the destruction bytes.
    MapHouses {
        key: i32,
        bytes: Vec<u8>,
    },
    /// A bridge's half was destroyed.
    BridgeDead {
        b: u16,
        seg: u16,
        half: u8,
    },
    /// A bridge's state (`28`): bit `2·segment + half` set for each half down.
    Bridge {
        b: u16,
        bytes: Vec<u8>,
    },
    /// Co-op: a mission aircraft's state from the server (`actor`: its actor id).
    AiUpdate {
        actor: u16,
        update: il2_formats::ntrk_play::NetUpdate,
    },
    /// Co-op: a user's place (none: freed), a user ready.
    CoopPlace {
        who: String,
        place: Option<usize>,
    },
    CoopReady {
        who: String,
    },
    /// Co-op: news of a mission aircraft from the server (a client), or a message to one from a
    /// client (the server: hits), references in our numbering.
    AiNews {
        actor: u16,
        body: Vec<u8>,
    },
    /// Co-op: a client's pilot at a gun of the aircraft named `aircraft` (`NetGunner`): its
    /// cockpit (index in the class's `cockpitClass` list).
    Gunner {
        gid: u16,
        aircraft: String,
        cockpit: u8,
    },
    /// A gunner's aim and trigger (`NetGunner` update): the turret's yaw (right positive) and
    /// pitch in degrees.
    GunnerAim {
        gid: u16,
        yaw: f32,
        pitch: f32,
        fire: bool,
    },
}

/// A gunner's update (`NetGunner.Master.netUpdate`): yaw (2), pitch with the trigger in bit 15
/// (2), the multi-function switch (1).
pub fn gunner_aim(body: &[u8]) -> Option<(f32, f32, bool)> {
    if body.len() < 4 {
        return None;
    }
    let y = u16::from_be_bytes([body[0], body[1]]);
    let p = u16::from_be_bytes([body[2], body[3]]);
    let yaw = (y as f64 * 360.0 / 65000.0 - 180.0) as f32;
    let pitch = ((p & 0x7fff) as f64 * 360.0 / 32000.0 - 180.0) as f32;
    Some((yaw, pitch, p & 0x8000 != 0))
}

/// The `NetGunner` spawn data: the aircraft's name, the cockpit (the user reference trails).
pub fn gunner_spawn(data: &[u8]) -> Option<(String, u8)> {
    let n = *data.first()? as usize;
    let name = data.get(1..1 + n)?;
    let cockpit = *data.get(1 + n)?;
    Some((String::from_utf8_lossy(name).into_owned(), cockpit))
}

/// The file transport's object (`NetFileTransport`).
const ID_FILES: u16 = 6;

/// A file request's answer (`NetFileTransport`): a request is a word (type in the top four
/// bits, the request's id with bit 0 set), then its data; when the name has come (type 2) we
/// answer "not found" (type 4, the id without bit 0).
pub fn file_request_answer(body: &[u8]) -> Option<Vec<u8>> {
    let w = u32::from_be_bytes(body.get(..4)?.try_into().ok()?);
    let (kind, id) = (w >> 28, w & 0x0fff_ffff);
    (kind == 2 && id & 1 == 1).then(|| ((4 << 28) | (id & !1)).to_be_bytes().to_vec())
}

/// The owner of the game's own objects in the relay.
const OWN: ClientId = 0;
/// The game's own aircraft's id in the relay's owner numbering.
const OWN_AIRCRAFT: u16 = 1;

/// A Java properties file's `key value` lines (enough for the game's message tables).
pub(crate) fn properties(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .filter_map(|l| {
            let end = l.find(|c: char| c.is_whitespace() || c == '=' || c == ':')?;
            let (k, v) = l.split_at(end);
            let v = v.trim_start_matches(|c: char| c.is_whitespace() || c == '=' || c == ':');
            Some((k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// Where an aircraft parked at spot `stay` of the map (`maps/.../load.ini`) stands: the last
/// point of the spot's polyline (x, y), facing back along it (heading from +x).
pub fn spot_start(vfs: &il2_vfs::Vfs, map_ini: &str, stay: i32) -> Option<(f64, f64, f64)> {
    let st = crate::net_actors::first_static(vfs, map_ini)?;
    let line = st.parking.get(usize::try_from(stay).ok()?)?;
    let last = *line.last()?;
    let prev = if line.len() >= 2 {
        line[line.len() - 2]
    } else {
        [last[0] + 1.0, last[1]]
    };
    let heading = ((prev[1] - last[1]) as f64).atan2((prev[0] - last[0]) as f64);
    Some((last[0] as f64, last[1] as f64, heading))
}

/// Whether a mission is a dogfight: it has born places.
pub fn is_dogfight(text: &str) -> bool {
    SectFile::parse(text)
        .section("BornPlace")
        .is_some_and(|l| !l.is_empty())
}

/// A dogfight born place (`[BornPlace]`): army, radius (m) and position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BornPlace {
    pub army: u8,
    pub r: f64,
    pub x: f64,
    pub y: f64,
}

/// The mission's born places. Each line is `army radius x y ...` in whole numbers; a missing or
/// bad number (decimals included) takes its default (army 0, radius 1000, position 0); army and
/// radius are clamped (`0..=16`, `500..=10000`).
pub fn born_places(file: &SectFile) -> Vec<BornPlace> {
    let Some(lines) = file.section("BornPlace") else {
        return Vec::new();
    };
    lines
        .iter()
        .map(|(k, v)| {
            let mut t = std::iter::once(k.as_str()).chain(v.split_whitespace());
            let mut num = |def: i32| t.next().and_then(|w| w.parse::<i32>().ok()).unwrap_or(def);
            let army = num(0).clamp(0, 16) as u8;
            let r = num(1000).clamp(500, 10000) as f64;
            BornPlace {
                army,
                r,
                x: num(0) as f64,
                y: num(0) as f64,
            }
        })
        .collect()
}

/// The aircraft offered at born place `n` (`[BornPlace<n>]`): each line's first word, an
/// `air.ini` key (then a count and loadouts, which may go on over lines starting `+ `). Empty
/// when the section is missing or empty: then every aircraft is offered
/// (`zutiCreateCompleteACList`).
pub fn born_aircraft(file: &SectFile, n: usize) -> Vec<String> {
    let Some(s) = file.section(&format!("BornPlace{n}")) else {
        return Vec::new();
    };
    s.iter()
        .filter(|(k, _)| k != "+")
        .map(|(k, _)| k.clone())
        .collect()
}

/// The parking spot for a pilot at born place `b`: the nearest spot (by its last point) within
/// the born place's radius that nobody holds (`taken`); a later spot wins a tie. `-1` if none.
pub fn pick_stay(b: &BornPlace, spots: &[[f32; 2]], taken: &[i32]) -> i32 {
    let mut best = b.r * b.r;
    let mut pick = -1;
    for (i, p) in spots.iter().enumerate() {
        let (dx, dy) = (p[0] as f64 - b.x, p[1] as f64 - b.y);
        let d = dx * dx + dy * dy;
        if d <= best && !taken.contains(&(i as i32)) {
            best = d;
            pick = i as i32;
        }
    }
    pick
}

pub struct Server {
    sock: UdpSocket,
    listener: Listener,
    key_table: Vec<u8>,
    clients: Vec<Client>,
    mission: MissionServer,
    born: Vec<BornPlace>,
    /// The map's parking spots: the last point of each parking polyline.
    spots: Vec<[f32; 2]>,
    relay: Relay,
    aircraft: HashMap<i32, (String, String)>,
    /// For the game: what happened since it last looked.
    pub events: Vec<GameEvent>,
    /// The aircraft the game has been told about.
    known: Vec<u16>,
    /// The parking spot our own pilot holds.
    own_stay: i32,
    own_flying: bool,
    /// Mission actors that are statics or guns, and those destroyed (with the gun's death
    /// seed).
    ground_kinds: HashMap<u16, UnitKind>,
    dead_ground: HashMap<u16, i16>,
    /// The shared vehicles as the game last told: state, whether we last sent a move, and
    /// when the next move is due (ms).
    vehicles: HashMap<u16, (VehicleState, bool, u64)>,
    /// Small ships sunk, with the server time of their death (ms).
    ships_sunk: HashMap<u16, u64>,
    /// Big ships as last told (`relay.md`, "Big ships"): the state, the states sent last,
    /// when the next `83` may go (ms), and whether their death went out.
    big_ships: HashMap<u16, BigShip>,
    /// The `[Buildings]` manager's id, its houses' starting states (alive), and the houses
    /// destroyed since.
    houses_id: Option<u16>,
    houses_init: Vec<bool>,
    dead_houses: std::collections::BTreeSet<u32>,
    /// The map's houses destroyed (block key → house numbers) and bridge halves (bridge →
    /// state bit `2·segment + half`).
    dead_map_houses: std::collections::BTreeMap<i32, std::collections::BTreeSet<u16>>,
    dead_bridges: std::collections::BTreeMap<u16, std::collections::BTreeSet<u16>>,
    /// Our own statistics (the host's user).
    own_stat: UserStat,
    own_cur: UserStat,
    next_client: ClientId,
    /// Log filtered messages nobody takes.
    pub log_filtered: bool,
    name: String,
    /// The server's name for clients, when not the host's (`--server-name`).
    server_name: Option<String>,
    /// Chat notice texts by key (`i18n/netmessages.properties`).
    texts: HashMap<String, String>,
    /// The password clients must answer for (`--password`), with the tables to check it.
    password: Option<String>,
    fingers: FingerTables,
    start: Instant,
    pub log: bool,
    /// Co-op (`docs/network/coop.md`): the places, ours, the clients' places and readiness, and
    /// the start.
    coop: Option<CoopState>,
    /// The mission's aircraft (wing aircraft) by actor id: their names (`r01000`).
    wing_aircraft: HashMap<u16, String>,
    last_ai_log: u64,
}

/// The server's co-op lobby and start.
struct CoopState {
    places: Vec<crate::net_coop::CoopPlace>,
    own: Option<usize>,
    own_ready: bool,
    taken: HashMap<ClientId, usize>,
    ready: std::collections::HashSet<ClientId>,
    sync: crate::net_coop::StartSync,
    next_tell: u64,
}

/// Prints a line with the server's clock.
macro_rules! say {
    ($s:expr, $($a:tt)*) => {
        if $s.log {
            println!("{:8.3} {}", $s.start.elapsed().as_secs_f64(), format!($($a)*));
        }
    };
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

impl Server {
    /// Opens the server on `port` with the mission `path` (under `Missions/`).
    pub fn open(
        vfs: &il2_vfs::Vfs,
        fms: &il2_data::FlightModels,
        port: u16,
        path: &str,
        name: &str,
    ) -> Result<Server, String> {
        let classes = il2_data::Classes::new(vfs, &fms.keys);
        let key_table = classes
            .net_key_table()
            .ok_or("no network key table in the install")?;
        let (a, b) = classes
            .finger_tables()
            .ok_or("no fingerprint tables in the install")?;
        // A mission outside the install (an absolute path) is offered as `Net/<file>`:
        // clients lack it, so they download it.
        let (text, path) = if std::path::Path::new(path).is_absolute() {
            let text = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
            let file = std::path::Path::new(path)
                .file_name()
                .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
            (text, format!("Net/{file}"))
        } else {
            let text = vfs
                .read(&format!("Missions/{path}"))
                .map_err(|e| format!("{path}: {e}"))?;
            (text, path.to_owned())
        };
        let path = path.as_str();
        let text = String::from_utf8_lossy(&text).into_owned();
        let file = SectFile::parse(&text);
        let fingers = FingerTables { a, b };
        let finger = file.finger(&fingers);
        let time_of_day = file
            .section("MAIN")
            .and_then(|l| l.iter().find(|(k, _)| k == "TIME"))
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(12.0);
        let (actor_ids, plan) = actor_ids(vfs, fms, &text);
        // The ground objects whose deaths we replicate (`docs/network/relay.md`, "Ground
        // objects"): statics (stationary objects, parked aircraft) and guns.
        let ground_kinds: HashMap<u16, UnitKind> = plan
            .iter()
            .zip(&actor_ids)
            .filter_map(|(e, &id)| match e {
                crate::net_actors::Entry::Unit(
                    k @ (UnitKind::Static | UnitKind::Gun | UnitKind::Vehicle),
                ) => Some((id, *k)),
                _ => None,
            })
            .collect();
        let houses_id = plan
            .iter()
            .zip(&actor_ids)
            .find(|(e, _)| matches!(e, crate::net_actors::Entry::Houses))
            .map(|(_, &id)| id);
        let wing_aircraft: HashMap<u16, String> = plan
            .iter()
            .zip(&actor_ids)
            .filter(|(e, _)| matches!(e, crate::net_actors::Entry::Aircraft))
            .map(|(_, &id)| id)
            .zip(crate::net_actors::wing_aircraft(&text))
            .collect();
        let born = born_places(&file);
        let m = il2_formats::mission::Mission::parse(text.as_bytes());
        let spots = crate::net_actors::first_static(vfs, &format!("maps/{}", m.map))
            .map(|s| s.parking.iter().filter_map(|p| p.last().copied()).collect())
            .unwrap_or_default();
        let sock = UdpSocket::bind(("0.0.0.0", port)).map_err(|e| e.to_string())?;
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Server {
            sock,
            listener: Listener::new(31),
            key_table,
            clients: Vec::new(),
            mission: MissionServer {
                id: ID_MISSION,
                name: path.to_owned(),
                file,
                finger,
                actor_ids,
                time_of_day,
            },
            born,
            spots,
            relay: Relay::new(ID_RELAY),
            aircraft: aircraft_classes(vfs),
            events: Vec::new(),
            known: Vec::new(),
            own_stay: -1,
            ground_kinds,
            dead_ground: HashMap::new(),
            vehicles: HashMap::new(),
            ships_sunk: HashMap::new(),
            big_ships: HashMap::new(),
            houses_id,
            houses_init: m
                .buildings
                .iter()
                .filter(|b| !b.class.starts_with("Plate"))
                .map(|b| b.flag != 0)
                .collect(),
            dead_houses: std::collections::BTreeSet::new(),
            dead_map_houses: Default::default(),
            dead_bridges: Default::default(),
            own_stat: UserStat::default(),
            own_cur: UserStat::default(),
            own_flying: false,
            next_client: 0,
            log_filtered: false,
            name: name.to_owned(),
            server_name: None,
            password: None,
            fingers,
            texts: vfs
                .read("i18n/netmessages.properties")
                .map(|d| properties(&String::from_utf8_lossy(&d)))
                .unwrap_or_default(),
            start: Instant::now(),
            log: true,
            coop: None,
            wing_aircraft,
            last_ai_log: 0,
        })
    }

    /// Goes on to another mission (`path` as for `open`), the clients staying connected: the
    /// aircraft go, each client's mission object is destroyed (its game ends the mission),
    /// and the new mission object is spawned to it, which starts the mission's transfer
    /// again (`docs/network/mission.md`).
    pub fn next_mission(
        &mut self,
        vfs: &il2_vfs::Vfs,
        fms: &il2_data::FlightModels,
        path: &str,
    ) -> Result<(), String> {
        let fresh = Server::open(vfs, fms, 0, path, &self.name)?;
        let out = self.relay.end_mission();
        self.send(out);
        let gone = (self.mission.id | 0x8000).to_be_bytes().to_vec();
        let spawn = fresh.mission.spawn().encode();
        for c in &mut self.clients {
            c.loaded = false;
            c.born = None;
            c.stay = -1;
            if c.approved {
                c.ch.send_guaranteed(OBJ_DESTROY, gone.clone());
                c.ch.send_guaranteed(OBJ_SPAWN, spawn.clone());
            }
        }
        say!(self, "next mission: {}", fresh.mission.name);
        self.mission = fresh.mission;
        self.born = fresh.born;
        self.spots = fresh.spots;
        self.known.clear();
        self.own_stay = -1;
        self.ground_kinds = fresh.ground_kinds;
        self.dead_ground.clear();
        self.vehicles.clear();
        self.ships_sunk.clear();
        self.big_ships.clear();
        self.houses_id = fresh.houses_id;
        self.houses_init = fresh.houses_init;
        self.dead_houses.clear();
        self.dead_map_houses.clear();
        self.dead_bridges.clear();
        self.coop = None;
        self.wing_aircraft = fresh.wing_aircraft;
        Ok(())
    }

    /// Hosts the mission as co-op: the lobby's places and ours (the server's pilot).
    pub fn set_coop(&mut self, places: Vec<crate::net_coop::CoopPlace>, own: Option<usize>) {
        say!(self, "co-op: {} places, ours {own:?}", places.len());
        let mut ids: Vec<(&u16, &String)> = self.wing_aircraft.iter().collect();
        ids.sort();
        say!(
            self,
            "co-op: mission aircraft {:?}",
            ids.iter().take(8).collect::<Vec<_>>()
        );
        self.coop = Some(CoopState {
            places,
            own,
            own_ready: false,
            taken: HashMap::new(),
            ready: Default::default(),
            sync: Default::default(),
            next_tell: 0,
        });
    }

    /// Co-op: the lobby as the game shows it: each pilot (ours first), its place and whether
    /// it is ready.
    pub fn coop_lobby(&self) -> Vec<(String, Option<crate::net_coop::CoopPlace>, bool)> {
        let Some(c) = &self.coop else {
            return Vec::new();
        };
        let mut out = vec![(
            self.name.clone(),
            c.own.and_then(|p| c.places.get(p).cloned()),
            true,
        )];
        for cl in &self.clients {
            if let Some((_, name)) = &cl.user {
                out.push((
                    name.clone(),
                    c.taken.get(&cl.id).and_then(|&p| c.places.get(p).cloned()),
                    c.ready.contains(&cl.id),
                ));
            }
        }
        out
    }

    /// Co-op: whether the mission is running (always, outside co-op).
    pub fn coop_running(&self) -> bool {
        self.coop
            .as_ref()
            .is_none_or(|c| c.sync.phase == crate::net_coop::Phase::Running)
    }

    /// Co-op: the milliseconds left to the start once it is set.
    pub fn coop_countdown(&self) -> Option<u64> {
        let now = self.ms();
        match self.coop.as_ref()?.sync.phase {
            crate::net_coop::Phase::Sync { start, .. }
            | crate::net_coop::Phase::Starting { at: start } => Some(start.saturating_sub(now)),
            _ => None,
        }
    }

    /// Co-op: our pilot presses Fly. New pilots are refused from now on; `1` goes out.
    pub fn coop_start(&mut self) {
        let now = self.ms();
        let users = self.coop_users();
        let Some(c) = self.coop.as_mut() else { return };
        c.own_ready = true;
        self.listener.accepting = false;
        match c.sync.begin(now, &users) {
            Some(stamp) => {
                say!(self, "co-op: starting (stamp {stamp})");
                for cl in self.clients.iter_mut().filter(|c| c.user.is_some()) {
                    cl.ch.send_guaranteed(ID_PARAMS | 0x8000, vec![1, stamp]);
                }
            }
            None => {
                say!(self, "co-op: started (no pilots waiting)");
            }
        }
    }

    /// The clients with users (`NetEnv.hosts()`).
    fn coop_users(&self) -> Vec<u32> {
        self.clients
            .iter()
            .filter(|c| c.user.is_some())
            .map(|c| c.id)
            .collect()
    }

    /// A step of the co-op start.
    fn coop_step(&mut self) {
        let now = self.ms();
        let users = self.coop_users();
        let Some(c) = self.coop.as_mut() else { return };
        let out = c.sync.step(now, &users);
        let tell = out.tell.filter(|_| {
            let due = now >= c.next_tell;
            if due {
                c.next_tell = now + 50;
            }
            due
        });
        self.coop_out(out.drop, out.go, tell, out.started);
    }

    fn coop_out(&mut self, drop: Vec<u32>, go: bool, tell: Option<(u8, i32)>, started: bool) {
        for id in drop {
            say!(self, "co-op: client {id} never answered the start");
            if let Some(i) = self.index(id) {
                self.clients[i].ch.send_guaranteed(
                    il2_net::channel::OBJ_CONTROL,
                    il2_net::channel::Control::Close(Some("kicked".into())).encode(),
                );
            }
            self.drop_client(id);
        }
        if let Some((stamp, ms)) = tell {
            let mut body = vec![3, stamp];
            body.extend_from_slice(&ms.to_be_bytes());
            for cl in self.clients.iter_mut().filter(|c| c.user.is_some()) {
                cl.ch.send_filtered(ID_PARAMS | 0x8000, None, body.clone());
            }
        }
        if go {
            say!(self, "co-op: the start is set");
            for cl in self.clients.iter_mut().filter(|c| c.user.is_some()) {
                cl.ch.send_guaranteed(ID_PARAMS | 0x8000, vec![5]);
            }
        }
        if started {
            say!(self, "co-op: the mission starts");
        }
    }

    /// A message to our server parameters: a user entering (`2`) or answering a stamp (`4`).
    fn params_message(&mut self, cid: ClientId, m: &Msg) {
        let now = self.ms();
        let users = self.coop_users();
        let Some(c) = self.coop.as_mut() else { return };
        let out = match m.body.first() {
            Some(2) => c.sync.answer(cid, None, now, &users),
            Some(4) if m.body.len() >= 2 => c.sync.answer(cid, Some(m.body[1]), now, &users),
            _ => return,
        };
        say!(
            self,
            "co-op: client {cid} answers {:?}",
            &m.body[..2.min(m.body.len())]
        );
        self.coop_out(out.drop, out.go, None, out.started);
    }

    /// `14` to every client: user `g` (global id; ours `ID_USER`) has place `p`.
    fn coop_tell_place(&mut self, g: u16, p: Option<usize>) {
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.user.is_some())
            .map(|c| c.id)
            .collect();
        for to in to {
            let r = if g == ID_USER {
                ID_USER | 0x8000
            } else {
                self.relay.local(to, g)
            };
            let mut body = vec![14, p.map_or(255, |p| p as u8)];
            body.extend_from_slice(&r.to_be_bytes());
            if let Some(i) = self.index(to) {
                self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
            }
        }
    }

    /// `16` to every client: user `g` is ready.
    fn coop_tell_ready(&mut self, g: u16) {
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.user.is_some())
            .map(|c| c.id)
            .collect();
        for to in to {
            let r = if g == ID_USER {
                ID_USER | 0x8000
            } else {
                self.relay.local(to, g)
            };
            let mut body = vec![16];
            body.extend_from_slice(&r.to_be_bytes());
            if let Some(i) = self.index(to) {
                self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
            }
        }
    }

    /// The global id of client `cid`'s user.
    fn user_gid(&self, cid: ClientId) -> Option<u16> {
        let i = self.index(cid)?;
        let local = self.clients[i].user.as_ref()?.0;
        Some(self.relay.global(cid, local | 0x8000))
    }

    /// A client asks for a place (`13`): given when nobody has it.
    fn coop_request(&mut self, cid: ClientId, want: u8) {
        let Some(c) = self.coop.as_mut() else { return };
        let want = (want != 255)
            .then_some(want as usize)
            .filter(|&p| p < c.places.len());
        let free =
            want.filter(|p| c.own != Some(*p) && !c.taken.iter().any(|(&o, t)| o != cid && t == p));
        match free {
            Some(p) => {
                c.taken.insert(cid, p);
            }
            None => {
                c.taken.remove(&cid);
            }
        }
        c.ready.remove(&cid);
        say!(self, "co-op: client {cid} asks for {want:?}, gets {free:?}");
        if let Some(g) = self.user_gid(cid) {
            self.coop_tell_place(g, free);
        }
    }

    /// A client is ready (`15`).
    fn coop_ready(&mut self, cid: ClientId) {
        let Some(c) = self.coop.as_mut() else { return };
        if !c.taken.contains_key(&cid) {
            return;
        }
        c.ready.insert(cid);
        say!(self, "co-op: client {cid} is ready");
        if let Some(g) = self.user_gid(cid) {
            self.coop_tell_ready(g);
        }
    }

    /// Co-op: a state update of the mission's aircraft `actor` (a filtered message from its
    /// actor id, `NetUpdate`), to every client with the mission loaded.
    pub fn ai_update(&mut self, actor: u16, body: &[u8]) {
        // Every 5 s, one aircraft's position (the log only).
        if self.log {
            let now = self.ms();
            if now / 5000 != self.last_ai_log / 5000 {
                self.last_ai_log = now;
                if let Some(u) = il2_formats::ntrk_play::NetUpdate::parse(body) {
                    say!(self, "mission aircraft {actor} at {:.0?}", u.pos);
                }
            }
        }
        for c in self.clients.iter_mut().filter(|c| c.loaded) {
            c.ch.send_filtered(actor | 0x8000, None, body.to_vec());
        }
    }

    /// Co-op: a guaranteed message from mission aircraft `actor` (cuts, death) to every client,
    /// references in our numbering.
    pub fn ai_message(&mut self, actor: u16, body: &[u8]) {
        say!(self, "mission aircraft {actor} says: {}", hex(body));
        let n = il2_net::relay::aircraft_refs(body).unwrap_or(0);
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded)
            .map(|c| c.id)
            .collect();
        for to in to {
            let relay = &self.relay;
            // Our references: our own objects flagged, the clients' by their global ids.
            let b = il2_net::relay::remap(body, n, |r| relay.local(to, relay.global(OWN, r)));
            if let Some(i) = self.index(to) {
                self.clients[i].ch.send_guaranteed(actor | 0x8000, b);
            }
        }
    }

    /// The mission's aircraft by actor id, with their names.
    pub fn wing_aircraft(&self) -> &HashMap<u16, String> {
        &self.wing_aircraft
    }

    fn ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    /// The objects replicated to a client once it is approved: our user, then the parameters.
    fn server_objects(&self) -> Vec<Spawn> {
        let user = UserSpawn {
            name: self.name.clone(),
            born_place: None,
            place: None,
            first_channel: 0,
            track_writer: false,
            path: vec![],
        };
        vec![
            Spawn {
                class: class_id(NET_USER),
                id: ID_USER,
                data: user.encode(),
            },
            Spawn {
                class: class_id(NET_SERVER_PARAMS),
                id: ID_PARAMS,
                data: {
                    let name = self.server_name.as_deref().unwrap_or(&self.name);
                    let mut p = ServerParams::dedicated(
                        ID_USER | 0x8000,
                        name,
                        self.listener.max_users.min(32) as u8,
                    );
                    if self.password.is_some() {
                        p.flags |= il2_net::objects::FLAG_PROTECTED;
                    }
                    // The mode, bits 0–2: 1 co-op.
                    if self.coop.is_some() {
                        p.flags = p.flags & !7 | 1;
                    }
                    p.encode()
                },
            },
            Spawn {
                class: class_id(CHAT),
                id: ID_CHAT,
                data: Vec::new(),
            },
        ]
    }

    /// Handles everything that arrived and sends what is due. Call often (every few ms).
    pub fn poll(&mut self) {
        let mut buf = [0u8; 65536];
        while let Ok((n, from)) = self.sock.recv_from(&mut buf) {
            self.datagram(from, &buf[..n].to_vec());
        }
        let now = self.ms();
        let gone: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.ch.timed_out(now))
            .map(|c| c.id)
            .collect();
        for id in gone {
            say!(self, "client {id} timed out");
            self.drop_client(id);
        }
        for c in &mut self.clients {
            if let Some(p) = c.ch.poll(now) {
                let _ = self.sock.send_to(&p, c.addr);
            }
        }
        self.coop_step();
        let relay = &self.relay;
        let (stay, gone): (Vec<u16>, Vec<u16>) =
            self.known.iter().partition(|&&g| relay.get(g).is_some());
        self.known = stay;
        self.events
            .extend(gone.into_iter().map(|gid| GameEvent::Gone { gid }));
    }

    fn index(&self, id: ClientId) -> Option<usize> {
        self.clients.iter().position(|c| c.id == id)
    }

    fn peers(&self) -> Vec<Peer> {
        self.clients.iter().map(Client::peer).collect()
    }

    fn send(&mut self, out: Vec<Out>) {
        for o in out {
            if let Out::Guaranteed { to: OWN, body, .. } = &o {
                say!(self, "to our aircraft: {}", hex(body));
                self.events.push(GameEvent::ToOwn(body.clone()));
                continue;
            }
            let (to, f) = match &o {
                Out::Guaranteed { to, .. } => (*to, false),
                Out::Filtered { to, .. } => (*to, true),
            };
            let Some(i) = self.index(to) else { continue };
            let ch = &mut self.clients[i].ch;
            match o {
                Out::Guaranteed { obj, body, .. } => ch.send_guaranteed(obj, body),
                Out::Filtered { obj, body, .. } if f => ch.send_filtered(obj, None, body),
                Out::Filtered { .. } => {}
            }
        }
    }

    /// Removes a client and its objects from the others.
    fn drop_client(&mut self, id: ClientId) {
        let name = self
            .index(id)
            .and_then(|i| self.clients[i].user.as_ref())
            .map(|u| u.1.clone());
        if let Some(c) = self.coop.as_mut() {
            c.taken.remove(&id);
            c.ready.remove(&id);
        }
        let out = self.relay.left(id);
        self.clients.retain(|c| c.id != id);
        self.send(out);
        if let Some(n) = name {
            self.notice("user_leaves", &[&n]);
        }
    }

    /// A chat line from our side to every approved client (`ChatMsg::notice`).
    fn notice(&mut self, key: &str, names: &[&str]) {
        say!(self, "chat: --- {key} {names:?}");
        let params: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let text = self.translate(key, &params);
        self.events.push(GameEvent::Message(text));
        let body = ChatMsg::notice(key, names);
        for c in self.clients.iter_mut().filter(|c| c.approved) {
            c.ch.send_guaranteed(ID_CHAT | 0x8000, body.clone());
        }
    }

    /// A client's chat message: shown here and passed on to the other clients.
    fn chat(&mut self, cid: ClientId, body: &[u8]) {
        let Some(m) = ChatMsg::parse(body) else {
            say!(self, "client {cid} bad chat: {}", hex(body));
            return;
        };
        let from = self.index(cid).and_then(|i| self.clients[i].user.as_ref());
        let who = from.map_or("?".to_owned(), |u| u.1.clone());
        say!(self, "chat: {who}: {} {:?}", m.text, m.strings);
        let line = match (m.flags & 14) >> 1 {
            0 => format!("{who}: {}", m.text),
            // Parameters: users (the references after the sender) or strings.
            mode @ (2 | 3) => {
                let refs = &body[body.len() - 2 * m.refs..];
                let names: Vec<String> = refs
                    .chunks(2)
                    .skip(1)
                    .take(mode as usize - 1)
                    .map(|r| {
                        let g = self.relay.global(cid, u16::from_be_bytes([r[0], r[1]]));
                        self.user_name(g).unwrap_or_default()
                    })
                    .collect();
                self.translate(&m.text, &names)
            }
            _ => self.translate(&m.text, &m.strings),
        };
        self.events.push(GameEvent::Message(line));
        let g = il2_net::relay::remap(body, m.refs, |r| self.relay.global(cid, r));
        let out = self
            .clients
            .iter()
            .filter(|c| c.approved && c.id != cid)
            .map(|c| Out::Guaranteed {
                to: c.id,
                obj: ID_CHAT | 0x8000,
                body: il2_net::relay::remap(&g, m.refs, |r| self.relay.local(c.id, r)),
            })
            .collect();
        self.send(out);
    }

    fn datagram(&mut self, from: SocketAddr, d: &[u8]) {
        let now = self.ms();
        let id = if d.len() >= 2 {
            u16::from_be_bytes([d[0], d[1]])
        } else {
            0
        };
        if let Some(i) = self
            .clients
            .iter()
            .position(|c| c.addr == from && c.ch.local_id == id)
        {
            let cid = self.clients[i].id;
            match self.clients[i].ch.receive(now, d) {
                Ok(msgs) => {
                    for m in msgs {
                        if self.index(cid).is_none() {
                            break;
                        }
                        self.incoming(cid, m);
                    }
                }
                Err(e) => say!(self, "bad packet from {from}: {e:?}"),
            }
            return;
        }
        // The LAN search's `rinfo`: our server-list line (docs/network/handshake.md).
        if let Some(il2_net::Oob::RequestInfo { token }) = il2_net::Oob::decode(d) {
            let users = self.clients.len() + self.listener.host_flies as usize;
            let info = il2_net::ServerInfo {
                token,
                version: il2_net::VERSION.into(),
                master: true,
                kind: 0,
                protected: self.password.is_some(),
                dedicated: !self.listener.host_flies,
                coop: false,
                playing: true,
                max_channels: self.listener.max_channels as i32,
                channels: self.listener.channels().count() as i32,
                max_users: self.listener.max_users.min(32) as i32,
                users: users as i32,
                name: self
                    .server_name
                    .clone()
                    .unwrap_or_else(|| self.name.clone()),
            };
            let _ = self
                .sock
                .send_to(&il2_net::Oob::AnswerInfo(info).encode(), from);
            return;
        }
        match self.listener.on_datagram(from, d) {
            Event::Opened(c, reply) => {
                let key = ChannelKey::derive(c.stamp, c.server_id, c.client_id, &self.key_table);
                let mut ctl = ServerControl::new(ID_CONTROL);
                ctl.objects = self.server_objects();
                ctl.password = self.password.clone().map(|p| (p, self.fingers.clone()));
                self.next_client += 1;
                say!(self, "{from} joins as client {}", self.next_client);
                self.clients.push(Client {
                    id: self.next_client,
                    addr: from,
                    ch: Channel::new(c.server_id as u16, c.client_id as u16, 1, key, now),
                    ctl,
                    user: None,
                    born: None,
                    stay: -1,
                    approved: false,
                    stat: UserStat::default(),
                    cur: UserStat::default(),
                    loaded: false,
                });
                let _ = self.sock.send_to(&reply, from);
            }
            Event::Reply(reply) => {
                let _ = self.sock.send_to(&reply, from);
            }
            Event::Dropped(c) => {
                say!(self, "{from} restarted, dropping its channel");
                let gone: Vec<ClientId> = self
                    .clients
                    .iter()
                    .filter(|x| x.addr == from && x.ch.local_id == c.server_id as u16)
                    .map(|x| x.id)
                    .collect();
                for id in gone {
                    self.drop_client(id);
                }
            }
            Event::Other => {}
        }
    }

    fn incoming(&mut self, cid: ClientId, m: Incoming) {
        let Some(i) = self.index(cid) else { return };
        match m {
            Incoming::Guaranteed(m) => {
                let c = &mut self.clients[i];
                match c.ctl.on_message(&mut c.ch, m) {
                    ServerEvent::Other(m) => self.guaranteed(cid, m),
                    ServerEvent::Approved => {
                        say!(self, "client {cid} approved");
                        self.clients[i].approved = true;
                        let out = self.relay.catch_up(self.clients[i].peer());
                        self.send(out);
                    }
                    ServerEvent::Closed(r) => {
                        say!(self, "client {cid} left: {r:?}");
                        self.drop_client(cid);
                    }
                    ServerEvent::Refused(r) => {
                        say!(self, "client {cid} refused: {r}");
                        // The refusal goes out before the channel does.
                        let now = self.ms();
                        let c = &mut self.clients[i];
                        if let Some(p) = c.ch.poll(now) {
                            let _ = self.sock.send_to(&p, c.addr);
                        }
                        self.drop_client(cid);
                    }
                    e => say!(self, "client {cid}: {e:?}"),
                }
            }
            Incoming::Filtered(f) => {
                // A death request for a parked aircraft or a gun (`68`, the killer, untimed).
                if f.obj & 0x8000 == 0 && self.ground_kinds.contains_key(&f.obj) {
                    // A mirror's damage to a big ship's parts (`80`: part, damage byte,
                    // the one who did it; up to 14).
                    if f.body.first() == Some(&80) && self.big_ships.contains_key(&f.obj) {
                        for c in f.body[1..].chunks_exact(4) {
                            let r = u16::from_be_bytes([c[2], c[3]]);
                            let by = if r == 0 { 0 } else { self.relay.global(cid, r) };
                            self.events.push(GameEvent::ShipDamage {
                                id: f.obj,
                                part: c[0] as usize,
                                dmg: ((c[1] & 127) as f64 + 1.0) / 128.0,
                                right: c[1] & 128 != 0,
                                by,
                            });
                        }
                        return;
                    }
                    if f.body.first() == Some(&68) {
                        let by = ref_at_end(&f.body).map_or(0, |r| self.relay.global(cid, r));
                        self.ground_death(f.obj, by);
                    }
                    return;
                }
                if f.obj & 0x8000 != 0 {
                    if let Some(o) = self.relay.find(cid, f.obj & 0x7fff) {
                        if o.kind == Kind::Aircraft {
                            if let Some(update) = il2_formats::ntrk_play::NetUpdate::parse(&f.body)
                            {
                                self.events.push(GameEvent::Update { gid: o.gid, update });
                            }
                        }
                        if o.kind == Kind::Gunner {
                            if let Some((yaw, pitch, fire)) = gunner_aim(&f.body) {
                                self.events.push(GameEvent::GunnerAim {
                                    gid: o.gid,
                                    yaw,
                                    pitch,
                                    fire,
                                });
                            }
                        }
                    }
                }
                let out = self.relay.filtered(cid, f.obj, &f.body);
                if out.is_empty() && self.log_filtered {
                    say!(
                        self,
                        "client {cid} filtered {:#06x}: {}",
                        f.obj,
                        hex(&f.body)
                    );
                }
                self.send(out);
            }
        }
    }

    fn guaranteed(&mut self, cid: ClientId, m: Msg) {
        let Some(i) = self.index(cid) else { return };
        let peers = self.peers();
        // Spawns of the client's objects.
        if m.obj == OBJ_SPAWN {
            let Some(s) = Spawn::parse(&m.body) else {
                say!(self, "client {cid} bad spawn: {}", hex(&m.body));
                return;
            };
            if s.class == class_id(NET_USER) {
                let Some(u) = UserSpawn::parse(&s.data) else {
                    return;
                };
                say!(self, "client {cid} is {:?}", u.name);
                self.clients[i].user = Some((s.id, u.name.clone()));
                self.notice("user_joins", &[&u.name]);
                // Its record, empty, goes to it from our user (`replicateStat` on a new user).
                let mut body = vec![il2_net::stat::STAT];
                UserStat::default().encode(&mut body);
                body.extend_from_slice(&s.id.to_be_bytes());
                self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
                // The others see it behind our user.
                let relayed = UserSpawn {
                    path: vec![ID_USER],
                    ..u
                };
                let out = self.relay.spawn_global(
                    cid,
                    s.id,
                    s.class,
                    Kind::User,
                    relayed.encode(),
                    1,
                    &peers,
                );
                self.send(out);
            } else if let Some((name, key)) = self.aircraft.get(&s.class).cloned() {
                say!(
                    self,
                    "client {cid} flies {name} as {}: {}",
                    s.id,
                    hex(&s.data)
                );
                let out = self
                    .relay
                    .spawn(cid, s.id, s.class, Kind::Aircraft, &s.data, 1, &peers);
                self.send(out);
                if let (Some(o), Some(spawn)) = (
                    self.relay.find(cid, s.id),
                    il2_net::aircraft::AircraftSpawn::parse(&s.data),
                ) {
                    let pilot = self.clients.iter().find(|c| c.id == cid);
                    let pilot = pilot
                        .and_then(|c| c.user.as_ref())
                        .map_or_else(|| spawn.name.clone(), |u| u.1.clone());
                    self.events.push(GameEvent::Added {
                        gid: o.gid,
                        pilot,
                        key,
                        spawn,
                    });
                    self.known.push(o.gid);
                }
            } else if s.class == class_id(NET_GUNNER) {
                let Some((aircraft, cockpit)) = gunner_spawn(&s.data) else {
                    return;
                };
                say!(
                    self,
                    "client {cid} mans {aircraft} cockpit {cockpit} as {}",
                    s.id
                );
                let out = self
                    .relay
                    .spawn(cid, s.id, s.class, Kind::Gunner, &s.data, 1, &peers);
                self.send(out);
                if let Some(o) = self.relay.find(cid, s.id) {
                    self.events.push(GameEvent::Gunner {
                        gid: o.gid,
                        aircraft,
                        cockpit,
                    });
                    self.known.push(o.gid);
                }
            } else {
                say!(
                    self,
                    "client {cid} spawns class {:#010x} as {}: {}",
                    s.class as u32,
                    s.id,
                    hex(&s.data)
                );
            }
            return;
        }
        if m.obj == OBJ_DESTROY && m.body.len() >= 2 {
            let r = u16::from_be_bytes([m.body[0], m.body[1]]);
            if r & 0x8000 != 0 {
                say!(self, "client {cid} destroys {}", r & 0x7fff);
                let out = self.relay.destroy(cid, r & 0x7fff, &peers);
                self.send(out);
            }
            return;
        }
        // A house destroyed (`HouseManager`): its number, the killer; passed on to the others.
        if Some(m.obj) == self.houses_id {
            if m.body.len() == 6 {
                let n = u32::from_be_bytes([m.body[0], m.body[1], m.body[2], m.body[3]]);
                let by = ref_at_end(&m.body).map_or(0, |r| self.relay.global(cid, r));
                self.house_death(n, by, Some(cid));
            }
            return;
        }
        // A death request for a static (`100`, the killer referenced; StationaryGeneric).
        if self.ground_kinds.contains_key(&m.obj) {
            if m.body.first() == Some(&100) {
                let by = ref_at_end(&m.body).map_or(0, |r| self.relay.global(cid, r));
                self.ground_death(m.obj, by);
            }
            return;
        }
        if m.obj == self.mission.id {
            let c = &mut self.clients[i];
            let e = self.mission.on_message(&mut c.ch, m);
            say!(self, "client {cid} mission: {e:?}");
            match e {
                MissionEvent::Loaded => {
                    self.clients[i].loaded = true;
                    let out = self.relay.catch_up(self.clients[i].peer());
                    self.send(out);
                    // Co-op: everyone's places and readiness (ours first).
                    if let Some(c) = &self.coop {
                        let mut tell: Vec<(u16, Option<usize>, bool)> =
                            vec![(ID_USER, c.own, c.own_ready)];
                        for cl in &self.clients {
                            if let (Some(&p), Some((local, _))) = (c.taken.get(&cl.id), &cl.user) {
                                let g = self.relay.global(cl.id, local | 0x8000);
                                tell.push((g, Some(p), c.ready.contains(&cl.id)));
                            }
                        }
                        for (g, p, ready) in tell {
                            let r = if g == ID_USER {
                                ID_USER | 0x8000
                            } else {
                                self.relay.local(cid, g)
                            };
                            let mut body = vec![14, p.map_or(255, |p| p as u8)];
                            body.extend_from_slice(&r.to_be_bytes());
                            self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
                            if ready {
                                let mut body = vec![16];
                                body.extend_from_slice(&r.to_be_bytes());
                                self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
                            }
                        }
                    }
                    // The houses' states where they differ from the mission's (`fullUpdateChannel`):
                    // block number (2) and 64 alive bits (8).
                    if let Some(hid) = self.houses_id {
                        for (block, mask) in self.house_blocks() {
                            let mut body = (block as u16).to_be_bytes().to_vec();
                            body.extend_from_slice(&mask.to_be_bytes());
                            self.clients[i].ch.send_guaranteed(hid | 0x8000, body);
                        }
                    }
                    // The map's houses and bridges destroyed (`25`, `28` from our user).
                    for (key, dead) in &self.dead_map_houses {
                        let mut body = vec![25];
                        body.extend_from_slice(&key.to_be_bytes());
                        body.extend(block_bytes(dead));
                        self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
                    }
                    for (b, bits) in &self.dead_bridges {
                        let mut body = vec![28];
                        body.extend_from_slice(&b.to_be_bytes());
                        let mut bytes = vec![0u8; 64];
                        for &k in bits {
                            if let Some(x) = bytes.get_mut(k as usize / 8) {
                                *x |= 1 << (k % 8);
                            }
                        }
                        body.extend(bytes);
                        self.clients[i].ch.send_guaranteed(ID_USER | 0x8000, body);
                    }
                    // The ground objects already destroyed (`netFirstUpdate`: `73`).
                    let dead: Vec<(u16, i16)> =
                        self.dead_ground.iter().map(|(&k, &v)| (k, v)).collect();
                    for (id, seed) in dead {
                        match self.ground_kinds[&id] {
                            UnitKind::Vehicle | UnitKind::Ship => continue,
                            UnitKind::Unknown => {
                                // A wagon: `73` with its life, 0 for dead.
                                let mut body = vec![73];
                                body.extend(0f32.to_be_bytes());
                                self.clients[i].ch.send_guaranteed(id | 0x8000, body);
                                continue;
                            }
                            _ => {}
                        }
                        let body = ground_body(73, self.ground_kinds[&id], seed, None);
                        self.clients[i].ch.send_guaranteed(id | 0x8000, body);
                    }
                    // Small ships: `73` with the time of death, −1 when afloat.
                    let ships: Vec<u16> = self
                        .ground_kinds
                        .iter()
                        .filter(|e| *e.1 == UnitKind::Ship)
                        .map(|e| *e.0)
                        .collect();
                    for id in ships {
                        if let Some(b) = self.big_ships.get(&id) {
                            // A big ship: `73` (−1), then its settling (`100`) or its sinking
                            // (`68`, with how far it has got), then its parts (`83`).
                            let mut body = vec![73];
                            body.extend((-1i64).to_be_bytes());
                            let st = &b.state;
                            let dog = !self.born.is_empty();
                            let mut out = vec![body];
                            match b.killer {
                                Some((by, t)) if st.dying => {
                                    let by = self.relay.local(cid, by);
                                    out.push(big_death(st, by, t, true));
                                }
                                _ => out.push(big_drown(st, st.t1 - st.clock)),
                            }
                            out.push(big_parts(st, dog));
                            for body in out {
                                self.clients[i].ch.send_guaranteed(id | 0x8000, body);
                            }
                            continue;
                        }
                        let t = self.ships_sunk.get(&id).map_or(-1, |&t| t as i64);
                        let mut body = vec![73];
                        body.extend(t.to_be_bytes());
                        self.clients[i].ch.send_guaranteed(id | 0x8000, body);
                    }
                    // The vehicles: alive (`73`) or dead (`105`), with their poses.
                    let vs: Vec<(u16, VehicleState)> =
                        self.vehicles.iter().map(|(&k, v)| (k, v.0)).collect();
                    for (id, v) in vs {
                        let dead = self.dead_ground.contains_key(&id) || !v.alive;
                        let mut body = vec![if dead { 105 } else { 73 }];
                        body.extend(vehicle_pose(&v));
                        self.clients[i].ch.send_guaranteed(id | 0x8000, body);
                    }
                }
                MissionEvent::Other(m) => say!(self, "  unhandled {}", hex(&m.body)),
                _ => {}
            }
            return;
        }
        let user = self.clients[i].user.as_ref().map(|u| u.0);
        if m.obj & 0x8000 != 0 && Some(m.obj & 0x7fff) == user {
            self.user_message(cid, m);
            return;
        }
        if m.obj & 0x8000 != 0 {
            if let Some(o) = self.relay.find(cid, m.obj & 0x7fff) {
                if let (Kind::Aircraft, Some(n)) = (o.kind, il2_net::relay::aircraft_refs(&m.body))
                {
                    let gid = o.gid;
                    let relay = &self.relay;
                    let body = il2_net::relay::remap(&m.body, n, |r| {
                        relay.local(OWN, relay.global(cid, r))
                    });
                    say!(self, "client {cid} aircraft {gid}: {}", hex(&body));
                    self.events.push(GameEvent::Remote { gid, body });
                }
            }
            let out = self.relay.from_owner(cid, m.obj & 0x7fff, &m.body);
            if out.is_empty() && self.relay.find(cid, m.obj & 0x7fff).is_none() {
                say!(
                    self,
                    "client {cid} guaranteed {:#06x}: {}",
                    m.obj,
                    hex(&m.body)
                );
            }
            self.send(out);
            return;
        }
        if m.obj == ID_CHAT {
            self.chat(cid, &m.body);
            return;
        }
        // The client's file requests (`NetFileTransport`): a mission's description, a skin.
        // We have none to give: each request named gets "not found" (`docs/network/objects.md`,
        // "File requests").
        if m.obj == ID_FILES {
            if let Some(answer) = file_request_answer(&m.body) {
                say!(self, "client {cid} asks for a file: not found");
                if let Some(i) = self.index(cid) {
                    self.clients[i].ch.send_guaranteed(ID_FILES, answer);
                }
            }
            return;
        }
        if m.obj == ID_PARAMS {
            self.params_message(cid, &m);
            return;
        }
        // Co-op: a message to one of the mission's aircraft (hits and the like).
        if self.coop.is_some() && self.wing_aircraft.contains_key(&m.obj) {
            if let Some(n) = il2_net::relay::aircraft_refs(&m.body) {
                let relay = &self.relay;
                let body =
                    il2_net::relay::remap(&m.body, n, |r| relay.local(OWN, relay.global(cid, r)));
                say!(
                    self,
                    "client {cid} to mission aircraft {}: {}",
                    m.obj,
                    hex(&body)
                );
                // A gunner takes its place (`12`) or the gun from the AI (`13`): the others
                // hear it from the aircraft (`netCockpitEnter`, `netCockpitAuto` pass it on).
                if matches!(m.body.first(), Some(12) | Some(13)) {
                    let g = il2_net::relay::remap(&m.body, n, |r| self.relay.global(cid, r));
                    let to: Vec<ClientId> = self
                        .clients
                        .iter()
                        .filter(|c| c.loaded && c.id != cid)
                        .map(|c| c.id)
                        .collect();
                    for t in to {
                        let b = il2_net::relay::remap(&g, n, |r| self.relay.local(t, r));
                        if let Some(i) = self.index(t) {
                            self.clients[i].ch.send_guaranteed(m.obj | 0x8000, b);
                        }
                    }
                }
                self.events.push(GameEvent::AiNews { actor: m.obj, body });
            }
            return;
        }
        if self.relay.get(m.obj).is_some() {
            let out = self.relay.to_object(cid, m.obj, &m.body);
            self.send(out);
            return;
        }
        say!(
            self,
            "client {cid} guaranteed {:#06x}: {}",
            m.obj,
            hex(&m.body)
        );
    }

    /// A message from a client's user object.
    fn user_message(&mut self, cid: ClientId, m: Msg) {
        let Some(i) = self.index(cid) else { return };
        let local = m.obj & 0x7fff;
        match m.body.first() {
            // Connect ready: send the mission.
            Some(1) => {
                let s = self.mission.spawn().encode();
                self.clients[i].ch.send_guaranteed(OBJ_SPAWN, s);
                say!(self, "client {cid} ready: sending the mission");
            }
            // Ping report: announce the user's ping from our user (`8`, ping, the user).
            Some(9) => {
                let ping = self.clients[i].ch.ping().unwrap_or(0) as i32;
                let g = self.relay.global(cid, m.obj);
                let to: Vec<ClientId> = self
                    .clients
                    .iter()
                    .filter(|c| c.approved)
                    .map(|c| c.id)
                    .collect();
                let out = to
                    .into_iter()
                    .map(|to| {
                        let mut body = vec![8];
                        body.extend_from_slice(&ping.to_be_bytes());
                        body.extend_from_slice(&self.relay.local(to, g).to_be_bytes());
                        Out::Guaranteed {
                            to,
                            obj: ID_USER | 0x8000,
                            body,
                        }
                    })
                    .collect();
                self.send(out);
            }
            // Born place chosen: give it a parking spot (`3`), tell the others.
            Some(2) if m.body.len() >= 2 => {
                self.choose_born(i, m.body[1]);
                let out = self.relay.from_owner(cid, local, &m.body);
                self.send(out);
            }
            Some(&t) if il2_net::relay::user_refs(&m.body).is_some() => {
                say!(self, "client {cid} user msg {t}: {}", hex(&m.body[1..]));
                let out = self.relay.from_owner(cid, local, &m.body);
                self.send(out);
            }
            // Statistics: a sortie's (`5`) or the running ones (`7`, every 20 s). Kept, and
            // everyone told from our user (`4`, `6`; `NetUser._sendStatInc`, dogfight rules).
            Some(&t @ (il2_net::stat::STAT_INC | il2_net::stat::STAT_CUR_INC)) => {
                let Some(st) = UserStat::parse(&m.body[1..]) else {
                    return;
                };
                let c = &mut self.clients[i];
                let (kind, rec) = if t == il2_net::stat::STAT_INC {
                    c.stat.inc(&st);
                    c.cur = c.stat.clone();
                    (il2_net::stat::STAT, c.stat.clone())
                } else {
                    c.cur = c.stat.clone();
                    c.cur.inc(&st);
                    (il2_net::stat::STAT_CUR, c.cur.clone())
                };
                let g = self.relay.global(cid, m.obj);
                self.tell_stat(kind, &rec, g);
            }
            // A map house destroyed (`24`: block key, house, the killer): kept and passed on.
            Some(24) if m.body.len() == 9 => {
                let key = i32::from_be_bytes([m.body[1], m.body[2], m.body[3], m.body[4]]);
                let n = u16::from_be_bytes([m.body[5], m.body[6]]);
                let by = ref_at_end(&m.body).map_or(0, |r| self.relay.global(cid, r));
                let from = self.relay.global(cid, m.obj);
                self.map_house_death(key, n, by, from, Some(cid));
            }
            // A bridge part destroyed, asked of us as the master (`26`: bridge, segment, half,
            // the killer).
            Some(26) if m.body.len() == 8 => {
                let b = u16::from_be_bytes([m.body[1], m.body[2]]);
                let seg = u16::from_be_bytes([m.body[3], m.body[4]]);
                let by = ref_at_end(&m.body).map_or(0, |r| self.relay.global(cid, r));
                self.bridge_death(b, seg, m.body[5], by, true);
            }
            // Co-op: a place asked for (`13`), ready (`15`).
            Some(13) if m.body.len() >= 2 => self.coop_request(cid, m.body[1]),
            Some(15) => self.coop_ready(cid),
            // An entry for the server's event log (`31`: kind, time, two names, a number and
            // a place; `NetUser.replicateEventLog`). OpenIL2 keeps no event log file: logged.
            Some(31) => {
                let b = &m.body;
                let name = |p: usize| -> Option<(String, usize)> {
                    let n = *b.get(p)? as usize;
                    let s = b.get(p + 1..p + 1 + n)?;
                    Some((String::from_utf8_lossy(s).into_owned(), p + 1 + n))
                };
                if let Some((a, p)) = name(6) {
                    if let Some((who, _)) = name(p) {
                        say!(
                            self,
                            "client {cid} event {}: {a} {who}",
                            b.get(1).unwrap_or(&0)
                        );
                    }
                }
            }
            // Zuti requests needing no answer here.
            Some(0x2b) | Some(0x2d) => {}
            _ => say!(self, "client {cid} user msg: {}", hex(&m.body)),
        }
    }
}

/// A map house block's destruction bytes (`Block.getDestruction`): house `i` sets bit
/// `i & 31` of byte `i >> 8`, lost past bit 7. 32 bytes, more than any block needs (the reader
/// takes what it needs).
fn block_bytes(dead: &std::collections::BTreeSet<u16>) -> Vec<u8> {
    let mut b = vec![0u8; 32];
    for &i in dead {
        let k = i & 31;
        if k < 8 {
            if let Some(x) = b.get_mut(i as usize >> 8) {
                *x |= 1 << k;
            }
        }
    }
    b
}

/// The trailing reference of a message.
fn ref_at_end(b: &[u8]) -> Option<u16> {
    let n = b.len();
    (n >= 3).then(|| u16::from_be_bytes([b[n - 2], b[n - 1]]))
}

/// A ground object's death message (`68`, the killer referenced) or state (`73`): statics
/// carry a short (1: dead), guns their death seed and the first gun's yaw and pitch (left 0).
fn ground_body(kind_byte: u8, kind: UnitKind, seed: i16, by: Option<u16>) -> Vec<u8> {
    let mut b = vec![kind_byte];
    match kind {
        UnitKind::Gun => {
            b.extend_from_slice(&seed.to_be_bytes());
            b.extend_from_slice(&0f32.to_be_bytes());
            b.extend_from_slice(&0f32.to_be_bytes());
        }
        _ if kind_byte == 73 => b.extend_from_slice(&1i16.to_be_bytes()),
        _ => {}
    }
    if let Some(r) = by {
        b.extend_from_slice(&r.to_be_bytes());
    }
    b
}

impl Server {
    /// Map house `n` of block `key` destroyed by aircraft `by`, told by the user `user` (global
    /// ids) of client `from` (none: our own game): passed on to the others once
    /// (`replicateHouseDie`, a message of that user's).
    fn map_house_death(&mut self, key: i32, n: u16, by: u16, user: u16, from: Option<ClientId>) {
        if !self.dead_map_houses.entry(key).or_default().insert(n) {
            return;
        }
        say!(self, "map house {key}/{n} destroyed by {by}");
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded && Some(c.id) != from)
            .map(|c| c.id)
            .collect();
        let out = to
            .into_iter()
            .map(|to| {
                let mut body = vec![24];
                body.extend_from_slice(&key.to_be_bytes());
                body.extend_from_slice(&n.to_be_bytes());
                body.extend_from_slice(&self.relay.local(to, by).to_be_bytes());
                let obj = if user == ID_USER {
                    ID_USER | 0x8000
                } else {
                    self.relay.local(to, user)
                };
                Out::Guaranteed { to, obj, body }
            })
            .collect();
        self.send(out);
        if from.is_some() {
            self.events.push(GameEvent::MapHouseDead { key, n });
        }
    }

    /// A bridge's half destroyed (`27` from our user to everyone, `Statics.onBridgeDied` on a
    /// server); `tell_game`: the request came from a client.
    fn bridge_death(&mut self, b: u16, seg: u16, half: u8, by: u16, tell_game: bool) {
        let bit = 2 * seg + u16::from(half & 1);
        if !self.dead_bridges.entry(b).or_default().insert(bit) {
            return;
        }
        say!(
            self,
            "bridge {b} segment {seg} half {half} destroyed by {by}"
        );
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded)
            .map(|c| c.id)
            .collect();
        let out = to
            .into_iter()
            .map(|to| {
                let mut body = vec![27];
                body.extend_from_slice(&b.to_be_bytes());
                body.extend_from_slice(&seg.to_be_bytes());
                body.push(half);
                body.extend_from_slice(&self.relay.local(to, by).to_be_bytes());
                Out::Guaranteed {
                    to,
                    obj: ID_USER | 0x8000,
                    body,
                }
            })
            .collect();
        self.send(out);
        if tell_game {
            self.events.push(GameEvent::BridgeDead { b, seg, half });
        }
    }

    /// The house blocks whose alive bits differ from the mission's, with their bits.
    fn house_blocks(&self) -> Vec<(usize, i64)> {
        let n = self.houses_init.len();
        (0..n / 64 + 1)
            .filter_map(|b| {
                let mut now = 0i64;
                let mut init = 0i64;
                for k in 0..64 {
                    let i = b * 64 + k;
                    if i >= n {
                        break;
                    }
                    if self.houses_init[i] {
                        init |= 1 << k;
                        if !self.dead_houses.contains(&(i as u32)) {
                            now |= 1 << k;
                        }
                    }
                }
                (now != init).then_some((b, now))
            })
            .collect()
    }

    /// House `n` destroyed by aircraft `by` (global id), heard from client `from` (or our own
    /// game): passed on to every other machine once.
    fn house_death(&mut self, n: u32, by: u16, from: Option<ClientId>) {
        let Some(hid) = self.houses_id else { return };
        if n as usize >= self.houses_init.len() || !self.dead_houses.insert(n) {
            return;
        }
        say!(self, "house {n} destroyed by {by}");
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded && Some(c.id) != from)
            .map(|c| c.id)
            .collect();
        let out = to
            .into_iter()
            .map(|to| {
                let mut body = n.to_be_bytes().to_vec();
                body.extend_from_slice(&self.relay.local(to, by).to_be_bytes());
                Out::Guaranteed {
                    to,
                    obj: hid | 0x8000,
                    body,
                }
            })
            .collect();
        self.send(out);
        if from.is_some() {
            self.events.push(GameEvent::HouseDead { n, by });
        }
    }

    /// A static or gun destroyed (by the aircraft `by`, global id, 0 for none): we are its
    /// master; everyone is told (`send_DeathCommand`) and the game hears of it.
    fn ground_death(&mut self, id: u16, by: u16) {
        let Some(&kind) = self.ground_kinds.get(&id) else {
            return;
        };
        if self.dead_ground.contains_key(&id) {
            return;
        }
        // A gun's death seed: 1…30000 (`Die`).
        let seed =
            1 + ((self.ms() as u32 ^ (id as u32).wrapping_mul(2_654_435_761)) % 30_000) as i16;
        self.dead_ground.insert(id, seed);
        if kind == UnitKind::Ship {
            let now = self.ms();
            self.ships_sunk.insert(id, now);
        }
        say!(self, "ground object {id} destroyed by {by}");
        let now = self.ms();
        if let Some(b) = self.big_ships.get_mut(&id) {
            // A big ship's death goes out once its sinking is worked out (`big_ships`).
            b.killer = Some((by, now));
            self.events.push(GameEvent::GroundDead { id, by });
            return;
        }
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded)
            .map(|c| c.id)
            .collect();
        let out = to
            .into_iter()
            .map(|to| {
                let by = self.relay.local(to, by);
                let sunk = self.ships_sunk.get(&id).copied();
                let body = match (kind, self.vehicles.get(&id)) {
                    (UnitKind::Ship, _) => {
                        let mut b = vec![68];
                        b.extend((sunk.unwrap_or(0) as i64).to_be_bytes());
                        b.extend(by.to_be_bytes());
                        b
                    }
                    (UnitKind::Vehicle, Some(v)) => {
                        let mut b = vec![68];
                        b.extend(vehicle_pose(&v.0));
                        b.extend(by.to_be_bytes());
                        b
                    }
                    _ => ground_body(68, kind, seed, Some(by)),
                };
                Out::Guaranteed {
                    to,
                    obj: id | 0x8000,
                    body,
                }
            })
            .collect();
        self.send(out);
        self.events.push(GameEvent::GroundDead { id, by });
    }

    /// A user's record from our user to every approved client (`replicateStat`): kind, the
    /// record, the user (global id; ours is `ID_USER`).
    fn tell_stat(&mut self, kind: u8, rec: &UserStat, g: u16) {
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.approved)
            .map(|c| c.id)
            .collect();
        let out = to
            .into_iter()
            .map(|to| {
                let mut body = vec![kind];
                rec.encode(&mut body);
                let r = if g == ID_USER {
                    ID_USER | 0x8000
                } else {
                    self.relay.local(to, g)
                };
                body.extend_from_slice(&r.to_be_bytes());
                Out::Guaranteed {
                    to,
                    obj: ID_USER | 0x8000,
                    body,
                }
            })
            .collect();
        self.send(out);
    }

    /// The scores as the server keeps them, by user name, ours included (`own`).
    pub fn scores(&self) -> Vec<(String, f32)> {
        let mut v: Vec<(String, f32)> = self
            .clients
            .iter()
            .filter_map(|c| Some((c.user.as_ref()?.1.clone(), c.cur.score())))
            .collect();
        v.push((self.name.clone(), self.own_cur.score()));
        v
    }

    /// Our own running score (the host flies too): kept and told to everyone, as the
    /// clients' `7` is.
    pub fn report_score(&mut self, score: f32, state: u8) {
        let mut st = UserStat::default();
        st.set_score(score);
        st.state = state;
        self.own_cur = self.own_stat.clone();
        self.own_cur.inc(&st);
        let rec = self.own_cur.clone();
        self.tell_stat(il2_net::stat::STAT_CUR, &rec, ID_USER);
    }

    fn choose_born(&mut self, i: usize, b: u8) {
        let born = (b != 255).then_some(b);
        if self.clients[i].born == born {
            return;
        }
        self.clients[i].born = born;
        self.clients[i].stay = -1;
        let Some(place) = born.and_then(|b| self.born.get(b as usize)) else {
            return;
        };
        let mut taken: Vec<i32> = self.clients.iter().map(|c| c.stay).collect();
        taken.push(self.own_stay);
        let stay = pick_stay(place, &self.spots, &taken);
        let c = &mut self.clients[i];
        c.stay = stay;
        let Some((user, _)) = c.user else { return };
        let mut body = vec![3, b];
        body.extend_from_slice(&stay.to_be_bytes());
        c.ch.send_guaranteed(user, body);
        say!(
            self,
            "client {} born place {b}: parking spot {stay}",
            self.clients[i].id
        );
    }
}

/// The game's end of an original-protocol game: hosting (`Server`) or joining
/// (`net_client::Client`). References in what it reports and takes follow the protocol's
/// numbering from our side (`relay.md`): our objects by their id with bit 15 set when we
/// send, without it when we receive; the other side's the other way round.
pub trait Link {
    /// Sends and receives; news land in the events.
    fn poll(&mut self);
    fn take_events(&mut self) -> Vec<GameEvent>;
    /// Where our pilot starts (x, y, heading from +x): a parking spot at born place `born`
    /// or at the first of `army`.
    fn own_start(
        &mut self,
        vfs: &il2_vfs::Vfs,
        army: u8,
        born: Option<usize>,
    ) -> Option<(f64, f64, f64)>;
    fn class_of(&self, key: &str) -> Option<i32>;
    fn fly_own(&mut self, class: i32, spawn: il2_net::aircraft::AircraftSpawn);
    /// A client: the server's next mission has arrived after the one we flew ended.
    fn next_ready(&self) -> bool {
        false
    }
    /// A client going on to the server's next mission: its name and text.
    fn take_next(&mut self) -> Option<(String, String)> {
        None
    }
    /// Co-op client: we man cockpit `cockpit` of aircraft `aircraft` (`r01000`) instead of
    /// flying (a `NetGunner`, `docs/network/coop.md`, "Gunners").
    fn fly_gunner(&mut self, _aircraft: &str, _cockpit: u8) {}
    /// Our gunner's update (filtered, from the `NetGunner`).
    fn gunner_update(&mut self, _body: &[u8]) {}
    fn own_update(&mut self, body: &[u8]);
    fn own_message(&mut self, body: &[u8]);
    fn land_own(&mut self);
    /// Our aircraft's id as we name it in references we receive.
    fn own_local(&self) -> u16;
    fn to_aircraft(&mut self, gid: u16, body: &[u8]);
    fn pilot_of(&self, gid: u16) -> Option<String>;
    fn announce(&mut self, key: &str, names: &[&str]);
    fn own_name(&self) -> &str;
    fn say(&mut self, text: &str);
    /// We leave the game.
    fn leave(&mut self) {}
    /// Everyone's scores as last known, by user name (`docs/network/relay.md`, "Statistics").
    fn scores(&self) -> Vec<(String, f32)>;
    /// Our running score, every 20 s (`7` to the server; a host tells everyone itself).
    fn report_score(&mut self, score: f32);
    /// The mission's actor ids, in the actor list's order.
    fn actor_ids(&self) -> Vec<u16>;
    /// We destroyed mission actor `id` (a static or a gun).
    fn ground_death(&mut self, id: u16, kind: UnitKind);
    /// We destroyed mission house `n`.
    fn house_death(&mut self, n: u32);
    /// We destroyed the map's house `n` of block `key`.
    fn map_house_death(&mut self, key: i32, n: u16);
    /// We destroyed a bridge's half.
    fn bridge_death(&mut self, b: u16, seg: u16, half: u8);
    /// Co-op: whether the server plays co-op.
    fn coop(&self) -> bool {
        false
    }
    /// Co-op: asks for a place (a client) or takes it (the server).
    fn coop_request(&mut self, _place: Option<usize>) {}
    /// Co-op: the place we were given, once answered.
    fn coop_place(&self) -> Option<Option<usize>> {
        None
    }
    /// Co-op: we pressed Fly (a client says it is ready; the server starts).
    fn coop_ready(&mut self) {}
    /// Co-op: whether the mission runs (always outside co-op).
    fn coop_running(&self) -> bool {
        true
    }
    /// Co-op: a state update of a mission aircraft (the server).
    fn ai_update(&mut self, _actor: u16, _body: &[u8]) {}
    /// Co-op: news of a mission aircraft to the clients (the server).
    fn ai_message(&mut self, _actor: u16, _body: &[u8]) {}
    /// Co-op: hosts the mission as co-op with these places and ours (the server).
    fn coop_setup(&mut self, _places: Vec<crate::net_coop::CoopPlace>, _own: Option<usize>) {}
    /// Co-op: each pilot, its place and whether it is ready (the server).
    fn coop_lobby(&self) -> Vec<(String, Option<crate::net_coop::CoopPlace>, bool)> {
        Vec::new()
    }
    /// Co-op: milliseconds left to the start, once set (the server).
    fn coop_countdown(&self) -> Option<u64> {
        None
    }
    /// The game has paired the mission's actors; the `[Buildings]` manager is `houses`.
    fn bind_actors(&mut self, _houses: Option<u16>) {}
    /// The shared vehicles' state, every frame (the server sends their moves; `relay.md`,
    /// "Columns").
    fn vehicles(&mut self, _states: &[VehicleState]) {}
    /// The actor ids that are vehicles (a client: their `73` carries a pose).
    fn set_vehicles(&mut self, _ids: &[u16]) {}
    /// The actor ids that are small ships (`ShipGeneric`; `relay.md`, "Ships"): their deaths
    /// are shared.
    fn set_ships(&mut self, _ids: &[u16]) {}
    /// The actor ids that are train wagons (`relay.md`, "Trains"): their deaths are shared.
    fn set_trains(&mut self, _ids: &[u16]) {}
    /// The big ships' state, every frame (the server tells their parts, settling and
    /// sinking; `relay.md`, "Big ships").
    fn big_ships(&mut self, _states: &[(u16, crate::ground::BigShipNet)]) {}
    /// Our damage to big ships' parts for the master (`80`; a client): ship, then part,
    /// damage 0…1, from the right.
    fn ship_damage(&mut self, _id: u16, _parts: &[(usize, f64, bool)]) {}
}

/// A big ship as the server keeps it.
#[derive(Clone, Debug)]
struct BigShip {
    state: crate::ground::BigShipNet,
    sent: Option<crate::ground::BigShipNet>,
    next_parts: u64,
    /// Killed: by whom and when (server ms); and whether its `68` went out.
    killer: Option<(u16, u64)>,
    death_sent: bool,
}

/// A value over `scale` as the big ships' shorts carry it: 0…32767, or −32767…32767 when
/// `signed`.
fn short_of(v: f64, scale: f64, signed: bool) -> [u8; 2] {
    let x = (v / scale).clamp(if signed { -1.0 } else { 0.0 }, 1.0);
    ((x * 32767.0) as i32).clamp(-32767, 32767).to_be_bytes()[2..]
        .try_into()
        .unwrap()
}

/// `master_sendDrown` (`100`): where the ship settles to and in how many seconds.
pub(crate) fn big_drown(b: &crate::ground::BigShipNet, secs: f64) -> Vec<u8> {
    let mut v = vec![100];
    v.extend(short_of(b.b1[0], 1000.0, false));
    v.extend(short_of(b.b1[1], 90.0, true));
    v.extend(short_of(b.b1[2], 90.0, true));
    v.extend(short_of(secs.max(0.0), 1200.0, false));
    v
}

/// `send_bufferized_PartsState` (`83`): the speed it is down to (not in dogfights), then the
/// parts' states.
pub(crate) fn big_parts(b: &crate::ground::BigShipNet, dogfight: bool) -> Vec<u8> {
    let mut v = vec![83];
    if !dogfight {
        v.push(b.speed);
    }
    v.extend(&b.states);
    v
}

/// `send_DeathCommand` (`68`): the time of death, the killer, the settling it ends at and over
/// how long, the sinking's depth (its pitch and roll 0, OpenIL2 keeps none) and how long that
/// takes; to a joiner also how long ago the settling began (ms).
pub(crate) fn big_death(b: &crate::ground::BigShipNet, by: u16, time: u64, join: bool) -> Vec<u8> {
    let mut v = vec![68];
    v.extend((time as i64).to_be_bytes());
    v.extend(by.to_be_bytes());
    v.extend(short_of(b.b1[0], 1000.0, false));
    v.extend(short_of(b.b1[1], 90.0, true));
    v.extend(short_of(b.b1[2], 90.0, true));
    v.extend(short_of(b.t1 - b.t0, 1200.0, false));
    v.extend(short_of(b.sink, 1000.0, false));
    v.extend(short_of(0.0, 90.0, true));
    v.extend(short_of(0.0, 90.0, true));
    v.extend(short_of(b.t_stop - b.t1, 1200.0, false));
    if join {
        v.extend((((b.clock - b.t0) * 1000.0) as i64).to_be_bytes());
    }
    v
}

/// A shared vehicle as the game has it.
#[derive(Clone, Copy, Debug)]
pub struct VehicleState {
    pub id: u16,
    pub tank: bool,
    pub pos: [f64; 3],
    /// Radians, counter-clockwise from +x.
    pub yaw: f64,
    pub vel: [f64; 3],
    pub alive: bool,
}

/// A vehicle's pose (`relay.md`, "Columns"): packed position, yaw, pitch and roll; tanks add
/// their first gun's yaw and pitch (sent as 0).
pub fn vehicle_pose(v: &VehicleState) -> Vec<u8> {
    let mut b = pack_pos(v.pos);
    let deg = v.yaw.to_degrees().rem_euclid(360.0);
    b.extend([(deg * 256.0 / 360.0) as i32 as u8, 0, 0]);
    if v.tank {
        b.extend([0, 0]);
    }
    b
}

/// A position packed in 8 bytes: x and y × 20 (24 bits), z × 10 (16 bits), little-endian.
pub fn pack_pos(p: [f64; 3]) -> Vec<u8> {
    let x = (p[0] * 20.0 + 0.5) as i32;
    let y = (p[1] * 20.0 + 0.5) as i32;
    let z = (p[2] * 10.0 + 0.5) as i32;
    vec![
        x as u8,
        (x >> 8) as u8,
        (x >> 16) as u8,
        y as u8,
        (y >> 8) as u8,
        (y >> 16) as u8,
        z as u8,
        (z >> 8) as u8,
    ]
}

/// The inverse of `pack_pos`.
pub fn unpack_pos(b: &[u8]) -> Option<[f64; 3]> {
    let b = b.get(..8)?;
    let x = b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16;
    let y = b[3] as u32 | (b[4] as u32) << 8 | (b[5] as u32) << 16;
    let z = b[6] as u32 | (b[7] as u32) << 8;
    Some([x as f64 * 0.05, y as f64 * 0.05, z as f64 * 0.1])
}

/// A vehicle's move order (`77`): target, the terrain's normal (z byte below zero), and the ms
/// to get there.
pub fn vehicle_move(dst: [f64; 3], ms: u16) -> Vec<u8> {
    let mut b = vec![77];
    b.extend(pack_pos(dst));
    b.push((-127i8) as u8);
    b.extend(ms.to_be_bytes());
    b
}

/// Reads a move order: target and seconds; `None` for other messages.
pub fn read_vehicle_move(body: &[u8]) -> Option<([f64; 3], f64)> {
    if !matches!(body.first(), Some(77 | 109)) {
        return None;
    }
    let dst = unpack_pos(body.get(1..9)?)?;
    let nz = *body.get(9)? as i8;
    let at = if nz >= 0 { 12 } else { 10 };
    let ms = u16::from_be_bytes(body.get(at..at + 2)?.try_into().ok()?);
    Some((dst, ms as f64 / 1000.0))
}

impl Link for Server {
    fn big_ships(&mut self, states: &[(u16, crate::ground::BigShipNet)]) {
        let now = self.ms();
        let dog = !self.born.is_empty();
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded)
            .map(|c| c.id)
            .collect();
        let mut out = Vec::new();
        for (id, st) in states {
            let b = self.big_ships.entry(*id).or_insert_with(|| BigShip {
                state: st.clone(),
                sent: Some(st.clone()),
                next_parts: 0,
                killer: None,
                death_sent: false,
            });
            b.state = st.clone();
            let sent = b.sent.clone().unwrap_or_else(|| st.clone());
            // The sinking, once worked out (or 2 s after the death at the latest).
            if let Some((by, t)) = b.killer {
                if !b.death_sent && (st.dying && st.t_stop > st.t1 || now >= t + 2000) {
                    b.death_sent = true;
                    for &c in &to {
                        let by = self.relay.local(c, by);
                        out.push(Out::Guaranteed {
                            to: c,
                            obj: id | 0x8000,
                            body: big_death(st, by, t, false),
                        });
                    }
                }
                continue;
            }
            // A new settling (`100`).
            if (st.b1 != sent.b1 || st.t1 != sent.t1) && !st.dying {
                for &c in &to {
                    out.push(Out::Guaranteed {
                        to: c,
                        obj: id | 0x8000,
                        body: big_drown(st, st.t1 - st.clock),
                    });
                }
                let mut s2 = sent.clone();
                s2.b1 = st.b1;
                s2.t1 = st.t1;
                b.sent = Some(s2);
            }
            // The parts and speed (`83`), at most every 0.65–1.1 s.
            let sent = b.sent.clone().unwrap_or_else(|| st.clone());
            if (st.states != sent.states || st.speed != sent.speed) && now >= b.next_parts {
                b.next_parts = now + 650 + (now.wrapping_mul(2_654_435_761) >> 7) % 451;
                for &c in &to {
                    out.push(Out::Guaranteed {
                        to: c,
                        obj: id | 0x8000,
                        body: big_parts(st, dog),
                    });
                }
                let mut s2 = sent;
                s2.states = st.states.clone();
                s2.speed = st.speed;
                b.sent = Some(s2);
            }
        }
        self.send(out);
    }
    fn set_ships(&mut self, ids: &[u16]) {
        for &id in ids {
            self.ground_kinds.insert(id, UnitKind::Ship);
        }
    }
    fn set_trains(&mut self, ids: &[u16]) {
        // Trains have no kind of their own in the actor list: `Unknown` marks them here.
        for &id in ids {
            self.ground_kinds.insert(id, UnitKind::Unknown);
        }
    }
    fn vehicles(&mut self, states: &[VehicleState]) {
        let now = self.ms();
        let to: Vec<ClientId> = self
            .clients
            .iter()
            .filter(|c| c.loaded)
            .map(|c| c.id)
            .collect();
        let mut out = Vec::new();
        for v in states {
            let e = self.vehicles.entry(v.id).or_insert((*v, false, 0));
            e.0 = *v;
            if !v.alive || self.dead_ground.contains_key(&v.id) {
                continue;
            }
            let speed = (v.vel[0] * v.vel[0] + v.vel[1] * v.vel[1]).sqrt();
            let body = if speed > 0.3 {
                if now < e.2 && e.1 {
                    continue;
                }
                e.1 = true;
                e.2 = now + 1000;
                let dst = [
                    v.pos[0] + v.vel[0] * 1.5,
                    v.pos[1] + v.vel[1] * 1.5,
                    v.pos[2],
                ];
                vehicle_move(dst, 1500)
            } else if e.1 {
                e.1 = false;
                vec![83]
            } else {
                continue;
            };
            // Moves carry their time (now); stops don't.
            let time = (body[0] == 77).then_some(0);
            out.push((v.id | 0x8000, time, body));
        }
        for c in self.clients.iter_mut().filter(|c| to.contains(&c.id)) {
            for (obj, time, body) in &out {
                c.ch.send_filtered(*obj, *time, body.clone());
            }
        }
    }
    fn scores(&self) -> Vec<(String, f32)> {
        Server::scores(self)
    }
    fn report_score(&mut self, score: f32) {
        Server::report_score(self, score, 0);
    }
    fn actor_ids(&self) -> Vec<u16> {
        self.mission.actor_ids.clone()
    }
    fn house_death(&mut self, n: u32) {
        let by = if self.own_flying { self.own_gid() } else { 0 };
        Server::house_death(self, n, by, None);
    }
    fn map_house_death(&mut self, key: i32, n: u16) {
        let by = if self.own_flying { self.own_gid() } else { 0 };
        Server::map_house_death(self, key, n, by, ID_USER, None);
    }
    fn coop(&self) -> bool {
        self.coop.is_some()
    }
    fn coop_request(&mut self, place: Option<usize>) {
        if let Some(c) = self.coop.as_mut() {
            c.own = place;
        }
        self.coop_tell_place(ID_USER, place);
    }
    fn coop_place(&self) -> Option<Option<usize>> {
        self.coop.as_ref().map(|c| c.own)
    }
    fn coop_ready(&mut self) {
        self.coop_start();
    }
    fn coop_running(&self) -> bool {
        Server::coop_running(self)
    }
    fn ai_update(&mut self, actor: u16, body: &[u8]) {
        Server::ai_update(self, actor, body)
    }
    fn ai_message(&mut self, actor: u16, body: &[u8]) {
        Server::ai_message(self, actor, body)
    }
    fn coop_setup(&mut self, places: Vec<crate::net_coop::CoopPlace>, own: Option<usize>) {
        self.set_coop(places, own)
    }
    fn coop_lobby(&self) -> Vec<(String, Option<crate::net_coop::CoopPlace>, bool)> {
        Server::coop_lobby(self)
    }
    fn coop_countdown(&self) -> Option<u64> {
        Server::coop_countdown(self)
    }
    fn bridge_death(&mut self, b: u16, seg: u16, half: u8) {
        let by = if self.own_flying { self.own_gid() } else { 0 };
        Server::bridge_death(self, b, seg, half, by, false);
    }
    fn ground_death(&mut self, id: u16, _kind: UnitKind) {
        let by = if self.own_flying { self.own_gid() } else { 0 };
        Server::ground_death(self, id, by);
    }
    fn poll(&mut self) {
        Server::poll(self)
    }
    fn take_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }
    fn own_start(
        &mut self,
        vfs: &il2_vfs::Vfs,
        army: u8,
        born: Option<usize>,
    ) -> Option<(f64, f64, f64)> {
        Server::own_start(self, vfs, army, born)
    }
    fn class_of(&self, key: &str) -> Option<i32> {
        Server::class_of(self, key)
    }
    fn fly_own(&mut self, class: i32, spawn: il2_net::aircraft::AircraftSpawn) {
        Server::fly_own(self, class, spawn)
    }
    fn own_update(&mut self, body: &[u8]) {
        Server::own_update(self, body)
    }
    fn own_message(&mut self, body: &[u8]) {
        Server::own_message(self, body)
    }
    fn land_own(&mut self) {
        Server::land_own(self)
    }
    fn own_local(&self) -> u16 {
        OWN_AIRCRAFT
    }
    fn to_aircraft(&mut self, gid: u16, body: &[u8]) {
        Server::to_aircraft(self, gid, body)
    }
    fn pilot_of(&self, gid: u16) -> Option<String> {
        Server::pilot_of(self, gid)
    }
    fn announce(&mut self, key: &str, names: &[&str]) {
        Server::announce(self, key, names)
    }
    fn own_name(&self) -> &str {
        Server::own_name(self)
    }
    fn say(&mut self, text: &str) {
        Server::say(self, text)
    }
}

/// The game's own pilot (`--host` with a dogfight mission): its start, aircraft and chat.
impl Server {
    /// Where our pilot starts: the nearest free parking spot of born place `born` (its index
    /// in the mission), or else of the first born place of `army` (x, y, heading in radians
    /// from +x), facing along the spot's polyline.
    pub fn own_start(
        &mut self,
        vfs: &il2_vfs::Vfs,
        army: u8,
        born: Option<usize>,
    ) -> Option<(f64, f64, f64)> {
        let b = match born {
            Some(i) => *self.born.get(i)?,
            None => *self.born.iter().find(|b| b.army == army)?,
        };
        let taken: Vec<i32> = self.clients.iter().map(|c| c.stay).collect();
        let stay = pick_stay(&b, &self.spots, &taken);
        let at = spot_start(vfs, &format!("{}/load.ini", self.map()), stay)?;
        self.own_stay = stay;
        Some(at)
    }

    /// The network class id of an aircraft class (`air.A_20C`).
    pub fn class_of(&self, key: &str) -> Option<i32> {
        self.aircraft
            .iter()
            .find(|(_, (_, k))| k == key)
            .map(|(id, _)| *id)
    }

    /// Our pilot's aircraft appears on the clients (`spawn.user` is filled in).
    pub fn fly_own(&mut self, class: i32, mut spawn: il2_net::aircraft::AircraftSpawn) {
        self.land_own();
        spawn.user = ID_USER;
        let spawn_data = spawn.encode();
        let peers = self.peers();
        let out = self.relay.spawn_global(
            OWN,
            OWN_AIRCRAFT,
            class,
            Kind::Aircraft,
            spawn.encode(),
            1,
            &peers,
        );
        self.send(out);
        self.own_flying = true;
        say!(self, "our aircraft flies as {}", self.own_gid());
        say!(self, "  spawn: {}", hex(&spawn_data));
    }

    /// Our aircraft's state update (filtered, `NetUpdate`).
    pub fn own_update(&mut self, body: &[u8]) {
        if self.own_flying {
            let out = self.relay.filtered(OWN, OWN_AIRCRAFT | 0x8000, body);
            self.send(out);
        }
    }

    /// A guaranteed message from our aircraft to the clients.
    pub fn own_message(&mut self, body: &[u8]) {
        if self.own_flying {
            say!(self, "our aircraft says: {}", hex(body));
            let out = self.relay.from_owner(OWN, OWN_AIRCRAFT, body);
            self.send(out);
        }
    }

    /// A guaranteed message from our side to a client's aircraft (`gid`), such as hits, with
    /// references in our numbering (our aircraft is `0x8001`).
    pub fn to_aircraft(&mut self, gid: u16, body: &[u8]) {
        say!(self, "to aircraft {gid}: {}", hex(body));
        let out = self.relay.to_object(OWN, gid, body);
        self.send(out);
    }

    /// The server's name shown to clients (`None`: the host's), and its player limit
    /// (`GUINetNewServer` Max. Players, 2–32; the hosting pilot counts when `host_flies`).
    pub fn set_server(&mut self, name: Option<String>, max_users: usize, host_flies: bool) {
        self.server_name = name.filter(|n| !n.trim().is_empty());
        self.listener.max_users = max_users.clamp(2, 32);
        self.listener.host_flies = host_flies;
    }

    /// Clients must give this password to join (`None`: anyone may).
    pub fn set_password(&mut self, password: Option<String>) {
        self.password = password.filter(|p| !p.is_empty());
    }

    /// A notice's text: its translation with `{0}`, `{1}` filled in (the key itself when the
    /// game has no translation).
    fn translate(&self, key: &str, params: &[String]) -> String {
        let mut t = self
            .texts
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_owned());
        for (i, p) in params.iter().enumerate() {
            t = t.replace(&format!("{{{i}}}"), p);
        }
        t.replace("''", "'")
    }

    /// The name of the user whose object has id `gid` (the server's own user too).
    fn user_name(&self, gid: u16) -> Option<String> {
        if gid == ID_USER {
            return Some(self.name.clone());
        }
        let o = self.relay.get(gid).filter(|o| o.kind == Kind::User)?;
        let c = self.clients.iter().find(|c| c.id == o.owner)?;
        c.user.as_ref().map(|u| u.1.clone())
    }

    /// A notice to everyone, with the names as its parameters (`gore_kill1` and the like).
    pub fn announce(&mut self, key: &str, names: &[&str]) {
        self.notice(key, names);
    }

    /// Our pilot's name.
    pub fn own_name(&self) -> &str {
        &self.name
    }

    /// The name of the pilot flying aircraft `gid`.
    pub fn pilot_of(&self, gid: u16) -> Option<String> {
        let o = self.relay.get(gid)?;
        let c = self.clients.iter().find(|c| c.id == o.owner)?;
        c.user.as_ref().map(|u| u.1.clone())
    }

    /// Our aircraft is gone (refly, quit).
    pub fn land_own(&mut self) {
        if self.own_flying {
            let peers = self.peers();
            let out = self.relay.destroy(OWN, OWN_AIRCRAFT, &peers);
            self.send(out);
            self.own_flying = false;
        }
    }

    /// The id the clients know our aircraft by (`0`: not flying).
    pub fn own_gid(&self) -> u16 {
        self.relay.find(OWN, OWN_AIRCRAFT).map_or(0, |o| o.gid)
    }

    /// A chat line from our pilot to everyone.
    pub fn say(&mut self, text: &str) {
        say!(self, "chat: {}: {text}", self.name);
        let mut body = vec![0u8];
        let t = &text.as_bytes()[..text.len().min(80)];
        body.push(t.len() as u8);
        body.extend_from_slice(t);
        body.extend_from_slice(&(ID_USER | 0x8000).to_be_bytes());
        for c in self.clients.iter_mut().filter(|c| c.approved) {
            c.ch.send_guaranteed(ID_CHAT | 0x8000, body.clone());
        }
    }

    /// The mission's map directory (`maps/...`, without `load.ini`).
    pub fn map(&self) -> String {
        let m = self
            .mission
            .file
            .section("MAIN")
            .and_then(|l| l.iter().find(|(k, _)| k == "MAP"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let dir = m.rsplit_once('/').map_or("", |(d, _)| d);
        format!("maps/{dir}")
    }
}

/// The actor id list for a mission (`net_actors`).
fn actor_ids(
    vfs: &il2_vfs::Vfs,
    fms: &il2_data::FlightModels,
    text: &str,
) -> (Vec<u16>, Vec<crate::net_actors::Entry>) {
    let m = il2_formats::mission::Mission::parse(text.as_bytes());
    let map = format!("maps/{}", m.map);
    let Ok(mut field) = crate::world::load_heights(vfs, &map) else {
        return (Vec::new(), Vec::new());
    };
    let mut loader = il2_render::scene::Loader::new(vfs);
    if let Ok(t) = loader.load_terrain(&map) {
        crate::world::set_water(&mut field, &t.types, &t.water);
    }
    let g = crate::ground::Ground::from_mission(vfs, fms, &m, &field, "summer");
    let kinds: Vec<_> = g.actors.iter().map(|a| a.0).collect();
    let plan = crate::net_actors::plan(vfs, text, &kinds, &|x, y| field.is_water(x, y));
    if std::env::var_os("IL2_PLAN").is_some() {
        eprintln!("plan (server): {:?}", crate::net_actors::summary(&plan));
    }
    let ids = crate::net_actors::ids(&plan, ID_ACTORS);
    let count = |e: crate::net_actors::Entry| plan.iter().filter(|&&x| x == e).count();
    eprintln!(
        "mission actors: {} bridges, {} airfields",
        count(crate::net_actors::Entry::Bridge),
        count(crate::net_actors::Entry::Airport)
    );
    eprintln!("mission actors: {}", ids.len());
    (ids, plan)
}

/// `--serve`: runs the server until interrupted.
#[allow(clippy::too_many_arguments)]
pub fn run(
    vfs: &il2_vfs::Vfs,
    fms: &il2_data::FlightModels,
    port: u16,
    mission: &str,
    password: Option<String>,
    server_name: Option<String>,
    max_players: usize,
    cycle: &[String],
    cycle_time: f64,
) -> ! {
    let mut s = match Server::open(vfs, fms, port, mission, "OpenIL2") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("server: {e}");
            std::process::exit(1)
        }
    };
    s.set_password(password);
    s.set_server(server_name, max_players, false);
    println!("serving {mission} on UDP port {port}");
    // A mission cycle: each mission runs `cycle_time` seconds, then the next (round).
    let list: Vec<String> = std::iter::once(mission.to_owned())
        .chain(cycle.iter().cloned())
        .collect();
    let mut k = 0;
    let mut since = Instant::now();
    loop {
        s.poll();
        if list.len() > 1 && cycle_time > 0.0 && since.elapsed().as_secs_f64() >= cycle_time {
            k = (k + 1) % list.len();
            let next = list[k].trim_start_matches("Missions/");
            if let Err(e) = s.next_mission(vfs, fms, next) {
                eprintln!("server: {e}");
            }
            since = Instant::now();
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn born_place_aircraft() {
        let f = SectFile::parse(
            "[BornPlace]\n  1 1000 10 20\n  2 1500 30 40\n[BornPlace1]\n  Bf-109E-4 2 default\n  + SC250\n  Bf-109F-2\n",
        );
        assert_eq!(born_places(&f).len(), 2);
        assert!(born_aircraft(&f, 0).is_empty());
        assert_eq!(born_aircraft(&f, 1), ["Bf-109E-4", "Bf-109F-2"]);
    }

    #[test]
    fn file_requests_are_not_found() {
        // A request's begin, then its name ("N"), as the original client sends them.
        assert_eq!(
            file_request_answer(&[0x10, 0, 0, 1, 0xdc, 0, 0x28, 0, 0xfe, 1, 0x2d]),
            None
        );
        assert_eq!(
            file_request_answer(&[0x20, 0, 0, 3, 0x4e, 0]),
            Some(vec![0x40, 0, 0, 2])
        );
    }

    #[test]
    fn message_tables_parse() {
        let t = properties("# c\nuser_joins      {0} joins the game.\nk=v w\n\ngore_kill5 {0} brings down {1}''s plane.\n");
        assert_eq!(t["user_joins"], "{0} joins the game.");
        assert_eq!(t["k"], "v w");
        assert_eq!(t.len(), 3);
    }

    #[test]
    fn born_places_take_defaults_and_clamps() {
        let f = SectFile::parse("[BornPlace]\n  1 3000 12000 13000 1\n  20 100 5.5 9\n");
        assert_eq!(
            born_places(&f),
            vec![
                BornPlace {
                    army: 1,
                    r: 3000.0,
                    x: 12000.0,
                    y: 13000.0
                },
                BornPlace {
                    army: 16,
                    r: 500.0,
                    x: 0.0,
                    y: 9.0
                },
            ]
        );
    }

    #[test]
    fn vehicle_messages() {
        // Position packing: x, y in 5 cm steps, z in 10 cm steps.
        let p = [123456.78, 98765.43, 210.3];
        let q = unpack_pos(&pack_pos(p)).unwrap();
        for k in 0..3 {
            assert!((p[k] - q[k]).abs() <= 0.1, "{p:?} {q:?}");
        }
        // A move order: target, "use the terrain's normal", 1.5 s.
        let m = vehicle_move(p, 1500);
        assert_eq!(m.len(), 12);
        let (dst, secs) = read_vehicle_move(&m).unwrap();
        assert!((dst[0] - p[0]).abs() < 0.1 && (secs - 1.5).abs() < 1e-9);
        // With a normal (z ≥ 0): x and y follow before the time.
        let mut n = m[..10].to_vec();
        n[9] = 127;
        n.extend([0, 0]);
        n.extend(2000u16.to_be_bytes());
        assert_eq!(read_vehicle_move(&n).unwrap().1, 2.0);
        // Poses: a car's is 11 bytes, a tank's 13; yaw 90° is 64.
        let v = VehicleState {
            id: 1,
            tank: false,
            pos: p,
            yaw: std::f64::consts::FRAC_PI_2,
            vel: [0.0; 3],
            alive: true,
        };
        assert_eq!(vehicle_pose(&v).len(), 11);
        assert_eq!(vehicle_pose(&v)[8], 64);
        assert_eq!(vehicle_pose(&VehicleState { tank: true, ..v }).len(), 13);
    }

    #[test]
    fn gunner_messages_decode() {
        // Yaw 0 (32500), pitch 10 degrees (16000 + 444) with the trigger, the multi switch.
        let p = 16000 + (10.0f64 * 32000.0 / 360.0).round() as u16;
        let mut b = 32500u16.to_be_bytes().to_vec();
        b.extend_from_slice(&(p | 0x8000).to_be_bytes());
        b.push(0);
        let (yaw, pitch, fire) = gunner_aim(&b).unwrap();
        assert!(yaw.abs() < 0.01 && (pitch - 10.0).abs() < 0.02 && fire);
        // The spawn: the aircraft's name, the cockpit (the user's reference trails).
        let mut s = vec![6];
        s.extend_from_slice(b"r01001");
        s.extend_from_slice(&[1, 0x80, 0x02]);
        assert_eq!(gunner_spawn(&s), Some(("r01001".to_owned(), 1)));
    }

    #[test]
    fn aircraft_class_ids() {
        // Observed in an original client's spawn.
        assert_eq!(
            class_id("com.maddox.il2.objects.air.A_20C") as u32,
            0x43002fc2
        );
    }

    #[test]
    fn nearest_free_spot_in_range() {
        let b = BornPlace {
            army: 1,
            r: 1000.0,
            x: 0.0,
            y: 0.0,
        };
        let spots = [[900.0, 0.0], [100.0, 0.0], [2000.0, 0.0], [100.0, 0.0]];
        assert_eq!(pick_stay(&b, &spots, &[]), 3);
        assert_eq!(pick_stay(&b, &spots, &[3]), 1);
        assert_eq!(pick_stay(&b, &spots, &[1, 3]), 0);
        assert_eq!(pick_stay(&b, &spots, &[0, 1, 3]), -1);
    }
}
