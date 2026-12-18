//! Multiplay (`GUINet`, `GUINetNewClient`, `GUINetNewServer`; docs/behavior/menus.md
//! "Multiplay"): join a game by address or host one on a dogfight mission, launched as flights
//! with `--join` / `--host` (docs/behavior/multiplayer.md).

use super::{Menu, Screen};
use winit::keyboard::KeyCode;

/// The dogfight missions under `Missions/Net/dogfight`, as `--mission` takes them, sorted.
fn dogfight_missions(root: &std::path::Path) -> Vec<String> {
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
                .find(|e| e.file_name().eq_ignore_ascii_case("dogfight"))
                .map(|e| e.path())
        });
        if let Some(df) = df {
            walk(&df, &missions, &mut out);
        }
    }
    out.sort();
    out.into_iter().map(|p| format!("Missions/{p}")).collect()
}

/// The dogfight missions, for `--menu-shot net-server`.
pub(super) fn missions_for_shot(root: &std::path::Path) -> Vec<String> {
    dogfight_missions(root)
}

impl Menu {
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

    pub(super) fn open_net(&mut self) {
        self.screen = Screen::Net;
    }

    /// A one-line text field (`GWindowEditControl`): a sunken box; a click gives it the keys.
    fn text_field(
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
                    self.net_missions = dogfight_missions(&self.root);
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
        if join || (self.keys.contains(&KeyCode::Enter) && !self.net_addr.is_empty()) {
            let addr = if self.net_addr.contains(':') {
                self.net_addr.clone()
            } else {
                format!("{}:21000", self.net_addr)
            };
            let name = self.roster.pilot().callsign.clone();
            // The original's protocol: original servers and OpenIL2's hosted dogfights alike.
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
            if let Some(c) = self.net_aircraft() {
                args.extend(["--aircraft".into(), c]);
            }
            self.net_focus = None;
            self.launch(&args);
        } else if back || (self.net_focus.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.net_focus = None;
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
            3,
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
                m.trim_start_matches("Missions/Net/dogfight/")
                    .trim_start_matches("Missions/Net/Dogfight/")
                    .to_owned()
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
            px + x1024(144.0),
            py + y1024(200.0),
            x1024(400.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let counts: Vec<String> = (2..=32).map(|n| n.to_string()).collect();
        let (cx, cy, cw) = (px + x1024(560.0), py + y1024(200.0), x1024(272.0));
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
        if open == Some(0) {
            match self.combo_list(mx, my, mh, mw, &names, &[], self.net_mission, click, 14, h) {
                Some(i) => {
                    self.net_mission = i;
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
            if let Some(c) = self.net_aircraft() {
                args.extend(["--aircraft".into(), c]);
            }
            self.net_focus = None;
            self.launch(&args);
        } else if back
            || (open.is_none() && self.net_focus.is_none() && self.keys.contains(&KeyCode::Escape))
        {
            self.net_focus = None;
            self.screen = Screen::Net;
        }
    }
}
