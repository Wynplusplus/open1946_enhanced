//! Multiplayer (`docs/behavior/multiplayer.md`), OpenIL2's own protocol over UDP: a host relays
//! the pilots' states, rounds and damage; every machine flies its own aircraft.

use crate::airframe::Airframe;
use crate::track::{self, AircraftState, BulletSpawn, OrdnanceSpawn, R, W};
use crate::world::{self, AircraftAssets};
use glam::{DMat4, DVec3};
use il2_fm::Sim;
use il2_render::{GpuMesh, MeshData, Renderer};
use il2_vfs::Vfs;
use std::collections::{HashMap, VecDeque};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// First hit-target id of remote aircraft (`hitbox::Target::id`).
pub const ID_BASE: usize = 3_000_000;

const HELLO: u8 = 1;
const WELCOME: u8 = 2;
const PEER: u8 = 3;
const STATE: u8 = 4;
const DAMAGE: u8 = 5;
const FIRE: u8 = 6;
const BYE: u8 = 7;
const CHAT: u8 = 8;
/// Co-op: the host's AI aircraft states.
const COOP_STATES: u8 = 9;
/// Co-op: damage a client did to one of the host's AI aircraft.
const AI_DAMAGE: u8 = 10;
/// Co-op: a kill credited to a client (host → that client).
const CREDIT: u8 = 11;
/// Co-op: a ground unit destroyed (a client's kill → host; host → all).
const GROUND_DEAD: u8 = 12;
/// The co-op lobby: a pilot's menu asks for the places (anyone → host), and the answer.
const LOBBY_Q: u8 = 13;
const LOBBY: u8 = 14;
/// A pilot's score and ping, every 2 s: each → host → others (the in-flight statistics).
const STAT: u8 = 15;
/// A ping (sender's clock) and its echo: client → host → that client.
const PING: u8 = 16;
const PONG: u8 = 17;
/// Bombs and rockets released: the releasing pilot, then each as it left its rack.
const ORDNANCE: u8 = 18;

/// The lobby question.
pub fn lobby_request() -> Vec<u8> {
    vec![LOBBY_Q]
}

/// Reads a lobby answer: the places with their pilots, and the mission (empty when the host
/// does not say).
pub fn parse_lobby(data: &[u8]) -> Option<(Vec<LobbyPlace>, String)> {
    if data.first() != Some(&LOBBY) {
        return None;
    }
    let mut r = R { d: data, p: 1 };
    let n = r.u16()?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(LobbyPlace {
            place: Place {
                wing: r.str()?,
                slot: r.u8()? as usize,
                class: r.str()?,
                army: r.u8()?,
            },
            pilot: r.str()?,
        });
    }
    let mission = r.str().unwrap_or_default();
    Some((out, mission))
}

fn lobby_answer(list: &[LobbyPlace], mission: &str) -> Vec<u8> {
    packet(LOBBY, |w| {
        w.u16(list.len());
        for l in list {
            w.str(&l.place.wing);
            w.u8(l.place.slot as u8);
            w.str(&l.place.class);
            w.u8(l.place.army);
            w.str(&l.pilot);
        }
        w.str(mission);
    })
}

/// The reason our own protocol's host gives the original's connect: joiners then use ours.
pub const OWN_PROTOCOL: &str = "openil2 own protocol";

/// A co-op game (`docs/network/coop.md`): the host flies the mission's AI, the pilots fly
/// places of the player's flight.
#[derive(Default)]
struct Coop {
    /// Host: the places pilots may take (`GUINetAircraft`), the host's own among them.
    list: Vec<Place>,
    /// Host: the host's place (index into `list`).
    host_place: usize,
    /// Client: the host's AI states as they came (arrival time).
    frames: VecDeque<(f64, Vec<AircraftState>)>,
    next_send: f64,
    /// Host: every pilot's place (index into `list`), the host's included.
    taken: HashMap<u32, usize>,
}

/// A place a co-op pilot can fly: an aircraft of a flight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub wing: String,
    pub slot: usize,
    pub class: String,
    pub army: u8,
}

/// A place as the lobby lists it, with the pilot who has it (empty when free).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LobbyPlace {
    pub place: Place,
    pub pilot: String,
}

/// Seconds between state packets, and how far behind real time remote aircraft are shown.
const DELAY: f64 = 0.1;

pub struct Remote {
    pub id: u32,
    pub name: String,
    pub army: u8,
    /// Its aircraft class (`air.A_20C`).
    pub class: String,
    pub assets: AircraftAssets,
    mesh: Option<MeshData>,
    gpu: Option<GpuMesh>,
    states: VecDeque<(f64, AircraftState)>,
    /// Pose holder for drawing, hit tests and damage.
    pub sim: Sim,
    pub airframe: Airframe,
    /// Shown time of the last update (propeller turning).
    shown_at: f64,
}

enum Role {
    Host {
        clients: Vec<(u32, SocketAddr)>,
        options: Vec<String>,
        next_id: u32,
    },
    Client {
        server: SocketAddr,
    },
    /// Hosting a dogfight mission over the original game's protocol (`net_server`).
    Original(Box<Original>),
}

/// Our side of an original-protocol game.
struct Original {
    server: Box<dyn crate::net_server::Link>,
    army: u8,
    /// Our aircraft's class (`air.A_20C`) and loadout.
    key: String,
    loadout: String,
    /// Our aircraft's network name (regiment, squadron, `0`, number), if chosen.
    net_name: Option<String>,
    spawned: bool,
    /// Sending period and the next send time for the original's updates.
    next_update: f64,
    /// Triggers held since the last update (from the rounds we fired).
    firing: bool,
    /// The aircraft that hit us last (its id in the relay; 0 none).
    damager: u16,
    /// Our intact parts at the last look, to report the ones torn off since.
    ops: Option<u64>,
    /// Our death has been reported.
    dead: bool,
    /// Our systems' states at the last look (engines, tanks, oil, crew), to report changes.
    systems: Option<[Vec<u8>; 4]>,
    /// Tests (`IL2_NET_HIT=part`): client aircraft and when to hit them.
    test_hits: Vec<(u16, f64)>,
    /// We host: the master of the mission's actors.
    master: bool,
    /// The mission's statics and guns: ground unit (column, unit) ↔ actor id.
    ground: HashMap<(usize, usize), (u16, il2_formats::ntrk_play::UnitKind)>,
    ground_rev: HashMap<u16, (usize, usize)>,
    /// Co-op: the mission's aircraft (actor id, name `r01000`), in the actor list's order;
    /// those paired with the game's AI aircraft (actor id ↔ 1 + AI index).
    wing_ids: Vec<(u16, String)>,
    ai_of: HashMap<u16, u32>,
    actor_of: HashMap<u32, u16>,
    /// Co-op client: the server's AI aircraft as last told, and whether news came since.
    latest: HashMap<u32, AircraftState>,
    fresh: bool,
    next_ai: f64,
    /// Co-op: our aircraft's name (`r01000`; its spawn is a co-op one), and whether we said
    /// we are ready.
    coop_name: Option<String>,
    ready_sent: bool,
    /// Co-op: we man a gun (the aircraft's name, the cockpit) instead of flying; the aim we
    /// last gave (yaw, pitch, trigger); whether the aircraft was told (`12`, `13`).
    gunner: Option<(String, usize)>,
    gunner_aim: (f32, f32, bool),
    gunner_told: bool,
    /// Co-op: the pilots' aircraft by name (`r01000`).
    craft_of: HashMap<String, u16>,
    /// Our `13`'s rounds (`set_gunner_rounds`).
    gunner_rounds: Vec<i16>,
    /// Co-op host: the AI aircraft's intact parts and death as last told (by actor id).
    ai_told: HashMap<u16, (u64, bool)>,
    /// Our spawn's weapon states (`getWeaponsBitStates`: a bit per weapon of the loadout, set
    /// while it has rounds), which receivers read after the propeller byte.
    weapon_bits: Vec<u8>,
}

/// The type bit for messages to an aircraft's owner (`docs/network/relay.md`).
const TO_OWNER: u8 = 0x80;

/// Seconds between our updates over the original protocol (its pilots send about 60 a second).
const ORIGINAL_STEP: f64 = 1.0 / 30.0;

/// What arrived for the game to act on.
pub enum Event {
    /// Damage to our own aircraft.
    Damage(String, usize),
    /// A change to our aircraft's systems (original protocol): code and two values
    /// (`apply_state_change`).
    State(u8, u8, u8),
    /// Rounds another pilot fired (for show).
    Fire(Vec<BulletSpawn>),
    /// Bombs and rockets another pilot released.
    Ordnance(Vec<OrdnanceSpawn>),
    Message(String),
    /// Co-op host: pilot `id` took place `slot` of flight `wing`.
    CoopJoined(u32, String, usize),
    /// A pilot left.
    Left(u32),
    /// Co-op host: client `from` damaged AI aircraft `n` (chunk, levels).
    AiDamage(u32, usize, String, u8),
    /// Co-op client: the host credits us with (a share of) AI aircraft `n` destroyed.
    Credit(Credit),
    /// Co-op: ground unit (column, unit) destroyed, by pilot `from` (0 the host's side).
    GroundDead(u32, usize, usize),
    /// Over the original protocol: a big ship's news from the master (column, unit, the
    /// message; `Ground::ship_message`).
    ShipMessage(usize, usize, Vec<u8>),
    /// Over the original protocol, as master: pilot `from` damaged part `part` of big ship
    /// (column, unit) by `dmg`, from the right or not.
    ShipDamage(u32, usize, usize, usize, f64, bool),
    /// Over the original protocol: the server orders vehicle (column, unit) to `dst` (x, y),
    /// arriving in the seconds given (0: stop).
    VehicleMove(usize, usize, glam::DVec2, f64),
    /// Mission house `n` destroyed elsewhere (original protocol).
    HouseDead(u32),
    /// Co-op client over the original protocol: the server's AI aircraft `n` lost a part, or
    /// died (killer as a remote id, 0 none).
    AiCut(usize, usize),
    AiDead(usize, u32),
    /// The map's house `n` of block `key` destroyed elsewhere; a block's destruction bytes.
    MapHouseDead(u32, usize),
    MapHouses(u32, Vec<u8>),
    /// A bridge's half destroyed elsewhere (bridge, segment, half); a bridge's state bytes.
    BridgeDead(usize, usize, usize),
    Bridge(usize, Vec<u8>),
    /// Co-op host over the original protocol: a remote pilot took the gun of cockpit `cockpit`
    /// of AI aircraft `plane` (gunner id), or gave it back to the AI (`None`).
    AiManned {
        plane: usize,
        cockpit: usize,
        gunner: Option<u32>,
        /// With Limited Ammunition, the rounds left in each gun of the cockpit's trigger
        /// group (-1 unlimited); empty without.
        rounds: Vec<i16>,
    },
    /// A remote pilot took the gun of cockpit `cockpit` of our own aircraft (gunner id), or
    /// gave it back (`None`; `13` to our aircraft, `docs/network/coop.md`, "Gunners").
    OwnManned {
        cockpit: usize,
        gunner: Option<u32>,
        rounds: Vec<i16>,
    },
    /// A remote gunner's aim (degrees, yaw right positive) and trigger.
    GunnerAim(u32, f32, f32, bool),
    /// A remote gunner left its gun.
    GunnerGone(u32),
}

