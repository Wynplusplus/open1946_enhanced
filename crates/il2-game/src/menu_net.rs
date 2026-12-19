//! Multiplay (`GUINet`, `GUINetNewClient`, `GUINetNewServer`; docs/behavior/menus.md
//! "Multiplay"): join a game by address or host one on a dogfight mission, launched as flights
//! with `--join` / `--host` (docs/behavior/multiplayer.md).

use super::{language, properties_file, Menu, Screen};
use std::path::Path;
use winit::keyboard::KeyCode;

/// The LAN search (`GUINetNewClient` Search): an `rinfo` broadcast to port 21000 each second
/// (and to this machine), collecting the `ainfo` answers (docs/network/handshake.md).
pub(super) struct LanSearch {
    sock: std::net::UdpSocket,
    start: std::time::Instant,
    next: f64,
    /// Where requests go.
    targets: Vec<String>,
    /// Answers: `address:port`, the server's line, ping in ms; in order of first answer.
    pub servers: Vec<(String, il2_net::ServerInfo, i64)>,
}

impl LanSearch {
    pub fn start() -> Option<Self> {
        Self::start_to(&["255.255.255.255:21000", "127.0.0.1:21000"])
    }

    fn start_to(targets: &[&str]) -> Option<Self> {
        let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.set_broadcast(true).ok()?;
        sock.set_nonblocking(true).ok()?;
        Some(LanSearch {
            sock,
            start: std::time::Instant::now(),
            next: 0.0,
            targets: targets.iter().map(|t| t.to_string()).collect(),
            servers: Vec::new(),
        })
    }

    /// Sends the next request when due and takes the answers that arrived.
    pub fn poll(&mut self) {
        let now = self.start.elapsed().as_secs_f64();
        if now >= self.next {
            self.next = now + 1.0;
            let ms = (now * 1000.0) as i64;
            let req = il2_net::Oob::RequestInfo {
                token: ms.to_string(),
            }
            .encode();
            for to in &self.targets {
                let _ = self.sock.send_to(&req, to.as_str());
            }
        }
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = self.sock.recv_from(&mut buf) {
            let Some(il2_net::Oob::AnswerInfo(info)) = il2_net::Oob::decode(&buf[..n]) else {
                continue;
            };
            let Ok(sent) = info.token.parse::<i64>() else {
                continue;
            };
            let ping = (now * 1000.0) as i64 - sent;
            if ping < 0 {
                continue;
            }
            let key = from.to_string();
            match self.servers.iter_mut().find(|s| s.0 == key) {
                Some(s) => {
                    s.1 = info;
                    s.2 = ping;
                }
                None => self.servers.push((key, info, ping)),
            }
        }
    }
}

/// Joining: the co-op lobby's places asked of the server (`docs/behavior/multiplayer.md`,
/// "Lobby"), once a second; an OpenIL2 co-op host answers.
pub(super) struct Lobby {
    sock: std::net::UdpSocket,
    pub addr: String,
    start: std::time::Instant,
    next: f64,
    /// The places, once the host answered; the chosen row.
    pub places: Option<Vec<crate::net::LobbyPlace>>,
    pub sel: Option<usize>,
    /// The mission, as the host named it (empty when it did not).
    pub mission: String,
    /// Each place's aircraft number as its paint scheme writes it, worked out once.
    pub numbers: Vec<String>,
}

/// The mission of an original-protocol server, fetched by joining and leaving at once on a
/// thread (the original's client gets it on connecting, before its briefing).
pub(super) struct Fetch {
    rx: std::sync::mpsc::Receiver<Result<(String, String), String>>,
}

impl Fetch {
    pub fn start(
        vfs: std::sync::Arc<il2_vfs::Vfs>,
        addr: String,
        name: String,
        password: String,
    ) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = (|| {
                let fms = il2_data::FlightModels::open(&vfs).map_err(|e| e.to_string())?;
                let pw = (!password.is_empty()).then_some(password.as_str());
                let mut c = crate::net_client::Client::join(&vfs, &fms, &addr, &name, pw, false)?;
                let got = (c.mission_name.clone(), c.mission_text().to_owned());
                crate::net_server::Link::leave(&mut c);
                Ok(got)
            })();
            let _ = tx.send(r);
        });
        Fetch { rx }
    }
}

/// A dogfight joined over the original protocol (`GUINetClientDBrief`, arming state 2): the
/// mission's born places, the one picked, and the aircraft chosen for it.
pub(super) struct NetDogfight {
    /// The description, all sides.
    pub raw: String,
    pub born: Vec<crate::net_server::BornPlace>,
    /// Per born place, its `air.ini` keys (empty: all).
    pub lists: Vec<Vec<String>>,
    pub sel: Option<usize>,
    /// The aircraft chosen (`air.ini` key) for the born place picked.
    pub air: Option<(usize, String)>,
}

impl Lobby {
    pub fn ask(addr: &str) -> Option<Self> {
        let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.set_nonblocking(true).ok()?;
        Some(Lobby {
            sock,
            addr: addr.to_owned(),
            start: std::time::Instant::now(),
            next: 0.0,
            places: None,
            sel: None,
            mission: String::new(),
            numbers: Vec::new(),
        })
    }

