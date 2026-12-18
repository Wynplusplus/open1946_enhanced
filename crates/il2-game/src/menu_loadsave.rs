//! The Quick Mission Builder's Load and Save screens (`GUIQuickLoad`, `GUIQuickSave`, both on
//! `GUILoadSave`; docs/behavior/menus.md "Quick Mission Builder").

use super::{data_dir, Menu, Screen};
use std::path::{Path, PathBuf};
use winit::keyboard::KeyCode;

/// The screen's state.
#[derive(Default)]
pub(super) struct LoadSave {
    /// Save (else Load).
    pub save: bool,
    pub files: Vec<String>,
    pub sel: Option<usize>,
    pub name: String,
    /// A question open: replace (`true`) or delete (`false`) the file named.
    pub ask: Option<bool>,
}

/// OpenIL2 saves to `quicks/` of its data directory; the install's `Quicks` (any letter case)
/// is read too.
fn user_dir() -> PathBuf {
    data_dir().join("quicks")
}

fn install_dir(root: &Path) -> Option<PathBuf> {
    std::fs::read_dir(root).ok()?.flatten().find_map(|e| {
        (e.file_name().eq_ignore_ascii_case("quicks") && e.path().is_dir()).then(|| e.path())
    })
}

/// `.quick` files of both folders, by name, each once (`fillFiles`), without the builder's own
/// `.last.quick`.
fn list(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for dir in [Some(user_dir()), install_dir(root)].into_iter().flatten() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.path().is_file()
                && n.to_ascii_lowercase().ends_with(".quick")
                && !n.starts_with('.')
                && !out.iter().any(|o| o.eq_ignore_ascii_case(&n))
            {
                out.push(n);
            }
        }
    }
    out.sort();
    out
}

/// `appendExtension`.
fn with_ext(name: &str) -> String {
    if name.to_ascii_lowercase().ends_with(".quick") {
        name.to_owned()
    } else {
        format!("{name}.quick")
    }
}

/// The file `name` names: the user's copy first, then the install's.
pub(super) fn find(root: &Path, name: &str) -> Option<PathBuf> {
    let name = with_ext(name);
    [Some(user_dir()), install_dir(root)]
        .into_iter()
        .flatten()
        .find_map(|dir| {
            std::fs::read_dir(&dir).ok()?.flatten().find_map(|e| {
                e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&name)
                    .then(|| e.path())
            })
        })
}

/// Writes `text` as `name` in the user's folder.
pub(super) fn write(name: &str, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(user_dir())?;
    std::fs::write(user_dir().join(with_ext(name)), text)
}

impl Menu {
    pub(super) fn open_quick_files(&mut self, save: bool) {
        let files = list(&self.root);
        self.loadsave = LoadSave {
            save,
            sel: (!files.is_empty()).then_some(0),
            name: files.first().cloned().unwrap_or_default(),
            files,
            ask: None,
        };
        self.net_focus = None;
        self.screen = if save {
            Screen::QuickSave
        } else {
            Screen::QuickLoad
        };
    }

    /// Load: the builder takes the file (`GUIQuick.load`) and the screen closes.
    fn quick_load_file(&mut self, name: &str) -> bool {
        let Some(text) = find(&self.root, name).and_then(|p| std::fs::read(p).ok()) else {
            return false;
        };
        let text: String = text.iter().map(|&b| b as char).collect();
        self.qmb_load_text(&text)
    }