/// A kill the host credits to a client pilot (`Tally::credit` as the client sees it).
#[derive(Clone, Debug, PartialEq)]
pub struct Credit {
    /// The AI aircraft (index), to take each credit once.
    pub n: usize,
    pub entry: (i32, f64, f64),
    pub enemy: bool,
    /// The client made the kill (else someone else did and it assisted).
    pub killer: bool,
    /// 0 no assister, 1 the client, 2 someone else.
    pub assist: u8,
    /// The victim's regiment branch.
    pub branch: String,
}

pub struct Net {
    /// Co-op client: the AI aircraft the host credited to us already.
    credited: std::collections::HashSet<u32>,
    socket: Option<UdpSocket>,
    role: Role,
    pub id: u32,
    pub name: String,
    pub remotes: Vec<Remote>,
    start: Instant,
    next_send: f64,
    /// Seconds between state packets (Setup's Network speed).
    send_step: f64,
    last_bullet: u64,
    pending_fire: Vec<BulletSpawn>,
    /// Our bombs and rockets not yet sent.
    pending_ordnance: Vec<OrdnanceSpawn>,
    peers_info: HashMap<u32, (String, String, u8)>,
    coop: Option<Coop>,
    /// Every pilot's score and ping (ms) as last told, ours included; when ours is next told.
    pub stats: HashMap<u32, (f64, u16)>,
    next_stat: f64,
}

fn packet(kind: u8, f: impl FnOnce(&mut W)) -> Vec<u8> {
    let mut buf = vec![kind];
    f(&mut W(&mut buf));
    buf
}

impl Net {
    /// Tells everyone our score every 2 s (with our last ping to the host), and pings the host.
    pub fn send_stat(&mut self, score: f64) {
        let now = self.now();
        if now < self.next_stat {
            return;
        }
        // The original protocol: our score every 20 s, everyone's as the server tells them.
        if let Role::Original(o) = &mut self.role {
            self.next_stat = now + 20.0;
            o.server.report_score(score as f32);
            let scores = o.server.scores();
            for (name, sc) in scores {
                let id = if name == self.name {
                    Some(self.id)
                } else {
                    self.remotes.iter().find(|r| r.name == name).map(|r| r.id)
                };
                if let Some(id) = id {
                    let ping = self.stats.get(&id).map_or(0, |s| s.1);
                    self.stats.insert(id, (sc as f64, ping));
                }
            }
            self.stats.entry(self.id).or_insert((score, 0)).0 = score;
            return;
        }
        self.next_stat = now + 2.0;
        let ping = self.stats.get(&self.id).map_or(0, |s| s.1);
        self.stats.insert(self.id, (score, ping));
        let p = packet(STAT, |w| {
            w.u32(self.id);
            w.f64(score);
            w.u16(ping as usize);
        });
        self.send(&p, None);
        if matches!(self.role, Role::Client { .. }) {
            self.send(&packet(PING, |w| w.f64(now)), None);
        }
    }

    /// Hosts a game on `port`; `options` set the flight up on the clients (map or mission, time).
    pub fn host(port: u16, name: &str, options: Vec<String>) -> std::io::Result<Net> {
        let socket = UdpSocket::bind(("0.0.0.0", port))?;
        socket.set_nonblocking(true)?;
        eprintln!("net: hosting on port {port}");
        Ok(Net {
            credited: Default::default(),
            socket: Some(socket),
            role: Role::Host {
                clients: Vec::new(),
                options,
                next_id: 2,
            },
            id: 1,
            name: name.to_owned(),
            remotes: Vec::new(),
            start: Instant::now(),
            next_send: 0.0,
            send_step: crate::setup::Setup::load(&crate::menu::data_dir()).net_send_step(),
            last_bullet: 0,
            pending_fire: Vec::new(),
            pending_ordnance: Vec::new(),
            peers_info: HashMap::new(),
            coop: None,
            stats: HashMap::new(),
            next_stat: 0.0,
        })
    }