    pub fn age(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    pub fn poll(&mut self) {
        let now = self.age();
        if now >= self.next {
            self.next = now + 1.0;
            let _ = self
                .sock
                .send_to(&crate::net::lobby_request(), self.addr.as_str());
        }
        let mut buf = [0u8; 16384];
        while let Ok((n, _)) = self.sock.recv_from(&mut buf) {
            if let Some((p, m)) = crate::net::parse_lobby(&buf[..n]) {
                self.places = Some(p);
                self.mission = m;
            }
        }
    }
}

/// The dogfight missions under `Missions/Net/dogfight`, as `--mission` takes them, sorted.
fn dogfight_missions(root: &std::path::Path) -> Vec<String> {
    net_missions(root, "dogfight")
}

/// The missions under `Missions/Net/<kind>` (`dogfight`, `coop`), sorted.
fn net_missions(root: &std::path::Path, kind: &str) -> Vec<String> {
    fn walk(dir: &std::path::Path, base: &std::path::Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, base, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mis")) {
                if let Ok(rel) = p.strip_prefix(base) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut out = Vec::new();
    let missions = root.join("Missions");
    let net = std::fs::read_dir(&missions).ok().and_then(|r| {
        r.flatten()
            .find(|e| e.file_name().eq_ignore_ascii_case("Net"))
            .map(|e| e.path())
    });
    if let Some(net) = net {
        let df = std::fs::read_dir(&net).ok().and_then(|r| {
            r.flatten()
                .find(|e| e.file_name().eq_ignore_ascii_case(kind))
                .map(|e| e.path())
        });
        if let Some(df) = df {
            walk(&df, &missions, &mut out);
        }
    }
    out.sort();
    out.into_iter().map(|p| format!("Missions/{p}")).collect()
}

/// The co-op missions, for `--menu-shot net-coop`.
pub(super) fn coop_missions_for_shot(root: &std::path::Path) -> Vec<String> {
    net_missions(root, "coop")
}

/// The dogfight missions, for `--menu-shot net-server`.
pub(super) fn missions_for_shot(root: &std::path::Path) -> Vec<String> {
    dogfight_missions(root)
}

impl Menu {
    /// Multiplay Create: the chosen mission's flights (for co-op), the first one picked.
    pub(super) fn net_mission_changed(&mut self) {
        self.net_wings.clear();
        self.net_wing = 0;
        if !self.net_coop {
            return;
        }
        let Some(m) = self.net_missions.get(self.net_mission) else {
            return;
        };
        if let Ok(d) = std::fs::read(self.root.join(m)) {
            let mis = il2_formats::mission::Mission::parse(&d);
            self.net_wings = mis.wings.iter().map(|w| w.name.clone()).collect();
            if let Some(i) = mis
                .player_wing
                .and_then(|p| self.net_wings.iter().position(|w| *w == p))
            {
                self.net_wing = i;
            }
        }
    }

    /// Multiplay Create: dogfight or co-op missions.
    fn set_net_coop(&mut self, coop: bool) {
        self.net_coop = coop;
        self.net_missions = net_missions(&self.root, if coop { "coop" } else { "dogfight" });
        self.net_mission = 0;
        self.net_mission_changed();
    }

    /// The aircraft flown online: the Quick Mission Builder's player aircraft (its first wing
    /// of the player's side).
    fn net_aircraft(&mut self) -> Option<String> {
        self.ensure_qmb();
        let s = self.qmb.setup.as_ref()?;
        let key = &s.wings.get(if s.red { 0 } else { 8 })?.plane;
        self.qmb
            .air
            .iter()
            .find(|a| &a.key == key)
            .map(|a| a.class.clone())
    }

    /// The class (`air.X`) of `air.ini` key `key`.
    pub(super) fn air_class(&self, key: &str) -> Option<String> {
        self.vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&il2_formats::SectFile::parse(&d)))
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.key == key)
            .map(|a| a.class)
    }

    pub(super) fn open_net(&mut self) {
        self.screen = Screen::Net;
    }

    /// A one-line text field (`GWindowEditControl`): a sunken box; a click gives it the keys.
    pub(super) fn text_field(
        &mut self,
        slot: u8,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        value: &mut String,
        digits: bool,
    ) {
        let (cx, cy) = self.cursor;
        if self.clicked {
            let over = cx >= x && cx <= x + w && cy >= y && cy <= y + h;
            if over {
                self.net_focus = Some(slot);
            } else if self.net_focus == Some(slot) {
                self.net_focus = None;
            }
        }
        let focused = self.net_focus == Some(slot);
        if focused {
            for ch in self.typed.chars() {
                let ok = if digits {
                    ch.is_ascii_digit()
                } else {
                    !ch.is_control()
                };
                if ok && value.chars().count() < 64 {
                    value.push(ch);
                }
            }
            if self.keys.contains(&KeyCode::Backspace) {
                value.pop();
            }
        }
        self.bevel("combo_down", x, y, w, h);
        let lh = self.hud.line_height() * self.fs;
        // Password fields (slots 2 and 3) show stars.
        let plain = if slot == 2 || slot == 3 {
            "*".repeat(value.chars().count())
        } else {
            value.clone()
        };
        let shown = if focused { format!("{plain}|") } else { plain };
        self.hud.text_sized(
            x + 6.0,
            y + (h - lh) / 2.0,
            &shown,
            self.fs,
            [0.0, 0.0, 0.0, 1.0],
        );
    }

    /// `GUINet`: Join (`net.Client`), Create (`net.Server`), Main Menu.
    pub(super) fn draw_net(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(272.0), y1024(256.0));
        self.panel(px, py, x1024(512.0), y1024(304.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        self.sep1024(px, py, w, h, [32.0, 192.0, 448.0, 2.0]);
        let size = 48.0 * h / 768.0;
        let mut go = None;
        for (k, d, y, row, to) in [
            (
                "net.Client",
                "Join a server",
                32.0,
                48.0,
                Some(Screen::NetJoin),
            ),
            (
                "net.Server",
                "Create a server",
                112.0,
                48.0,
                Some(Screen::NetServer),
            ),
            ("net.MainMenu", "Main Menu", 224.0, 96.0, None),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(384.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            if self.lamp(px + x1024(56.0), py + y1024(y + 24.0), size, row, true) {
                go = Some(to);
            }
        }
        match go {
            Some(Some(Screen::NetServer)) => {
                if self.net_missions.is_empty() {
                    self.set_net_coop(self.net_coop);
                }
                self.screen = Screen::NetServer;
            }
            Some(Some(s)) => self.screen = s,
            Some(None) => self.screen = Screen::Main,
            None if self.keys.contains(&KeyCode::Escape) => self.screen = Screen::Main,
            None => {}
        }
    }

    /// `GUINetNewClient` (without the LAN search): the server's address and Join.
    pub(super) fn draw_net_join(&mut self, w: f32, h: f32) {
        if self.net_search.is_some() {
            return self.draw_net_search(w, h);
        }
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(240.0), y1024(240.0));
        self.panel(px, py, x1024(544.0), y1024(320.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let t = self.s("netnc.Server", "Server");
        self.label(
            px + x1024(96.0),
            py + y1024(96.0),
            x1024(352.0),
            y1024(32.0),
            1,
            &t,
            gray,
        );
        let mut addr = std::mem::take(&mut self.net_addr);
        self.text_field(
            0,
            px + x1024(144.0),
            py + y1024(144.0),
            x1024(256.0),
            y1024(32.0),
            &mut addr,
            false,
        );
        self.net_addr = addr;
        // The server's password, when it asks for one (`netns.Password`).
        let t = self.s("netns.Password", "Password");
        self.label(
            px + x1024(32.0),
            py + y1024(192.0),
            x1024(104.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let mut pw = std::mem::take(&mut self.net_password);
        self.text_field(
            2,
            px + x1024(144.0),
            py + y1024(192.0),
            x1024(256.0),
            y1024(32.0),
            &mut pw,
            false,
        );
        self.net_password = pw;
        let t = self.s("netnc.Join", "Join");
        self.label(
            px + x1024(288.0),
            py + y1024(240.0),
            x1024(160.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let t = self.s("netnc.MainMenu", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(240.0),
            x1024(160.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(264.0), size, 96.0, true);
        let join = self.lamp(
            px + x1024(488.0),
            py + y1024(264.0),
            size,
            48.0,
            !self.net_addr.is_empty(),
        );
        // Search (`netnc.Search`): the LAN search's layout.
        let t = self.s("netnc.Search", "Search");
        self.label(
            px + x1024(96.0),
            py + y1024(32.0),
            x1024(416.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        if self.lamp(px + x1024(56.0), py + y1024(56.0), size, 48.0, true) {
            self.net_search = LanSearch::start();
            return;
        }
        if join || (self.keys.contains(&KeyCode::Enter) && !self.net_addr.is_empty()) {
            self.net_join_launch();
        } else if back || (self.net_focus.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.net_focus = None;
            self.screen = Screen::Net;
        }
    }

    /// Joins the server in the address field (port 21000 when none is given): first asks it
    /// for a co-op lobby; an OpenIL2 co-op host answers and its places are shown to pick from,
    /// any other server is joined straight away (`poll_lobby`).
    fn net_join_launch(&mut self) {
        let addr = self.net_join_addr();
        self.net_lobby = Lobby::ask(&addr);
        if self.net_lobby.is_none() {
            self.net_join_go(None);
        }
    }

    fn net_join_addr(&self) -> String {
        if self.net_addr.contains(':') {
            self.net_addr.clone()
        } else {
            format!("{}:21000", self.net_addr)
        }
    }

    /// The lobby question's progress: the answer opens the lobby; none within 1.2 s joins as
    /// before.
    pub(super) fn poll_lobby(&mut self) {
        // The host's own lobby is made from its mission, not asked over the network.
        if self.net_host.is_some() {
            return;
        }
        let Some(l) = self.net_lobby.as_mut() else {
            return;
        };
        l.poll();
        if self.screen == Screen::NetLobby
            || (self.screen == Screen::Briefing && self.brief.as_ref().is_some_and(|b| b.net))
        {
            return;
        }
        if l.places.is_some() {
            l.sel = None;
            // `GUINetClientCBrief`: the server's briefing first, when we have its mission.
            if !self.open_net_briefing() {
                self.screen = Screen::NetLobby;
            }
        } else if l.age() > 1.2 {
            // Not an OpenIL2 co-op host: fetch the mission over the original protocol.
            self.net_lobby = None;
            let addr = self.net_join_addr();
            let name = self.roster.pilot().callsign.clone();
            self.net_fetch = Some(Fetch::start(
                self.vfs.clone(),
                addr,
                name,
                self.net_password.clone(),
            ));
            self.status = self.s("netc.Connecting", "Connecting...");
        }
    }

    /// The fetched mission: a dogfight opens its briefing to pick a born place; any other
    /// joins as before.
    pub(super) fn poll_fetch(&mut self) {
        let Some(f) = self.net_fetch.as_ref() else {
            return;
        };
        let r = match f.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("connection lost".into()),
        };
        self.net_fetch = None;
        self.status.clear();
        let (name, text) = match r {
            Ok(x) => x,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        let file = il2_net::mission::SectFile::parse(&text);
        let born = crate::net_server::born_places(&file);
        if born.is_empty() {
            self.net_join_go(None);
            return;
        }
        let lists = (0..born.len())
            .map(|n| crate::net_server::born_aircraft(&file, n))
            .collect();
        let dir = std::env::temp_dir().join("openil2-net");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("briefing.mis");
        if std::fs::write(&path, &text).is_err() {
            self.net_join_go(None);
            return;
        }
        // The description, when the install has the mission too.
        let stem = name.trim_end_matches(".mis");
        let props = properties_file(&self.root.join("Missions").join(stem), &language());
        let raw = props.get("Description").cloned().unwrap_or_default();
        self.net_df = Some(NetDogfight {
            raw: raw.clone(),
            born,
            lists,
            sel: None,
            air: None,
        });
        let path = path.display().to_string();
        self.open_briefing(&path, crate::briefing::army_text(&raw, 0), false);
        if let Some(b) = self.brief.as_mut() {
            b.net = true;
        }
    }

    /// The co-op server's briefing (`GUINetClientCBrief`), as the side of the place picked reads
    /// it (before one is picked, the text for none). False when the mission is not at hand.
    pub(super) fn open_net_briefing(&mut self) -> bool {
        let Some(l) = self.net_lobby.as_ref() else {
            return false;
        };
        let mut mission = l.mission.clone();
        // A path from another machine: the same mission under our own `Missions/`.
        if !Path::new(&mission).is_file() && !self.root.join(&mission).is_file() {
            match mission.find("Missions/") {
                Some(k) if self.root.join(&mission[k..]).is_file() => {
                    mission = mission[k..].to_owned()
                }
                _ => return false,
            }
        }
        let army = l
            .sel
            .and_then(|i| l.places.as_ref()?.get(i))
            .map_or(0, |p| p.place.army);
        let props = properties_file(
            &self.root.join(mission.trim_end_matches(".mis")),
            &language(),
        );
        let text = props.get("Description").cloned().unwrap_or_default();
        // Split for our side before the briefing splits it for the mission's player.
        let text = crate::briefing::army_text(&text, army);
        self.open_briefing(&mission, text, false);
        if let Some(b) = self.brief.as_mut() {
            b.net = true;
            if army != 0 {
                b.army = army;
            }
        }
        true
    }

    /// Over the original's protocol: original servers and OpenIL2's hosted games alike, with
    /// the co-op place chosen in the lobby.
    pub(super) fn net_join_go(&mut self, place: Option<(String, usize)>) {
        let addr = self.net_join_addr();
        let name = self.roster.pilot().callsign.clone();
        let mut args = vec![
            "--join".into(),
            addr,
            "--original".into(),
            "--name".into(),
            name,
        ];
        if !self.net_password.is_empty() {
            args.extend(["--password".into(), self.net_password.clone()]);
        }
        // A dogfight's born place and the aircraft chosen for it, with the pilot's loadout and
        // fuel; else the builder's aircraft.
        let df = self
            .net_df
            .as_ref()
            .and_then(|d| Some((d.sel?, d.air.clone()?)))
            .filter(|(s, (n, _))| s == n);
        if let Some((born, (_, key))) = df {
            let class = self.air_class(&key);
            let dir = crate::pilots::pilot_dir();
            args.extend(["--born".into(), born.to_string()]);
            if let Some(c) = class {
                args.extend(["--aircraft".into(), c]);
            }
            if let Some(l) = crate::arming::net::loadout(&dir, &key) {
                args.extend(["--loadout".into(), l]);
            }
            args.extend(["--fuel".into(), crate::arming::net::fuel(&dir).to_string()]);
            args.extend(net_name_args());
        } else if let Some(c) = self.net_aircraft() {
            args.extend(["--aircraft".into(), c]);
        }
        if let Some((w, k)) = place {
            args.extend(self.place_loadout(&w, k));
            args.extend(["--coop-place".into(), format!("{w},{k}")]);
        }
        self.net_focus = None;
        self.net_search = None;
        self.net_lobby = None;
        self.net_df = None;
        self.launch(&args);
    }

    /// The pilot's own loadout for a lobby place's aircraft, and fuel (`GUINetAircraft.doFly`;
    /// a mission with `WEAPONSCONSTANT 1` keeps its own).
    fn place_loadout(&self, wing: &str, slot: usize) -> Vec<String> {
        let mut args = Vec::new();
        let class = self
            .net_lobby
            .as_ref()
            .and_then(|l| l.places.as_ref())
            .and_then(|ps| {
                ps.iter()
                    .find(|p| p.place.wing == wing && p.place.slot == slot)
            })
            .map(|p| p.place.class.clone());
        if let Some(class) = class {
            let key = self
                .vfs
                .read("com/maddox/il2/objects/air.ini")
                .map(|d| crate::quick::air_list(&il2_formats::SectFile::parse(&d)))
                .unwrap_or_default()
                .into_iter()
                .find(|a| a.class.eq_ignore_ascii_case(&class))
                .map(|a| a.key);
            let dir = crate::pilots::pilot_dir();
            if let Some(l) = key.and_then(|k| crate::arming::net::loadout(&dir, &k)) {
                args.extend(["--loadout".into(), l]);
            }
            args.extend(["--fuel".into(), crate::arming::net::fuel(&dir).to_string()]);
        }
        args
    }

    /// The co-op host's places before it flies (`GUINetAircraft.createListItems`): red flights,
    /// then blue, each aircraft of the flights that start at once, are not `OnlyAI` and have a
    /// cockpit.
    fn host_places(&mut self, mission: &str) -> Vec<crate::net::LobbyPlace> {
        let data = if Path::new(mission).is_absolute() {
            std::fs::read(mission).ok()
        } else {
            self.vfs.read(mission).ok()
        }
        .unwrap_or_default();
        let m = il2_formats::mission::Mission::parse(&data);
        let mis = il2_formats::SectFile::parse(&data);
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let Some(fms) = self.fms.as_ref() else {
            return Vec::new();
        };
        let classes = il2_data::Classes::new(&self.vfs, &fms.keys);
        let armies = crate::traffic::armies(&self.vfs);
        let mut out = Vec::new();
        for army in [1u8, 2] {
            for w in &m.wings {
                let num = |k: &str| {
                    mis.section_ci(&w.name)
                        .and_then(|s| s.get_ci(k))
                        .and_then(|v| v.trim().parse::<f64>().ok())
                        .unwrap_or(0.0)
                };
                if crate::traffic::wing_army(&armies, &w.name) != army
                    || num("StartTime") > 0.0
                    || num("OnlyAI") == 1.0
                    || !classes.has_cockpit(&w.class)
                {
                    continue;
                }
                for slot in 0..w.planes.clamp(1, 4) as usize {
                    out.push(crate::net::LobbyPlace {
                        place: crate::net::Place {
                            wing: w.name.clone(),
                            slot,
                            class: w.class.clone(),
                            army,
                        },
                        pilot: String::new(),
                    });
                }
            }
        }
        out
    }

    /// Create for co-op: the host's briefing (`GUINetServerCBrief`), its lobby the mission's
    /// places; it flies from there.
    fn open_host_briefing(&mut self, mission: String, args: Vec<String>) {
        let Some(mut l) = Lobby::ask("127.0.0.1:9") else {
            self.launch(&args);
            return;
        };
        l.places = Some(self.host_places(&mission));
        l.sel = None;
        l.mission = mission;
        self.net_lobby = Some(l);
        self.net_host = Some(args);
        if !self.open_net_briefing() {
            self.screen = Screen::NetLobby;
        }
    }

    /// `--menu-shot net-host-brief`: the host's briefing of `mission`.
    pub(super) fn open_host_briefing_for_shot(&mut self, mission: String) {
        let args = vec![
            "--host".into(),
            "21000".into(),
            "--mission".into(),
            mission.clone(),
        ];
        self.open_host_briefing(mission, args);
    }

    /// The host flies in the place picked: the server starts with it.
    pub(super) fn net_host_go(&mut self, (wing, slot): (String, usize)) {
        let Some(mut args) = self.net_host.take() else {
            return;
        };
        args.extend(self.place_loadout(&wing, slot));
        args.extend([
            "--coop-wing".into(),
            wing,
            "--coop-num".into(),
            slot.to_string(),
        ]);
        self.net_lobby = None;
        self.brief = None;
        self.screen = Screen::NetServer;
        self.launch(&args);
    }

    /// `GUINetAircraft`: the host's places, red then blue, numbered per side; a click picks a
    /// free one; Fly joins in it, Back returns to Join.
    /// The lobby's Number column: `typedName` of each place's aircraft paint scheme for its
    /// regiment, squadron, flight and slot (wing `<regiment><squadron><flight>`); plain
    /// `flight·4 + slot + 1` when the scheme cannot be run.
    fn lobby_numbers(&mut self, places: &[crate::net::LobbyPlace]) -> Vec<String> {
        if let Some(l) = &self.net_lobby {
            if l.numbers.len() == places.len() {
                return l.numbers.clone();
            }
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let classes = self
            .fms
            .as_ref()
            .map(|f| il2_data::Classes::new(&self.vfs, &f.keys));
        let out: Vec<String> = places
            .iter()
            .map(|l| {
                let p = &l.place;
                let d: Vec<i32> = p
                    .wing
                    .chars()
                    .rev()
                    .take(2)
                    .filter_map(|c| c.to_digit(10).map(|d| d as i32))
                    .collect();
                let (flight, squadron) = match d[..] {
                    [f, s] => (f, s),
                    _ => (0, 0),
                };
                let reg = &p.wing[..p.wing.len().saturating_sub(2)];
                classes
                    .as_ref()
                    .zip(il2_data::markings::Regiment::load(&self.vfs, reg))
                    .and_then(|(c, r)| {
                        c.typed_name(&p.class, &r, squadron, flight, p.slot as i32)
                            .ok()
                    })
                    .unwrap_or_else(|| (flight * 4 + p.slot as i32 + 1).to_string())
            })
            .collect();
        if let Some(l) = self.net_lobby.as_mut() {
            l.numbers = out.clone();
        }
        out
    }

    pub(super) fn draw_net_lobby(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let Some(places) = self.net_lobby.as_ref().and_then(|l| l.places.clone()) else {
            self.screen = Screen::NetJoin;
            return;
        };
        let sel = self.net_lobby.as_ref().and_then(|l| l.sel);
        let lang = super::language();
        let regs = super::properties_vfs(&self.vfs, "i18n/regShort", &lang);
        let planes = super::properties_vfs(&self.vfs, "i18n/plane", &lang);
        let air: Vec<crate::quick::Air> = self
            .vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&il2_formats::SectFile::parse(&d)))
            .unwrap_or_default();
        let pilot_t = self.s("netair.Pilot", "Pilot");
        let numbers = self.lobby_numbers(&places);
        let mut per_army = [0usize; 3];
        let rows: Vec<Vec<String>> = places
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let p = &l.place;
                per_army[p.army.min(2) as usize] += 1;
                let reg = &p.wing[..p.wing.len().saturating_sub(2)];
                let key = air
                    .iter()
                    .find(|a| a.class.eq_ignore_ascii_case(&p.class))
                    .map_or_else(
                        || p.class.trim_start_matches("air.").to_owned(),
                        |a| a.key.clone(),
                    );
                let number = numbers.get(i).cloned().unwrap_or_default();
                vec![
                    per_army[p.army.min(2) as usize].to_string(),
                    regs.get(reg).cloned().unwrap_or_else(|| reg.to_owned()),
                    planes.get(&key).cloned().unwrap_or(key),
                    number,
                    pilot_t.clone(),
                    l.pilot.clone(),
                ]
            })
            .collect();
        // N in the side's colour: red for army 1, blue for the others (`renderCell`).
        self.first_col_tint = places
            .iter()
            .map(|l| {
                if l.place.army == 1 {
                    [1.0, 0.0, 0.0, 1.0]
                } else {
                    [0.0, 0.0, 1.0, 1.0]
                }
            })
            .collect();
        let heads = vec![
            "N".to_owned(),
            self.s("netair.Regiment", "Regiment"),
            self.s("netair.Plane", "Plane"),
            self.s("netair.Number", "Number"),
            self.s("netair.Position", "Position"),
            self.s("netair.Player", "Player"),
        ];
        if let Some(i) = self.table(
            3,
            (
                px + x1024(32.0),
                py + y1024(32.0),
                x1024(960.0),
                y1024(560.0),
            ),
            &[1.0, 4.0, 4.0, 4.0, 4.0, 4.0],
            &heads,
            &rows,
            sel,
        ) {
            if places[i].pilot.is_empty() {
                if let Some(l) = self.net_lobby.as_mut() {
                    l.sel = Some(i);
                }
            }
        }
        self.sep1024(px, py, w, h, [32.0, 624.0, 924.0, 2.5]);
        let m = self.hud.line_height() * self.fs * 2.0;
        for (x, wd, k, d) in [
            (15.0, 140.0, "netair.Brief", "Brief"),
            (427.0, 170.0, "netair.Fly", "Fly"),
            (680.0, 176.0, "netair.Arming", "Arming"),
        ] {
            let t = self.s(k, d);
            self.label(px + x1024(x), py + y1024(633.0), x1024(wd), m, 1, &t, gray);
        }
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(85.0), py + y1024(689.0), size, 96.0, true);
        let chosen = sel.filter(|&i| places.get(i).is_some_and(|l| l.pilot.is_empty()));
        let fly = self.lamp(
            px + x1024(512.0),
            py + y1024(689.0),
            size,
            192.0,
            chosen.is_some(),
        );
        let arm = self.lamp(
            px + x1024(768.0),
            py + y1024(689.0),
            size,
            48.0,
            chosen.is_some(),
        );
        if arm {
            if let Some(i) = chosen {
                let p = places[i].place.clone();
                self.open_arming_net(&p);
                return;
            }
        }
        if back || self.keys.contains(&KeyCode::Escape) {
            // Back to the server's briefing; without its mission, to Join.
            if !self.open_net_briefing() {
                self.net_lobby = None;
                self.screen = Screen::NetJoin;
            }
        } else if fly {
            if let Some(i) = chosen {
                let p = places[i].place.clone();
                if self.net_host.is_some() {
                    self.net_host_go((p.wing, p.slot));
                } else {
                    self.net_join_go(Some((p.wing, p.slot)));
                }
            }
        }
    }

    /// The LAN search's layout of `GUINetNewClient`: the servers that answered in a table,
    /// the address (a row's click fills it), the password, Back and Join.
    fn draw_net_search(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(32.0), y1024(144.0));
        self.panel(px, py, x1024(960.0), y1024(480.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        if let Some(search) = self.net_search.as_mut() {
            search.poll();
        }
        let servers = self
            .net_search
            .as_ref()
            .map(|s| s.servers.clone())
            .unwrap_or_default();
        let kind = |i: &il2_net::ServerInfo| -> String {
            let key = match (i.master, i.coop) {
                (true, true) => ("netnc.Cooperative", "Cooperative"),
                (true, false) => ("netnc.Dogfight", "Dogfight"),
                (false, true) => ("netnc.Cooperative_routing", "Cooperative (routing)"),
                (false, false) => ("netnc.Dogfight_routing", "Dogfight (routing)"),
            };
            format!(
                "{}{}",
                if i.protected { "* " } else { "  " },
                self.s(key.0, key.1)
            )
        };
        let rows: Vec<Vec<String>> = servers
            .iter()
            .map(|(addr, i, ping)| {
                vec![
                    addr.clone(),
                    i.name.clone(),
                    ping.to_string(),
                    format!("{}/{}", i.users, i.max_users),
                    kind(i),
                ]
            })
            .collect();
        let heads = [
            self.s("netnc.Address", "Address"),
            self.s("netnc.Name", "Name"),
            self.s("netnc.Ping", "Ping"),
            self.s("netnc.Users", "Users"),
            self.s("netnc.Type", "Type"),
        ];
        let area = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(892.0),
            y1024(192.0),
        );
        let sel = servers.iter().position(|s| s.0 == self.net_addr);
        if let Some(i) = self.table(0, area, &[8.0, 10.0, 4.0, 4.0, 8.0], &heads, &rows, sel) {
            self.net_addr = servers[i].0.clone();
        }
        let t = self.s("netnc.Server", "Server");
        self.label(
            px + x1024(304.0),
            py + y1024(256.0),
            x1024(352.0),
            y1024(32.0),
            1,
            &t,
            gray,
        );
        let mut addr = std::mem::take(&mut self.net_addr);
        self.text_field(
            0,
            px + x1024(352.0),
            py + y1024(304.0),
            x1024(256.0),
            y1024(32.0),
            &mut addr,
            false,
        );
        self.net_addr = addr;
        let t = self.s("netns.Password", "Password");
        self.label(
            px + x1024(232.0),
            py + y1024(352.0),
            x1024(104.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let mut pw = std::mem::take(&mut self.net_password);
        self.text_field(
            2,
            px + x1024(352.0),
            py + y1024(352.0),
            x1024(256.0),
            y1024(32.0),
            &mut pw,
            false,
        );
        self.net_password = pw;
        let t = self.s("netnc.Join", "Join");
        self.label(
            px + x1024(672.0),
            py + y1024(400.0),
            x1024(192.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let t = self.s("netnc.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(400.0),
            x1024(160.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(424.0), size, 96.0, true);
        let ready = !self.net_addr.is_empty();
        let join = self.lamp(px + x1024(904.0), py + y1024(424.0), size, 48.0, ready);
        if join || (ready && self.keys.contains(&KeyCode::Enter)) {
            self.net_join_launch();
        } else if back || (self.net_focus.is_none() && self.keys.contains(&KeyCode::Escape)) {
            // Back ends the search and returns to the Multiplay menu, as the original does.
            self.net_focus = None;
            self.net_search = None;
            self.screen = Screen::Net;
        }
    }

    /// `GUINetNewServer`, trimmed to what OpenIL2 hosts: the port, a dogfight mission, Create.
    pub(super) fn draw_net_server(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(80.0), y1024(216.0));
        self.panel(px, py, x1024(864.0), y1024(360.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        // The server's name (`netns.Name`, the host's callsign when empty) and password.
        let t = self.s("netns.Name", "Name");
        self.label(
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(160.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let mut name = std::mem::take(&mut self.net_server_name);
        self.text_field(
            4,
            px + x1024(208.0),
            py + y1024(32.0),
            x1024(288.0),
            y1024(32.0),
            &mut name,
            false,
        );
        self.net_server_name = name;
        let t = self.s("netns.Password", "Password");
        self.label(
            px + x1024(512.0),
            py + y1024(32.0),
            x1024(120.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let mut pw = std::mem::take(&mut self.net_password);
        self.text_field(
            4,
            px + x1024(640.0),
            py + y1024(32.0),
            x1024(192.0),
            y1024(32.0),
            &mut pw,
            false,
        );
        self.net_password = pw;
        self.label(
            px + x1024(32.0),
            py + y1024(88.0),
            x1024(160.0),
            y1024(32.0),
            2,
            "Port",
            gray,
        );
        let mut port = std::mem::take(&mut self.net_port);
        self.text_field(
            1,
            px + x1024(208.0),
            py + y1024(88.0),
            x1024(160.0),
            y1024(32.0),
            &mut port,
            true,
        );
        self.net_port = port;
        // Game type (`netns.GameType`): dogfight or co-op.
        let t = self.s("netns.GameType", "Game Type");
        self.label(
            px + x1024(384.0),
            py + y1024(88.0),
            x1024(240.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let types = [
            self.s("netns.Dogfight", "Dogfight"),
            self.s("netns.Cooperative", "Cooperative"),
        ];
        let (tx, ty, tw) = (px + x1024(640.0), py + y1024(88.0), x1024(192.0));
        self.combo(2, tx, ty, tw, y1024(32.0), &types[self.net_coop as usize]);
        self.label(
            px + x1024(32.0),
            py + y1024(144.0),
            x1024(160.0),
            y1024(32.0),
            2,
            "Mission",
            gray,
        );
        let names: Vec<String> = self
            .net_missions
            .iter()
            .map(|m| {
                let m = m.strip_prefix("Missions/Net/").unwrap_or(m);
                m.split_once('/').map_or(m, |(_, r)| r).to_owned()
            })
            .collect();
        let (mx, my, mw, mh) = (
            px + x1024(208.0),
            py + y1024(144.0),
            x1024(560.0),
            y1024(32.0),
        );
        let cur = names.get(self.net_mission).cloned().unwrap_or_default();
        self.combo(0, mx, my, mw, mh, &cur);
        // Max. Players (`netns.Max.Players`): 2–32, the host included.
        let t = self.s("netns.Max.Players", "Max. Players");
        self.label(
            px + x1024(480.0),
            py + y1024(200.0),
            x1024(160.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let counts: Vec<String> = (2..=32).map(|n| n.to_string()).collect();
        let (cx, cy, cw) = (px + x1024(656.0), py + y1024(200.0), x1024(176.0));
        let players = self.net_players.clamp(2, 32);
        self.combo(1, cx, cy, cw, mh, &players.to_string());
        let t = self.s("netns.MainMenu", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(280.0),
            x1024(256.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let t = self.s("netns.Create", "Create");
        self.label(
            px + x1024(464.0),
            py + y1024(280.0),
            x1024(304.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(304.0), size, 96.0, true);
        let ready = !names.is_empty() && self.net_port.parse::<u16>().is_ok();
        let create = self.lamp(px + x1024(808.0), py + y1024(304.0), size, 48.0, ready);
        if open == Some(1) {
            match self.combo_list(cx, cy, mh, cw, &counts, &[], players - 2, click, 14, h) {
                Some(i) => {
                    self.net_players = i + 2;
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        if open == Some(2) {
            let types: Vec<String> = types.to_vec();
            match self.combo_list(
                tx,
                ty,
                mh,
                tw,
                &types,
                &[],
                self.net_coop as usize,
                click,
                14,
                h,
            ) {
                Some(i) => {
                    if (i == 1) != self.net_coop {
                        self.set_net_coop(i == 1);
                    }
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        if open == Some(0) {
            match self.combo_list(mx, my, mh, mw, &names, &[], self.net_mission, click, 14, h) {
                Some(i) => {
                    self.net_mission = i;
                    self.net_mission_changed();
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        if create && ready {
            let mission = self.net_missions[self.net_mission].clone();
            let name = self.roster.pilot().callsign.clone();
            let mut args = vec![
                "--host".into(),
                self.net_port.clone(),
                "--mission".into(),
                mission,
                "--name".into(),
                name,
                "--max-players".into(),
                self.net_players.clamp(2, 32).to_string(),
            ];
            if !self.net_server_name.trim().is_empty() {
                args.extend([
                    "--server-name".into(),
                    self.net_server_name.trim().to_owned(),
                ]);
            }
            if !self.net_password.is_empty() {
                args.extend(["--password".into(), self.net_password.clone()]);
            }
            self.net_focus = None;
            if self.net_coop {
                // Co-op: the host's briefing first; it picks its place in the lobby.
                let mission = self.net_missions[self.net_mission].clone();
                self.open_host_briefing(mission, args);
                return;
            } else if let Some(c) = self.net_aircraft() {
                args.extend(["--aircraft".into(), c]);
            }
            args.extend(net_name_args());
            self.launch(&args);
        } else if back
            || (open.is_none() && self.net_focus.is_none() && self.keys.contains(&KeyCode::Escape))
        {
            self.net_focus = None;
            self.screen = Screen::Net;
        }
    }
}

/// The dogfight aircraft's network name from the pilot's regiment, squadron and number, once
/// a regiment has been chosen on the arming screen.
fn net_name_args() -> Vec<String> {
    let dir = crate::pilots::pilot_dir();
    if crate::arming::net::regiment(&dir).is_none() {
        return Vec::new();
    }
    vec![
        "--net-name".into(),
        crate::arming::net::aircraft_name(&dir, 1),
    ]
}

#[cfg(test)]
mod tests {
    use super::LanSearch;

    #[test]
    fn lan_search_collects_answers() {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let to = server.local_addr().unwrap().to_string();
        let mut search = LanSearch::start_to(&[to.as_str()]).unwrap();
        search.poll();
        let mut buf = [0u8; 512];
        server
            .set_read_timeout(Some(std::time::Duration::from_secs(2)))
            .unwrap();
        let (n, from) = server.recv_from(&mut buf).unwrap();
        let Some(il2_net::Oob::RequestInfo { token }) = il2_net::Oob::decode(&buf[..n]) else {
            panic!("no rinfo")
        };
        let info = il2_net::ServerInfo {
            token,
            version: il2_net::VERSION.into(),
            master: true,
            max_users: 8,
            users: 1,
            name: "Test Server".into(),
            ..Default::default()
        };
        server
            .send_to(&il2_net::Oob::AnswerInfo(info).encode(), from)
            .unwrap();
        for _ in 0..200 {
            search.poll();
            if !search.servers.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(search.servers.len(), 1);
        assert_eq!(search.servers[0].0, to);
        assert_eq!(search.servers[0].1.name, "Test Server");
    }
}
