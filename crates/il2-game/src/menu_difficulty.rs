//! The Difficulty screen (`GUIDifficulty`, docs/behavior/difficulty.md): page buttons on the
//! left, the page's switches on the right, Easy / Normal / Hard presets and Back at the bottom.

use super::{Menu, Screen};
use crate::difficulty::{Difficulty, Flag, PAGES};

impl Menu {
    /// Opens the screen; Back returns to `back`.
    pub(super) fn open_difficulty(&mut self, back: Screen) {
        self.diff_back = back;
        self.screen = Screen::Difficulty;
    }

    pub(super) fn draw_difficulty(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        // The dialog at 92,32 832×736.
        let (px, py) = (x1024(92.0), y1024(32.0));
        self.panel(px, py, x1024(832.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let dim = [0.5, 0.5, 0.5, 1.0];
        self.sep1024(px, py, w, h, [360.0, 32.0, 2.0, 560.0]);
        self.sep1024(px, py, w, h, [32.0, 640.0, 768.0, 2.0]);
        let size = 48.0 * h / 768.0;
        let page = self.diff_page.min(PAGES.len() - 1);
        // Page buttons; the green lamp marks the page shown.
        for (i, (key, fallback, _)) in PAGES.iter().enumerate() {
            let y = 28.0 + 56.0 * i as f32;
            let t = self.s(key, fallback);
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(272.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            let row = if i == page { 192.0 } else { 48.0 };
            if self.lamp(px + x1024(56.0), py + y1024(y + 25.0), size, row, true) {
                self.diff_page = i;
            }
        }
        // The page's switches: right column, one row each 56 units from 28; the 24-bit skins
        // switch sits in the left column at 588.
        let mut d = self.difficulty;
        let (sw, sh) = (x1024(112.0), y1024(54.0));
        let (cx, cy) = self.cursor;
        for (n, (flag, key)) in PAGES[page].2.iter().enumerate() {
            let (sx, lx, y) = if *flag == Flag::Use24bitSkins {
                (56.0, 96.0, 588.0)
            } else {
                (488.0, 528.0, 28.0 + 56.0 * n as f32)
            };
            let editable = d.editable(*flag);
            let t = self.s(key, key.trim_start_matches("diff."));
            self.label(
                px + x1024(lx),
                py + y1024(y),
                x1024(272.0),
                y1024(48.0),
                0,
                &t,
                if editable { gray } else { dim },
            );
            let (bx, by) = (px + x1024(sx) - sw / 2.0, py + y1024(y + 24.0) - sh / 2.0);
            let on = d.has(*flag);
            // `GUISwitchBox3`: staticelements 80,172 (on) / 80,116 (off); disabled from
            // basicelements 141,14 (on) / 141,82 (off); 112×54.
            let (img, src) = match (editable, on) {
                (true, true) => ("static", [80.0, 172.0, 112.0, 54.0]),
                (true, false) => ("static", [80.0, 116.0, 112.0, 54.0]),
                (false, true) => ("basic", [141.0, 14.0, 112.0, 54.0]),
                (false, false) => ("basic", [141.0, 82.0, 112.0, 54.0]),
            };
            self.hud.image(img, src, bx, by, bx + sw, by + sh, [1.0; 4]);
            let hover = cx >= bx && cx <= bx + sw && cy >= by && cy <= by + sh;
            if hover && self.clicked && editable {
                d.set(*flag, !on);
            }
        }
        // Back and the presets.
        let t = self.s("diff.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(657.0),
            x1024(224.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let back = self.lamp(px + x1024(56.0), py + y1024(682.0), size, 96.0, true);
        for (x, lx, key, fallback, preset) in [
            (392.0, 224.0, "diff.Easy", "Easy", Difficulty::easy()),
            (584.0, 416.0, "diff.Normal", "Normal", Difficulty::normal()),
            (776.0, 608.0, "diff.Hard", "Hard", Difficulty::realistic()),
        ] {
            let t = self.s(key, fallback);
            self.label(
                px + x1024(lx),
                py + y1024(657.0),
                x1024(128.0),
                y1024(48.0),
                2,
                &t,
                gray,
            );
            let row = if d == preset { 192.0 } else { 48.0 };
            if self.lamp(px + x1024(x), py + y1024(682.0), size, row, true) {
                d = preset;
            }
        }
        if d != self.difficulty {
            self.difficulty = d;
            d.save(&crate::pilots::pilot_dir());
        }
        if back || self.keys.contains(&winit::keyboard::KeyCode::Escape) {
            self.screen = self.diff_back;
        }
    }
}
