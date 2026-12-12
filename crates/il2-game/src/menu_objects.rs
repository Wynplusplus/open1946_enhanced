//! View Objects (docs/behavior/menus.md "View Objects"): the type menu (`GUIView`), the list
//! with descriptions (`GUIObjectInspector`) and the 3D view (`GUIObjectView`), drawn by the
//! renderer's inset pass inside the menu.

use super::{Menu, Screen};
use glam::{Mat4, Vec3};
use il2_formats::SectFile;
use il2_render::{GpuMesh, Renderer};
use winit::keyboard::KeyCode;

/// The object types and their `view.*` labels, as `GUIView` lists them.
const TYPES: [(&str, &str, &str); 4] = [
    ("air", "view.Aircraft", "Aircraft"),
    ("tanks", "view.Tanks", "Tanks"),
    ("vehicle", "view.Vehicles", "Vehicles"),
    ("ship", "view.Ships", "Ships"),
];

/// One object of the list.
#[derive(Clone)]
pub(super) struct ObjEntry {
    name: String,
    info: String,
    /// The model (ground objects), or the aircraft class whose model is looked up.
    mesh: Option<String>,
    class: Option<String>,
    /// The aircraft's camouflage season from `air.ini` (`SUMMER`, `WINTER`, `DESERT`).
    season: Option<String>,
}

/// The 3D view's state (`GUIObjectView`): the camera's azimuth and tangage in degrees
/// (`ROT_X`, `ROT_Y`), its distance (`SCALE_FACTOR`) and the type's limits from
/// `i18n/Distance` (near, far, start, gap).
pub(super) struct ObjView {
    rot_x: f32,
    rot_y: f32,
    scale: f32,
    near: f32,
    far: f32,
    /// The model shown: list index, the uploaded model and backdrop, its lift onto the ground.
    loaded: Option<(usize, GpuMesh, Option<GpuMesh>, f32)>,
    /// The model to upload next (list index), when it changed.
    want: Option<usize>,
    /// Where to draw this frame: the rectangle in pixels, the camera.
    pub(super) inset: Option<([u32; 4], Mat4)>,
    drag_from: Option<(f32, f32)>,
}

impl Default for ObjView {
    fn default() -> Self {
        ObjView {
            rot_x: 220.0,
            rot_y: 20.0,
            scale: 30.0,
            near: 20.0,
            far: 100.0,
            loaded: None,
            want: None,
            inset: None,
            drag_from: None,
        }
    }
}

impl Menu {
    pub(super) fn open_view_types(&mut self) {
        self.screen = Screen::ViewTypes;
    }

