//! A server for the original game's network protocol (`docs/network/*.md`): original clients
//! join it, load its mission and fly. `openil2 --serve <port> --mission <file>` runs it alone.

use il2_net::channel::{Channel, Incoming, Msg, OBJ_SPAWN};
use il2_net::control::{class_id, ServerControl, ServerEvent, Spawn};
use il2_net::mission::{FingerTables, MissionEvent, MissionServer, SectFile};
use il2_net::objects::{ServerParams, UserSpawn, NET_SERVER_PARAMS, NET_USER};
use il2_net::{ChannelKey, Event, Listener};
use std::net::{SocketAddr, UdpSocket};
use std::time::Instant;

/// Our objects' ids: control, user, server parameters, mission, then the mission's actors.
const ID_CONTROL: u16 = 255;
const ID_USER: u16 = 300;
const ID_PARAMS: u16 = 301;
const ID_MISSION: u16 = 302;
const ID_ACTORS: u16 = 1000;

/// One joined client.
struct Client {
    addr: SocketAddr,
    ch: Channel,
    ctl: ServerControl,
    /// The client's user object (its id on this channel) and name.
    user: Option<(u16, String)>,
}

pub struct Server {
    sock: UdpSocket,
    listener: Listener,
    key_table: Vec<u8>,
    clients: Vec<Client>,
    mission: MissionServer,
    name: String,
    start: Instant,
    pub log: bool,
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
        let text = vfs
            .read(&format!("Missions/{path}"))
            .map_err(|e| format!("{path}: {e}"))?;
        let text = String::from_utf8_lossy(&text).into_owned();
        let file = SectFile::parse(&text);
        let finger = file.finger(&FingerTables { a, b });
        let time_of_day = file
            .section("MAIN")
            .and_then(|l| l.iter().find(|(k, _)| k == "TIME"))
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(12.0);
        let actor_ids = actor_ids(vfs, fms, &text);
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
            name: name.to_owned(),
            start: Instant::now(),
            log: true,
        })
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
                data: ServerParams::dedicated(ID_USER | 0x8000, &self.name, 32).encode(),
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
        for c in &mut self.clients {
            if let Some(p) = c.ch.poll(now) {
                let _ = self.sock.send_to(&p, c.addr);
            }
        }
        let before = self.clients.len();
        self.clients.retain(|c| !c.ch.timed_out(now));
        if self.clients.len() != before {
            say!(self, "{} client(s) timed out", before - self.clients.len());
        }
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
            match self.clients[i].ch.receive(now, d) {
                Ok(msgs) => {
                    for m in msgs {
                        self.incoming(i, m);
                    }
                }
                Err(e) => say!(self, "bad packet from {from}: {e:?}"),
            }
            return;
        }
        match self.listener.on_datagram(from, d) {
            Event::Opened(c, reply) => {
                say!(self, "{from} joins (client id {})", c.client_id);
                let key = ChannelKey::derive(c.stamp, c.server_id, c.client_id, &self.key_table);
                let mut ctl = ServerControl::new(ID_CONTROL);
                ctl.objects = self.server_objects();
                self.clients.push(Client {
                    addr: from,
                    ch: Channel::new(c.server_id as u16, c.client_id as u16, 1, key, now),
                    ctl,
                    user: None,
                });
                let _ = self.sock.send_to(&reply, from);
            }
            Event::Reply(reply) => {
                let _ = self.sock.send_to(&reply, from);
            }
            Event::Dropped(c) => {
                say!(self, "{from} restarted, dropping its channel");
                self.clients
                    .retain(|x| !(x.addr == from && x.ch.local_id == c.server_id as u16));
            }
            Event::Other => {}
        }
    }

    fn incoming(&mut self, i: usize, m: Incoming) {
        match m {
            Incoming::Guaranteed(m) => {
                let c = &mut self.clients[i];
                match c.ctl.on_message(&mut c.ch, m) {
                    ServerEvent::Other(m) => self.guaranteed(i, m),
                    ServerEvent::Approved => say!(self, "client {i} approved"),
                    ServerEvent::Closed(r) => {
                        say!(self, "client {i} left: {r:?}");
                    }
                    e => say!(self, "client {i}: {e:?}"),
                }
            }
            Incoming::Filtered(f) => {
                say!(self, "client {i} filtered {:#06x}: {}", f.obj, hex(&f.body));
            }
        }
    }

    fn guaranteed(&mut self, i: usize, m: Msg) {
        // Spawns of the client's objects.
        if m.obj == OBJ_SPAWN {
            if let Some(s) = Spawn::parse(&m.body) {
                if s.class == class_id(NET_USER) {
                    if let Some(u) = UserSpawn::parse(&s.data) {
                        say!(self, "client {i} is {:?}", u.name);
                        self.clients[i].user = Some((s.id, u.name));
                    }
                    return;
                }
                say!(
                    self,
                    "client {i} spawns class {:#010x} as {}",
                    s.class as u32,
                    s.id
                );
                return;
            }
        }
        if m.obj == self.mission.id {
            let c = &mut self.clients[i];
            let e = self.mission.on_message(&mut c.ch, m);
            say!(self, "client {i} mission: {e:?}");
            if let MissionEvent::Other(m) = e {
                say!(self, "  unhandled {}", hex(&m.body));
            }
            return;
        }
        let user = self.clients[i].user.as_ref().map(|u| u.0);
        if Some(m.obj & 0x7fff) == user && m.obj & 0x8000 != 0 {
            match m.body.first() {
                // Connect ready: send the mission.
                Some(1) => {
                    let s = self.mission.spawn().encode();
                    self.clients[i].ch.send_guaranteed(OBJ_SPAWN, s);
                    say!(self, "client {i} ready: sending the mission");
                }
                // Ping report: announce the channel ping from our user (`8`).
                Some(9) => {
                    let ping = self.clients[i].ch.ping().unwrap_or(0) as i32;
                    let mut b = vec![8];
                    b.extend_from_slice(&ping.to_be_bytes());
                    b.extend_from_slice(&(m.obj & 0x7fff).to_be_bytes());
                    for c in &mut self.clients {
                        c.ch.send_guaranteed(ID_USER | 0x8000, b.clone());
                    }
                }
                _ => say!(self, "client {i} user msg: {}", hex(&m.body)),
            }
            return;
        }
        say!(
            self,
            "client {i} guaranteed {:#06x}: {}",
            m.obj,
            hex(&m.body)
        );
    }
}

