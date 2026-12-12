//! The Credits screen (`GUICredits`, docs/behavior/menus.md "Credits"): the install's
//! `i18n/credits` text in a scrolling box, its two copyright lines and Back.

use super::{Menu, Screen};
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_credits(&mut self) {
        if self.credits.is_empty() {
            self.credits = super::properties_vfs(&self.vfs, "i18n/credits", &super::language());
        }
        self.scroll[0] = 0;
        self.screen = Screen::Credits;
    }

    pub(super) fn draw_credits(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let white = [1.0; 4];
        // The text box at 32,32 960×576; the wheel scrolls.
        let (bx, by, bw, bh) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(960.0),
            y1024(576.0),
        );
        self.bevel("combo_down", bx, by, bw, bh);
        let text = self.credits.get("credits").cloned().unwrap_or_default();
        let lines = self.wrap(&text, (bw - 14.0) / self.fs);
        let lh = self.hud.line_height() * self.fs;
        let rows = ((bh - 8.0) / lh) as usize;
        let (cx, cy) = self.cursor;
        let over = cx >= bx && cx <= bx + bw && cy >= by && cy <= by + bh;
        let max = lines.len().saturating_sub(rows);
        let mut step = 0i64;
        if over && self.wheel != 0.0 {
            step -= self.wheel.signum() as i64 * 3;
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            step += 1;
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            step -= 1;
        }
        if self.keys.contains(&KeyCode::PageDown) {
            step += rows as i64;
        }
        if self.keys.contains(&KeyCode::PageUp) {
            step -= rows as i64;
        }
        self.scroll[0] = (self.scroll[0] as i64 + step).clamp(0, max as i64) as usize;
        let mut y = by + 4.0;
        for l in lines.iter().skip(self.scroll[0]).take(rows) {
            self.hud.text_sized(bx + 7.0, y, l, self.fs, black);
            y += lh;
        }
        let t = self.s("credits.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(648.0),
            x1024(264.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        for (k, y) in [("copyright1", 640.0), ("copyright2", 672.0)] {
            let t = self.credits.get(k).cloned().unwrap_or_default();
            self.label(
                px + x1024(336.0),
                py + y1024(y),
                x1024(656.0),
                y1024(32.0),
                0,
                &t,
                white,
            );
        }
        let size = 48.0 * h / 768.0;
        if self.lamp(px + x1024(56.0), py + y1024(672.0), size, 96.0, true)
            || self.keys.contains(&KeyCode::Escape)
        {
            self.screen = Screen::Main;
        }
    }
}
