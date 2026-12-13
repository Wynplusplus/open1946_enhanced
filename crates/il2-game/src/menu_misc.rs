//! The Setup's Misc Settings (`GUISetupMisc`, docs/behavior/menus.md "Misc Settings"): its General
//! and HUD pages' switches, saved to `setup.ini`.

use super::{Menu, Screen};
use crate::setup::MISC;
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_misc(&mut self) {
        self.setup = crate::setup::Setup::load(&super::data_dir());
        self.setup_edit = self.setup;
        self.misc_page = 0;
        self.screen = Screen::SetupMisc;
    }

    pub(super) fn draw_setup_misc(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(96.0), y1024(32.0));
        self.panel(px, py, x1024(832.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        let size = 48.0 * h / 768.0;
        // The pages, lamps at x 56 (the green one shows the page open).
        for (i, (k, d)) in [("misc.General", "General"), ("misc.HUD", "HUD")]
            .iter()
            .enumerate()
        {
            let y = 30.0 + 64.0 * i as f32;
            let t = self.s(k, d);
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(160.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            let row = if self.misc_page == i { 192.0 } else { 48.0 };
            if self.lamp(px + x1024(56.0), py + y1024(y + 24.0), size, row, true) {
                self.misc_page = i;
            }
        }
        self.sep1024(px, py, w, h, [320.0, 32.0, 2.0, 560.0]);
        // The page's switches (`GUISwitchBox3`), 58 apart from y 54.
        let (mx, my) = self.cursor;
        let rows: Vec<usize> = (0..MISC.len())
            .filter(|&i| MISC[i].3 as usize == self.misc_page)
            .collect();
        for (n, i) in rows.into_iter().enumerate() {
            let y = 54.0 + 58.0 * n as f32;
            let t = self.s(MISC[i].0, MISC[i].1);
            self.label(
                px + x1024(400.0),
                py + y1024(y - 24.0),
                x1024(272.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            let (bx, by) = (px + x1024(368.0), py + y1024(y));
            let s = y1024(28.0);
            self.bevel("combo_down", bx - s / 2.0, by - s / 2.0, s, s);
            if self.setup_edit.misc[i] {
                self.hud
                    .text_sized(bx - lh * 0.3, by - lh / 2.0, "x", self.fs, black);
            }
            if self.clicked && (mx - bx).abs() < s / 2.0 && (my - by).abs() < s / 2.0 {
                self.setup_edit.misc[i] = !self.setup_edit.misc[i];
            }
        }
        let t = self.s("misc.Apply_Back", "Apply & Back");
        self.label(
            px + x1024(96.0),
            py + y1024(656.0),
            x1024(288.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        if self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true)
            || self.keys.contains(&KeyCode::Escape)
        {
            self.setup.misc = self.setup_edit.misc;
            self.setup.save(&super::data_dir());
            self.screen = Screen::Setup;
        }
    }
}
