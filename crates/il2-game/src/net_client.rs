//! Joining an original-protocol game (an original game's server, or OpenIL2 hosting a
//! dogfight): the client's side of `docs/network/handshake.md`, `objects.md`, `mission.md`
//! and `relay.md`.

use crate::net_server::{aircraft_classes, born_places, properties, GameEvent, Link};
use il2_net::aircraft::AircraftSpawn;
use il2_net::channel::{Channel, Control, Incoming, Msg, OBJ_CONTROL, OBJ_DESTROY, OBJ_SPAWN};
use il2_net::control::{
    class_id, ControlMsg, Spawn, CTL_ANSWER, CTL_ASK, CTL_NAK, CTL_NEW_CLIENT, CTL_REQUEST,
    NET_CONTROL,
};
use il2_net::mission::{
    FingerTables, SectFile, MISSION, M_ACTORS, M_ACTORS_DONE, M_HELLO, M_SEND, M_SENT,
};
use il2_net::objects::{UserSpawn, NET_GUNNER, NET_SERVER_PARAMS, NET_USER};
use il2_net::relay::{ChatMsg, CHAT};
use il2_net::{ChannelKey, Oob, VERSION};
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

/// Our user object's id.
const USER_ID: u16 = 256;
/// Our channel id (the joining side's are even).
const CLIENT_ID: i32 = 2;

