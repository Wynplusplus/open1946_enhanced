//! The Setup's Video Options (`GUISetup3D1`, docs/behavior/menus.md "Video Options"): one common
//! level, or (Custom) visibility, object lighting and detail, land lighting and detail, and sky.

use super::{Menu, Screen};
use crate::setup::{COMMON, VIDEO_LEVELS};
use winit::keyboard::KeyCode;

/// The options' headings and level names (`setup3d.*`).
const OPTIONS: [(&str, &[&str]); 6] = [
    ("Visible", &["Low", "Medium", "High", "Excellent"]),
    ("ObjLight", &["Low", "Medium", "High"]),
    ("ObjDetail", &["Low", "Medium", "High", "Perfect"]),
    ("LandLight", &["Low", "Medium", "High", "Excellent"]),
    (
        "LandDetail",
        &["Very Low", "Low", "Medium", "High", "Excellent", "Perfect"],
    ),
    ("Sky", &["Low", "Medium", "High"]),
];

impl Menu {
    pub(super) fn open_video3d(&mut self) {
        self.setup = crate::setup::Setup::load(&super::data_dir());
        self.setup_edit = self.setup;
        self.combo_open = None;
        self.screen = Screen::SetupVideo3d;
    }

    pub(super) fn draw_setup_video3d(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let simple = self.setup_edit.common.is_some();
        let (px, py, ph) = if simple {
            (0.0, y1024(512.0), y1024(256.0))
        } else {
            (0.0, y1024(112.0), y1024(656.0))
        };
        self.panel(px, py, x1024(480.0), ph);
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        let fh = y1024(32.0);
        let names = |m: &Menu, key: &str, d: &[&str]| -> Vec<String> {
            (0..d.len())
                .map(|i| m.s(&format!("setup3d.{key}{i}"), d[i]))
                .collect()
        };
        // (slot, y, heading, items, selected)
        let mut fields: Vec<(usize, f32, String, Vec<String>, usize)> = Vec::new();
        if let Some(c) = self.setup_edit.common {
            let items = names(
                self,
                "Common",
                &["Low", "Medium", "High", "Very High", "Perfect"],
            );
            fields.push((
                0,
                56.0,
                self.s("setup3d.Common", "Video Options"),
                items,
                c as usize,
            ));
        } else {
            for (i, (key, d)) in OPTIONS.iter().enumerate() {
                let items = names(self, key, d);
                let head = self.s(&format!("setup3d.{key}"), key);
                fields.push((
                    i,
                    56.0 + 80.0 * i as f32,
                    head,
                    items,
                    self.setup_edit.video[i] as usize,
                ));
            }
        }
        for (slot, y, head, items, sel) in &fields {
            self.label(
                px + x1024(48.0),
                py + y1024(y - 32.0),
                x1024(384.0),
                y1024(32.0),
                1,
                head,
                gray,
            );
            let v = items.get(*sel).cloned().unwrap_or_default();
            self.combo(
                *slot,
                px + x1024(80.0),
                py + y1024(*y),
                x1024(320.0),
                fh,
                &v,
            );
        }
        let (by, cy) = if simple {
            (200.0, 144.0)
        } else {
            (600.0, 544.0)
        };
        let t = self.s("setup3d.Back", "Back");
        self.label(
            px + x1024(80.0),
            py + y1024(by - 24.0),
            x1024(160.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let t = if simple {
            self.s("setup3d.Custom", "Custom")
        } else {
            self.s("setup3d.Simple", "Simple")
        };
        self.label(
            px + x1024(144.0),
            py + y1024(cy - 24.0),
            x1024(256.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let t = self.s("setup3d.Apply", "Apply");
        self.label(
            px + x1024(240.0),
            py + y1024(by - 24.0),
            x1024(160.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(by), size, 96.0, true);
        let mode = self.lamp(px + x1024(424.0), py + y1024(cy), size, 48.0, true);
        let apply = self.lamp(px + x1024(424.0), py + y1024(by), size, 48.0, true);
        if let Some(slot) = open {
            if let Some((_, y, _, items, sel)) = fields.iter().find(|f| f.0 == slot).cloned() {
                match self.combo_list(
                    px + x1024(80.0),
                    py + y1024(y),
                    fh,
                    x1024(320.0),
                    &items,
                    &[],
                    sel,
                    click,
                    8,
                    h,
                ) {
                    Some(i) => {
                        if simple {
                            self.setup_edit.common = Some(i as u8);
                            self.setup_edit.video = COMMON[i];
                        } else {
                            self.setup_edit.video[slot] = (i as u8).min(VIDEO_LEVELS[slot] - 1);
                        }
                        self.combo_open = None;
                    }
                    None if click => self.combo_open = None,
                    None => {}
                }
            }
        }
        if mode {
            // Custom keeps the levels; Simple goes back to the common level that matches them
            // (`ComboCfg.reset`: else the last).
            self.setup_edit.common = if simple {
                None
            } else {
                Some(
                    COMMON
                        .iter()
                        .position(|c| *c == self.setup_edit.video)
                        .unwrap_or(COMMON.len() - 1) as u8,
                )
            };
            if let Some(c) = self.setup_edit.common {
                self.setup_edit.video = COMMON[c as usize];
            }
        }
        if apply {
            self.setup = self.setup_edit;
            self.setup.save(&super::data_dir());
        }
        if back || (open.is_none() && self.keys.contains(&KeyCode::Escape)) {
            self.screen = Screen::Setup;
        }
    }
}
