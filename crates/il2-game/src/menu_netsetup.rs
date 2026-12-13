//! The Setup's Network page (`GUISetupNet`, docs/behavior/menus.md "Network"): the connection's
//! speed and skin download, saved to `setup.ini`.

use super::{Menu, Screen};
use crate::setup::NET_SPEEDS;
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_net_setup(&mut self) {
        self.setup = crate::setup::Setup::load(&super::data_dir());
        self.setup_edit = self.setup;
        self.combo_open = None;
        self.screen = Screen::SetupNet;
    }

    pub(super) fn draw_setup_net(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(224.0), y1024(176.0));
        self.panel(px, py, x1024(576.0), y1024(288.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        self.sep1024(px, py, w, h, [32.0, 176.0, 512.0, 2.0]);
        let t = self.s("setupNet.Internet", "Connection");
        self.label(
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(208.0),
            y1024(32.0),
            0,
            &t,
            gray,
        );
        let names: Vec<String> = NET_SPEEDS.iter().map(|(_, k, d)| self.s(k, d)).collect();
        let sel = self.setup_edit.net_speed_index();
        let (cx, cy, cw, ch) = (
            px + x1024(256.0),
            py + y1024(32.0),
            x1024(272.0),
            y1024(32.0),
        );
        self.combo(0, cx, cy, cw, ch, &names[sel]);
        let t = self.s("setupNet.Skin", "Download skins");
        self.label(
            px + x1024(32.0),
            py + y1024(96.0),
            x1024(432.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let (bx, by) = (px + x1024(520.0), py + y1024(120.0));
        let s = y1024(28.0);
        self.bevel("combo_down", bx - s / 2.0, by - s / 2.0, s, s);
        if self.setup_edit.net_skins {
            self.hud
                .text_sized(bx - lh * 0.3, by - lh / 2.0, "x", self.fs, black);
        }
        let (mx, my) = self.cursor;
        if self.clicked && (mx - bx).abs() < s / 2.0 && (my - by).abs() < s / 2.0 {
            self.setup_edit.net_skins = !self.setup_edit.net_skins;
        }
        let t = self.s("setupNet.Back", "Back");
        self.label(
            px + x1024(88.0),
            py + y1024(208.0),
            x1024(136.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(232.0), size, 96.0, true);
        if open == Some(0) {
            match self.combo_list(cx, cy, ch, cw, &names, &[], sel, click, 8, h) {
                Some(i) => {
                    self.setup_edit.net_speed = NET_SPEEDS[i].0;
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        // The original applies a choice at once; Back saves and returns.
        if back || (open.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.setup.net_speed = self.setup_edit.net_speed;
            self.setup.net_skins = self.setup_edit.net_skins;
            self.setup.save(&super::data_dir());
            self.screen = Screen::Setup;
        }
    }
}