/// The actor id list for a mission (`net_actors`).
fn actor_ids(vfs: &il2_vfs::Vfs, fms: &il2_data::FlightModels, text: &str) -> Vec<u16> {
    let m = il2_formats::mission::Mission::parse(text.as_bytes());
    let map = format!("maps/{}", m.map);
    let Ok(mut field) = crate::world::load_heights(vfs, &map) else {
        return Vec::new();
    };
    let mut loader = il2_render::scene::Loader::new(vfs);
    if let Ok(t) = loader.load_terrain(&map) {
        crate::world::set_water(&mut field, &t.types, &t.water);
    }
    let g = crate::ground::Ground::from_mission(vfs, fms, &m, &field, "summer");
    let kinds: Vec<_> = g.actors.iter().map(|a| a.0).collect();
    let plan = crate::net_actors::plan(vfs, text, &kinds, &|x, y| field.is_water(x, y));
    let ids = crate::net_actors::ids(&plan, ID_ACTORS);
    let count = |e: crate::net_actors::Entry| plan.iter().filter(|&&x| x == e).count();
    eprintln!(
        "mission actors: {} bridges, {} airfields",
        count(crate::net_actors::Entry::Bridge),
        count(crate::net_actors::Entry::Airport)
    );
    eprintln!(
        "mission actors: {} ({} built by the clients themselves)",
        ids.len(),
        ids.iter().filter(|&&i| i == 0).count()
    );
    ids
}

/// `--serve`: runs the server until interrupted.
pub fn run(vfs: &il2_vfs::Vfs, fms: &il2_data::FlightModels, port: u16, mission: &str) -> ! {
    let mut s = match Server::open(vfs, fms, port, mission, "OpenIL2") {
        Ok(s) => s,
        Err(e) => {
            eprintln!("server: {e}");
            std::process::exit(1)
        }
    };
    println!("serving {mission} on UDP port {port}");
    loop {
        s.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}