    /// The dialog at 304,48 448×704: the file table at 32,32 384×336, the name field at 32,432
    /// under its label, Delete, Load/Save and Done lamps at 56,504 / 568 / 648 with their labels
    /// to the right, a separator at 32,608.
    pub(super) fn draw_quick_files(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(304.0), y1024(48.0));
        self.panel(px, py, x1024(448.0), y1024(704.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let save = self.loadsave.save;
        let head = self.s("loadsave.QuickFiles", "Quick Mission Files");
        let rows: Vec<Vec<String>> = self
            .loadsave
            .files
            .iter()
            .map(|f| vec![f.clone()])
            .collect();
        let asking = self.loadsave.ask.is_some();
        let sel = self.loadsave.sel;
        if let Some(i) = self.table(
            0,
            (
                px + x1024(32.0),
                py + y1024(32.0),
                x1024(384.0),
                y1024(336.0),
            ),
            &[1.0],
            &[head],
            &rows,
            sel,
        ) {
            if !asking {
                self.loadsave.sel = Some(i);
                self.loadsave.name = self.loadsave.files[i].clone();
            }
        }
        let t = self.s("loadsave.QuickName", "Type Quick Mission Name");
        self.label(
            px + x1024(64.0),
            py + y1024(384.0),
            x1024(320.0),
            y1024(32.0),
            1,
            &t,
            gray,
        );
        let lh = self.hud.line_height() * self.fs;
        let mut name = std::mem::take(&mut self.loadsave.name);
        if save && !asking {
            self.text_field(
                40,
                px + x1024(32.0),
                py + y1024(432.0),
                x1024(384.0),
                lh * 1.7,
                &mut name,
                false,
            );
        } else {
            // Load: the name is chosen from the list only (`setEditable(false)`).
            let (x, y) = (px + x1024(32.0), py + y1024(432.0));
            self.bevel("combo_down", x, y, x1024(384.0), lh * 1.7);
            self.label(
                x + 6.0,
                y,
                x1024(372.0),
                lh * 1.7,
                0,
                &name,
                [0.0, 0.0, 0.0, 1.0],
            );
        }
        self.loadsave.name = name;
        self.hud.rect(
            px + x1024(32.0),
            py + y1024(608.0),
            px + x1024(416.0),
            py + y1024(608.0) + 2.0,
            gray,
        );
        let labels = [
            (480.0, self.s("loadsave.Delete", "Delete")),
            (
                544.0,
                if save {
                    self.s("loadsave.Save", "Save")
                } else {
                    self.s("loadsave.Load", "Load")
                },
            ),
            (624.0, self.s("loadsave.Done", "Done")),
        ];
        for (y, t) in &labels {
            self.label(
                px + x1024(96.0),
                py + y1024(*y),
                x1024(208.0),
                y1024(48.0),
                0,
                t,
                gray,
            );
        }
        let size = 48.0 * h / 768.0;
        let at = |x: f32, y: f32| (px + x1024(x), py + y1024(y));
        let (bx, by) = at(56.0, 504.0);
        let del = self.lamp(bx, by, size, 48.0, !asking);
        let (bx, by) = at(56.0, 568.0);
        let doit = self.lamp(bx, by, size, 48.0, !asking);
        let (bx, by) = at(56.0, 648.0);
        let done = self.lamp(bx, by, size, 96.0, !asking);
        let name = self.loadsave.name.trim().to_owned();
        if done || (!asking && self.keys.contains(&KeyCode::Escape)) {
            self.net_focus = None;
            self.screen = Screen::Quick;
            return;
        }
        let exists = !name.is_empty() && find(&self.root, &name).is_some();
        if del && exists {
            self.loadsave.ask = Some(false);
        }
        if doit && !name.is_empty() {
            if save {
                if exists {
                    self.loadsave.ask = Some(true);
                } else {
                    self.quick_save_file(&name);
                }
            } else if exists && self.quick_load_file(&name) {
                self.screen = Screen::Quick;
            }
        }
        if let Some(replace) = self.loadsave.ask {
            let text = if replace {
                self.s(
                    "warning.ReplaceFile",
                    "Would you like to replace the existing file?",
                )
            } else {
                self.s("warning.DeleteFile", "Do you wish to delete this file?")
            };
            match self.yes_no(w, h, &text) {
                Some(true) if replace => self.quick_save_file(&name),
                Some(true) => {
                    // Only the user's own copy goes; the install is left alone.
                    let mine = user_dir().join(with_ext(&name));
                    let _ = std::fs::remove_file(mine);
                    self.loadsave.files = list(&self.root);
                    self.loadsave.sel = None;
                    self.loadsave.ask = None;
                }
                Some(false) => self.loadsave.ask = None,
                None => {}
            }
        }
    }

    /// Save writes the builder's state under `name` and the screen closes (`exitOnDo`).
    fn quick_save_file(&mut self, name: &str) {
        self.loadsave.ask = None;
        if let Some(s) = &self.qmb.setup {
            if write(name, &s.to_quick()).is_ok() {
                self.net_focus = None;
                self.screen = Screen::Quick;
            }
        }
    }

    /// `GWindowMessageBox` with Yes and No: a framed box centred on the screen with the
    /// "Warning !" title. `Some(answer)` once one is clicked (Esc: No).
    pub(super) fn yes_no(&mut self, w: f32, h: f32, text: &str) -> Option<bool> {
        let (bw, bh) = (w * 0.42, h * 0.2);
        let (x, y) = ((w - bw) / 2.0, (h - bh) / 2.0);
        self.panel(x, y, bw, bh);
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        let title = self.s("warning.Warning", "Warning !");
        self.label(x, y + lh * 0.4, bw, lh, 1, &title, gray);
        self.label(x + lh, y + lh * 2.0, bw - 2.0 * lh, lh, 1, text, gray);
        let fs = self.fs;
        let bwid = bw * 0.22;
        let by = y + bh - lh * 2.6;
        self.fs = 1.0;
        let yes = self.button(x + bw * 0.5 - bwid - lh * 0.5, by, bwid, "Yes");
        let no = self.button(x + bw * 0.5 + lh * 0.5, by, bwid, "No");
        self.fs = fs;
        if yes {
            Some(true)
        } else if no || self.keys.contains(&KeyCode::Escape) {
            Some(false)
        } else {
            None
        }
    }
}

impl Menu {
    /// `GUIQuickStats`: the table of the last mission's, the session's and the career's figures,
    /// with Back and Reset.
    pub(super) fn draw_quick_stats(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let heads = vec![
            String::new(),
            self.s("q.LastMission", "Last Mission"),
            self.s("q.CurrentSession", "Current Session"),
            self.s("q.Career", "Career"),
        ];
        let st = &self.qmb_stats;
        let cols = [st.mission.cells(), st.session.cells(), st.career.cells()];
        let labels: Vec<String> = crate::qmb_stats::ROWS
            .iter()
            .map(|(k, d)| format!("  {}", self.s(k, d)))
            .collect();
        let rows: Vec<Vec<String>> = labels
            .into_iter()
            .enumerate()
            .map(|(i, l)| {
                let mut r = vec![l];
                r.extend(cols.iter().map(|c| c[i].clone()));
                r
            })
            .collect();
        self.table(
            0,
            (
                px + x1024(80.0),
                py + y1024(32.0),
                x1024(880.0),
                y1024(540.0),
            ),
            &[34.0, 22.0, 22.0, 22.0],
            &heads,
            &rows,
            None,
        );
        self.sep1024(px, py, w, h, [48.0, 630.0, 924.0, 2.5]);
        let m = self.hud.line_height() * self.fs * 2.0;
        for (x, k, d) in [(0.0, "q.BAC", "Back"), (285.0, "q.RES", "Reset")] {
            let t = self.s(k, d);
            self.label(
                px + x1024(x),
                py + y1024(633.0),
                x1024(170.0),
                m,
                1,
                &t,
                gray,
            );
        }
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(85.0), py + y1024(689.0), size, 96.0, true);
        let reset = self.lamp(px + x1024(370.0), py + y1024(689.0), size, 48.0, true);
        if reset {
            self.qmb_stats.reset(&crate::pilots::pilot_dir());
        }
        if back || self.keys.contains(&winit::keyboard::KeyCode::Escape) {
            self.screen = Screen::Quick;
        }
    }
}
