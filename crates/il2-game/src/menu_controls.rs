//! The Controls screen (`GUIControls`, docs/behavior/controls.md "Key bindings"): every command
//! under its group's heading with its keys; click a row and press a key to bind it, or for the
//! stick's move commands move an axis ("Joystick axes"). Back
//! (`ctrl.Apply`) saves, Default (`ctrl.Reset`) restores the defaults. The third lamp, the
//! original's joystick Input setup, cycles OpenIL2's flight assist.

use super::{Menu, Screen};
use crate::bindings::{key_name, Bindings, Trigger, CMDS, ENVS};
use crate::joystick::{AxisBind, Joystick, MOVES};
use winit::keyboard::KeyCode;

/// Rows of the list: a heading (group index) or a command (command index).
#[derive(Clone, Copy)]
enum Row {
    Head(usize),
    Cmd(usize),
    /// The stick's heading, and a move command.
    MoveHead,
    Move(usize),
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
    out.push(Row::MoveHead);
    out.extend((0..MOVES.len()).map(Row::Move));
    out
}

/// An axis moved past half its travel since `start`, and which way.
fn moved_axis(start: &[(String, f64)], now: &[(String, f64)]) -> Option<(String, bool)> {
    now.iter()
        .filter_map(|(a, v)| {
            let s = start.iter().find(|(b, _)| b == a).map_or(0.0, |x| x.1);
            let d = v - s;
            (d.abs() > 0.5).then(|| (a.clone(), d < 0.0, d.abs()))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(a, inv, _)| (a, inv))
}

impl Menu {
    pub(super) fn open_controls(&mut self) {
        if self.controls_labels.is_empty() {
            self.controls_labels =
                super::properties_vfs(&self.vfs, "i18n/controls", &super::language());
        }
        self.bind = Bindings::load(&crate::pilots::pilot_dir());
        self.ctrl_sel = None;
        self.ctrl_axis = None;
        self.scroll[0] = 0;
        self.screen = Screen::Controls;
    }

    /// A binding's name as the screen shows it: each word by its label (`Pov90` "Hat Switch
    /// 90", `JoystickDevice0` nothing).
    fn trigger_label(&self, name: &str) -> String {
        name.split(' ')
            .map(|w| self.ctrl_label(w, w))
            .filter(|w| !w.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// A stick button or hat direction pressed since the row was chosen (the first call
    /// notes how they stand).
    fn stick_trigger(&mut self) -> Option<Trigger> {
        // Looked for when a row is chosen, not every frame.
        if self.ctrl_joy.is_none() && self.ctrl_joy_start.is_none() {
            self.ctrl_joy = crate::joystick::Joystick::open().map(|(j, _)| j);
            if self.ctrl_joy.is_none() {
                self.ctrl_joy_start = Some(([false; 32], None));
            }
        }
        let j = self.ctrl_joy.as_mut()?;
        j.poll();
        let (hx, hy) = j.hat();
        let now = (j.buttons, Trigger::pov_of(hx, hy));
        let Some((b0, p0)) = self.ctrl_joy_start else {
            self.ctrl_joy_start = Some(now);
            return None;
        };
        let pressed = (0..32).find(|&n| now.0[n] && !b0[n]);
        let t = match pressed {
            Some(n) => Some(Trigger::Button(n as u8)),
            None => now.1.filter(|&p| Some(p) != p0),
        };
        if t.is_none() {
            // Released ones may be pressed again.
            self.ctrl_joy_start = Some((
                std::array::from_fn(|n| b0[n] && now.0[n]),
                p0.filter(|&p| Some(p) == now.1),
            ));
        }
        t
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

        // A key pressed while a row is chosen binds it, with the modifier held a combination;
        // so does a stick button or the hat. Escape gives up.
        if let Some(i) = self.ctrl_sel {
            let k = self.keys.iter().copied().find(|k| key_name(*k).is_some());
            let stick = self.stick_trigger();
            let combo = k
                .filter(|_| self.mods != 0)
                .map(|k| Trigger::Combo(self.mods, k))
                .or(stick);
            if self.keys.contains(&KeyCode::Escape) {
                self.ctrl_sel = None;
                self.keys.clear();
            } else if let Some(t) = combo {
                let (named, canon) = self.bind.trigger_commands(t);
                let before = if crate::bindings::named(&CMDS[i]) {
                    named
                } else {
                    canon
                }
                .filter(|&j| j != i);
                self.bind.bind_trigger(i, t);
                self.bind.save(&crate::pilots::pilot_dir());
                self.status = match before {
                    Some(j) => format!(
                        "{} {} {}",
                        self.trigger_label(&t.name().unwrap_or_default()),
                        self.s("ctrl.ReplaceCommand0", "replaces"),
                        self.ctrl_label(CMDS[j].name, CMDS[j].name)
                    ),
                    None => String::new(),
                };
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

        // A move command takes the axis moved furthest past half its travel, reversed if moved
        // down; Backspace clears it, Escape gives up.
        if let Some((m, start)) = self.ctrl_axis.clone() {
            let now = self
                .ctrl_joy
                .as_mut()
                .map(|j| {
                    j.poll();
                    j.named_axes()
                })
                .unwrap_or_default();
            if self.keys.contains(&KeyCode::Escape) {
                self.ctrl_axis = None;
                self.keys.clear();
            } else if self.keys.contains(&KeyCode::Backspace) {
                self.bind.axes.retain(|a| a.cmd != MOVES[m]);
                self.bind.save(&crate::pilots::pilot_dir());
                self.ctrl_axis = None;
                self.keys.clear();
            } else if let Some((axis, invert)) = moved_axis(&start, &now) {
                self.bind.bind_axis(AxisBind {
                    device: 0,
                    axis,
                    cmd: MOVES[m],
                    invert,
                });
                self.bind.save(&crate::pilots::pilot_dir());
                self.ctrl_axis = None;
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
                Row::MoveHead => {
                    let t = self.ctrl_label("move", "HOTAS CONTROL");
                    self.hud.text_sized(lx + x1024(16.0), ty, &t, self.fs, head);
                }
                Row::Move(m) => {
                    let t = self.ctrl_label(MOVES[m], MOVES[m]);
                    self.hud
                        .text_sized(lx + x1024(48.0), ty, &t, self.fs, black);
                    let chosen = self.ctrl_axis.as_ref().is_some_and(|c| c.0 == m);
                    let v = if chosen {
                        if self.ctrl_joy.is_some() {
                            "?".to_owned()
                        } else {
                            "(no joystick)".to_owned()
                        }
                    } else {
                        self.bind
                            .axes
                            .iter()
                            .filter(|a| a.cmd == MOVES[m])
                            .map(|a| {
                                let minus = if a.invert { "-" } else { "" };
                                format!("{minus}Joystick {}", a.axis)
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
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
                        self.clicked = false;
                        self.ctrl_sel = None;
                        if chosen {
                            self.ctrl_axis = None;
                        } else {
                            if self.ctrl_joy.is_none() {
                                self.ctrl_joy = Joystick::open().map(|(j, _)| j);
                            }
                            let start = self
                                .ctrl_joy
                                .as_mut()
                                .map(|j| {
                                    j.poll();
                                    j.named_axes()
                                })
                                .unwrap_or_default();
                            self.ctrl_axis = Some((m, start));
                        }
                    }
                }
                Row::Cmd(i) => {
                    let c = &CMDS[i];
                    let t =
                        self.ctrl_label(c.name, if c.label.is_empty() { c.name } else { c.label });
                    self.hud
                        .text_sized(lx + x1024(48.0), ty, &t, self.fs, black);
                    let chosen = self.ctrl_sel == Some(i);
                    let keys: Vec<String> = self
                        .bind
                        .names_of(i)
                        .iter()
                        .map(|n| self.trigger_label(n))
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
                        self.ctrl_axis = None;
                        self.clicked = false;
                        if self.ctrl_sel.is_some() {
                            self.ctrl_joy_start = None;
                            self.stick_trigger();
                        }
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
        let waiting = self.ctrl_sel.is_some() || self.ctrl_axis.is_some();
        if back || (!waiting && self.keys.contains(&KeyCode::Escape)) {
            self.bind.save(&crate::pilots::pilot_dir());
            self.screen = Screen::Main;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::moved_axis;

    #[test]
    fn the_axis_moved_furthest_binds() {
        let start = vec![("X".to_string(), 0.0), ("U".to_string(), 0.9)];
        assert_eq!(moved_axis(&start, &start), None);
        let now = vec![("X".to_string(), 0.3), ("U".to_string(), -0.6)];
        assert_eq!(moved_axis(&start, &now), Some(("U".to_string(), true)));
        let now = vec![("X".to_string(), 0.8), ("U".to_string(), 0.9)];
        assert_eq!(moved_axis(&start, &now), Some(("X".to_string(), false)));
    }
}