    /// Joins a host; returns the connection and the options the host's flight uses.
    pub fn join(
        server: &str,
        name: &str,
        class: &str,
        army: u8,
        place: Option<(&str, usize)>,
    ) -> Result<(Net, Vec<String>), String> {
        let server: SocketAddr = std::net::ToSocketAddrs::to_socket_addrs(server)
            .map_err(|e| e.to_string())?
            .next()
            .ok_or("no address")?;
        let socket = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(Duration::from_millis(500)))
            .map_err(|e| e.to_string())?;
        let hello = packet(HELLO, |w| {
            w.str(name);
            w.str(class);
            w.u8(army);
            if let Some((wing, k)) = place {
                w.str(wing);
                w.u8(k as u8);
            }
        });
        let mut buf = [0u8; 4096];
        for _ in 0..20 {
            socket.send_to(&hello, server).map_err(|e| e.to_string())?;
            if let Ok((n, from)) = socket.recv_from(&mut buf) {
                if from == server && n > 0 && buf[0] == WELCOME {
                    let mut r = R { d: &buf[..n], p: 1 };
                    let id = r.u32().ok_or("bad welcome")?;
                    let k = r.u16().ok_or("bad welcome")?;
                    let options = (0..k)
                        .map(|_| r.str())
                        .collect::<Option<Vec<_>>>()
                        .ok_or("bad welcome")?;
                    socket.set_nonblocking(true).map_err(|e| e.to_string())?;
                    eprintln!("net: joined {server} as pilot {id}");
                    let net = Net {
                        credited: Default::default(),
                        socket: Some(socket),
                        role: Role::Client { server },
                        id,
                        name: name.to_owned(),
                        remotes: Vec::new(),
                        start: Instant::now(),
                        next_send: 0.0,
                        send_step: crate::setup::Setup::load(&crate::menu::data_dir())
                            .net_send_step(),
                        last_bullet: 0,
                        pending_fire: Vec::new(),
                        pending_ordnance: Vec::new(),
                        peers_info: HashMap::new(),
                        coop: None,
                        stats: HashMap::new(),
                        next_stat: 0.0,
                    };
                    return Ok((net, options));
                }
            }
        }
        Err(format!("no answer from {server}"))
    }

    /// Hosts the dogfight mission `mission` (under `Missions/`) over the original game's
    /// protocol: original clients and OpenIL2 pilots join it alike.
    #[allow(clippy::too_many_arguments)]
    pub fn host_original(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        port: u16,
        mission: &str,
        name: &str,
        army: u8,
        key: &str,
        loadout: &str,
        password: Option<&str>,
        server_name: Option<&str>,
        max_players: usize,
    ) -> Result<Net, String> {
        let mut server = crate::net_server::Server::open(vfs, fms, port, mission, name)?;
        server.log = std::env::var_os("IL2_NET_LOG").is_some();
        server.set_password(password.map(str::to_owned));
        server.set_server(server_name.map(str::to_owned), max_players, true);
        eprintln!("net: hosting {mission} on port {port} (original protocol)");
        let mut n = Net::original(Box::new(server), name, army, key, loadout);
        if let Role::Original(o) = &mut n.role {
            o.master = true;
            o.weapon_bits = weapon_bits(vfs, fms, key, loadout);
        }
        Ok(n)
    }

    /// Joins an original-protocol game at `addr` (an original game's server, or OpenIL2
    /// hosting a dogfight). Returns the connection and the received mission, saved to a file.
    #[allow(clippy::too_many_arguments)]
    pub fn join_original(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        addr: &str,
        name: &str,
        army: u8,
        key: &str,
        loadout: &str,
        password: Option<&str>,
    ) -> Result<(Net, std::path::PathBuf), String> {
        let log = std::env::var_os("IL2_NET_LOG").is_some();
        let client = crate::net_client::Client::join(vfs, fms, addr, name, password, log)?;
        let path = save_mission(&client.mission_name, &client.mission_text())?;
        eprintln!(
            "net: joined {addr}, mission {} (original protocol)",
            client.mission_name
        );
        let mut n = Net::original(Box::new(client), name, army, key, loadout);
        if let Role::Original(o) = &mut n.role {
            o.weapon_bits = weapon_bits(vfs, fms, key, loadout);
        }
        Ok((n, path))
    }

    /// A client over the original protocol: the server has gone on to its next mission and
    /// we have it (the game is then set up anew, `docs/network/original-server.md`).
    pub fn next_mission_ready(&self) -> bool {
        matches!(&self.role, Role::Original(o) if o.server.next_ready())
    }

    /// Goes on to the server's next mission on the same connection: a fresh `Net` for it
    /// (our pilot, side and aircraft as before) and the mission's file.
    pub fn into_next(
        self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
    ) -> Option<(Net, std::path::PathBuf)> {
        let Role::Original(mut o) = self.role else {
            return None;
        };
        let (name, text) = o.server.take_next()?;
        let path = save_mission(&name, &text).ok()?;
        eprintln!("net: the server's next mission: {name}");
        let mut n = Net::original(o.server, &self.name, o.army, &o.key, &o.loadout);
        if let Role::Original(p) = &mut n.role {
            p.weapon_bits = weapon_bits(vfs, fms, &o.key, &o.loadout);
            p.net_name = o.net_name.take();
        }
        Some((n, path))
    }

    /// The network name our aircraft takes over the original protocol (the dogfight arming
    /// screen's regiment, squadron and number). Names that do not parse keep the default.
    pub fn set_net_name(&mut self, name: &str) {
        if let Role::Original(o) = &mut self.role {
            if valid_net_name(name) {
                o.net_name = Some(name.to_owned());
            }
        }
    }

    fn original(
        server: Box<dyn crate::net_server::Link>,
        name: &str,
        army: u8,
        key: &str,
        loadout: &str,
    ) -> Net {
        Net {
            credited: Default::default(),
            socket: None,
            role: Role::Original(Box::new(Original {
                server,
                army,
                key: key.to_owned(),
                loadout: loadout.to_owned(),
                net_name: None,
                spawned: false,
                next_update: 0.0,
                firing: false,
                damager: 0,
                ops: None,
                dead: false,
                test_hits: Vec::new(),
                master: false,
                ground: HashMap::new(),
                ground_rev: HashMap::new(),
                systems: None,
                wing_ids: Vec::new(),
                ai_of: HashMap::new(),
                actor_of: HashMap::new(),
                latest: HashMap::new(),
                fresh: false,
                next_ai: 0.0,
                coop_name: None,
                ready_sent: false,
                gunner: None,
                gunner_aim: (0.0, 0.0, false),
                gunner_told: false,
                craft_of: HashMap::new(),
                gunner_rounds: Vec::new(),
                ai_told: HashMap::new(),
                weapon_bits: Vec::new(),
            })),
            id: 0,
            name: name.to_owned(),
            remotes: Vec::new(),
            start: Instant::now(),
            next_send: 0.0,
            send_step: crate::setup::Setup::load(&crate::menu::data_dir()).net_send_step(),
            last_bullet: 0,
            pending_fire: Vec::new(),
            pending_ordnance: Vec::new(),
            peers_info: HashMap::new(),
            coop: None,
            stats: HashMap::new(),
            next_stat: 0.0,
        }
    }

    /// Our pilot name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// We fly a new aircraft: the old one leaves the game, the new one joins with our next
    /// update.
    pub fn fly_again(&mut self) {
        if let Role::Original(o) = &mut self.role {
            o.server.land_own();
            o.spawned = false;
            o.dead = false;
            o.damager = 0;
            o.ops = None;
            o.systems = None;
        }
    }

    /// Where our pilot starts in an original-protocol dogfight: a parking spot at our army's
    /// born place (x, y, heading).
    pub fn own_start(&mut self, vfs: &Vfs, born: Option<usize>) -> Option<(f64, f64, f64)> {
        match &mut self.role {
            Role::Original(o) => {
                let army = o.army;
                o.server.own_start(vfs, army, born)
            }
            _ => None,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Sends to the host, or (as host) to every client except `except`.
    fn send(&self, data: &[u8], except: Option<SocketAddr>) {
        let Some(socket) = &self.socket else { return };
        match &self.role {
            Role::Client { server } => {
                let _ = socket.send_to(data, server);
            }
            Role::Host { clients, .. } => {
                for (_, a) in clients {
                    if Some(*a) != except {
                        let _ = socket.send_to(data, a);
                    }
                }
            }
            Role::Original(_) => {}
        }
    }

    /// Receives everything waiting; loads the models of new pilots.
    pub fn poll(
        &mut self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        field: &il2_formats::map::HeightField,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let mut buf = [0u8; 65536];
        let now = self.now();
        self.poll_original(vfs, fms, field, now, &mut events);
        while let Some(Ok((n, from))) = self.socket.as_ref().map(|s| s.recv_from(&mut buf)) {
            let data = buf[..n].to_vec();
            if data.is_empty() {
                continue;
            }
            // The original protocol's questions (`docs/network/coop.md`): a connect is refused
            // with our protocol's name, so that OpenIL2 pilots join the other way; the LAN
            // search is answered.
            if let (Role::Host { clients, .. }, Some(oob)) =
                (&self.role, il2_net::Oob::decode(&data))
            {
                let reply = match oob {
                    il2_net::Oob::Connect {
                        client_id, stamp, ..
                    } => Some(il2_net::Oob::Reject {
                        client_id,
                        stamp: Some(stamp),
                        reason: OWN_PROTOCOL.into(),
                    }),
                    il2_net::Oob::RequestInfo { token } => {
                        Some(il2_net::Oob::AnswerInfo(il2_net::ServerInfo {
                            token,
                            version: il2_net::VERSION.into(),
                            master: true,
                            kind: 0,
                            protected: false,
                            dedicated: false,
                            coop: self.coop.is_some(),
                            playing: true,
                            max_channels: 32,
                            channels: clients.len() as i32,
                            max_users: 32,
                            users: 1 + clients.len() as i32,
                            name: self.name.clone(),
                        }))
                    }
                    _ => None,
                };
                if let (Some(r), Some(sock)) = (reply, &self.socket) {
                    let _ = sock.send_to(&r.encode(), from);
                }
                continue;
            }
            if data[0] == LOBBY_Q {
                if matches!(self.role, Role::Host { .. }) && self.coop.is_some() {
                    let mission = match &self.role {
                        Role::Host { options, .. } => options
                            .iter()
                            .position(|o| o == "--mission")
                            .and_then(|k| options.get(k + 1))
                            .cloned()
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    let a = lobby_answer(&self.lobby(), &mission);
                    if let Some(s) = &self.socket {
                        let _ = s.send_to(&a, from);
                    }
                }
                continue;
            }
            let mut r = R { d: &data, p: 1 };
            match data[0] {
                HELLO => {
                    let (Some(name), Some(class), Some(army)) = (r.str(), r.str(), r.u8()) else {
                        continue;
                    };
                    // Co-op: the place the pilot chose in the lobby, when it did.
                    let wanted = r.str().zip(r.u8()).filter(|(w, _)| !w.is_empty());
                    let Role::Host {
                        clients,
                        options,
                        next_id,
                    } = &mut self.role
                    else {
                        continue;
                    };
                    let id = match clients.iter().find(|c| c.1 == from) {
                        Some(c) => c.0,
                        None => {
                            let id = *next_id;
                            *next_id += 1;
                            clients.push((id, from));
                            id
                        }
                    };
                    let mut opts = options.clone();
                    let fresh = !self.peers_info.contains_key(&id);
                    // Co-op: the place chosen if it is free, else the first free one of the
                    // host's flight.
                    let place = match self.coop.as_mut() {
                        Some(c) if fresh && !c.list.is_empty() => {
                            let free = |i: usize| !c.taken.values().any(|&t| t == i);
                            let host_wing = c.list[c.host_place].wing.clone();
                            let chosen = wanted
                                .as_ref()
                                .and_then(|(w, k)| {
                                    c.list
                                        .iter()
                                        .position(|p| p.wing == *w && p.slot == *k as usize)
                                })
                                .filter(|&i| free(i))
                                .or_else(|| {
                                    (0..c.list.len())
                                        .find(|&i| c.list[i].wing == host_wing && free(i))
                                });
                            chosen.map(|i| {
                                c.taken.insert(id, i);
                                (c.list[i].clone(), c.list[c.host_place].clone())
                            })
                        }
                        _ => None,
                    };
                    // Co-op pilots fly their place's aircraft, on its side.
                    let (class, army) = match &place {
                        Some((p, _)) => (p.class.clone(), p.army),
                        _ => (class, army),
                    };
                    if let Some((p, h)) = &place {
                        // Co-op: our place and the host's (the clients leave the host's out of
                        // their AI), in place of the host's own flight option.
                        if let Some(i) = opts.iter().position(|o| o == "--coop-wing") {
                            opts.drain(i..(i + 2).min(opts.len()));
                        }
                        opts.extend([
                            "--coop-wing".into(),
                            p.wing.clone(),
                            "--coop-slot".into(),
                            p.slot.to_string(),
                            "--coop-host-wing".into(),
                            h.wing.clone(),
                            "--coop-host-slot".into(),
                            h.slot.to_string(),
                        ]);
                        events.push(Event::CoopJoined(id, p.wing.clone(), p.slot));
                    } else {
                        // New pilots start spread around the host's start, 1.5 km apart.
                        let a = id as f64 * 2.4;
                        opts.extend([
                            "--spawn-offset".into(),
                            format!("{:.0},{:.0}", a.cos() * 1500.0, a.sin() * 1500.0),
                        ]);
                    }
                    let welcome = packet(WELCOME, |w| {
                        w.u32(id);
                        w.u16(opts.len());
                        for o in &opts {
                            w.str(o);
                        }
                    });
                    if let Some(s) = &self.socket {
                        let _ = s.send_to(&welcome, from);
                    }
                    events.push(Event::Message(format!("{name} joined")));
                    self.peers_info
                        .insert(id, (name.clone(), class.clone(), army));
                    // Everyone learns about everyone (the host included); co-op adds the flight
                    // and place.
                    let coop = self.coop.as_ref();
                    let announce = |id: u32, name: &str, class: &str, army: u8| {
                        packet(PEER, |w| {
                            w.u32(id);
                            w.str(name);
                            w.str(class);
                            w.u8(army);
                            if let Some(p) = coop.and_then(|c| c.list.get(*c.taken.get(&id)?)) {
                                w.str(&p.wing);
                                w.u8(p.slot as u8);
                            }
                        })
                    };
                    let all: Vec<(u32, String, String, u8)> = self
                        .peers_info
                        .iter()
                        .map(|(i, (n, c, a))| (*i, n.clone(), c.clone(), *a))
                        .collect();
                    for (i, n, c, a) in &all {
                        self.send(&announce(*i, n, c, *a), None);
                    }
                    let mark = place.map(|(p, _)| (p.wing, p.slot));
                    self.add_remote(vfs, fms, field, id, &name, &class, army);
                    self.paint_remote(vfs, fms, id, mark);
                }
                PEER => {
                    let (Some(id), Some(name), Some(class), Some(army)) =
                        (r.u32(), r.str(), r.str(), r.u8())
                    else {
                        continue;
                    };
                    let mark = r.str().zip(r.u8().map(|k| k as usize));
                    if id != self.id && !self.remotes.iter().any(|x| x.id == id) {
                        events.push(Event::Message(format!("{name} is here")));
                        self.add_remote(vfs, fms, field, id, &name, &class, army);
                        self.paint_remote(vfs, fms, id, mark);
                    }
                }
                STATE => {
                    let Some(s) = track::get_state(&mut r) else {
                        continue;
                    };
                    if let Some(rm) = self.remotes.iter_mut().find(|x| x.id == s.id) {
                        rm.states.push_back((now, s));
                        while rm.states.len() > 40 {
                            rm.states.pop_front();
                        }
                    }
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                DAMAGE => {
                    let (Some(target), Some(chunk), Some(levels)) = (r.u32(), r.str(), r.u8())
                    else {
                        continue;
                    };
                    if target == self.id {
                        events.push(Event::Damage(chunk, levels as usize));
                    } else if let Some(rm) = self.remotes.iter_mut().find(|x| x.id == target) {
                        rm.airframe
                            .next_dmg_levels(&mut rm.sim, levels as usize, &chunk);
                        rm.airframe.log.clear();
                    }
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                FIRE => {
                    let _shooter = r.u32();
                    let k = r.u16().unwrap_or(0);
                    let spawns: Vec<BulletSpawn> =
                        (0..k).filter_map(|_| track::get_bullet(&mut r)).collect();
                    events.push(Event::Fire(spawns));
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                ORDNANCE => {
                    let _shooter = r.u32();
                    let k = r.u16().unwrap_or(0);
                    let spawns: Vec<OrdnanceSpawn> =
                        (0..k).filter_map(|_| track::get_ordnance(&mut r)).collect();
                    events.push(Event::Ordnance(spawns));
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                CHAT => {
                    let (Some(_id), Some(text)) = (r.u32(), r.str()) else {
                        continue;
                    };
                    events.push(Event::Message(text));
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                STAT => {
                    let (Some(id), Some(score), Some(ping)) = (r.u32(), r.f64(), r.u16()) else {
                        continue;
                    };
                    if id != self.id {
                        self.stats.insert(id, (score, ping as u16));
                    }
                    if matches!(self.role, Role::Host { .. }) {
                        self.send(&data, Some(from));
                    }
                }
                PING => {
                    // Echoed to the sender as it came.
                    let mut echo = data.clone();
                    echo[0] = PONG;
                    if let Some(s) = &self.socket {
                        let _ = s.send_to(&echo, from);
                    }
                }
                PONG => {
                    if let Some(sent) = r.f64() {
                        let ms = ((now - sent) * 1000.0).clamp(0.0, 9999.0) as u16;
                        let e = self.stats.entry(self.id).or_insert((0.0, 0));
                        e.1 = ms;
                    }
                }
                COOP_STATES => {
                    let (Some(c), Some(n)) = (self.coop.as_mut(), r.u16()) else {
                        continue;
                    };
                    let mut v = Vec::with_capacity(n as usize);
                    for _ in 0..n {
                        let Some(mut s) = track::get_state(&mut r) else {
                            break;
                        };
                        let Some(tr) = r.u8() else { break };
                        s.triggers = tr;
                        v.push(s);
                    }
                    c.frames.push_back((now, v));
                    while c.frames.len() > 40 {
                        c.frames.pop_front();
                    }
                }
                AI_DAMAGE => {
                    let (Some(n), Some(chunk), Some(levels)) = (r.u32(), r.str(), r.u8()) else {
                        continue;
                    };
                    if let Role::Host { clients, .. } = &self.role {
                        let who = clients.iter().find(|c| c.1 == from).map_or(0, |c| c.0);
                        events.push(Event::AiDamage(who, n as usize, chunk, levels));
                    }
                }
                CREDIT => {
                    let (Some(n), Some(kind), Some(e), Some(f), Some(enemy), Some(k), Some(a)) =
                        (r.u32(), r.u32(), r.f64(), r.f64(), r.u8(), r.u8(), r.u8())
                    else {
                        continue;
                    };
                    let branch = r.str().unwrap_or_default();
                    if matches!(self.role, Role::Client { .. }) && self.credited.insert(n) {
                        events.push(Event::Credit(Credit {
                            n: n as usize,
                            entry: (kind as i32, e, f),
                            enemy: enemy != 0,
                            killer: k != 0,
                            assist: a,
                            branch,
                        }));
                    }
                }
                GROUND_DEAD => {
                    let (Some(c), Some(u)) = (r.u16(), r.u16()) else {
                        continue;
                    };
                    let who = match &self.role {
                        Role::Host { clients, .. } => {
                            clients.iter().find(|x| x.1 == from).map_or(0, |x| x.0)
                        }
                        _ => 0,
                    };
                    events.push(Event::GroundDead(who, c, u));
                }
                BYE => {
                    let Some(id) = r.u32() else { continue };
                    if let Some(i) = self.remotes.iter().position(|x| x.id == id) {
                        events.push(Event::Message(format!("{} left", self.remotes[i].name)));
                        events.push(Event::Left(id));
                        self.remotes.remove(i);
                    }
                    if let Role::Host { clients, .. } = &mut self.role {
                        clients.retain(|c| c.0 != id);
                        self.send(&data, Some(from));
                    }
                }
                _ => {}
            }
        }
        // Remote aircraft shown a little behind real time, between the states around then.
        let show = now - DELAY;
        for rm in &mut self.remotes {
            let st = &rm.states;
            let Some(i) = st.iter().position(|(t, _)| *t > show) else {
                if let Some((_, s)) = st.back() {
                    apply(&mut rm.sim, s, s, 1.0);
                }
                continue;
            };
            if i == 0 {
                apply(&mut rm.sim, &st[0].1, &st[0].1, 1.0);
            } else {
                let (t0, a) = &st[i - 1];
                let (t1, b) = &st[i];
                let k = ((show - t0) / (t1 - t0).max(1e-3)).clamp(0.0, 1.0) as f32;
                apply(&mut rm.sim, a, b, k);
            }
            let dt = if rm.shown_at > 0.0 {
                (show - rm.shown_at).clamp(0.0, 0.5)
            } else {
                0.0
            };
            rm.shown_at = show;
            rm.airframe.update(&mut rm.sim, field, dt);
        }
        events
    }

    /// Co-op over the original protocol: pairs the mission's aircraft with the game's AI
    /// aircraft (`index(name)`: 1 + its AI index, for an aircraft named `r01000`).
    pub fn coop_bind(&mut self, index: impl Fn(&str) -> Option<u32>) {
        let Role::Original(o) = &mut self.role else {
            return;
        };
        for (id, name) in &o.wing_ids {
            if let Some(n) = index(name) {
                o.ai_of.insert(*id, n);
                o.actor_of.insert(n, *id);
            }
        }
        eprintln!("net: {} mission aircraft paired", o.ai_of.len());
    }

    /// Co-op over the original protocol: we man cockpit `cockpit` of aircraft `craft`
    /// (`r01000`) instead of flying it (`docs/network/coop.md`, "Gunners").
    pub fn set_coop_gunner(&mut self, craft: &str, cockpit: usize) {
        if let Role::Original(o) = &mut self.role {
            o.gunner = Some((craft.to_owned(), cockpit));
        }
    }

    /// Co-op gunner with Limited Ammunition: the rounds of the cockpit's guns, for our `13`.
    pub fn set_gunner_rounds(&mut self, rounds: Vec<i16>) {
        if let Role::Original(o) = &mut self.role {
            o.gunner_rounds = rounds;
        }
    }

    /// Co-op: the pilot's aircraft of this name (`r01000`), as shown.
    pub fn craft_remote(&self, craft: &str) -> Option<&Remote> {
        let Role::Original(o) = &self.role else {
            return None;
        };
        let gid = *o.craft_of.get(craft)?;
        self.remotes.iter().find(|r| r.id == gid as u32)
    }

    /// A gunner's aim: degrees in the turret's rest frame (yaw right positive, pitch up), and
    /// the trigger.
    pub fn set_gunner_aim(&mut self, yaw: f32, pitch: f32, fire: bool) {
        if let Role::Original(o) = &mut self.role {
            o.gunner_aim = (yaw, pitch, fire);
        }
    }

    /// Co-op over the original protocol: our place's aircraft name (`r01000`).
    pub fn set_coop_name(
        &mut self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        name: &str,
        class: &str,
        army: u8,
    ) {
        if let Role::Original(o) = &mut self.role {
            o.coop_name = Some(name.to_owned());
            o.key = class.to_owned();
            o.army = army;
            o.weapon_bits = weapon_bits(vfs, fms, class, &o.loadout);
        }
    }

    /// Co-op over the original protocol: whether the server plays co-op.
    pub fn original_coop(&self) -> bool {
        matches!(&self.role, Role::Original(o) if o.server.coop())
    }

    /// Co-op over the original protocol: asks for a place (a client; the server takes it).
    pub fn coop_request(&mut self, place: Option<usize>) {
        if let Role::Original(o) = &mut self.role {
            o.server.coop_request(place);
        }
    }

    /// Co-op over the original protocol: the place we were given, once answered.
    pub fn coop_given(&mut self) -> Option<Option<usize>> {
        match &mut self.role {
            Role::Original(o) => {
                o.server.poll();
                o.server.coop_place()
            }
            _ => None,
        }
    }

    /// Co-op over the original protocol: we pressed Fly (ready; the server starts).
    pub fn coop_ready(&mut self) {
        if let Role::Original(o) = &mut self.role {
            o.server.coop_ready();
        }
    }

    /// Whether the mission runs (co-op over the original protocol waits for the start).
    pub fn coop_running(&self) -> bool {
        match &self.role {
            Role::Original(o) => o.server.coop_running(),
            _ => true,
        }
    }

    /// Co-op host over the original protocol: sets the lobby up.
    pub fn coop_setup(&mut self, places: Vec<crate::net_coop::CoopPlace>, own: Option<usize>) {
        if let Role::Original(o) = &mut self.role {
            o.server.coop_setup(places, own);
        }
    }

    /// Co-op host over the original protocol: the lobby and the time left to the start.
    pub fn coop_lobby(
        &self,
    ) -> (
        Vec<(String, Option<crate::net_coop::CoopPlace>, bool)>,
        Option<u64>,
    ) {
        match &self.role {
            Role::Original(o) => (o.server.coop_lobby(), o.server.coop_countdown()),
            _ => (Vec::new(), None),
        }
    }

    /// Whether the co-op view lists every AI aircraft each time (OpenIL2's protocol), so those
    /// missing are gone.
    pub fn coop_lists_all(&self) -> bool {
        !matches!(self.role, Role::Original(_))
    }

    /// Original protocol: the server's news become remote aircraft, their states and messages.
    #[allow(clippy::too_many_lines)]
    fn poll_original(
        &mut self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        field: &il2_formats::map::HeightField,
        now: f64,
        events: &mut Vec<Event>,
    ) {
        let news = {
            let Role::Original(o) = &mut self.role else {
                return;
            };
            o.server.poll();
            o.server.take_events()
        };
        use crate::net_server::GameEvent;
        for e in news {
            match e {
                GameEvent::AiUpdate { actor, update } => {
                    if let Role::Original(o) = &mut self.role {
                        if let Some(&n) = o.ai_of.get(&actor) {
                            o.latest.insert(n, state_of(n, &update));
                            o.fresh = true;
                        }
                    }
                }
                GameEvent::CoopPlace { who, place } => {
                    let _ = (who, place);
                }
                GameEvent::Gunner {
                    gid,
                    aircraft,
                    cockpit,
                } => {
                    eprintln!("net: a gunner ({gid}) mans {aircraft}, cockpit {cockpit}");
                }
                GameEvent::GunnerAim {
                    gid,
                    yaw,
                    pitch,
                    fire,
                } => events.push(Event::GunnerAim(gid as u32, yaw, pitch, fire)),
                GameEvent::AiNews { actor, body } => {
                    let Role::Original(o) = &mut self.role else {
                        continue;
                    };
                    let Some(&n) = o.ai_of.get(&actor) else {
                        continue;
                    };
                    let n = n as usize - 1;
                    let refd = |i: usize| -> u32 {
                        body.get(i..i + 2)
                            .map_or(0, |b| u32::from(u16::from_be_bytes([b[0], b[1]]) & 0x7fff))
                    };
                    match body.first().map(|t| t & 0x7f) {
                        // A pilot takes a gun of it from the AI, or gives it back (`13`: the
                        // cockpit, bit 7 back to the AI, the rounds left, the gunner).
                        Some(13) if o.master && body.len() >= 4 => {
                            let gunner = refd(body.len() - 2);
                            events.push(Event::AiManned {
                                plane: n,
                                cockpit: (body[1] & 0x7f) as usize,
                                gunner: (body[1] & 0x80 == 0).then_some(gunner),
                                rounds: manned_rounds(&body),
                            });
                        }
                        // A hit on it (the host): count and kind, the part, the shooter.
                        Some(6) if o.master && body.len() >= 3 => {
                            let levels = (body[1] & 15) as usize;
                            if let Some(name) = il2_fm::damage::PART_NAMES.get(body[2] as usize) {
                                events.push(Event::AiDamage(
                                    refd(3),
                                    n + 1,
                                    format!("{name}_D0"),
                                    levels as u8,
                                ));
                            }
                        }
                        // Its news (a client): a part torn off, the airframe blown apart, its
                        // death.
                        Some(8) if !o.master && body.len() >= 2 => {
                            events.push(Event::AiCut(n, body[1] as usize))
                        }
                        Some(9) if !o.master => events.push(Event::AiCut(n, il2_fm::damage::CF)),
                        Some(10) if !o.master => events.push(Event::AiDead(n, refd(1))),
                        _ => {}
                    }
                }
                GameEvent::CoopReady { who } => {
                    events.push(Event::Message(format!("{who} is ready")));
                }
                GameEvent::Added {
                    gid,
                    pilot,
                    key,
                    spawn,
                } => {
                    let plane = key.strip_prefix("air.").unwrap_or(&key);
                    events.push(Event::Message(format!("{pilot} flies a {plane}")));
                    // Co-op: the pilot's aircraft takes the place of the mission's of its name.
                    let army = if spawn.coop {
                        let armies = crate::traffic::armies(vfs);
                        crate::traffic::wing_army(
                            &armies,
                            &spawn.name[..spawn.name.len().saturating_sub(1)],
                        )
                    } else {
                        spawn.army
                    };
                    if let (true, Role::Original(o)) = (spawn.coop, &mut self.role) {
                        o.craft_of.insert(spawn.name.clone(), gid);
                    }
                    if spawn.coop && spawn.name.len() > 1 {
                        let (wing, k) = spawn.name.split_at(spawn.name.len() - 1);
                        if let Ok(k) = k.parse::<usize>() {
                            events.push(Event::CoopJoined(gid as u32, wing.to_owned(), k));
                        }
                    }
                    self.add_remote(vfs, fms, field, gid as u32, &pilot, &key, army);
                    if let Role::Original(o) = &mut self.role {
                        o.test_hits.push((gid, now + 5.0));
                    }
                }
                GameEvent::Update { gid, update } => {
                    if let Some(rm) = self.remotes.iter_mut().find(|r| r.id == gid as u32) {
                        rm.states.push_back((now, state_of(gid as u32, &update)));
                        while rm.states.len() > 60 {
                            rm.states.pop_front();
                        }
                    }
                }
                GameEvent::Gone { gid } => {
                    if let Some(i) = self.remotes.iter().position(|r| r.id == gid as u32) {
                        self.remotes.remove(i);
                    }
                    events.push(Event::GunnerGone(gid as u32));
                }
                GameEvent::ToOwn(body) => {
                    if body.len() >= 4 && body[0] & 0x7f == 0 {
                        if body.len() >= 6 {
                            let shooter = u16::from_be_bytes([body[4], body[5]]) & 0x7fff;
                            if let Role::Original(o) = &mut self.role {
                                o.damager = shooter;
                            }
                        }
                        events.push(Event::State(body[1], body[2], body[3]));
                    }
                    // A pilot takes a gun of ours, or gives it back (`13`: the cockpit, bit 7 back
                    // to the AI, the rounds left, the gunner).
                    if body.len() >= 4 && body[0] & 0x7f == 13 {
                        let n = body.len();
                        let gunner =
                            u32::from(u16::from_be_bytes([body[n - 2], body[n - 1]]) & 0x7fff);
                        events.push(Event::OwnManned {
                            cockpit: (body[1] & 0x7f) as usize,
                            gunner: (body[1] & 0x80 == 0).then_some(gunner),
                            rounds: manned_rounds(&body),
                        });
                    }
                    // A hit: count and kind, the part, the shooter (as `relay.md` describes).
                    if body.len() >= 5 && body[0] & 0x7f == 6 {
                        let n = (body[1] & 15) as usize;
                        let part = body[2] as usize;
                        let shooter = u16::from_be_bytes([body[3], body[4]]) & 0x7fff;
                        if let Some(name) = il2_fm::damage::PART_NAMES.get(part) {
                            if let Role::Original(o) = &mut self.role {
                                o.damager = shooter;
                            }
                            events.push(Event::Damage(format!("{name}_D0"), n));
                        }
                    }
                }
                GameEvent::Remote { gid, body } => {
                    let Some(rm) = self.remotes.iter_mut().find(|r| r.id == gid as u32) else {
                        continue;
                    };
                    match body.first() {
                        Some(0) if body.len() >= 4 => {
                            mirror_state(&mut rm.sim, body[1], body[2], body[3])
                        }
                        Some(8) if body.len() >= 3 => {
                            rm.airframe.cut_part(&mut rm.sim, body[1] as usize)
                        }
                        Some(9) => rm.airframe.cut_part(&mut rm.sim, il2_fm::damage::CF),
                        Some(10) if body.len() >= 3 => {
                            let killer = u16::from_be_bytes([body[1], body[2]]);
                            let own = match &self.role {
                                Role::Original(o) => o.server.own_local(),
                                _ => 0,
                            };
                            let by = if killer == own {
                                Some(self.name.clone())
                            } else {
                                match &self.role {
                                    Role::Original(o) => o.server.pilot_of(killer & 0x7fff),
                                    _ => None,
                                }
                            };
                            let msg = match by {
                                Some(by) => format!("{} shot down by {by}", rm.name),
                                None => format!("{} shot down", rm.name),
                            };
                            events.push(Event::Message(msg));
                        }
                        _ => {}
                    }
                }
                GameEvent::Message(m) => events.push(Event::Message(m)),
                GameEvent::HouseDead { n, .. } => events.push(Event::HouseDead(n)),
                GameEvent::MapHouseDead { key, n } => {
                    events.push(Event::MapHouseDead(key as u32, n as usize))
                }
                GameEvent::MapHouses { key, bytes } => {
                    events.push(Event::MapHouses(key as u32, bytes))
                }
                GameEvent::BridgeDead { b, seg, half } => {
                    events.push(Event::BridgeDead(b as usize, seg as usize, half as usize))
                }
                GameEvent::Bridge { b, bytes } => events.push(Event::Bridge(b as usize, bytes)),
                GameEvent::VehicleMove { id, dst, secs } => {
                    if let Role::Original(o) = &self.role {
                        if let Some(&(c, u)) = o.ground_rev.get(&id) {
                            let d = glam::DVec2::new(dst[0], dst[1]);
                            events.push(Event::VehicleMove(c, u, d, secs));
                        }
                    }
                }
                GameEvent::GroundDead { id, by } => {
                    let cu = match &self.role {
                        Role::Original(o) => o.ground_rev.get(&id).copied(),
                        _ => None,
                    };
                    if let Some((c, u)) = cu {
                        events.push(Event::GroundDead(u32::from(by), c, u));
                    }
                }
                GameEvent::ShipMessage { id, body } => {
                    if let Role::Original(o) = &self.role {
                        if let Some(&(c, u)) = o.ground_rev.get(&id) {
                            events.push(Event::ShipMessage(c, u, body));
                        }
                    }
                }
                GameEvent::ShipDamage {
                    id,
                    part,
                    dmg,
                    right,
                    by,
                } => {
                    if let Role::Original(o) = &self.role {
                        if let Some(&(c, u)) = o.ground_rev.get(&id) {
                            events.push(Event::ShipDamage(u32::from(by), c, u, part, dmg, right));
                        }
                    }
                }
            }
        }
        // Co-op client: the server's AI aircraft as last told, one frame per poll with news.
        if let (Role::Original(o), Some(c)) = (&mut self.role, self.coop.as_mut()) {
            if o.fresh {
                o.fresh = false;
                let mut v: Vec<AircraftState> = o.latest.values().cloned().collect();
                v.sort_by_key(|s| s.id);
                c.frames.push_back((now, v));
                while c.frames.len() > 40 {
                    c.frames.pop_front();
                }
            }
        }
    }

    /// Original protocol: our aircraft appears on the clients, then sends its state.
    fn send_original(&mut self, sim: &Sim, fired: bool) {
        let now = self.now();
        let Role::Original(o) = &mut self.role else {
            return;
        };
        o.firing |= fired;
        if let Some((craft, cockpit)) = o.gunner.clone() {
            // A gunner: our `NetGunner`, then, once the mission runs, the aircraft told we sit
            // at its gun (`12`, `13`: the cockpit, us), then our aim ten times a second.
            if !o.spawned {
                o.server.fly_gunner(&craft, cockpit as u8);
                o.spawned = true;
                if !o.master && !o.ready_sent {
                    o.server.coop_ready();
                    o.ready_sent = true;
                }
            }
            if !o.gunner_told && o.server.coop_running() {
                let target = o.craft_of.get(&craft).copied().or_else(|| {
                    o.wing_ids
                        .iter()
                        .find(|(_, n)| *n == craft)
                        .map(|(id, _)| *id)
                });
                if let Some(t) = target {
                    let me = (o.server.own_local() | 0x8000).to_be_bytes();
                    o.server.to_aircraft(t, &[12, cockpit as u8, me[0], me[1]]);
                    let mut auto = vec![13, cockpit as u8];
                    for r in &o.gunner_rounds {
                        auto.extend(r.to_be_bytes());
                    }
                    auto.extend(me);
                    o.server.to_aircraft(t, &auto);
                    o.gunner_told = true;
                }
            }
            if now >= o.next_update {
                o.next_update = now + 0.1;
                let (yaw, pitch, fire) = o.gunner_aim;
                let y = (((yaw as f64 + 180.0).rem_euclid(360.0)) * 65000.0 / 360.0) as u16;
                let p = ((((pitch as f64 + 180.0).rem_euclid(360.0)) * 32000.0 / 360.0) as u16
                    & 0x7fff)
                    | if fire { 0x8000 } else { 0 };
                let mut b = y.to_be_bytes().to_vec();
                b.extend(p.to_be_bytes());
                b.push(0);
                o.server.gunner_update(&b);
            }
            return;
        }
        if !o.spawned {
            let Some(class) = o.server.class_of(&o.key) else {
                return;
            };
            let [yaw, pitch, roll] = ypr_deg(sim.ori);
            // The aircraft's network name: regiment, squadron, wing, two-digit number (the
            // generic red and blue regiments).
            let net_name = o
                .net_name
                .clone()
                .unwrap_or_else(|| format!("{}0001", if o.army == 2 { "g01" } else { "r01" }));
            let mut spawn = il2_net::aircraft::AircraftSpawn::fresh(
                o.army,
                o.coop_name.as_deref().unwrap_or(&net_name),
                &o.loadout,
                1.0,
                sim.pos.as_vec3().to_array(),
                [(360.0 - yaw).rem_euclid(360.0), -pitch, roll],
                sim.vel.as_vec3().to_array(),
                0,
            );
            // Co-op: the mission's aircraft of our place (no army byte).
            spawn.coop = o.coop_name.is_some();
            spawn.rest = o.weapon_bits.clone();
            o.server.fly_own(class, spawn);
            o.spawned = true;
            // A co-op client is ready once its aircraft exists (`15`).
            if o.coop_name.is_some() && !o.master && !o.ready_sent {
                o.server.coop_ready();
                o.ready_sent = true;
            }
        }
        // Parts torn off since the last look, and our death, go to everyone.
        let ops = sim.structure.ops();
        let lost = o.ops.map_or(0, |was| was & !ops);
        o.ops = Some(ops);
        let damager = o.damager.to_be_bytes();
        for part in (0..il2_fm::damage::NULL_PART).filter(|p| lost & (1 << p) != 0) {
            o.server
                .own_message(&[8, part as u8, 2, damager[0], damager[1]]);
        }
        // Systems: engines (1), tanks (9), oil (11) and crew (17) as the original reports them.
        let sys = &sim.systems;
        let now_sys = [
            sys.engines.clone(),
            sys.tanks.to_vec(),
            sys.oil.clone(),
            sys.crew.clone(),
        ];
        if let Some(was) = &o.systems {
            for (k, code) in [1u8, 9, 11, 17].into_iter().enumerate() {
                for (i, (&a, &b)) in was[k].iter().zip(&now_sys[k]).enumerate() {
                    if a != b {
                        o.server.own_message(&[0, code, i as u8, b]);
                    }
                }
            }
        }
        o.systems = Some(now_sys);
        let pilot_dead = sim.systems.crew.first().is_some_and(|&h| h > 95);
        if (sim.structure.destroyed || pilot_dead) && !o.dead {
            o.dead = true;
            if o.damager != 0 {
                let mut m = vec![10];
                m.extend_from_slice(&damager);
                m.extend_from_slice(&damager);
                o.server.own_message(&m);
                // The pilot whose aircraft died tells everyone, as the original's do.
                if let Some(killer) = o.server.pilot_of(o.damager) {
                    let me = o.server.own_name().to_owned();
                    o.server.announce("gore_kill1", &[&killer, &me]);
                }
            }
        }
        if now < o.next_update {
            return;
        }
        o.next_update = now + ORIGINAL_STEP;
        let u = update_of(sim, o.firing);
        o.firing = false;
        o.server.own_update(&u.encode());
    }

    /// The host announces its own aircraft to the pilots who join.
    pub fn set_own(&mut self, class: &str, army: u8) {
        if matches!(self.role, Role::Host { .. }) {
            self.peers_info
                .insert(self.id, (self.name.clone(), class.to_owned(), army));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_remote(
        &mut self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        field: &il2_formats::map::HeightField,
        id: u32,
        name: &str,
        class: &str,
        army: u8,
    ) {
        if id == self.id || self.remotes.iter().any(|r| r.id == id) {
            return;
        }
        let Ok(mut assets) = world::load_aircraft_with(vfs, fms, class, false) else {
            eprintln!("net: no aircraft {class} for {name}");
            return;
        };
        let mesh = std::mem::take(&mut assets.mesh);
        let sim = world::spawn_airborne(assets.fm.clone(), field, 1000.0, 0.0);
        let airframe = Airframe::new(
            assets.rig.names.clone(),
            assets.rig.parents.clone(),
            &assets.hidden,
            assets.gear_chunks.clone(),
        );
        self.remotes.push(Remote {
            id,
            name: name.to_owned(),
            army,
            class: class.to_owned(),
            assets,
            mesh: Some(mesh),
            gpu: None,
            states: VecDeque::new(),
            sim,
            airframe,
            shown_at: 0.0,
        });
    }

    /// Sends our state, the rounds we fired and the damage we dealt.
    pub fn send_own(&mut self, sim: &Sim, bullets: &[crate::weapons::Bullet]) {
        if matches!(self.role, Role::Original(_)) {
            let last = self.last_bullet;
            let fired = bullets.iter().any(|b| b.id > last && b.owner == 0);
            self.last_bullet = bullets
                .iter()
                .filter(|b| b.owner == 0)
                .map(|b| b.id)
                .max()
                .unwrap_or(last)
                .max(last);
            // Our hits on others' aircraft go to their owners, at most four levels a message.
            let mut hits = Vec::new();
            for r in &mut self.remotes {
                for (chunk, levels) in std::mem::take(&mut r.airframe.log) {
                    let part = il2_fm::damage::part(&chunk) as u8;
                    let mut left = levels;
                    while left > 0 {
                        let n = left.min(4);
                        left -= n;
                        hits.push((r.id as u16, vec![TO_OWNER | 6, n as u8 | 2 << 4, part]));
                    }
                }
            }
            let now = self.now();
            if let Role::Original(o) = &mut self.role {
                let part = std::env::var("IL2_NET_HIT")
                    .ok()
                    .and_then(|p| p.parse::<u8>().ok());
                o.test_hits.retain(|&(gid, at)| {
                    if at > now {
                        return true;
                    }
                    if let Some(part) = part {
                        hits.push((gid, vec![TO_OWNER | 6, 4 | 2 << 4, part]));
                    }
                    false
                });
                // The shooter: our aircraft, as we name our own objects when sending.
                let shooter = (o.server.own_local() | 0x8000).to_be_bytes();
                for (gid, mut m) in hits {
                    m.extend_from_slice(&shooter);
                    o.server.to_aircraft(gid, &m);
                }
            }
            self.send_original(sim, fired);
            return;
        }
        let now = self.now();
        let last = self.last_bullet;
        for b in bullets.iter().filter(|b| b.id > last && b.owner == 0) {
            self.last_bullet = self.last_bullet.max(b.id);
            self.pending_fire.push(BulletSpawn {
                pos: b.pos,
                vel: b.vel.as_vec3(),
                gun: b.spec.name.clone(),
                kind: b.kind as u8,
                tracer: b.tracer,
                life: b.life as f32,
                fuse: b.fuse.map(|v| v as f32),
            });
        }
        for i in 0..self.remotes.len() {
            let target = self.remotes[i].id;
            for (chunk, levels) in std::mem::take(&mut self.remotes[i].airframe.log) {
                let p = packet(DAMAGE, |w| {
                    w.u32(target);
                    w.str(&chunk);
                    w.u8(levels.min(255) as u8);
                });
                self.send(&p, None);
            }
        }
        if now < self.next_send {
            return;
        }
        self.next_send = now + self.send_step;
        let s = track::AircraftState {
            id: self.id,
            pos: sim.pos,
            ori: sim.ori.as_quat(),
            vel: sim.vel.as_vec3(),
            ct: [
                sim.ct.aileron,
                sim.ct.elevator,
                sim.ct.rudder,
                sim.ct.flaps,
                sim.ct.gear,
                sim.ct.throttle,
                sim.airbrake,
            ]
            .map(|v| v as f32),
            destroyed: sim.structure.destroyed,
            triggers: 0,
        };
        let p = packet(STATE, |w| track::put_state(w, &s));
        self.send(&p, None);
        if !self.pending_fire.is_empty() {
            let fire = std::mem::take(&mut self.pending_fire);
            for chunk in fire.chunks(400) {
                let p = packet(FIRE, |w| {
                    w.u32(self.id);
                    w.u16(chunk.len());
                    for b in chunk {
                        track::put_bullet(w, b);
                    }
                });
                self.send(&p, None);
            }
        }
        if !self.pending_ordnance.is_empty() {
            let out = std::mem::take(&mut self.pending_ordnance);
            for chunk in out.chunks(100) {
                let p = packet(ORDNANCE, |w| {
                    w.u32(self.id);
                    w.u16(chunk.len());
                    for o in chunk {
                        track::put_ordnance(w, o);
                    }
                });
                self.send(&p, None);
            }
        }
    }

    /// Our bombs and rockets just released, for the next update (our protocol only).
    pub fn queue_ordnance(&mut self, spawns: impl IntoIterator<Item = OrdnanceSpawn>) {
        if !matches!(self.role, Role::Original(_)) {
            self.pending_ordnance.extend(spawns);
        }
    }

    /// Hosting a co-op game: the flight (its aircraft and army), our place in it and the places
    /// left for others.
    pub fn coop_host(&mut self, list: Vec<Place>, host_place: usize) {
        let Some(own) = list.get(host_place).cloned() else {
            return;
        };
        self.coop = Some(Coop {
            list,
            host_place,
            taken: HashMap::from([(self.id, host_place)]),
            ..Default::default()
        });
        self.set_own(&own.class, own.army);
    }

    /// Co-op host: the places with their pilots, for the lobby.
    pub fn lobby(&self) -> Vec<LobbyPlace> {
        let Some(c) = self.coop.as_ref() else {
            return Vec::new();
        };
        c.list
            .iter()
            .enumerate()
            .map(|(i, p)| LobbyPlace {
                place: p.clone(),
                pilot: c
                    .taken
                    .iter()
                    .find(|(_, &t)| t == i)
                    .map(|(id, _)| {
                        if *id == self.id {
                            self.name.clone()
                        } else {
                            self.peers_info
                                .get(id)
                                .map_or(String::new(), |x| x.0.clone())
                        }
                    })
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// Co-op: a remote pilot's aircraft wears the markings of its place in the flight.
    fn paint_remote(
        &mut self,
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        id: u32,
        mark: Option<(String, usize)>,
    ) {
        let Some((wing, k)) = mark.filter(|m| !m.0.is_empty()) else {
            return;
        };
        let Some(r) = self.remotes.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let class = r.class.clone();
        let paint = world::markings(vfs, fms, &class, &wing, k, true);
        let country = world::country_of(vfs, &wing);
        if let Ok(mut a) =
            world::load_aircraft_painted(vfs, fms, &class, false, &paint, None, country.as_deref())
        {
            r.mesh = Some(std::mem::take(&mut a.mesh));
            r.gpu = None;
            r.assets = a;
        }
    }

    /// Joined a co-op game: the host's AI states will come.
    pub fn coop_client(&mut self) {
        self.coop = Some(Coop::default());
    }

    pub fn is_coop(&self) -> bool {
        self.coop.is_some()
    }

    /// Over the original protocol: whether we host (the master of the mission's actors).
    pub fn original_role(&self) -> Option<bool> {
        match &self.role {
            Role::Original(o) => Some(o.master),
            _ => None,
        }
    }

    /// We destroyed the map's house `n` of block `key` (original protocol).
    pub fn map_house_dead(&mut self, key: u32, n: usize) {
        if let Role::Original(o) = &mut self.role {
            o.server.map_house_death(key as i32, n as u16);
        }
    }

    /// We destroyed a bridge's half (original protocol).
    pub fn bridge_dead(&mut self, b: usize, seg: usize, half: usize) {
        if let Role::Original(o) = &mut self.role {
            o.server.bridge_death(b as u16, seg as u16, half as u8);
        }
    }

    /// We destroyed mission house `n` (original protocol).
    pub fn house_dead(&mut self, n: u32) {
        if let Role::Original(o) = &mut self.role {
            o.server.house_death(n);
        }
    }

    /// The statics and guns shared over the original protocol (column, unit), in id order.
    pub fn shared_ground(&self) -> Vec<(usize, usize)> {
        match &self.role {
            Role::Original(o) => {
                let mut v: Vec<(u16, (usize, usize))> =
                    o.ground_rev.iter().map(|(&k, &v)| (k, v)).collect();
                v.sort();
                v.into_iter().map(|x| x.1).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Over the original protocol: pairs the mission's statics and guns with their actor ids
    /// (`net_actors::plan` against the ids the actor list gave).
    pub fn bind_ground(
        &mut self,
        vfs: &Vfs,
        text: &str,
        ground: Option<&crate::ground::Ground>,
        field: &il2_formats::map::HeightField,
    ) {
        let Role::Original(o) = &mut self.role else {
            return;
        };
        use il2_formats::ntrk_play::UnitKind;
        let kinds: Vec<UnitKind> = ground
            .map(|g| g.actors.iter().map(|a| a.0).collect())
            .unwrap_or_default();
        let plan = crate::net_actors::plan(vfs, text, &kinds, &|x, y| field.is_water(x, y));
        let ids = o.server.actor_ids();
        if std::env::var_os("IL2_PLAN").is_some() {
            eprintln!("plan (game): {:?}", crate::net_actors::summary(&plan));
        }
        if ids.len() != plan.len() {
            eprintln!(
                "net: {} actor ids for {} actors; ground objects not shared",
                ids.len(),
                plan.len()
            );
            o.server.bind_actors(None);
            return;
        }
        let houses = plan
            .iter()
            .zip(&ids)
            .find(|(e, _)| matches!(e, crate::net_actors::Entry::Houses))
            .map(|(_, &id)| id);
        o.wing_ids = plan
            .iter()
            .zip(&ids)
            .filter(|(e, _)| matches!(e, crate::net_actors::Entry::Aircraft))
            .map(|(_, &id)| id)
            .zip(crate::net_actors::wing_aircraft(text))
            .collect();
        let Some(ground) = ground else {
            o.server.bind_actors(houses);
            return;
        };
        let mut k = 0;
        for (e, &id) in plan.iter().zip(&ids) {
            if let crate::net_actors::Entry::Unit(kind) = e {
                if let Some((_, Some(cu))) = ground.actors.get(k) {
                    // Small and big ships (`relay.md`, "Ships", "Big ships").
                    let small_ship = *kind == UnitKind::Ship;
                    let train = *kind == UnitKind::Unknown && ground.is_train(cu.0, cu.1);
                    if small_ship
                        || train
                        || matches!(kind, UnitKind::Static | UnitKind::Gun | UnitKind::Vehicle)
                    {
                        o.ground.insert(*cu, (id, *kind));
                        o.ground_rev.insert(id, *cu);
                    }
                }
                k += 1;
            }
        }
        eprintln!("net: {} ground objects shared", o.ground.len());
        let vehicles: Vec<u16> = o
            .ground
            .values()
            .filter(|v| v.1 == UnitKind::Vehicle)
            .map(|v| v.0)
            .collect();
        o.server.set_vehicles(&vehicles);
        let ships: Vec<u16> = o
            .ground
            .values()
            .filter(|v| v.1 == UnitKind::Ship)
            .map(|v| v.0)
            .collect();
        o.server.set_ships(&ships);
        let trains: Vec<u16> = o
            .ground
            .values()
            .filter(|v| v.1 == UnitKind::Unknown)
            .map(|v| v.0)
            .collect();
        o.server.set_trains(&trains);
        // Last: the actors' news held till now is read with every kind known (a joiner's
        // ships, vehicles and wagons come before the game has paired them).
        o.server.bind_actors(houses);
    }

    /// Over the original protocol: the big ships' state to the link (a host tells their parts,
    /// settling and sinking), and a client's damage to them for the master. Every frame.
    pub fn share_big_ships(&mut self, ground: &mut crate::ground::Ground) {
        use il2_formats::ntrk_play::UnitKind;
        let Role::Original(o) = &mut self.role else {
            return;
        };
        let states: Vec<(u16, crate::ground::BigShipNet)> = o
            .ground
            .iter()
            .filter(|(_, v)| v.1 == UnitKind::Ship)
            .filter_map(|(&(c, u), &(id, _))| Some((id, ground.big_ship_net(c, u)?)))
            .collect();
        o.server.big_ships(&states);
        let mut by_ship: std::collections::BTreeMap<u16, Vec<(usize, f64, bool)>> =
            Default::default();
        for (c, u, k, d, r) in ground.take_ship_damage() {
            if let Some(&(id, _)) = o.ground.get(&(c, u)) {
                by_ship.entry(id).or_default().push((k, d, r));
            }
        }
        for (id, parts) in by_ship {
            o.server.ship_damage(id, &parts);
        }
    }

    /// Over the original protocol: tells the link where the shared vehicles are (a host sends
    /// their moves; `docs/network/relay.md`, "Columns"). Every frame.
    pub fn share_vehicles(&mut self, ground: &crate::ground::Ground) {
        use il2_formats::ntrk_play::UnitKind;
        let Role::Original(o) = &mut self.role else {
            return;
        };
        let states: Vec<crate::net_server::VehicleState> = o
            .ground
            .iter()
            .filter(|(_, v)| v.1 == UnitKind::Vehicle)
            .filter_map(|(&(c, u), &(id, _))| {
                let unit = ground.columns.get(c)?.units.get(u)?;
                Some(crate::net_server::VehicleState {
                    id,
                    tank: ground.is_tank(c, u),
                    pos: unit.pos.to_array(),
                    yaw: unit.yaw,
                    vel: unit.vel.to_array(),
                    alive: unit.alive,
                })
            })
            .collect();
        if !states.is_empty() {
            o.server.vehicles(&states);
        }
    }

    /// Hosting co-op (the host decides kills and ground units).
    pub fn is_coop_host(&self) -> bool {
        self.coop.is_some() && matches!(self.role, Role::Host { .. })
    }

    /// Co-op host: pilot `id` left; its place is free again.
    pub fn coop_free(&mut self, id: u32) {
        if let Some(c) = self.coop.as_mut() {
            c.taken.remove(&id);
        }
    }

    /// Co-op host: sends the AI aircraft's states (at the Network speed).
    pub fn coop_send(&mut self, states: &[AircraftState]) {
        let now = self.now();
        if let Role::Original(o) = &mut self.role {
            if !o.master || now < o.next_ai || !o.server.coop_running() {
                return;
            }
            o.next_ai = now + 0.1;
            for st in states {
                if let Some(&actor) = o.actor_of.get(&st.id) {
                    o.server.ai_update(actor, &update_of_state(st).encode());
                }
            }
            return;
        }
        let step = self.send_step;
        let Some(c) = self.coop.as_mut() else { return };
        if now < c.next_send {
            return;
        }
        c.next_send = now + step;
        let p = packet(COOP_STATES, |w| {
            w.u16(states.len());
            for s in states {
                track::put_state(w, s);
                w.u8(s.triggers);
            }
        });
        self.send(&p, None);
    }

    /// Co-op client: the host's AI aircraft as shown now (a little behind, between the states
    /// around then); the triggers are those of the earlier state.
    pub fn coop_view(&self) -> Option<Vec<AircraftState>> {
        let c = self.coop.as_ref()?;
        let show = self.now() - DELAY;
        let f = &c.frames;
        let i = f.iter().position(|(t, _)| *t > show);
        let (a, b, k) = match i {
            None => {
                let (_, last) = f.back()?;
                (last, last, 1.0)
            }
            Some(0) => (&f[0].1, &f[0].1, 0.0),
            Some(i) => {
                let (ta, a) = &f[i - 1];
                let (tb, b) = &f[i];
                (
                    a,
                    b,
                    ((show - ta) / (tb - ta).max(1e-6)).clamp(0.0, 1.0) as f32,
                )
            }
        };
        Some(
            a.iter()
                .map(|s| {
                    let e = b.iter().find(|x| x.id == s.id).unwrap_or(s);
                    let (pos, ori) = track::lerp(s, e, k);
                    AircraftState {
                        pos,
                        ori: ori.as_quat(),
                        ..s.clone()
                    }
                })
                .collect(),
        )
    }

    /// Co-op host: credits client `to` with AI aircraft `c.n` destroyed (sent twice: there is
    /// no resending).
    pub fn coop_credit(&mut self, to: u32, c: &Credit) {
        let Role::Host { clients, .. } = &self.role else {
            return;
        };
        let Some(addr) = clients.iter().find(|x| x.0 == to).map(|x| x.1) else {
            return;
        };
        let p = packet(CREDIT, |w| {
            w.u32(c.n as u32);
            w.u32(c.entry.0 as u32);
            w.f64(c.entry.1);
            w.f64(c.entry.2);
            w.u8(c.enemy as u8);
            w.u8(c.killer as u8);
            w.u8(c.assist);
            w.str(&c.branch);
        });
        if let Some(s) = &self.socket {
            let _ = s.send_to(&p, addr);
            let _ = s.send_to(&p, addr);
        }
    }

    /// Co-op: ground unit (column, unit) was destroyed: a client tells the host, the host
    /// everyone (sent twice; destroying it again does nothing).
    pub fn ground_dead(&mut self, col: usize, unit: usize) {
        if let Role::Original(o) = &mut self.role {
            if let Some(&(id, kind)) = o.ground.get(&(col, unit)) {
                o.server.ground_death(id, kind);
            }
            return;
        }
        if self.coop.is_none() {
            return;
        }
        let p = packet(GROUND_DEAD, |w| {
            w.u16(col);
            w.u16(unit);
        });
        self.send(&p, None);
        self.send(&p, None);
    }

    /// Original protocol: our aircraft as our references name it (0 elsewhere).
    pub fn own_ref(&self) -> u16 {
        match &self.role {
            Role::Original(o) => o.server.own_local() | 0x8000,
            _ => 0,
        }
    }

    /// Co-op host over the original protocol: each AI aircraft's intact parts, whether it is
    /// destroyed and who did it (1 + AI index; the killer as our references name it, 0 none). Parts torn
    /// off since the last look and deaths go out from the aircraft's actor id.
    pub fn coop_news(&mut self, planes: &[(u32, u64, bool, u32)]) {
        let Role::Original(o) = &mut self.role else {
            return;
        };
        if !o.master {
            return;
        }
        for &(id, ops, dead, by) in planes {
            let Some(&actor) = o.actor_of.get(&id) else {
                continue;
            };
            let (was_ops, was_dead) = *o.ai_told.entry(actor).or_insert((ops, dead));
            let by = (by as u16).to_be_bytes();
            let lost = was_ops & !ops;
            for part in (0..il2_fm::damage::NULL_PART).filter(|p| lost & (1 << p) != 0) {
                o.server
                    .ai_message(actor, &[8, part as u8, 2, by[0], by[1]]);
            }
            if dead && !was_dead {
                o.server
                    .ai_message(actor, &[10, by[0], by[1], by[0], by[1]]);
            }
            o.ai_told.insert(actor, (ops, dead));
        }
    }

    /// Co-op client: damage we did to the host's AI aircraft `n`.
    pub fn coop_damage(&mut self, n: usize, chunk: &str, levels: usize) {
        // Over the original protocol: hits on the mission aircraft, to the server.
        if let Role::Original(o) = &mut self.role {
            let Some(&actor) = o.actor_of.get(&(n as u32)) else {
                eprintln!("net: no mission aircraft {n} to hit");
                return;
            };
            let part = il2_fm::damage::part(chunk) as u8;
            let shooter = (o.server.own_local() | 0x8000).to_be_bytes();
            let mut left = levels;
            while left > 0 {
                let k = left.min(4);
                left -= k;
                o.server.to_aircraft(
                    actor,
                    &[TO_OWNER | 6, k as u8 | 2 << 4, part, shooter[0], shooter[1]],
                );
            }
            return;
        }
        let p = packet(AI_DAMAGE, |w| {
            w.u32(n as u32);
            w.str(chunk);
            w.u8(levels.min(255) as u8);
        });
        self.send(&p, None);
    }

    pub fn chat(&mut self, text: &str) {
        if let Role::Original(o) = &mut self.role {
            o.server.say(text);
            return;
        }
        let p = packet(CHAT, |w| {
            w.u32(self.id);
            w.str(text);
        });
        self.send(&p, None);
    }

    pub fn bye(&mut self) {
        if let Role::Original(o) = &mut self.role {
            o.server.land_own();
            o.server.leave();
            o.server.poll();
            return;
        }
        let p = packet(BYE, |w| w.u32(self.id));
        self.send(&p, None);
    }

    /// Hit targets for the remote aircraft.
    pub fn targets(&self, out: &mut Vec<crate::hitbox::Target>) {
        for r in &self.remotes {
            if r.states.is_empty() {
                continue;
            }
            let mut nodes = world::pose(&r.assets, &r.sim);
            r.airframe.apply(&mut nodes, &r.sim);
            out.push(
                crate::hitbox::Target::new(
                    ID_BASE + r.id as usize,
                    r.sim.pos,
                    r.sim.ori,
                    &nodes,
                    &r.assets.boxes,
                )
                .with_hulls(&r.assets.hulls),
            );
        }
    }

    /// Our round hit a remote aircraft: the damage is worked out here and sent to its owner.
    pub fn shot(&mut self, id: usize, node: usize, tnt: f64) {
        let Some(r) = self
            .remotes
            .iter_mut()
            .find(|r| ID_BASE + r.id as usize == id)
        else {
            return;
        };
        let toughness = r.assets.toughness;
        r.airframe.shot(&mut r.sim, node, tnt, &toughness);
    }

    /// Places the remote aircraft relative to the camera and returns their meshes.
    pub fn prepare(&mut self, rend: &Renderer, eye: DVec3) -> Vec<&GpuMesh> {
        for r in &mut self.remotes {
            if r.states.is_empty() {
                continue;
            }
            if r.gpu.is_none() {
                if let Some(m) = r.mesh.take() {
                    r.gpu = Some(rend.upload(&m));
                }
            }
            let Some(g) = &r.gpu else { continue };
            rend.set_transform(
                g,
                DMat4::from_rotation_translation(r.sim.ori, r.sim.pos - eye).as_mat4(),
            );
            let mut nodes = world::pose(&r.assets, &r.sim);
            r.airframe.apply(&mut nodes, &r.sim);
            rend.set_nodes(g, &nodes);
        }
        self.remotes
            .iter()
            .filter(|r| !r.states.is_empty())
            .filter_map(|r| r.gpu.as_ref())
            .collect()
    }
}

fn apply(sim: &mut Sim, a: &AircraftState, b: &AircraftState, k: f32) {
    let (pos, ori) = track::lerp(a, b, k);
    sim.pos = pos;
    sim.ori = ori;
    sim.vel = b.vel.as_dvec3();
    let c = b.ct;
    sim.ct.aileron = c[0] as f64;
    sim.ct.elevator = c[1] as f64;
    sim.ct.rudder = c[2] as f64;
    sim.ct.flaps = c[3] as f64;
    sim.ct.gear = c[4] as f64;
    sim.ct.throttle = c[5] as f64;
    sim.airbrake = c[6] as f64;
    sim.structure.destroyed = b.destroyed;
}

/// Yaw, pitch, roll (degrees) of an orientation, as `Rz(yaw)·Ry(pitch)·Rx(roll)`: the
/// runtime's internal `Orient` angles.
fn ypr_deg(q: glam::DQuat) -> [f32; 3] {
    let (z, y, x) = q.to_euler(glam::EulerRot::ZYX);
    [
        z.to_degrees() as f32,
        y.to_degrees() as f32,
        x.to_degrees() as f32,
    ]
}

/// A remote aircraft's state from an original-protocol update.
fn state_of(id: u32, u: &il2_formats::ntrk_play::NetUpdate) -> AircraftState {
    let [y, p, r] = u.ypr.map(|a| (a as f64).to_radians());
    let ori = glam::DQuat::from_rotation_z(y)
        * glam::DQuat::from_rotation_y(p)
        * glam::DQuat::from_rotation_x(r);
    let [a, e, rud] = u.controls.unwrap_or_default();
    AircraftState {
        id,
        pos: DVec3::from_array(u.pos),
        ori: ori.as_quat(),
        vel: glam::Vec3::from_array(u.vel),
        ct: [
            a,
            e,
            rud,
            u.flaps(),
            if u.ctl & 1 != 0 { 1.0 } else { 0.0 },
            u.engines.first().map_or(0.5, |e| (e.0 / 300.0).min(1.1)),
            if u.ctl & 64 != 0 { 1.0 } else { 0.0 },
        ],
        destroyed: false,
        triggers: u.wct,
    }
}

/// A fresh aircraft's weapon states for its spawn (`getWeaponsBitStates`): one bit per weapon
/// of the loadout (each filled slot of `weaponsRegister`), all set (every weapon has rounds).
pub fn weapon_bits(vfs: &Vfs, fms: &il2_data::FlightModels, class: &str, loadout: &str) -> Vec<u8> {
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let n = classes
        .aircraft_weapons(class)
        .and_then(|w| {
            w.loadouts
                .iter()
                .find(|(name, _)| name == loadout)
                .or_else(|| w.loadouts.iter().find(|(name, _)| name == "default"))
                .map(|(_, slots)| slots.iter().filter(|s| s.is_some()).count())
        })
        .unwrap_or(0);
    let mut out = vec![0u8; n.div_ceil(8)];
    for k in 0..n {
        out[k / 8] |= 1 << (k % 8);
    }
    out
}

/// An AI aircraft's state as an original-protocol update.
fn update_of_state(s: &AircraftState) -> il2_formats::ntrk_play::NetUpdate {
    use il2_formats::ntrk_play::NetUpdate;
    let c = s.ct;
    let flaps = match c[3] {
        f if f < 0.1 => 0,
        f if f < 0.27 => 2,
        f if f < 0.6 => 4,
        _ => 6,
    };
    let ctl = (c[4] > 0.5) as u8 | flaps | ((c[6] > 0.5) as u8) << 6;
    NetUpdate {
        flags: 1,
        lag_ms: 0,
        ctl,
        wct: s.triggers,
        pos: s.pos.to_array(),
        ypr: ypr_deg(s.ori.as_dquat()),
        rot: [0.0; 3],
        vel: s.vel.to_array(),
        accel: [0.0; 3],
        engines: vec![(c[5] * 250.0, 0.8)],
        controls: Some([c[0], c[1], c[2]]),
    }
}

/// Our state as an original-protocol update.
fn update_of(sim: &Sim, firing: bool) -> il2_formats::ntrk_play::NetUpdate {
    use il2_formats::ntrk_play::{update_flags, NetUpdate};
    let flaps = match sim.ct.flaps {
        f if f < 0.1 => 0,
        f if f < 0.27 => 2,
        f if f < 0.6 => 4,
        _ => 6,
    };
    let ctl = (sim.ct.gear > 0.5) as u8 | flaps | ((sim.airbrake > 0.5) as u8) << 6;
    let w = sim
        .engines
        .first()
        .map_or(0.0, |e| e.rpm() * std::f64::consts::PI / 30.0) as f32;
    NetUpdate {
        flags: if sim.on_ground {
            update_flags::ON_GROUND
        } else {
            0
        } | 1,
        lag_ms: 0,
        ctl,
        wct: if firing { 3 } else { 0 },
        pos: sim.pos.to_array(),
        ypr: ypr_deg(sim.ori),
        rot: sim.w.as_vec3().to_array(),
        vel: sim.vel.as_vec3().to_array(),
        accel: [0.0; 3],
        engines: vec![(w, 0.8)],
        controls: Some([sim.ct.aileron, sim.ct.elevator, sim.ct.rudder].map(|v| v as f32)),
    }
}

/// A change to our aircraft's systems that another pilot's copy worked out (the original's
/// aircraft state commands, `docs/network/relay.md`): code, then two values.
pub fn apply_state_change(sim: &mut Sim, code: u8, a: u8, b: u8) {
    let (i, v) = (a as usize, b);
    let engines = sim.systems.engines.len();
    match code {
        1 if i < engines => sim.set_engine(i, v),
        2 if i < engines => sim.engine_specific(i, v as i32),
        9 if i < 4 => sim.set_tank(i, v),
        10 if i < 4 => sim.explode_tank(i),
        11 if sim.systems.oil.get(i) == Some(&0) && v == 1 => sim.hit_oil(i),
        17 if i < sim.systems.crew.len() => {
            // Crew health goes only up to 100 (dead above 95).
            let to = if v > 95 { 100 } else { v };
            let more = to as i32 - sim.systems.crew[i] as i32;
            if more > 0 {
                sim.hit_crew(i, more);
            }
        }
        21 => sim.cut_controls(v as usize),
        22 => sim.internal_damage(v as i32),
        _ => {}
    }
}

/// An owner's report of its aircraft's systems, copied onto our copy of it (for its smoke and
/// fire).
fn mirror_state(sim: &mut Sim, code: u8, a: u8, b: u8) {
    let s = &mut sim.systems;
    let i = a as usize;
    match code {
        1 if i < s.engines.len() => s.engines[i] = b,
        9 if i < 4 => s.tanks[i] = b,
        11 if i < s.oil.len() => s.oil[i] = b,
        17 if i < s.crew.len() => s.crew[i] = b,
        _ => {}
    }
}

#[cfg(test)]
mod lobby_tests {
    use super::*;

    #[test]
    fn lobby_answer_reads_back() {
        let list = vec![
            LobbyPlace {
                place: Place {
                    wing: "r0100".into(),
                    slot: 0,
                    class: "air.YAK_3".into(),
                    army: 1,
                },
                pilot: "Anna".into(),
            },
            LobbyPlace {
                place: Place {
                    wing: "g0111".into(),
                    slot: 3,
                    class: "air.BF_109G6".into(),
                    army: 2,
                },
                pilot: String::new(),
            },
        ];
        let m = "Missions/Net/coop/1/a.mis".to_owned();
        assert_eq!(parse_lobby(&lobby_answer(&list, &m)), Some((list, m)));
        assert_eq!(parse_lobby(&lobby_request()), None);
    }
}

/// An aircraft network name the original's spawn handler can parse: a regiment (letters,
/// digits and `_`), then the squadron and wing digits and a two-digit number.
fn valid_net_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() > 4
        && b.len() <= 40
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && b[b.len() - 4..].iter().all(u8::is_ascii_digit)
}

#[cfg(test)]
mod net_name_tests {
    #[test]
    fn names() {
        assert!(super::valid_net_name("I_JG522007"));
        assert!(super::valid_net_name("r010001"));
        assert!(!super::valid_net_name("0001"));
        assert!(!super::valid_net_name("I JG52207"));
        assert!(!super::valid_net_name("I_JG52x07"));
    }
}

/// Saves a mission the server sent where the game loads it from (a temporary folder, the
/// file named after the server's path).
fn save_mission(name: &str, text: &str) -> Result<std::path::PathBuf, String> {
    let dir = std::env::temp_dir().join("openil2-net");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(if file.is_empty() {
        "mission.mis".into()
    } else {
        file
    });
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The rounds in a `13` (`docs/network/coop.md`, "Gunners"): two bytes per gun between the
/// cockpit and the gunner's reference, `0xffff` unlimited.
fn manned_rounds(body: &[u8]) -> Vec<i16> {
    body.get(2..body.len().saturating_sub(2))
        .unwrap_or(&[])
        .chunks_exact(2)
        .map(|c| i16::from_be_bytes([c[0], c[1]]))
        .collect()
}

#[cfg(test)]
mod manned_tests {
    #[test]
    fn rounds_of_a_cockpit_auto() {
        // Cockpit 1, two guns with 500 rounds and unlimited, the gunner's reference.
        let body = [13, 1, 0x01, 0xf4, 0xff, 0xff, 0xc0, 0x02];
        assert_eq!(super::manned_rounds(&body), vec![500, -1]);
        assert!(super::manned_rounds(&[13, 1, 0xc0, 0x02]).is_empty());
    }
}