macro_rules! say {
    ($c:expr, $($t:tt)*) => {
        if $c.log {
            eprintln!("{:8.3} {}", $c.start.elapsed().as_secs_f64(), format!($($t)*));
        }
    };
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Our end of a joined game.
pub struct Client {
    sock: UdpSocket,
    server: SocketAddr,
    ch: Channel,
    start: Instant,
    name: String,
    pub log: bool,
    control: Option<u16>,
    ready_sent: bool,
    /// User objects (the server's ids) and their names; the first is the server's own.
    users: HashMap<u16, String>,
    mission_obj: Option<u16>,
    mission_parts: Vec<Vec<u8>>,
    mission: Option<SectFile>,
    /// The mission's path under `Missions/` as the server named it.
    pub mission_name: String,
    /// The actor list arrived and we told the server we loaded.
    loaded: bool,
    chat_obj: Option<u16>,
    born_reply: Option<(u8, i32)>,
    classes: HashMap<i32, (String, String)>,
    /// Other pilots' aircraft (the server's ids) and who flies them.
    aircraft: HashMap<u16, String>,
    /// Our aircraft's id, while it flies; the next id to use.
    own: Option<u16>,
    next_id: u16,
    texts: HashMap<String, String>,
    events: Vec<GameEvent>,
    closed: Option<String>,
    seen: HashSet<i32>,
    password: Option<String>,
    fingers: Option<FingerTables>,
    /// The users' scores as the server last told them (`4`, `6` from its user), by name.
    scores: HashMap<String, f32>,
    /// The mission's actor ids as the server gave them (`3` messages).
    actor_ids: Vec<u16>,
    actor_set: HashSet<u16>,
    /// Messages to mission actors not yet read; the game has paired the actors; the
    /// `[Buildings]` manager's id.
    actor_msgs: Vec<(u16, Vec<u8>)>,
    /// The mission's vehicles (`relay.md`, "Columns").
    vehicle_ids: std::collections::HashSet<u16>,
    /// The mission's ships (`relay.md`, "Ships", "Big ships").
    ship_ids: std::collections::HashSet<u16>,
    /// Pilots at guns (`NetGunner`).
    gunners: std::collections::HashSet<u16>,
    /// Our damage to big ships' parts not yet reported (under 1/128): ship and part.
    ship_dmg: std::collections::HashMap<(u16, usize), (f64, bool)>,
    /// The mission's train wagons (`relay.md`, "Trains").
    train_ids: std::collections::HashSet<u16>,
    bound: bool,
    houses_id: Option<u16>,
    /// Co-op (`docs/network/coop.md`): the server says so; its parameters object; the place
    /// the server gave us (once it answered); the start's stamp and time, and whether `5` came.
    coop: bool,
    params_obj: Option<u16>,
    coop_place: Option<Option<usize>>,
    sync_stamp: Option<u8>,
    start_at: Option<u64>,
    go: bool,
    started: bool,
    /// The server ended the mission we flew (its mission object went); the next one is
    /// ready once its actor list has come (`loaded`).
    mission_over: bool,
}

impl Client {
    /// Joins the game at `addr` as `name` and waits until the mission has arrived.
    pub fn join(
        vfs: &il2_vfs::Vfs,
        fms: &il2_data::FlightModels,
        addr: &str,
        name: &str,
        password: Option<&str>,
        log: bool,
    ) -> Result<Client, String> {
        let classes = il2_data::Classes::new(vfs, &fms.keys);
        let fingers = classes.finger_tables().map(|(a, b)| FingerTables { a, b });
        let key_table = classes
            .net_key_table()
            .ok_or("no network key table in the install")?;
        let server = addr
            .to_socket_addrs()
            .map_err(|e| format!("{addr}: {e}"))?
            .next()
            .ok_or(format!("{addr}: no address"))?;
        let sock = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
        sock.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stamp = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_millis()) as i32)
            & 0x7fff_ffff;
        let connect = Oob::Connect {
            version: VERSION.into(),
            client_id: CLIENT_ID,
            stamp,
        }
        .encode();
        // Ask every half second until the server answers (30 s at most).
        let t0 = Instant::now();
        let mut asked: Option<Instant> = None;
        let mut buf = [0u8; 65536];
        let server_id = loop {
            if t0.elapsed() > Duration::from_secs(30) {
                return Err(format!("joining {addr}: no answer"));
            }
            if asked.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
                let _ = sock.send_to(&connect, server);
                asked = Some(Instant::now());
            }
            match sock.recv_from(&mut buf) {
                Ok((n, from)) if from == server => match Oob::decode(&buf[..n]) {
                    Some(Oob::Connected {
                        version,
                        client_id,
                        stamp: s,
                        server_id,
                    }) if version == VERSION && client_id == CLIENT_ID && s == stamp => {
                        break server_id;
                    }
                    Some(Oob::Reject { reason, .. }) => {
                        return Err(format!("{addr} refused: {reason}"));
                    }
                    _ => {}
                },
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let key = ChannelKey::derive(stamp, server_id, CLIENT_ID, &key_table);
        let mut ch = Channel::new(CLIENT_ID as u16, server_id as u16, 7, key, 0);
        ch.send_guaranteed(
            OBJ_CONTROL,
            Control::RequestCreating {
                flags: 7,
                speed_milli: 25000,
                control: Some(0),
            }
            .encode(),
        );
        let mut c = Client {
            sock,
            server,
            ch,
            start: t0,
            name: name.to_owned(),
            log,
            control: None,
            ready_sent: false,
            users: HashMap::new(),
            mission_obj: None,
            mission_parts: Vec::new(),
            mission: None,
            mission_name: String::new(),
            loaded: false,
            chat_obj: None,
            born_reply: None,
            classes: aircraft_classes(vfs),
            aircraft: HashMap::new(),
            own: None,
            next_id: USER_ID,
            texts: vfs
                .read("i18n/netmessages.properties")
                .map(|d| properties(&String::from_utf8_lossy(&d)))
                .unwrap_or_default(),
            events: Vec::new(),
            closed: None,
            seen: HashSet::new(),
            password: password.map(str::to_owned),
            fingers,
            scores: HashMap::new(),
            actor_ids: Vec::new(),
            actor_set: HashSet::new(),
            actor_msgs: Vec::new(),
            vehicle_ids: Default::default(),
            ship_ids: Default::default(),
            ship_dmg: Default::default(),
            gunners: Default::default(),
            train_ids: Default::default(),
            bound: false,
            houses_id: None,
            coop: false,
            params_obj: None,
            coop_place: None,
            sync_stamp: None,
            start_at: None,
            go: false,
            started: false,
            mission_over: false,
        };
        say!(
            c,
            "joined {addr} as channel {CLIENT_ID} (server {server_id})"
        );
        let t1 = Instant::now();
        while !c.loaded {
            if let Some(r) = &c.closed {
                return Err(format!("{addr}: {r}"));
            }
            if t1.elapsed() > Duration::from_secs(120) {
                return Err(format!("{addr}: no mission"));
            }
            c.poll_net();
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(c)
    }

    /// The mission as text.
    /// The mission is over: what we knew of it goes, ready for the server's next one (its
    /// actors and our aircraft went with it).
    fn end_mission(&mut self) {
        self.mission_over = true;
        self.mission_parts.clear();
        self.mission = None;
        self.loaded = false;
        self.aircraft.clear();
        self.own = None;
        self.actor_ids.clear();
        self.actor_set.clear();
        self.actor_msgs.clear();
        self.vehicle_ids.clear();
        self.ship_ids.clear();
        self.gunners.clear();
        self.ship_dmg.clear();
        self.train_ids.clear();
        self.bound = false;
        self.houses_id = None;
        self.coop_place = None;
        self.sync_stamp = None;
        self.start_at = None;
        self.go = false;
        self.started = false;
    }

    pub fn mission_text(&self) -> String {
        self.mission
            .as_ref()
            .map(|m| m.to_text())
            .unwrap_or_default()
    }

    fn ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn poll_net(&mut self) {
        let mut buf = [0u8; 65536];
        while let Ok((n, from)) = self.sock.recv_from(&mut buf) {
            if from != self.server || Oob::decode(&buf[..n]).is_some() {
                continue;
            }
            let now = self.ms();
            match self.ch.receive(now, &buf[..n]) {
                Ok(msgs) => {
                    for m in msgs {
                        self.incoming(m);
                    }
                }
                Err(e) => say!(self, "bad packet: {e:?}"),
            }
        }
        let now = self.ms();
        if let Some(p) = self.ch.poll(now) {
            let _ = self.sock.send_to(&p, self.server);
        }
        if self.ch.timed_out(now) && self.closed.is_none() {
            self.closed = Some("timeout".into());
            self.events
                .push(GameEvent::Message("Connection to the server lost".into()));
        }
    }

    fn incoming(&mut self, m: Incoming) {
        match m {
            Incoming::Filtered(f) => {
                let id = f.obj & 0x7fff;
                if f.obj & 0x8000 != 0 && self.gunners.contains(&id) {
                    // A pilot at a gun (`NetGunner`): its turret's aim and trigger.
                    if let Some((yaw, pitch, fire)) = crate::net_server::gunner_aim(&f.body) {
                        self.events.push(GameEvent::GunnerAim {
                            gid: id,
                            yaw,
                            pitch,
                            fire,
                        });
                    }
                } else if f.obj & 0x8000 != 0 && self.aircraft.contains_key(&id) {
                    if let Some(update) = il2_formats::ntrk_play::NetUpdate::parse(&f.body) {
                        self.events.push(GameEvent::Update { gid: id, update });
                    }
                } else if f.obj & 0x8000 != 0 && self.vehicle_ids.contains(&id) {
                    // A column's vehicle: move (`77`/`109`) or stop (`83`) orders.
                    if let Some((dst, secs)) = crate::net_server::read_vehicle_move(&f.body) {
                        self.events.push(GameEvent::VehicleMove { id, dst, secs });
                    } else if f.body.first() == Some(&83) {
                        self.events.push(GameEvent::VehicleMove {
                            id,
                            dst: [0.0; 3],
                            secs: 0.0,
                        });
                    }
                } else if f.obj & 0x8000 != 0 && self.actor_set.contains(&id) {
                    // Co-op: the server's AI aircraft (mission actors) as they fly.
                    if let Some(update) = il2_formats::ntrk_play::NetUpdate::parse(&f.body) {
                        self.events.push(GameEvent::AiUpdate { actor: id, update });
                    }
                } else if f.obj & 0x8000 != 0 && Some(id) == self.params_obj {
                    self.params_msg(&f.body);
                }
            }
            Incoming::Guaranteed(m) => self.guaranteed(m),
        }
    }

    fn guaranteed(&mut self, m: Msg) {
        match m.obj {
            OBJ_CONTROL => {
                if let Some(Control::Close(r)) = Control::parse(&m.body) {
                    let r = r.filter(|r| !r.is_empty()).unwrap_or("closed".into());
                    self.events
                        .push(GameEvent::Message(format!("Disconnected: {r}")));
                    self.closed = Some(r);
                }
            }
            OBJ_SPAWN => {
                if let Some(s) = Spawn::parse(&m.body) {
                    self.spawn(s);
                }
            }
            OBJ_DESTROY if m.body.len() >= 2 => {
                let r = u16::from_be_bytes([m.body[m.body.len() - 2], m.body[m.body.len() - 1]]);
                let id = r & 0x7fff;
                if self.aircraft.remove(&id).is_some() | self.gunners.remove(&id) {
                    self.events.push(GameEvent::Gone { gid: id });
                }
                if Some(id) == self.mission_obj {
                    say!(self, "the server ended the mission");
                    self.mission_obj = None;
                    self.end_mission();
                    self.events.push(GameEvent::Message(
                        "The server ended the mission: on to the next one".into(),
                    ));
                }
                self.users.remove(&id);
            }
            o if o & 0x8000 != 0 => {
                let id = o & 0x7fff;
                if Some(id) == self.control {
                    self.control_msg(&m.body);
                } else if Some(id) == self.mission_obj {
                    self.mission_msg(&m.body);
                } else if Some(id) == self.chat_obj {
                    self.chat(&m.body);
                } else if Some(id) == self.params_obj {
                    self.params_msg(&m.body);
                } else if self.users.contains_key(&id)
                    && matches!(m.body.first(), Some(&(14 | 16)))
                    && m.body.len() >= 3
                {
                    self.lobby_msg(&m.body);
                } else if self.aircraft.contains_key(&id) {
                    self.events.push(GameEvent::Remote {
                        gid: id,
                        body: m.body,
                    });
                } else if self.actor_set.contains(&id) {
                    // Mission actors' news waits until the game has paired the actors.
                    self.actor_msgs.push((id, m.body));
                    if self.bound {
                        self.actor_news();
                    }
                } else if self.users.contains_key(&id)
                    && matches!(m.body.first(), Some(&(24 | 25 | 27 | 28)))
                {
                    self.statics_msg(&m.body);
                } else if self.users.contains_key(&id)
                    && matches!(
                        m.body.first(),
                        Some(&(il2_net::stat::STAT | il2_net::stat::STAT_CUR))
                    )
                    && m.body.len() >= 3 + il2_net::stat::STAT_LEN
                {
                    // A user's statistics: the record, then the user (ours unflagged).
                    let n = m.body.len();
                    let r = u16::from_be_bytes([m.body[n - 2], m.body[n - 1]]);
                    let who = if r & 0x8000 == 0 && r == USER_ID {
                        Some(self.name.clone())
                    } else {
                        self.users.get(&(r & 0x7fff)).cloned()
                    };
                    if let (Some(who), Some(st)) =
                        (who, il2_net::stat::UserStat::parse(&m.body[1..]))
                    {
                        say!(self, "statistics of {who}: score {}", st.score());
                        self.scores.insert(who, st.score());
                    }
                }
            }
            USER_ID => {
                // The server's answer to our born place: the place and our parking spot.
                if m.body.len() >= 6 && m.body[0] == 3 {
                    let stay = i32::from_be_bytes([m.body[2], m.body[3], m.body[4], m.body[5]]);
                    say!(self, "born place {}: parking spot {stay}", m.body[1]);
                    self.born_reply = Some((m.body[1], stay));
                }
            }
            o if Some(o) == self.own => {
                say!(self, "to our aircraft: {}", hex(&m.body));
                self.events.push(GameEvent::ToOwn(m.body));
            }
            o => say!(self, "guaranteed {o:#06x}: {}", hex(&m.body)),
        }
    }

    /// Reads the mission actors' news: house deaths and house states (`HouseManager`), deaths
    /// of statics and guns (`68`, the killer referenced) and their states on joining (`73`, a
    /// short: dead when positive).
    fn actor_news(&mut self) {
        let ref_at = |b: &[u8]| {
            let n = b.len();
            if n >= 3 {
                u16::from_be_bytes([b[n - 2], b[n - 1]])
            } else {
                0
            }
        };
        for (id, body) in std::mem::take(&mut self.actor_msgs) {
            if Some(id) == self.houses_id {
                if body.len() == 10 {
                    // A block of 64 houses: the alive bits.
                    let block = u16::from_be_bytes([body[0], body[1]]) as u32;
                    let mask = i64::from_be_bytes(body[2..10].try_into().unwrap());
                    say!(self, "houses {}…: alive bits {mask:#018x}", block * 64);
                    for k in 0..64 {
                        if mask & (1 << k) == 0 {
                            self.events.push(GameEvent::HouseDead {
                                n: block * 64 + k,
                                by: 0,
                            });
                        }
                    }
                } else if body.len() >= 6 {
                    let n = u32::from_be_bytes([body[0], body[1], body[2], body[3]]);
                    let r = ref_at(&body);
                    say!(self, "house {n} destroyed by {}", r & 0x7fff);
                    self.events.push(GameEvent::HouseDead {
                        n,
                        by: if r & 0x8000 != 0 { r & 0x7fff } else { 0 },
                    });
                }
                continue;
            }
            if self.train_ids.contains(&id) {
                // Wagons: `68` destroyed (the killer); `73` (wagons) and `83`/`115`
                // (locomotives) start with the life, dead at 0 or less.
                let life = body
                    .get(1..5)
                    .map_or(1.0, |b| f32::from_be_bytes(b.try_into().unwrap()));
                match body.first() {
                    Some(68) => {
                        let r = ref_at(&body);
                        let by = if r & 0x8000 != 0 { r & 0x7fff } else { 0 };
                        say!(self, "wagon {id} destroyed by {by}");
                        self.events.push(GameEvent::GroundDead { id, by });
                    }
                    Some(73 | 83 | 115) if life <= 0.0 => {
                        self.events.push(GameEvent::GroundDead { id, by: 0 });
                    }
                    _ => {}
                }
                continue;
            }
            if self.ship_ids.contains(&id) {
                // Small ships: `68` sunk (time, killer), `73` the time of death (−1 afloat).
                // Big ships also: `83` parts, `100` settling; their `68` carries the
                // sinking after the killer (`relay.md`, "Big ships").
                if matches!(body.first(), Some(83 | 100)) {
                    say!(self, "ship {id}: {}", hex(&body));
                    self.events.push(GameEvent::ShipMessage { id, body });
                    continue;
                }
                let t = body
                    .get(1..9)
                    .map_or(-1, |b| i64::from_be_bytes(b.try_into().unwrap()));
                match body.first() {
                    Some(68) if t >= 0 => {
                        let r = if body.len() > 11 {
                            u16::from_be_bytes([body[9], body[10]])
                        } else {
                            ref_at(&body)
                        };
                        let by = if body.len() >= 11 && r & 0x8000 != 0 {
                            r & 0x7fff
                        } else {
                            0
                        };
                        say!(self, "ship {id} sunk by {by}");
                        self.events.push(GameEvent::GroundDead { id, by });
                    }
                    Some(73) if t >= 0 => {
                        say!(self, "ship {id} already sunk");
                        self.events.push(GameEvent::GroundDead { id, by: 0 });
                    }
                    _ => {}
                }
                continue;
            }
            if self.vehicle_ids.contains(&id) {
                // Vehicles: `73` alive with its pose, `105` dead, `65`/`67`/`68` deaths.
                if matches!(body.first(), Some(105 | 65 | 67 | 68)) {
                    let r = ref_at(&body);
                    let by = if body[0] != 105 && body[0] != 67 && r & 0x8000 != 0 {
                        r & 0x7fff
                    } else {
                        0
                    };
                    say!(self, "vehicle {id} destroyed by {by}");
                    self.events.push(GameEvent::GroundDead { id, by });
                }
                continue;
            }
            match body.first() {
                Some(68) => {
                    let r = ref_at(&body);
                    let by = if r & 0x8000 != 0 { r & 0x7fff } else { 0 };
                    say!(self, "ground object {id} destroyed by {by}");
                    self.events.push(GameEvent::GroundDead { id, by });
                }
                Some(73) if body.len() >= 3 && i16::from_be_bytes([body[1], body[2]]) > 0 => {
                    say!(self, "ground object {id} already destroyed");
                    self.events.push(GameEvent::GroundDead { id, by: 0 });
                }
                // Co-op: the server's AI aircraft's news (cuts, explosion, death).
                Some(_) if self.coop => {
                    say!(self, "mission aircraft {id}: {}", hex(&body));
                    self.events.push(GameEvent::AiNews { actor: id, body });
                }
                _ => {}
            }
        }
    }

    /// The map's houses and bridges (`Statics`, messages of the users): a house destroyed
    /// (`24`: block key, house, the killer), a block's state (`25`: key, destruction bytes), a
    /// bridge half destroyed (`27`: bridge, segment, half, the killer), a bridge's state (`28`:
    /// bridge, state bits).
    fn statics_msg(&mut self, b: &[u8]) {
        let short = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        let int = |i: usize| i32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        match b[0] {
            24 if b.len() >= 7 => {
                say!(self, "map house {}/{} destroyed", int(1), short(5));
                self.events.push(GameEvent::MapHouseDead {
                    key: int(1),
                    n: short(5),
                })
            }
            25 if b.len() >= 5 => {
                say!(self, "map house block {} state", int(1));
                self.events.push(GameEvent::MapHouses {
                    key: int(1),
                    bytes: b[5..].to_vec(),
                })
            }
            27 if b.len() >= 6 => {
                say!(
                    self,
                    "bridge {} segment {} half {} destroyed",
                    short(1),
                    short(3),
                    b[5]
                );
                self.events.push(GameEvent::BridgeDead {
                    b: short(1),
                    seg: short(3),
                    half: b[5],
                })
            }
            28 if b.len() >= 3 => {
                say!(
                    self,
                    "bridge {} state {:02x?}",
                    short(1),
                    &b[3..4.min(b.len())]
                );
                self.events.push(GameEvent::Bridge {
                    b: short(1),
                    bytes: b[3..].to_vec(),
                })
            }
            _ => {}
        }
    }

    /// Co-op lobby news from the server's user: a user's place (`14`: place, the user) or a user
    /// ready (`16`: the user). Ours is the reference to our own user (unflagged).
    fn lobby_msg(&mut self, b: &[u8]) {
        let n = b.len();
        let r = u16::from_be_bytes([b[n - 2], b[n - 1]]);
        let ours = r & 0x8000 == 0 && r == USER_ID;
        let who = if ours {
            self.name.clone()
        } else {
            self.users.get(&(r & 0x7fff)).cloned().unwrap_or_default()
        };
        match b[0] {
            14 => {
                let p = (b[1] != 255).then_some(b[1] as usize);
                say!(self, "co-op: {who} has place {p:?}");
                if ours {
                    self.coop_place = Some(p);
                }
                self.events.push(GameEvent::CoopPlace { who, place: p });
            }
            _ => {
                say!(self, "co-op: {who} is ready");
                self.events.push(GameEvent::CoopReady { who });
            }
        }
    }

    /// The server parameters' start messages: enter (`1`), the start's stamp and time (`3`),
    /// the start set (`5`).
    fn params_msg(&mut self, b: &[u8]) {
        let Some(obj) = self.params_obj else { return };
        let answer = |stamp: Option<u8>, ch: &mut Channel| {
            let mut body = match stamp {
                None => vec![2],
                Some(s) => vec![4, s],
            };
            body.extend_from_slice(&(USER_ID | 0x8000).to_be_bytes());
            ch.send_guaranteed(obj, body);
        };
        match b.first() {
            Some(1) if b.len() >= 2 => {
                say!(self, "co-op: entering (stamp {})", b[1]);
                self.sync_stamp = Some(b[1]);
                answer(None, &mut self.ch);
            }
            Some(3) if b.len() >= 6 => {
                let ms = i32::from_be_bytes([b[2], b[3], b[4], b[5]]).max(0) as u64;
                let at = self.ms() + ms;
                if self.sync_stamp != Some(b[1]) {
                    say!(self, "co-op: stamp {}, start in {ms} ms", b[1]);
                    answer(Some(b[1]), &mut self.ch);
                    self.sync_stamp = Some(b[1]);
                    self.start_at = Some(at);
                } else if self.start_at.is_none_or(|t| at < t) {
                    self.start_at = Some(at);
                }
            }
            Some(5) => {
                say!(self, "co-op: the start is set");
                self.go = true;
            }
            _ => {}
        }
    }

    fn spawn(&mut self, s: Spawn) {
        let c = s.class;
        if c == class_id(NET_CONTROL) {
            self.control = Some(s.id);
            let check_in = ControlMsg {
                cmd: CTL_NEW_CLIENT,
                channel: -1,
                text: None,
                host: 0,
            };
            self.ch.send_guaranteed(s.id, check_in.encode());
        } else if c == class_id(NET_USER) {
            if let Some(u) = UserSpawn::parse(&s.data) {
                say!(self, "user {} is {:?}", s.id, u.name);
                self.users.insert(s.id, u.name);
            }
        } else if c == class_id(NET_SERVER_PARAMS) {
            self.params_obj = Some(s.id);
            if let Some(p) = il2_net::objects::ServerParams::parse(&s.data) {
                self.coop = p.flags & 7 == 1;
                if self.coop {
                    say!(self, "the server plays co-op");
                }
            }
            if !self.ready_sent {
                self.ch.send_guaranteed(USER_ID | 0x8000, vec![1]);
                self.ready_sent = true;
            }
        } else if c == class_id(MISSION) {
            self.mission_obj = Some(s.id);
            self.ch.send_guaranteed(s.id, vec![M_HELLO]);
        } else if c == class_id(CHAT) {
            self.chat_obj = Some(s.id);
        } else if c == class_id(NET_GUNNER) {
            if let Some((aircraft, cockpit)) = crate::net_server::gunner_spawn(&s.data) {
                say!(
                    self,
                    "a gunner ({}) mans {aircraft}, cockpit {cockpit}",
                    s.id
                );
            }
            self.gunners.insert(s.id);
        } else if let Some((name, key)) = self.classes.get(&c).cloned() {
            if let Some(spawn) = AircraftSpawn::parse(&s.data) {
                let pilot = self
                    .users
                    .get(&(spawn.user & 0x7fff))
                    .cloned()
                    .unwrap_or_else(|| spawn.name.clone());
                say!(self, "{pilot} flies {name} as {} ({})", s.id, spawn.name);
                self.aircraft.insert(s.id, pilot.clone());
                self.events.push(GameEvent::Added {
                    gid: s.id,
                    pilot,
                    key,
                    spawn,
                });
            }
        } else if self.seen.insert(c) {
            say!(self, "spawn of class {c:#x} as {}", s.id);
        }
    }

    fn control_msg(&mut self, body: &[u8]) {
        let Some(m) = ControlMsg::parse(body) else {
            return;
        };
        match m.cmd {
            CTL_ASK => {
                say!(self, "approved");
                let user = UserSpawn {
                    name: self.name.clone(),
                    born_place: None,
                    place: None,
                    first_channel: 0,
                    track_writer: false,
                    path: Vec::new(),
                };
                let spawn = Spawn {
                    class: class_id(NET_USER),
                    id: USER_ID,
                    data: user.encode(),
                };
                self.ch.send_guaranteed(OBJ_SPAWN, spawn.encode());
            }
            CTL_NAK => self.closed = Some(m.text.unwrap_or("refused".into())),
            CTL_REQUEST => {
                // The password challenge: `SP <key>`.
                let text = m.text.unwrap_or_default();
                let key = text.strip_prefix("SP ").map(str::trim);
                match (key, &self.password, &self.fingers, self.control) {
                    (Some(key), Some(pw), Some(t), Some(obj)) => {
                        let answer = ControlMsg {
                            cmd: CTL_ANSWER,
                            channel: -1,
                            text: Some(il2_net::control::password_answer(t, key, pw)),
                            host: 0,
                        };
                        self.ch.send_guaranteed(obj, answer.encode());
                    }
                    (Some(_), None, _, _) => {
                        self.closed = Some("the server wants a password (--password)".into())
                    }
                    _ => say!(self, "control request {text:?}"),
                }
            }
            _ => {}
        }
    }

    fn mission_msg(&mut self, body: &[u8]) {
        let Some(obj) = self.mission_obj else { return };
        match body.first().copied() {
            Some(M_HELLO) => {
                let n = body.get(1).copied().unwrap_or(0) as usize;
                self.mission_name =
                    String::from_utf8_lossy(body.get(2..2 + n).unwrap_or(&[])).into_owned();
                say!(self, "mission {}", self.mission_name);
                // Always fetch it: the server's copy is the one that counts.
                self.ch.send_guaranteed(obj, vec![M_SEND]);
            }
            Some(M_SEND) => self.mission_parts.push(body.to_vec()),
            Some(M_ACTORS) => {
                for c in body[1..].chunks_exact(2) {
                    let id = u16::from_be_bytes([c[0], c[1]]);
                    self.actor_ids.push(id);
                    self.actor_set.insert(id);
                }
            }
            Some(M_SENT) => {
                self.mission = SectFile::from_stream(&self.mission_parts);
                self.ch.send_guaranteed(obj, vec![M_ACTORS]);
            }
            Some(M_ACTORS_DONE) => {
                self.loaded = true;
                self.ch.send_guaranteed(obj, vec![M_ACTORS_DONE]);
            }
            Some(20) => self
                .events
                .push(GameEvent::Message("The mission has ended".into())),
            _ => {}
        }
    }

    fn chat(&mut self, body: &[u8]) {
        let Some(m) = ChatMsg::parse(body) else {
            return;
        };
        let refs: Vec<u16> = body[body.len() - 2 * m.refs..]
            .chunks(2)
            .map(|r| u16::from_be_bytes([r[0], r[1]]) & 0x7fff)
            .collect();
        let user = |r: Option<&u16>| {
            r.and_then(|r| self.users.get(r))
                .cloned()
                .unwrap_or_default()
        };
        let line = match (m.flags & 14) >> 1 {
            0 => format!("{}: {}", user(refs.first()), m.text),
            mode @ (2 | 3) => {
                let names: Vec<String> = refs
                    .iter()
                    .skip(1)
                    .take(mode as usize - 1)
                    .map(|r| user(Some(r)))
                    .collect();
                self.translate(&m.text, &names)
            }
            _ => self.translate(&m.text, &m.strings),
        };
        say!(self, "chat: {line}");
        self.events.push(GameEvent::Message(line));
    }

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
}

impl Link for Client {
    fn next_ready(&self) -> bool {
        self.mission_over && self.loaded
    }
    fn take_next(&mut self) -> Option<(String, String)> {
        if !(self.mission_over && self.loaded) {
            return None;
        }
        self.mission_over = false;
        Some((self.mission_name.clone(), self.mission_text()))
    }
    fn set_vehicles(&mut self, ids: &[u16]) {
        self.vehicle_ids = ids.iter().copied().collect();
    }
    fn set_ships(&mut self, ids: &[u16]) {
        self.ship_ids = ids.iter().copied().collect();
    }
    fn ship_damage(&mut self, id: u16, parts: &[(usize, f64, bool)]) {
        // `mirror_send_bufferized_Damage`: per part the damage in 128ths (less one) with the
        // right side in the top bit, and us as the one who did it; damage under 1/128 waits.
        let by = self.own.map_or(0, |o| o | 0x8000);
        for &(k, d, r) in parts {
            let e = self.ship_dmg.entry((id, k)).or_insert((0.0, r));
            e.0 += d;
            e.1 = r;
        }
        let ready: Vec<(usize, f64, bool)> = self
            .ship_dmg
            .iter()
            .filter(|(key, v)| key.0 == id && v.0 >= 1.0 / 128.0)
            .map(|(key, v)| (key.1, v.0, v.1))
            .collect();
        for chunk in ready.chunks(14) {
            let mut m = vec![80];
            for &(k, d, r) in chunk {
                self.ship_dmg.remove(&(id, k));
                if k > 255 {
                    continue;
                }
                let b = ((d * 128.0) as i32 - 1).clamp(0, 127) as u8 | if r { 128 } else { 0 };
                m.push(k as u8);
                m.push(b);
                m.extend(by.to_be_bytes());
            }
            if m.len() > 1 {
                self.ch.send_filtered(id, None, m);
            }
        }
    }
    fn set_trains(&mut self, ids: &[u16]) {
        self.train_ids = ids.iter().copied().collect();
    }
    fn bind_actors(&mut self, houses: Option<u16>) {
        self.houses_id = houses;
        self.bound = true;
        self.actor_news();
    }
    fn map_house_death(&mut self, key: i32, n: u16) {
        let by = self.own.map_or(0, |o| o | 0x8000);
        let mut body = vec![24];
        body.extend_from_slice(&key.to_be_bytes());
        body.extend_from_slice(&n.to_be_bytes());
        body.extend_from_slice(&by.to_be_bytes());
        self.ch.send_guaranteed(USER_ID | 0x8000, body);
    }
    fn bridge_death(&mut self, b: u16, seg: u16, half: u8) {
        let by = self.own.map_or(0, |o| o | 0x8000);
        let mut body = vec![26];
        body.extend_from_slice(&b.to_be_bytes());
        body.extend_from_slice(&seg.to_be_bytes());
        body.push(half);
        body.extend_from_slice(&by.to_be_bytes());
        self.ch.send_guaranteed(USER_ID | 0x8000, body);
    }
    fn house_death(&mut self, n: u32) {
        let Some(hid) = self.houses_id else { return };
        // The killer must be named, or the others ignore it: our aircraft.
        let Some(own) = self.own else { return };
        let mut body = n.to_be_bytes().to_vec();
        body.extend_from_slice(&(own | 0x8000).to_be_bytes());
        self.ch.send_guaranteed(hid, body);
    }
    fn actor_ids(&self) -> Vec<u16> {
        self.actor_ids.clone()
    }
    fn ground_death(&mut self, id: u16, kind: il2_formats::ntrk_play::UnitKind) {
        // Our aircraft as the killer (our own objects carry bit 15), or none.
        let by = self.own.map_or(0, |o| o | 0x8000);
        let mut req = vec![68];
        req.extend_from_slice(&by.to_be_bytes());
        // Parked aircraft and guns take an untimed filtered `68`; stationary objects a
        // guaranteed `100`. A static can be either: both go, each ignored by the other kind.
        self.ch.send_filtered(id, None, req);
        if kind == il2_formats::ntrk_play::UnitKind::Static {
            let mut g = vec![100];
            g.extend_from_slice(&by.to_be_bytes());
            self.ch.send_guaranteed(id, g);
        }
    }
    fn scores(&self) -> Vec<(String, f32)> {
        self.scores.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }
    fn report_score(&mut self, score: f32) {
        // The running total since the last sortie's report: all of it, as OpenIL2 sends no
        // sortie reports (`5`).
        let mut st = il2_net::stat::UserStat::default();
        st.set_score(score);
        let mut body = vec![il2_net::stat::STAT_CUR_INC];
        st.encode(&mut body);
        self.ch.send_guaranteed(USER_ID | 0x8000, body);
    }
    fn poll(&mut self) {
        self.poll_net();
        if self.go && !self.started && self.start_at.is_none_or(|t| self.ms() >= t) {
            say!(self, "co-op: the mission starts");
            self.started = true;
        }
    }
    fn coop(&self) -> bool {
        self.coop
    }
    fn coop_request(&mut self, place: Option<usize>) {
        self.coop_place = None;
        self.ch.send_guaranteed(
            USER_ID | 0x8000,
            vec![13, place.map_or(255, |p| p.min(254) as u8)],
        );
    }
    fn coop_place(&self) -> Option<Option<usize>> {
        self.coop_place
    }
    fn coop_ready(&mut self) {
        self.ch.send_guaranteed(USER_ID | 0x8000, vec![15]);
    }
    fn coop_running(&self) -> bool {
        !self.coop || self.started
    }

    fn take_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }

    /// Asks the server for a spot at the born place and waits for the answer (10 s at most).
    fn own_start(
        &mut self,
        vfs: &il2_vfs::Vfs,
        army: u8,
        born: Option<usize>,
    ) -> Option<(f64, f64, f64)> {
        let m = self.mission.as_ref()?;
        let places = born_places(m);
        let idx = born.or_else(|| places.iter().position(|b| b.army == army))?;
        places.get(idx)?;
        let map = m
            .section("MAIN")
            .and_then(|l| l.iter().find(|(k, _)| k == "MAP"))
            .map(|(_, v)| format!("maps/{v}"))?;
        self.born_reply = None;
        self.ch
            .send_guaranteed(USER_ID | 0x8000, vec![2, idx as u8]);
        let t0 = Instant::now();
        while self.born_reply.is_none() && t0.elapsed() < Duration::from_secs(10) {
            self.poll_net();
            std::thread::sleep(Duration::from_millis(5));
        }
        let (_, stay) = self.born_reply?;
        crate::net_server::spot_start(vfs, &map, stay)
    }

    fn class_of(&self, key: &str) -> Option<i32> {
        self.classes
            .iter()
            .find(|(_, (_, k))| k == key)
            .map(|(id, _)| *id)
    }

    fn fly_own(&mut self, class: i32, mut spawn: AircraftSpawn) {
        self.land_own();
        self.next_id += 1;
        let id = self.next_id;
        spawn.user = USER_ID | 0x8000;
        let s = Spawn {
            class,
            id,
            data: spawn.encode(),
        };
        self.ch.send_guaranteed(OBJ_SPAWN, s.encode());
        self.own = Some(id);
        say!(self, "our aircraft flies as {id}");
    }

    fn fly_gunner(&mut self, aircraft: &str, cockpit: u8) {
        self.land_own();
        self.next_id += 1;
        let id = self.next_id;
        let mut data = vec![aircraft.len() as u8];
        data.extend_from_slice(aircraft.as_bytes());
        data.push(cockpit);
        data.extend((USER_ID | 0x8000).to_be_bytes());
        let s = Spawn {
            class: class_id(NET_GUNNER),
            id,
            data,
        };
        self.ch.send_guaranteed(OBJ_SPAWN, s.encode());
        self.own = Some(id);
        say!(self, "we man {aircraft} cockpit {cockpit} as {id}");
    }

    fn gunner_update(&mut self, body: &[u8]) {
        if let Some(id) = self.own {
            self.ch.send_filtered(id | 0x8000, None, body.to_vec());
        }
    }

    fn own_update(&mut self, body: &[u8]) {
        if let Some(id) = self.own {
            self.ch.send_filtered(id | 0x8000, None, body.to_vec());
        }
    }

    fn own_message(&mut self, body: &[u8]) {
        if let Some(id) = self.own {
            say!(self, "our aircraft says: {}", hex(body));
            self.ch.send_guaranteed(id | 0x8000, body.to_vec());
        }
    }

    fn land_own(&mut self) {
        if let Some(id) = self.own.take() {
            self.ch
                .send_guaranteed(OBJ_DESTROY, (id | 0x8000).to_be_bytes().to_vec());
        }
    }

    fn own_local(&self) -> u16 {
        self.own.unwrap_or(0)
    }

    fn to_aircraft(&mut self, gid: u16, body: &[u8]) {
        say!(self, "to aircraft {gid}: {}", hex(body));
        self.ch.send_guaranteed(gid, body.to_vec());
    }

    fn pilot_of(&self, gid: u16) -> Option<String> {
        self.aircraft.get(&gid).cloned()
    }

    fn announce(&mut self, key: &str, names: &[&str]) {
        if let Some(chat) = self.chat_obj {
            self.ch.send_guaranteed(chat, ChatMsg::notice(key, names));
        }
        let params: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let line = self.translate(key, &params);
        self.events.push(GameEvent::Message(line));
    }

    fn own_name(&self) -> &str {
        &self.name
    }

    fn say(&mut self, text: &str) {
        let Some(chat) = self.chat_obj else { return };
        let t = &text.as_bytes()[..text.len().min(80)];
        let mut body = vec![0u8, t.len() as u8];
        body.extend_from_slice(t);
        body.extend_from_slice(&(USER_ID | 0x8000).to_be_bytes());
        self.ch.send_guaranteed(chat, body);
    }

    fn leave(&mut self) {
        self.land_own();
        self.ch
            .send_guaranteed(OBJ_CONTROL, Control::Close(None).encode());
        for _ in 0..20 {
            self.poll_net();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
