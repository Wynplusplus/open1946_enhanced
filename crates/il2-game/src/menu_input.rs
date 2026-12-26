//! The Setup's Input page (`GUISetupInput`, docs/behavior/menus.md "Input"): each stick
//! control's response curve, dead band, filtering and mode, saved to the pilot's `input.ini`.

use super::{data_dir, Menu, Screen};
use crate::curves::{Curves, AXES};
use winit::keyboard::KeyCode;

impl Menu {
    pub(super) fn open_input(&mut self) {
        self.curves = Curves::load(&crate::pilots::pilot_dir());
        self.curve_axis = 0;
        self.combo_open = None;
        self.screen = Screen::SetupInput;
    }

    /// A slider (`GWindowVSliderInt`/`HSliderInt`): a sunken groove with a raised thumb at
    /// `value` of `0..=max`; dragging or clicking along it, or the wheel over it, sets it.
    #[allow(clippy::too_many_arguments)]
    fn slider(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        value: i32,
        max: i32,
        vertical: bool,
    ) -> i32 {
        let (cx, cy) = self.cursor;
        let over = cx >= x && cx <= x + w && cy >= y && cy <= y + h;
        let mut v = value;
        if over && self.held {
            let t = if vertical {
                1.0 - (cy - y) / h
            } else {
                (cx - x) / w
            };
            v = (t.clamp(0.0, 1.0) * max as f32).round() as i32;
        }
        if over && self.wheel != 0.0 {
            v = (v + self.wheel.signum() as i32).clamp(0, max);
        }
        let t = v as f32 / max.max(1) as f32;
        if vertical {
            let gx = x + w / 2.0 - 3.0;
            self.bevel("combo_down", gx, y, 6.0, h);
            let ty = y + (1.0 - t) * (h - 12.0);
            self.bevel("combo_up", x, ty, w, 12.0);
        } else {
            let gy = y + h / 2.0 - 3.0;
            self.bevel("combo_down", x, gy, w, 6.0);
            let tx = x + t * (w - 12.0);
            self.bevel("combo_up", tx, y, 12.0, h);
        }
        v
    }

