//! The Controls screen (`GUIControls`, docs/behavior/controls.md "Key bindings"): every command
//! under its group's heading with its keys; click a row and press a key to bind it. Back
//! (`ctrl.Apply`) saves, Default (`ctrl.Reset`) restores the defaults. The third lamp, the
//! original's joystick Input setup, cycles OpenIL2's flight assist.

use super::{Menu, Screen};
use crate::bindings::{key_name, Bindings, CMDS, ENVS};
use winit::keyboard::KeyCode;

/// Rows of the list: a heading (group index) or a command (command index).
#[derive(Clone, Copy)]
enum Row {
    Head(usize),
    Cmd(usize),
}

fn rows() -> Vec<Row> {
    let mut out = Vec::new();
    for (g, (env, _)) in ENVS.iter().enumerate() {
        out.push(Row::Head(g));
        out.extend(
            CMDS.iter()
                .enumerate()
                .filter(|(_, c)| c.env == *env)
                .map(|(i, _)| Row::Cmd(i)),
        );
    }
    out
}

impl Menu {
    pub(super) fn open_controls(&mut self) {
        if self.controls_labels.is_empty() {
            self.controls_labels =
                super::properties_vfs(&self.vfs, "i18n/controls", &super::language());
        }
        self.bind = Bindings::load(&crate::pilots::pilot_dir());
        self.ctrl_sel = None;
        self.scroll[0] = 0;
        self.screen = Screen::Controls;
    }

    fn ctrl_label(&self, key: &str, fallback: &str) -> String {
        self.controls_labels
            .get(key)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    }

    pub(super) fn draw_controls(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let head = [182.0 / 255.0, 54.0 / 255.0, 2.0 / 255.0, 1.0];
        let (cx, cy) = self.cursor;

        // A key pressed while a row is chosen binds it; Escape gives up.
        if let Some(i) = self.ctrl_sel {
            let k = self.keys.iter().copied().find(|k| key_name(*k).is_some());
            if self.keys.contains(&KeyCode::Escape) {
                self.ctrl_sel = None;
                self.keys.clear();
            } else if let Some(k) = k {
                let before = self.bind.command_of(k).filter(|&j| j != i);
                self.bind.bind(i, k);
                self.bind.save(&crate::pilots::pilot_dir());
                self.status = match before {
                    Some(j) => format!(
                        "{} {} {}",
                        key_name(k).unwrap_or_default(),
                        self.s("ctrl.ReplaceCommand0", "replaces"),
                        self.ctrl_label(CMDS[j].name, CMDS[j].name)
                    ),
                    None => String::new(),
                };
                self.ctrl_sel = None;
            }
        }

        // The list: 32,32 962×562 on the dialog, rows 32 units, the wheel scrolls.
        let (lx, ly, lw, lh) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(962.0),
            y1024(562.0),
        );
        self.bevel("combo_down", lx, ly, lw, lh);
        let row_h = y1024(32.0);
        let all = rows();
        let visible = ((lh - 8.0) / row_h) as usize;
        let max_scroll = all.len().saturating_sub(visible);
        let over = cx >= lx && cx <= lx + lw && cy >= ly && cy <= ly + lh;
        if over && self.wheel != 0.0 {
            let s = self.scroll[0] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[0] = s.clamp(0, max_scroll as i64) as usize;
        }
        self.scroll[0] = self.scroll[0].min(max_scroll);
        let field_x = lx + lw - x1024(320.0 + 48.0);
        let field_w = x1024(320.0);
        let lhh = self.hud.line_height() * self.fs;
        let mut y = ly + 4.0;
        for r in all.iter().skip(self.scroll[0]).take(visible) {
            let ty = y + (row_h - lhh) * 0.5;
            match *r {
                Row::Head(g) => {
                    let (_, key) = ENVS[g];
                    let t = self.ctrl_label(key, key);
                    self.hud.text_sized(lx + x1024(16.0), ty, &t, self.fs, head);
                }
                Row::Cmd(i) => {
                    let c = &CMDS[i];
                    let t =
                        self.ctrl_label(c.name, if c.label.is_empty() { c.name } else { c.label });
                    self.hud
                        .text_sized(lx + x1024(48.0), ty, &t, self.fs, black);
                    let chosen = self.ctrl_sel == Some(i);
                    let keys: Vec<String> = self.bind.keys[i]
                        .iter()
                        .filter_map(|k| key_name(*k))
                        .map(|n| self.ctrl_label(&n, &n))
                        .collect();
                    let v = if chosen {
                        "?".to_owned()
                    } else {
                        keys.join(", ")
                    };
                    if chosen {
                        self.hud.rect(
                            field_x,
                            y + 2.0,
                            field_x + field_w,
                            y + row_h - 2.0,
                            [0.2, 0.3, 0.6, 0.35],
                        );
                    }
                    self.hud
                        .text_sized(field_x + 6.0, ty, &format!(" {v}"), self.fs, black);
                    let hover = cx >= lx && cx <= lx + lw && cy >= y && cy < y + row_h;
                    if hover && self.clicked {
                        self.ctrl_sel = if chosen { None } else { Some(i) };
                        self.clicked = false;
                    }
                }
            }
            y += row_h;
        }

        // Back, Default and (OpenIL2) the flight assist.
        let size = 48.0 * h / 768.0;
        let assist = self.assist.label().to_owned();
        for (x, wd, k, d) in [
            (96.0, 224.0, "ctrl.Apply", "Back"),
            (400.0, 352.0, "ctrl.Reset", "Default"),
            (704.0, 300.0, "", assist.as_str()),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(x),
                py + y1024(656.0),
                x1024(wd),
                y1024(48.0),
                0,
                &t,
                gray,
            );
        }
        let back = self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true);
        if self.lamp(px + x1024(360.0), py + y1024(680.0), size, 48.0, true) {
            self.bind = Bindings::default();
            self.bind.save(&crate::pilots::pilot_dir());
            self.ctrl_sel = None;
        }
        if self.lamp(px + x1024(664.0), py + y1024(680.0), size, 48.0, true) {
            self.assist = self.assist.next();
            self.assist.save();
        }
        if back || (self.ctrl_sel.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.bind.save(&crate::pilots::pilot_dir());
            self.screen = Screen::Main;
        }
    }
}
