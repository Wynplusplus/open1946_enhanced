//! The Awards screen (`GUIAwards`, docs/behavior/menus.md "Awards"): a career's award pictures
//! in two rows of four, each named below, and Back.

use super::{Menu, Screen};
use il2_formats::SectFile;
use winit::keyboard::KeyCode;

/// Atlas places kept for award pictures (`award_slot<k>`), each `SLOT` pixels square.
/// The ninth is the dynamic campaign pilot profile's latest award (`menu_dgen.rs`).
pub(super) const SLOTS: usize = 9;
pub(super) const SLOT: u32 = 256;

/// A campaign country's award picture: `missions/campaign/<branch>/award<i>.mat`'s texture.
pub(super) fn award_image(vfs: &il2_vfs::Vfs, branch: &str, i: i32) -> Option<il2_render::Image> {
    let dir = format!("missions/campaign/{branch}");
    let mat = SectFile::parse(&vfs.read(&format!("{dir}/award{i}.mat")).ok()?);
    let tex = mat
        .sections
        .iter()
        .find_map(|s| s.get_ci("TextureName").map(|t| t.trim().to_owned()))?;
    let path = format!("{dir}/{tex}");
    il2_render::scene::decode_image(&vfs.read(&path).ok()?, &path).ok()
}

impl Menu {
    /// Opens the Awards screen for awards `index` of campaign country `branch`, with their names
    /// from the country's `award.properties`; Back returns to `back`.
    pub(super) fn open_awards(&mut self, branch: &str, index: &[i32], back: Screen) {
        let branch = branch.to_ascii_lowercase();
        let names = super::properties_vfs(
            &self.vfs,
            &format!("missions/campaign/{branch}/award"),
            &super::language(),
        );
        self.awards_view.clear();
        for (k, &i) in index.iter().take(8).enumerate() {
            let size = match award_image(&self.vfs, &branch, i) {
                Some(img) => {
                    let img = crate::briefing::scale_to_fit(&img, SLOT);
                    // Clear the place, then the picture over it.
                    let blank = il2_render::Image {
                        width: SLOT,
                        height: SLOT,
                        rgba: vec![0; (SLOT * SLOT * 4) as usize],
                    };
                    self.hud.blit_image(&format!("award_slot{k}"), &blank);
                    self.hud.blit_image(&format!("award_slot{k}"), &img);
                    self.atlas_dirty = true;
                    Some((img.width, img.height))
                }
                None => None,
            };
            let name = names
                .get(&i.to_string())
                .map(|s| s.trim().to_owned())
                .unwrap_or_default();
            self.awards_view.push((size, name));
        }
        self.awards_back = back;
        self.screen = Screen::Awards;
    }

    pub(super) fn draw_awards(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let white = [1.0; 4];
        let lh = self.hud.line_height() * self.fs;
        // Two rows of four: 224×192 at 40 + 240·column, 40 + 288·row; the name below at +208.
        for (k, (size, name)) in self.awards_view.clone().into_iter().enumerate() {
            let (col, row) = ((k % 4) as f32, (k / 4) as f32);
            let (x, y) = (
                px + x1024(40.0 + 240.0 * col),
                py + y1024(40.0 + 288.0 * row),
            );
            let (bw, bh) = (x1024(224.0), y1024(192.0));
            if let Some((iw, ih)) = size {
                self.bevel("combo_down", x - 2.0, y - 2.0, bw + 4.0, bh + 4.0);
                // The picture fills the box (`GUIAwards` draws it at 224×192).
                self.hud.image(
                    &format!("award_slot{k}"),
                    [0.0, 0.0, iw as f32, ih as f32],
                    x,
                    y,
                    x + bw,
                    y + bh,
                    white,
                );
            }
            let mut ly = y + y1024(208.0);
            for l in self.wrap(&name, bw / self.fs).into_iter().take(4) {
                let tw = self.hud.text_width(&l) * self.fs;
                self.hud
                    .text_sized(x + (bw - tw).max(0.0) / 2.0, ly, &l, self.fs, white);
                ly += lh;
            }
        }
        self.sep1024(px, py, w, h, [32.0, 624.0, 960.0, 2.0]);
        let t = self.s("awards.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(658.0),
            x1024(320.0),
            y1024(48.0),
            0,
            &t,
            white,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true);
        if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = self.awards_back;
        }
    }
}