    /// `GUIView`: four lamps choosing the type, and back to the main menu.
    pub(super) fn draw_view_types(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(334.0), y1024(176.0));
        self.panel(px, py, x1024(384.0), y1024(480.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        self.sep1024(px, py, w, h, [32.0, 368.0, 320.0, 2.0]);
        let size = 48.0 * h / 768.0;
        for (i, (ty, k, f)) in TYPES.iter().enumerate() {
            let y = 56.0 + 64.0 * i as f32;
            let t = self.s(k, f);
            self.label(
                px + x1024(118.0),
                py + y1024(y) - lh,
                x1024(224.0),
                2.0 * lh,
                0,
                &t,
                gray,
            );
            if self.lamp(px + x1024(70.0), py + y1024(y), size, 48.0, true) {
                self.open_objects(ty);
                return;
            }
        }
        let t = self.s("view.MainMenu", "Main Menu");
        self.label(
            px + x1024(118.0),
            py + y1024(425.0) - lh,
            x1024(224.0),
            2.0 * lh,
            0,
            &t,
            gray,
        );
        if self.lamp(px + x1024(70.0), py + y1024(425.0), size, 96.0, true)
            || self.keys.contains(&KeyCode::Escape)
        {
            self.screen = Screen::Main;
        }
    }

    /// `--menu-shot objects` / `object-view`: the aircraft list (the type in `IL2_VIEW_TYPE`
    /// and the row in `IL2_VIEW_ROW`, for tests), described or in 3D.
    pub(super) fn open_objects_shot(&mut self, view: bool) {
        let ty = match std::env::var("IL2_VIEW_TYPE").as_deref() {
            Ok("tanks") => "tanks",
            Ok("vehicle") => "vehicle",
            Ok("ship") => "ship",
            _ => "air",
        };
        self.open_objects(ty);
        self.obj_sel = std::env::var("IL2_VIEW_ROW")
            .ok()
            .and_then(|r| r.parse().ok())
            .unwrap_or(0)
            .min(self.obj_list.len().saturating_sub(1));
        if view {
            self.open_object_view();
        }
    }

    fn open_objects(&mut self, ty: &'static str) {
        self.obj_type = ty;
        self.obj_sel = 0;
        self.scroll[0] = 0;
        self.fill_objects();
        self.screen = Screen::ObjInfo;
    }

    /// `fillObjects`: the type's objects of the chosen side (1 Allies, 2 Axis). Aircraft come
    /// from `air.ini` (not those marked `NOINFO`), named by `i18n/plane` and described by
    /// `i18n/air`; the others from `i18n/<type>.ini` `[ALL]` (`key model side`), named and
    /// described by `i18n/<type>` (`key_NAME`, `key_INFO`).
    fn fill_objects(&mut self) {
        let lang = super::language();
        let side = self.obj_country as u32 + 1;
        let mut out = Vec::new();
        if self.obj_type == "air" {
            let names = super::properties_vfs(&self.vfs, "i18n/plane", &lang);
            let infos = super::properties_vfs(&self.vfs, "i18n/air", &lang);
            let air = self
                .vfs
                .read("com/maddox/il2/objects/air.ini")
                .map(|d| SectFile::parse(&d))
                .unwrap_or_default();
            for (key, v) in air
                .section_ci("AIR")
                .map(|s| s.entries.as_slice())
                .unwrap_or_default()
            {
                let mut t = v.split_whitespace();
                let Some(class) = t.next() else { continue };
                let army: u32 = t.next().and_then(|a| a.parse().ok()).unwrap_or(0);
                let rest: Vec<&str> = t.collect();
                if army != side || rest.contains(&"NOINFO") {
                    continue;
                }
                let season = rest
                    .iter()
                    .find(|s| ["SUMMER", "WINTER", "DESERT"].contains(s))
                    .map(|s| s.to_ascii_lowercase());
                out.push(ObjEntry {
                    name: names.get(key).cloned().unwrap_or_else(|| key.clone()),
                    info: infos.get(key).cloned().unwrap_or_default(),
                    mesh: None,
                    class: Some(class.to_owned()),
                    season,
                });
            }
        } else {
            let base = format!("i18n/{}", self.obj_type);
            let text = super::properties_vfs(&self.vfs, &base, &lang);
            let ini = self
                .vfs
                .read(&format!("{base}.ini"))
                .map(|d| SectFile::parse(&d))
                .unwrap_or_default();
            for (key, v) in ini
                .section_ci("ALL")
                .map(|s| s.entries.as_slice())
                .unwrap_or_default()
            {
                let mut t = v.split_whitespace();
                let Some(mesh) = t.next() else { continue };
                if t.next().and_then(|a| a.parse::<u32>().ok()).unwrap_or(0) != side {
                    continue;
                }
                let name = text.get(&format!("{key}_NAME")).cloned();
                out.push(ObjEntry {
                    info: name
                        .as_ref()
                        .and_then(|_| text.get(&format!("{key}_INFO")).cloned())
                        .unwrap_or_default(),
                    name: name.unwrap_or_else(|| key.clone()),
                    mesh: Some(mesh.replace('\\', "/")),
                    class: None,
                    season: None,
                });
            }
        }
        self.obj_list = out;
        self.obj_sel = self.obj_sel.min(self.obj_list.len().saturating_sub(1));
    }

    /// The side combo and the object table, shared by both screens (`wCountry` at 40,82,
    /// `wTable` at 40,194 246×400). Returns true when the side changed.
    fn draw_object_list(&mut self, px: f32, py: f32, w: f32, h: f32, click: bool) -> bool {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let black = [0.0, 0.0, 0.0, 1.0];
        let white = [1.0; 4];
        let lh = self.hud.line_height() * self.fs;
        let fh = lh * 1.6;
        let lang = super::language();
        let countries = super::properties_vfs(&self.vfs, "i18n/country", &lang);
        let sides: Vec<String> = ["allies", "axis"]
            .iter()
            .map(|k| countries.get(*k).cloned().unwrap_or_else(|| k.to_string()))
            .collect();
        let (cx0, cy0) = (px + x1024(40.0), py + y1024(82.0));
        self.combo(0, cx0, cy0, x1024(246.0), fh, &sides[self.obj_country]);
        let (tx, ty, tw, th) = (
            px + x1024(40.0),
            py + y1024(194.0),
            x1024(246.0),
            y1024(400.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let row_h = lh * 1.25;
        let head = self.s("obj.ObjectTypesList", "Object types");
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
        let n = self.obj_list.len();
        let (cx, cy) = self.cursor;
        let over = cx >= tx && cx <= tx + tw && cy >= top && cy <= ty + th;
        if over && self.wheel != 0.0 && self.combo_open.is_none() {
            let s = self.scroll[0] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[0] = s.clamp(0, n.saturating_sub(rows) as i64) as usize;
        }
        if self.combo_open.is_none() {
            if self.keys.contains(&KeyCode::ArrowDown) {
                self.obj_sel = (self.obj_sel + 1).min(n.saturating_sub(1));
                self.obj_follow(rows);
            }
            if self.keys.contains(&KeyCode::ArrowUp) {
                self.obj_sel = self.obj_sel.saturating_sub(1);
                self.obj_follow(rows);
            }
        }
        for i in self.scroll[0]..n.min(self.scroll[0] + rows) {
            let y = top + (i - self.scroll[0]) as f32 * row_h;
            let chosen = i == self.obj_sel;
            if chosen {
                self.hud.rect(tx + 3.0, y, tx + tw - 3.0, y + row_h, black);
            }
            let name = self.obj_list[i].name.clone();
            self.hud.text_sized(
                tx + 8.0,
                y + (row_h - lh) * 0.5,
                &name,
                self.fs,
                if chosen { white } else { black },
            );
            if self.clicked && cx >= tx && cx <= tx + tw && cy >= y && cy < y + row_h {
                self.obj_sel = i;
            }
        }
        // The open side list, over the rest.
        if self.combo_open == Some(0) {
            match self.combo_list(
                cx0,
                cy0,
                fh,
                x1024(246.0),
                &sides,
                &[],
                self.obj_country,
                click,
                4,
                h,
            ) {
                Some(i) => {
                    self.combo_open = None;
                    if i != self.obj_country {
                        self.obj_country = i;
                        self.obj_sel = 0;
                        self.scroll[0] = 0;
                        self.fill_objects();
                        return true;
                    }
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        false
    }

    fn obj_follow(&mut self, rows: usize) {
        if self.obj_sel < self.scroll[0] {
            self.scroll[0] = self.obj_sel;
        } else if self.obj_sel >= self.scroll[0] + rows {
            self.scroll[0] = self.obj_sel + 1 - rows;
        }
    }

    /// `GUIObjectInspector`: the list and the chosen object's description; View shows it.
    pub(super) fn draw_objects(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        self.sep1024(px, py, w, h, [40.0, 620.0, 250.0, 2.0]);
        self.sep1024(px, py, w, h, [320.0, 32.0, 2.0, 655.0]);
        for (k, f, x, y, wd, al) in [
            ("obj.SelectCountry", "Select Country", 40.0, 40.0, 240.0, 0),
            ("obj.Description", "Description", 360.0, 40.0, 248.0, 0),
            ("obj.Back", "Back", 104.0, 652.0, 192.0, 0),
            ("obj.View", "View", 730.0, 652.0, 192.0, 2),
        ] {
            let t = self.s(k, f);
            let hh = if y > 600.0 { 48.0 } else { 32.0 };
            self.label(
                px + x1024(x),
                py + y1024(y),
                x1024(wd),
                y1024(hh),
                al,
                &t,
                gray,
            );
        }
        // The description at 360,80 625×514, scrolled by the wheel over it.
        let (dx, dy, dw, dh) = (
            px + x1024(360.0),
            py + y1024(80.0),
            x1024(625.0),
            y1024(514.0),
        );
        let info = self
            .obj_list
            .get(self.obj_sel)
            .map(|o| o.info.clone())
            .unwrap_or_default();
        if !info.is_empty() {
            self.bevel("combo_down", dx, dy, dw, dh);
            let lines = self.wrap(&info, (dw - 14.0) / self.fs);
            let lh = self.hud.line_height() * self.fs;
            let rows = ((dh - 8.0) / lh) as usize;
            let (cx, cy) = self.cursor;
            if cx >= dx && cx <= dx + dw && cy >= dy && cy <= dy + dh && self.wheel != 0.0 {
                let s = self.scroll[1] as i64 - self.wheel.signum() as i64 * 3;
                self.scroll[1] = s.clamp(0, lines.len().saturating_sub(rows) as i64) as usize;
            }
            self.scroll[1] = self.scroll[1].min(lines.len().saturating_sub(rows));
            let mut y = dy + 4.0;
            for l in lines.iter().skip(self.scroll[1]).take(rows) {
                self.hud.text_sized(dx + 7.0, y, l, self.fs, black);
                y += lh;
            }
        }
        let before = self.obj_sel;
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(64.0), py + y1024(676.0), size, 96.0, true);
        let view = self.lamp(
            px + x1024(960.0),
            py + y1024(676.0),
            size,
            48.0,
            !self.obj_list.is_empty(),
        );
        self.draw_object_list(px, py, w, h, click);
        if self.obj_sel != before {
            self.scroll[1] = 0;
        }
        if back || (open.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.screen = Screen::ViewTypes;
        } else if view && !self.obj_list.is_empty() {
            self.open_object_view();
        }
    }

    fn open_object_view(&mut self) {
        // `getDistanceProperties`: near, far, start and gap for the type.
        let lang = super::language();
        let d = super::properties_vfs(&self.vfs, "i18n/Distance", &lang);
        let v: Vec<f32> = d
            .get(self.obj_type)
            .map(|s| {
                s.split_whitespace()
                    .filter_map(|t| t.parse().ok())
                    .collect()
            })
            .unwrap_or_default();
        let (near, far, born) = match v.as_slice() {
            [n, f, b, ..] => (*n, *f, *b),
            _ => (20.0, 100.0, 30.0),
        };
        let gap = v.get(3).copied().unwrap_or(6.0);
        let keep = self.obj_view.loaded.take();
        self.obj_view = ObjView {
            near,
            far,
            scale: born,
            loaded: keep,
            ..Default::default()
        };
        self.obj_gap = gap;
        self.obj_view.want = Some(self.obj_sel);
        self.screen = Screen::ObjView;
    }

    /// `GUIObjectView`: the list and the chosen object in 3D at 360,50 625×540. Left drag turns
    /// the camera around it, right drag (and, in OpenIL2, the wheel) brings it nearer or
    /// farther.
    pub(super) fn draw_object_view(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        self.sep1024(px, py, w, h, [40.0, 620.0, 250.0, 2.0]);
        self.sep1024(px, py, w, h, [320.0, 32.0, 2.0, 650.0]);
        for (k, f, x, y, wd, hh, al) in [
            (
                "obj.SelectCountry",
                "Select Country",
                40.0,
                40.0,
                240.0,
                32.0,
                0,
            ),
            ("obj.Back", "Back", 104.0, 652.0, 192.0, 48.0, 0),
            ("obj.Text", "Text", 730.0, 652.0, 192.0, 48.0, 2),
        ] {
            let t = self.s(k, f);
            self.label(
                px + x1024(x),
                py + y1024(y),
                x1024(wd),
                y1024(hh),
                al,
                &t,
                gray,
            );
        }
        let small = self.fs * 0.8;
        for (k, y) in [("obj.Help0", 606.0), ("obj.Help1", 622.0)] {
            let t = self.s(k, "");
            self.hud
                .text_sized(px + x1024(360.0), py + y1024(y), &t, small, gray);
        }
        // The view: sunken frame, the original's clear colour inside.
        let (vx, vy, vw, vh) = (
            px + x1024(360.0),
            py + y1024(50.0),
            x1024(625.0),
            y1024(540.0),
        );
        self.bevel("combo_down", vx - 2.0, vy - 2.0, vw + 4.0, vh + 4.0);
        self.hud
            .rect(vx, vy, vx + vw, vy + vh, [0.39, 0.35, 0.23, 1.0]);
        let ground = self.obj_type != "air";
        let (cx, cy) = self.cursor;
        let inside = cx >= vx && cx <= vx + vw && cy >= vy && cy <= vy + vh;
        // `Z_DIST_NEAR` comes down to what still frames a small model.
        let near = self.obj_near_fit().min(self.obj_view.near);
        let ov = &mut self.obj_view;
        if (self.held || self.held_right) && open.is_none() {
            if let Some((lx, ly)) = ov.drag_from {
                let (dx, dy) = (cx - lx, cy - ly);
                if self.held_right {
                    ov.scale = (ov.scale - dy / 2.0).clamp(near, ov.far);
                } else {
                    ov.rot_x += dx / 2.0;
                    ov.rot_y -= dy / 2.0;
                    if ground {
                        ov.rot_y = ov.rot_y.clamp(-50.0, 20.0);
                    }
                }
                ov.drag_from = Some((cx, cy));
            } else if inside {
                ov.drag_from = Some((cx, cy));
            }
        } else {
            ov.drag_from = None;
        }
        if inside && self.wheel != 0.0 && open.is_none() {
            ov.scale = (ov.scale * 0.9f32.powf(self.wheel)).clamp(near, ov.far);
        }
        // The camera: `scale` back from the object along the view direction
        // (`Orient(ROT_X, ROT_Y)`, 45° lower for ground objects); a 50° horizontal field.
        let az = (-ov.rot_x).to_radians();
        let tang = (ov.rot_y - if ground { 45.0 } else { 0.0 }).to_radians();
        let fwd = Vec3::new(tang.cos() * az.cos(), tang.cos() * az.sin(), tang.sin());
        let up = Vec3::new(-tang.sin() * az.cos(), -tang.sin() * az.sin(), tang.cos());
        let eye = -fwd * ov.scale;
        let aspect = vw / vh;
        let fovy = 2.0 * ((25f32).to_radians().tan() / aspect).atan();
        let vp = Mat4::perspective_rh(fovy, aspect, 1.0, 20000.0) * Mat4::look_to_rh(eye, fwd, up);
        ov.inset = Some((
            [
                vx.round() as u32,
                vy.round() as u32,
                vw.round() as u32,
                vh.round() as u32,
            ],
            vp,
        ));
        let before = self.obj_sel;
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(64.0), py + y1024(676.0), size, 96.0, true);
        let text = self.lamp(px + x1024(960.0), py + y1024(676.0), size, 48.0, true);
        let changed = self.draw_object_list(px, py, w, h, click);
        if self.obj_sel != before || changed {
            // A new object starts from the type's distance and the first angles.
            let keep = (self.obj_view.near, self.obj_view.far);
            self.open_object_view();
            (self.obj_view.near, self.obj_view.far) = keep;
        }
        if back || (open.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.obj_view.inset = None;
            self.screen = Screen::ViewTypes;
        } else if text {
            self.obj_view.inset = None;
            self.screen = Screen::ObjInfo;
        }
    }

    /// How near the camera may come to the loaded model: its radius seen at the field's edge
    /// (`cos 45°` for ground objects, `cos 15°` for aircraft, over `sin 25°`) less the gap.
    fn obj_near_fit(&self) -> f32 {
        let Some((_, _, _, _)) = &self.obj_view.loaded else {
            return f32::MAX;
        };
        let k = if self.obj_type == "air" {
            (15f32).to_radians().cos()
        } else {
            (45f32).to_radians().cos()
        };
        self.obj_radius * k / (25f32).to_radians().sin() - self.obj_gap
    }

    /// Loads the object to show when it changed: its model (aircraft: the class's first,
    /// summer paint unless `air.ini` names a season), lifted onto its `Ground_Level` hook, and
    /// the type's backdrop `3do/GUI/ObjectInspector/<type>/mono.sim`.
    fn load_object(&mut self, r: &Renderer) {
        let Some(i) = self.obj_view.want.take() else {
            return;
        };
        if self.obj_view.loaded.as_ref().is_some_and(|l| l.0 == i) {
            return;
        }
        self.obj_view.loaded = None;
        let Some(o) = self.obj_list.get(i).cloned() else {
            return;
        };
        let path = match (&o.mesh, &o.class) {
            (Some(m), _) => Some(m.clone()),
            (None, Some(c)) => {
                if self.fms.is_none() {
                    self.fms = il2_data::FlightModels::open(&self.vfs).ok();
                }
                self.fms.as_ref().and_then(|f| {
                    il2_data::Classes::new(&self.vfs, &f.keys)
                        .aircraft(c)
                        .and_then(|a| a.meshes.first().cloned())
                })
            }
            _ => None,
        };
        let Some(path) = path else { return };
        let mut loader = il2_render::scene::Loader::new(&self.vfs);
        loader.season = Some(o.season.clone().unwrap_or_else(|| "summer".into()));
        let Ok(mut data) = loader.load_hier(&path, false) else {
            eprintln!("view objects: can't load {path}");
            return;
        };
        let lift = loader
            .hier_hooks(&path)
            .ok()
            .and_then(|h| {
                h.into_iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case("Ground_Level"))
            })
            .map_or(0.0, |(_, p)| -p.z);
        data.textures = loader.take_images();
        let (_, radius) = il2_render::scene::bounds(&data);
        self.obj_radius = radius;
        let mesh = r.upload(&data);
        let backdrop = format!("3do/GUI/ObjectInspector/{}/mono.sim", self.obj_type);
        let mut bl = il2_render::scene::Loader::new(&self.vfs);
        let world = bl.load_hier(&backdrop, false).ok().map(|mut d| {
            d.textures = bl.take_images();
            r.upload(&d)
        });
        self.obj_view.loaded = Some((i, mesh, world, lift));
    }

    /// Renders the menu frame, with the 3D view when it shows; `shot` returns the pixels
    /// instead of presenting them.
    pub(super) fn frame3d(&mut self, r: &mut Renderer, shot: bool) -> Option<Vec<u8>> {
        let inset = if self.screen == Screen::ObjView {
            self.obj_view.inset
        } else {
            None
        };
        if inset.is_some() {
            self.load_object(r);
        }
        let mut fg: Vec<&GpuMesh> = Vec::new();
        let mut vp = Mat4::IDENTITY;
        match (&self.obj_view.loaded, inset) {
            (Some((_, mesh, world, lift)), Some((rect, m))) => {
                r.set_inset(Some(rect));
                r.set_transform(mesh, Mat4::from_translation(Vec3::new(0.0, 0.0, *lift)));
                if let Some(wm) = world {
                    fg.push(wm);
                }
                fg.push(mesh);
                vp = m;
            }
            _ => r.set_inset(None),
        }
        let fore = (!fg.is_empty()).then_some((vp, fg.as_slice()));
        if shot {
            Some(r.screenshot(Mat4::IDENTITY, 1.0, None, &[], &[], fore))
        } else {
            r.render(Mat4::IDENTITY, 1.0, None, &[], &[], fore);
            None
        }
    }
}