    pub(super) fn draw_setup_input(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(64.0), y1024(48.0));
        self.panel(px, py, x1024(896.0), y1024(688.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        let at = |x: f32, y: f32| (px + x1024(x), py + y1024(y));
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        let names: Vec<String> = [
            ("setupIn.Aileron", "Aileron"),
            ("setupIn.Elevator", "Elevator"),
            ("setupIn.Rudder", "Rudder"),
            ("setupIn.Throttle", "Throttle"),
        ]
        .iter()
        .map(|(k, d)| self.s(k, d))
        .collect();
        let t = self.s("setupIn.JoystickAxes", "Joystick Axes");
        let (lx, ly) = at(48.0, 32.0);
        self.label(lx, ly, x1024(192.0), y1024(32.0), 2, &t, gray);
        let (cx, cy) = at(32.0, 80.0);
        let fh = y1024(32.0);
        let axis = self.curve_axis;
        self.combo(0, cx, cy, x1024(224.0), fh, &names[axis]);
        let (lx, ly) = at(384.0, 80.0);
        self.label(lx, ly, x1024(400.0), y1024(32.0), 0, &names[axis], gray);
        let mut c = self.curves.0[axis];
        // The curve: ten sliders at 10 %…100 % input, 0–100 % output, with their values.
        for i in 0..10 {
            let (sx, sy) = at(384.0 + 48.0 * i as f32, 128.0);
            let sw = x1024(16.0);
            c.points[i] = self.slider(
                sx + (x1024(48.0) - sw) / 2.0,
                sy,
                sw,
                y1024(176.0),
                c.points[i],
                100,
                true,
            );
            let (ex, ey) = at(384.0 + 48.0 * i as f32, 320.0);
            self.bevel("combo_down", ex, ey, x1024(48.0), y1024(32.0));
            let v = c.points[i].to_string();
            let tw = self.hud.text_width(&v) * self.fs;
            self.hud.text_sized(
                ex + (x1024(48.0) - tw) / 2.0,
                ey + (y1024(32.0) - lh) / 2.0,
                &v,
                self.fs,
                black,
            );
        }
        // Dead band 0–50, filtering 0–10 (tenths of the stored 0–100).
        for (k, d, y, lo, hi) in [
            ("setupIn.DeadBand", "Dead Band", 364.0, "0", "50"),
            ("setupIn.Filtering", "Filtering", 402.0, "0", "1"),
        ] {
            let t = self.s(k, d);
            let (lx, ly) = at(368.0, y);
            self.label(lx, ly, x1024(208.0), y1024(32.0), 2, &t, gray);
            let (ax, ay) = at(576.0, y);
            self.label(ax, ay, x1024(48.0), y1024(32.0), 1, lo, gray);
            let (bx, by) = at(832.0, y);
            self.label(bx, by, x1024(48.0), y1024(32.0), 1, hi, gray);
        }
        let (sx, sy) = at(624.0, 364.0);
        c.dead = self.slider(
            sx,
            sy + y1024(8.0),
            x1024(208.0),
            y1024(16.0),
            c.dead,
            50,
            false,
        );
        let (sx, sy) = at(624.0, 402.0);
        c.filter = self.slider(
            sx,
            sy + y1024(8.0),
            x1024(208.0),
            y1024(16.0),
            c.filter / 10,
            10,
            false,
        ) * 10;
        // Symmetrical: both ways from the centre (else the whole travel one way).
        let t = self.s("setupIn.Symmetrical", "Symmetrical");
        let (lx, ly) = at(368.0, 444.0);
        self.label(lx, ly, x1024(208.0), y1024(32.0), 2, &t, gray);
        let (bx, by) = at(672.0, 460.0);
        let s = y1024(32.0);
        self.bevel("combo_down", bx - s / 2.0, by - s / 2.0, s, s);
        if c.mode == 0 {
            self.hud
                .text_sized(bx - lh * 0.3, by - lh / 2.0, "x", self.fs, black);
        }
        let (mx, my) = self.cursor;
        if self.clicked && (mx - bx).abs() < s / 2.0 && (my - by).abs() < s / 2.0 {
            c.mode = if c.mode == 0 { 1 } else { 0 };
        }
        self.curves.0[axis] = c;
        // Mouse sensitivity, 0.1–10 (`setupIn.MouseSensitivity`).
        let t = self.s("setupIn.MouseSensitivity", "Mouse Sensitivity");
        let (lx, ly) = at(416.0, 520.0);
        self.label(lx, ly, x1024(336.0), y1024(32.0), 2, &t, gray);
        let shown = format!("{:.1}", self.setup.mouse_sens as f32 / 10.0);
        let mut text = self.mouse_edit.clone().unwrap_or(shown);
        let (fx, fy) = at(768.0, 520.0);
        let fh = 1.7 * lh;
        let was = self.net_focus == Some(40);
        self.text_field(40, fx, fy, x1024(96.0), fh, &mut text, false);
        text.retain(|ch| ch.is_ascii_digit() || ch == '.');
        let now = self.net_focus == Some(40);
        let done = was && (!now || self.keys.contains(&KeyCode::Enter));
        if done || (was && back_pressed(self)) {
            let v = text.parse::<f32>().unwrap_or(1.0).clamp(0.1, 10.0);
            let mut st = self.setup;
            st.mouse_sens = (v * 10.0).round() as u8;
            if st != self.setup {
                self.setup = st;
                st.save(&data_dir());
            }
            self.mouse_edit = None;
            self.net_focus = None;
        } else {
            self.mouse_edit = now.then_some(text);
        }
        // Back saves; Default resets every control.
        for (k, d, x, y, wd) in [
            ("setupIn.Back", "Back", 96.0, 608.0, 128.0),
            ("setupIn.Default", "Default", 304.0, 608.0, 160.0),
        ] {
            let t = self.s(k, d);
            let (lx, ly) = at(x, y);
            self.label(lx, ly, x1024(wd), y1024(48.0), 0, &t, gray);
        }
        let size = 48.0 * h / 768.0;
        let (bx, by) = at(56.0, 632.0);
        let back = self.lamp(bx, by, size, 96.0, true);
        let (dx, dy) = at(264.0, 632.0);
        if self.lamp(dx, dy, size, 48.0, true) {
            self.curves = Curves::default();
        }
        if open == Some(0) {
            let names2 = names.clone();
            match self.combo_list(cx, cy, fh, x1024(224.0), &names2, &[], axis, click, 4, h) {
                Some(i) => {
                    self.curve_axis = i;
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        if back || (open.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.curves.save(&crate::pilots::pilot_dir());
            self.screen = Screen::Setup;
        }
        let _ = AXES;
    }
}

/// Whether Back or Escape is being pressed this frame (ends an edit too).
fn back_pressed(m: &super::Menu) -> bool {
    m.keys.contains(&KeyCode::Escape)
}
