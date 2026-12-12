//! The Pilots screen (`GUIPlayerSelect`, docs/behavior/menus.md "Pilots"): the roster in a
//! table of name, callsign and surname, every cell editable; New, Delete and Select.

use super::{Menu, Screen};
use crate::pilots::{Pilot, Roster};
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_pilots(&mut self) {
        self.roster = Roster::load(&super::data_dir());
        self.pilot_cell = None;
        self.pilot_sel = (self.roster.current, 0);
        self.scroll[0] = 0;
        self.screen = Screen::Pilots;
    }

    /// Ends typing in a cell (`setValueAt`: empty becomes a space).
    fn pilot_commit(&mut self) {
        if let Some((r, c, text)) = self.pilot_cell.take() {
            let text = if text.is_empty() {
                " ".to_owned()
            } else {
                text
            };
            if let Some(p) = self.roster.pilots.get_mut(r) {
                *[&mut p.name, &mut p.callsign, &mut p.surname][c] = text;
            }
        }
    }

    pub(super) fn draw_pilots(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(254.0), y1024(48.0));
        self.panel(px, py, x1024(528.0), y1024(704.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let white = [1.0; 4];
        let lh = self.hud.line_height() * self.fs;
        let t = self.s("player.ListPlayers", "List of Players");
        self.label(
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(464.0),
            y1024(32.0),
            1,
            &t,
            gray,
        );
        // The table at 32,80 464×368: three equal columns under clickable headings (sort).
        let (tx, ty, tw, th) = (
            px + x1024(32.0),
            py + y1024(80.0),
            x1024(464.0),
            y1024(368.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let row_h = lh * 1.25;
        let cw = (tw - 4.0) / 3.0;
        let (cx, cy) = self.cursor;
        let heads = [
            self.s("player.Name", "Name"),
            self.s("player.Callsign", "Callsign"),
            self.s("player.Surname", "Surname"),
        ];
        for (c, head) in heads.iter().enumerate() {
            let x = tx + 2.0 + c as f32 * cw;
            self.bevel("combo_up", x, ty + 2.0, cw, row_h);
            self.hud
                .text_sized(x + 6.0, ty + 2.0 + (row_h - lh) * 0.5, head, self.fs, black);
            if self.clicked && cx >= x && cx < x + cw && cy >= ty + 2.0 && cy < ty + 2.0 + row_h {
                self.pilot_commit();
                self.pilot_sort(c);
            }
        }
        let top = ty + 4.0 + row_h;
        let rows = ((th - row_h - 8.0) / row_h).max(1.0) as usize;
        let n = self.roster.pilots.len();
        if self.pilot_cell.is_none() {
            let (r, c) = self.pilot_sel;
            if self.keys.contains(&KeyCode::ArrowDown) {
                self.pilot_sel.0 = (r + 1).min(n - 1);
            }
            if self.keys.contains(&KeyCode::ArrowUp) {
                self.pilot_sel.0 = r.saturating_sub(1);
            }
            if self.keys.contains(&KeyCode::ArrowRight) {
                self.pilot_sel.1 = (c + 1).min(2);
            }
            if self.keys.contains(&KeyCode::ArrowLeft) {
                self.pilot_sel.1 = c.saturating_sub(1);
            }
        }
        let over = cx >= tx && cx <= tx + tw && cy >= top && cy <= ty + th;
        if over && self.wheel != 0.0 {
            let s = self.scroll[0] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[0] = s.clamp(0, n.saturating_sub(rows) as i64) as usize;
        }
        if self.pilot_sel.0 < self.scroll[0] {
            self.scroll[0] = self.pilot_sel.0;
        } else if self.pilot_sel.0 >= self.scroll[0] + rows {
            self.scroll[0] = self.pilot_sel.0 + 1 - rows;
        }
        // Typing into the cell being edited (at most 32 characters); Enter or a click elsewhere
        // ends it, Esc drops it.
        if let Some((_, _, text)) = &mut self.pilot_cell {
            for ch in self.typed.chars() {
                if !ch.is_control() && text.chars().count() < 32 {
                    text.push(ch);
                }
            }
            if self.keys.contains(&KeyCode::Backspace) {
                text.pop();
            }
        }
        let editing = self.pilot_cell.is_some();
        if editing && self.keys.contains(&KeyCode::Enter) {
            self.pilot_commit();
        } else if editing && self.keys.contains(&KeyCode::Escape) {
            self.pilot_cell = None;
        } else if !editing && self.keys.contains(&KeyCode::F2) {
            let (r, c) = self.pilot_sel;
            let p = &self.roster.pilots[r];
            let v = [&p.name, &p.callsign, &p.surname][c].trim().to_owned();
            self.pilot_cell = Some((r, c, v));
        }
        for r in self.scroll[0]..n.min(self.scroll[0] + rows) {
            let y = top + (r - self.scroll[0]) as f32 * row_h;
            let p = self.roster.pilots[r].clone();
            for (c, v) in [&p.name, &p.callsign, &p.surname].into_iter().enumerate() {
                let x = tx + 2.0 + c as f32 * cw;
                let sel = self.pilot_sel == (r, c);
                let edit = self
                    .pilot_cell
                    .as_ref()
                    .filter(|(er, ec, _)| (*er, *ec) == (r, c))
                    .map(|(_, _, t)| t.clone());
                let text = match &edit {
                    Some(t) => format!("{t}|"),
                    None => v.clone(),
                };
                if edit.is_some() {
                    self.hud.rect(x + 1.0, y, x + cw - 1.0, y + row_h, white);
                } else if sel {
                    self.hud.rect(x + 1.0, y, x + cw - 1.0, y + row_h, black);
                }
                let color = if sel && edit.is_none() { white } else { black };
                self.hud
                    .text_sized(x + 6.0, y + (row_h - lh) * 0.5, &text, self.fs, color);
                if self.clicked && cx >= x && cx < x + cw && cy >= y && cy < y + row_h {
                    // A click on the chosen cell edits it (`GWindowTable`), elsewhere chooses.
                    if edit.is_none() {
                        self.pilot_commit();
                        if sel {
                            self.pilot_cell = Some((r, c, v.trim().to_owned()));
                        }
                        self.pilot_sel = (r, c);
                    }
                }
            }
        }
        self.sep1024(px, py, w, h, [32.0, 608.0, 464.0, 2.0]);
        for (k, f, y) in [
            ("player.NewPlayer", "New Player", 480.0),
            ("player.DeletePlayer", "Delete Player", 544.0),
            ("player.Select", "Select", 624.0),
        ] {
            let t = self.s(k, f);
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(400.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
        }
        let size = 48.0 * h / 768.0;
        if self.lamp(px + x1024(56.0), py + y1024(506.0), size, 48.0, true) {
            self.pilot_commit();
            let at = self.pilot_sel.0 + 1;
            self.roster.pilots.insert(at, Pilot::default_new());
            self.pilot_sel = (at, 0);
        }
        if self.lamp(px + x1024(56.0), py + y1024(568.0), size, 48.0, n > 1) && n > 1 {
            self.pilot_cell = None;
            let r = self.pilot_sel.0;
            self.roster.remove(&super::data_dir(), r);
            self.pilot_sel = (r.saturating_sub(1), 0);
        }
        // Select: the chosen pilot becomes current and the roster is saved. Esc leaves without
        // saving, as the screen has no other way back.
        let select = self.lamp(px + x1024(56.0), py + y1024(648.0), size, 48.0, true)
            || (!editing && self.keys.contains(&KeyCode::Enter));
        if select {
            self.pilot_commit();
            self.roster.current = self.pilot_sel.0.min(self.roster.pilots.len() - 1);
            self.roster.save(&super::data_dir());
            // Settings are the new pilot's own.
            let dir = crate::pilots::pilot_dir();
            self.difficulty = crate::difficulty::Difficulty::load(&dir);
            self.arming = crate::arming::Arming::load(&dir);
            self.assist = super::Assist::load();
            self.screen = Screen::Main;
        } else if !editing && self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::Main;
        }
    }

    /// `GUIPlayerSelect.sort`: by the clicked column, keeping the chosen pilot chosen.
    fn pilot_sort(&mut self, col: usize) {
        let chosen = self.roster.pilots.get(self.pilot_sel.0).cloned();
        let key = |p: &Pilot| [&p.name, &p.callsign, &p.surname][col].clone();
        self.roster.pilots.sort_by_key(key);
        if let Some(c) = chosen {
            if let Some(i) = self.roster.pilots.iter().position(|p| *p == c) {
                self.pilot_sel.0 = i;
            }
        }
    }
}
