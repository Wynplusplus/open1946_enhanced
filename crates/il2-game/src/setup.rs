//! The Setup screens' settings (docs/behavior/menus.md "Setup"): full screen or a window of a
//! chosen size (`GUISetupVideo`), master and objects volume (`GUISetupSound`, 0–14 like the
//! original's dials). Kept in `setup.ini` of the user data directory; the menu and its flights
//! read it.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub full: bool,
    pub width: u32,
    pub height: u32,
    pub master: u8,
    pub objects: u8,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            full: true,
            width: 1280,
            height: 960,
            master: 14,
            objects: 14,
        }
    }
}

/// The window sizes offered (`setupVideo.Resolution` for a window).
pub const SIZES: [(u32, u32); 8] = [
    (640, 480),
    (800, 600),
    (1024, 768),
    (1280, 960),
    (1280, 1024),
    (1600, 1200),
    (1920, 1080),
    (2560, 1440),
];

impl Setup {
    pub fn load(dir: &Path) -> Self {
        let mut s = Setup::default();
        let Ok(t) = std::fs::read_to_string(dir.join("setup.ini")) else {
            return s;
        };
        for l in t.lines() {
            let mut f = l.split_whitespace();
            let (Some(k), Some(v)) = (f.next(), f.next().and_then(|v| v.parse::<u32>().ok()))
            else {
                continue;
            };
            match k {
                "full" => s.full = v != 0,
                "width" => s.width = v.clamp(320, 16384),
                "height" => s.height = v.clamp(240, 16384),
                "master" => s.master = v.min(14) as u8,
                "objects" => s.objects = v.min(14) as u8,
                _ => {}
            }
        }
        s
    }

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join("setup.ini"),
            format!(
                "[window]\nfull {}\nwidth {}\nheight {}\n[sound]\nmaster {}\nobjects {}\n",
                self.full as u8, self.width, self.height, self.master, self.objects
            ),
        );
    }

    /// The loudness factor of the flight's sounds.
    pub fn volume(&self) -> f32 {
        self.master as f32 / 14.0 * self.objects as f32 / 14.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("openil2_setup_{}", std::process::id()));
        let s = Setup {
            full: false,
            width: 800,
            height: 600,
            master: 7,
            objects: 14,
        };
        s.save(&dir);
        assert_eq!(Setup::load(&dir), s);
        assert!((s.volume() - 0.5).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
