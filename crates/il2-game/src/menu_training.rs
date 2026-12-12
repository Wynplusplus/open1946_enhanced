//! The Training screen (`GUITrainingSelect`, docs/behavior/menus.md "Training"): the install's
//! training tracks in a table; Play runs the chosen one with its instructor's lines.

use super::{Menu, Screen};
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_training(&mut self) {
        self.training = crate::training::list(&self.root, super::language().as_deref());
        self.training_sel = 0;
        self.scroll[0] = 0;
        self.screen = Screen::Training;
    }

    pub(super) fn draw_training(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(64.0), y1024(194.0));
        self.panel(px, py, x1024(896.0), y1024(412.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let white = [1.0; 4];
        let lh = self.hud.line_height() * self.fs;
        // The table at 32,32 832×236: a column heading, then one row per track.
        let (tx, ty, tw, th) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(832.0),
            y1024(236.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let row_h = lh * 1.25;
        let head = self.s("training.Tracks", "Tracks");
        self.bevel("combo_up", tx + 2.0, ty + 2.0, tw - 4.0, row_h);
        self.hud.text_sized(
            tx + 8.0,
            ty + 2.0 + (row_h - lh) * 0.5,
            &head,
            self.fs,
            black,
        );
        let top = ty + 4.0 + row_h;
        let rows = ((th - row_h - 8.0) / row_h).max(1.0) as usize;
        let n = self.training.len();
        let (cx, cy) = self.cursor;
        let over = cx >= tx && cx <= tx + tw && cy >= top && cy <= ty + th;
        if over && self.wheel != 0.0 {
            let s = self.scroll[0] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[0] = s.clamp(0, n.saturating_sub(rows) as i64) as usize;
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            self.training_sel = (self.training_sel + 1).min(n.saturating_sub(1));
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            self.training_sel = self.training_sel.saturating_sub(1);
        }
        if self.training_sel < self.scroll[0] {
            self.scroll[0] = self.training_sel;
        } else if self.training_sel >= self.scroll[0] + rows {
            self.scroll[0] = self.training_sel + 1 - rows;
        }
        let mut play = false;
        for (i, (_, title)) in self
            .training
            .clone()
            .iter()
            .enumerate()
            .skip(self.scroll[0])
            .take(rows)
        {
            let y = top + (i - self.scroll[0]) as f32 * row_h;
            let chosen = i == self.training_sel;
            if chosen {
                self.hud.rect(tx + 3.0, y, tx + tw - 3.0, y + row_h, black);
            }
            self.hud.text_sized(
                tx + 8.0,
                y + (row_h - lh) * 0.5,
                title,
                self.fs,
                if chosen { white } else { black },
            );
            if self.clicked && cx >= tx && cx <= tx + tw && cy >= y && cy < y + row_h {
                self.training_sel = i;
            }
        }
        self.sep1024(px, py, w, h, [32.0, 300.0, 832.0, 2.0]);
        let t = self.s("training.MainMenu", "Main Menu");
        self.label(
            px + x1024(96.0),
            py + y1024(332.0),
            x1024(240.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let t = self.s("training.Play", "Play");
        self.label(
            px + x1024(512.0),
            py + y1024(332.0),
            x1024(288.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(356.0), size, 96.0, true);
        play |= self.lamp(px + x1024(840.0), py + y1024(356.0), size, 192.0, n > 0);
        play |= self.keys.contains(&KeyCode::Enter) && n > 0;
        if play {
            let lang = super::language();
            let (name, _) = self.training[self.training_sel].clone();
            let mut args = vec![
                "--play".to_owned(),
                self.root.join("Training").join(&name).display().to_string(),
            ];
            if let Some(m) = crate::training::msg_path(&self.root, &name, lang.as_deref()) {
                args.push("--subtitles".into());
                args.push(m.display().to_string());
            }
            self.launch(&args);
        }
        if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::Main;
        }
    }
}
