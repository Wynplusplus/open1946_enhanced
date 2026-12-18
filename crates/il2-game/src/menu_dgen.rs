//! The dynamic campaign's pilot screens (docs/behavior/menus.md "Dynamic campaign"): a squadron
//! pilot's profile (`GUIDGenPilot`), the player's logbook (`GUIDGenPilotDetail`) and the
//! campaign's documents (`GUIDGenDocs`).

use super::{Menu, Screen};
use std::path::{Path, PathBuf};
use winit::keyboard::KeyCode;

/// The atlas place of the profile's latest award (after the Awards screen's eight).
const AWARD_SLOT: &str = "award_slot8";

/// One logbook entry (`logbook.dat`): a block of `KEY: value` lines ended by `FLIGHT TIME:`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogEntry {
    pub date: String,
    /// The aircraft class without `air.`.
    pub plane: String,
    pub mission: String,
    pub events: Vec<String>,
    pub flight_time: String,
}

/// Reads a logbook: entries without a date, aircraft or mission are dropped.
pub fn parse_logbook(text: &str) -> Vec<LogEntry> {
    let mut out = Vec::new();
    let mut e = LogEntry::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim().to_owned();
        match k.trim() {
            "DATE" => e.date = v,
            "PLANE" => e.plane = v,
            "MISSION" => e.mission = v,
            "EVENT" => e.events.push(v),
            "FLIGHT TIME" => {
                e.flight_time = v;
                let done = std::mem::take(&mut e);
                if !done.date.is_empty() && !done.plane.is_empty() && !done.mission.is_empty() {
                    out.push(done);
                }
            }
            _ => {}
        }
    }
    out
}

/// One entry in the logbook format.
pub fn write_log_entry(e: &LogEntry) -> String {
    let mut s = format!(
        "DATE: {}\nPLANE: {}\nMISSION: {}\n",
        e.date, e.plane, e.mission
    );
    for ev in &e.events {
        s += &format!("EVENT: {ev}\n");
    }
    s += &format!("FLIGHT TIME: {}\n", e.flight_time);
    s
}

/// Minutes as the logbook's flight time, `h:mm`.
pub fn flight_time(minutes: f64) -> String {
    let m = minutes.max(0.0).round() as u64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// The documents of a roster folder (`documents.dat`: a file name, then its title, per line).
fn documents(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(d) = std::fs::read(dir.join("documents.dat")) else {
        return Vec::new();
    };
    let text: String = d.iter().map(|&b| b as char).collect();
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let (file, title) = l.split_once(char::is_whitespace)?;
            let title = title.trim();
            (!title.is_empty()).then(|| (title.to_owned(), dir.join(file)))
        })
        .collect()
}

/// The state of the pilot screens.
#[derive(Default)]
pub(super) struct PilotView {
    pub pilot: crate::roster::Pilot,
    pub player: bool,
    pub rank: String,
    pub branch: String,
    /// The latest award's picture size, when shown.
    pub award: Option<(u32, u32)>,
    pub scroll: usize,
    pub log: Vec<LogEntry>,
    pub docs: Vec<(String, PathBuf)>,
    pub doc: usize,
    pub doc_text: String,
}

impl Menu {
    /// Whether the roster folder has documents (the Roster's Docs button).
    pub(super) fn has_documents(dir: &Path) -> bool {
        dir.join("documents.dat").exists()
    }

    /// Opens the profile of a squadron pilot (`player`: the roster's first, whose logbook opens).
    pub(super) fn open_pilot(
        &mut self,
        pilot: crate::roster::Pilot,
        player: bool,
        rank: String,
        branch: &str,
    ) {
        let branch = branch.to_ascii_lowercase();
        let mut award = None;
        if let Some(&m) = pilot.medals.last() {
            if let Some(img) = super::awards_screen::award_image(&self.vfs, &branch, m as i32) {
                let img = crate::briefing::scale_to_fit(&img, super::awards_screen::SLOT);
                let n = super::awards_screen::SLOT;
                let blank = il2_render::Image {
                    width: n,
                    height: n,
                    rgba: vec![0; (n * n * 4) as usize],
                };
                self.hud.blit_image(AWARD_SLOT, &blank);
                self.hud.blit_image(AWARD_SLOT, &img);
                self.atlas_dirty = true;
                award = Some((img.width, img.height));
            }
        }
        self.pilot_view = PilotView {
            pilot,
            player,
            rank,
            branch,
            award,
            ..Default::default()
        };
        self.screen = Screen::DGenPilot;
    }

    /// `GUIDGenPilot`: photo place, name, rank, birth, sorties, kills and the pilot's history,
    /// the latest award (opening the Awards screen), Back and, for the player, Detail.
    pub(super) fn draw_dgen_pilot(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        let fs = (h / 768.0) * 0.62;
        self.fs = fs;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let brass = [99.0 / 255.0, 89.0 / 255.0, 74.0 / 255.0, 1.0];
        // The sheet (`Scroll` at 32,32 962×560, its contents scrolled by the wheel).
        let (sx, sy, sw, sh) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(962.0),
            y1024(560.0),
        );
        self.bevel("combo_down", sx, sy, sw, sh);
        let mut view = std::mem::take(&mut self.pilot_view);
        let p = view.pilot.clone();
        let small = fs * 0.8;
        let lh = self.hud.line_height() * fs;
        // The history's lines.
        let width = x1024(590.0) / fs;
        let lines: Vec<String> = p.events.iter().flat_map(|e| self.wrap(e, width)).collect();
        let (cx, cy) = self.cursor;
        let inside = cx >= sx && cx <= sx + sw && cy >= sy && cy <= sy + sh;
        let fits_top = ((y1024(560.0) - y1024(352.0)) / lh).max(1.0) as usize;
        if inside && self.wheel != 0.0 {
            let s = view.scroll as i64 - self.wheel.signum() as i64 * 3;
            view.scroll = s.clamp(0, lines.len().saturating_sub(fits_top) as i64) as usize;
        }
        let ox = sx;
        let oy = sy;
        let at = |x: f32, y: f32| (ox + x1024(x), oy + y1024(y));
        // Brass rules under the fields.
        for (x, y, wd) in [
            (416.0, 128.0, 480.0),
            (416.0, 160.0, 480.0),
            (416.0, 192.0, 224.0),
            (800.0, 192.0, 96.0),
            (416.0, 224.0, 480.0),
            (416.0, 256.0, 112.0),
            (416.0, 288.0, 112.0),
            (416.0, 320.0, 112.0),
        ] {
            let (x, y) = at(x, y);
            self.hud.rect(x, y, x + x1024(wd), y + 1.0, brass);
        }
        self.fs = small;
        for (y, key, fallback) in [
            (112.0, "dgenpilot.Name", "Name"),
            (144.0, "dgenpilot.Surname", "Surname"),
            (176.0, "dgenpilot.Rank", "Rank"),
            (208.0, "dgenpilot.Place", "Place of Birth"),
            (240.0, "dgenpilot.Sorties", "Sorties"),
            (272.0, "dgenpilot.Kills", "Kills"),
            (304.0, "dgenpilot.GroundKills", "Ground Kills"),
        ] {
            let t = self.s(key, fallback);
            let (x, y) = at(272.0, y);
            self.label(x, y, x1024(128.0), y1024(16.0), 2, &t, black);
        }
        let t = self.s("dgenpilot.Year", "Date of Birth");
        let (x, y) = at(648.0, 176.0);
        self.label(x, y, x1024(144.0), y1024(16.0), 2, &t, black);
        self.fs = fs;
        let t = self.s("dgenpilot.Title", "Pilot Profile");
        let (x, y) = at(400.0, 16.0);
        self.label(x, y, x1024(368.0), y1024(32.0), 1, &t, black);
        for (x, y, wd, text) in [
            (416.0, 100.0, 480.0, p.first.clone()),
            (416.0, 132.0, 480.0, p.last.clone()),
            (416.0, 164.0, 224.0, view.rank.clone()),
            (800.0, 164.0, 96.0, p.born.clone()),
            (416.0, 196.0, 480.0, p.place.clone()),
            (416.0, 228.0, 112.0, p.sorties.to_string()),
            (416.0, 260.0, 112.0, super::kill_string(p.kills)),
            (416.0, 292.0, 112.0, p.ground.to_string()),
        ] {
            let (x, y) = at(x, y);
            self.label(x, y, x1024(wd), y1024(32.0), 0, &text, black);
        }
        // The history from 352, wrapped at 590.
        let (hx, mut hy) = at(288.0, 352.0);
        for l in lines.iter().skip(view.scroll) {
            if hy + lh > sy + sh - 4.0 {
                break;
            }
            self.hud.text_sized(hx, hy, l, fs, black);
            hy += lh;
        }
        // The latest award (a button at 32,304 192×164): the pilot's awards.
        let mut open_awards = false;
        if let Some((iw, ih)) = view.award {
            let (bx, by) = at(32.0, 304.0);
            let (bw, bh) = (x1024(192.0), y1024(164.0));
            let (cx, cy) = self.cursor;
            let over = cx >= bx && cx <= bx + bw && cy >= by && cy <= by + bh;
            let down = over && self.held;
            let d = if down { 5.0 } else { 3.0 };
            self.bevel(
                if down { "button_down" } else { "button_up" },
                bx,
                by,
                bw,
                bh,
            );
            self.hud.image(
                AWARD_SLOT,
                [0.0, 0.0, iw as f32, ih as f32],
                bx + d,
                by + d,
                bx + d + x1024(186.0) - 6.0,
                by + d + y1024(158.0) - 6.0,
                [1.0; 4],
            );
            open_awards = over && self.clicked;
        }
        self.sep1024(px, py, w, h, [32.0, 624.0, 960.0, 2.0]);
        let t = self.s("camps.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(656.0),
            x1024(288.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let mut detail = false;
        if view.player {
            let t = self.s("dgenpilot.Detail", "Detail");
            self.label(
                px + x1024(464.0),
                py + y1024(656.0),
                x1024(460.0),
                y1024(48.0),
                2,
                &t,
                gray,
            );
            detail = self.lamp(px + x1024(968.0), py + y1024(680.0), size, 192.0, true);
        }
        let back = self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true);
        let medals: Vec<i32> = view.pilot.medals.iter().map(|&m| m as i32).collect();
        let branch = view.branch.clone();
        self.pilot_view = view;
        if open_awards {
            self.open_awards(&branch, &medals, Screen::DGenPilot);
        } else if detail {
            self.open_logbook();
        } else if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::Roster;
        }
    }

    /// The roster folder shown.
    fn shown_roster_dir(&self) -> PathBuf {
        let theater = self
            .dynamic
            .theaters
            .get(self.dynamic.sel)
            .cloned()
            .unwrap_or_default();
        super::roster_dir(&theater, self.dynamic.red)
    }

    pub(super) fn open_logbook(&mut self) {
        let dir = self.shown_roster_dir();
        let text: String = std::fs::read(dir.join("logbook.dat"))
            .map(|d| d.iter().map(|&b| b as char).collect())
            .unwrap_or_default();
        self.pilot_view.log = parse_logbook(&text);
        self.pilot_view.scroll = 0;
        self.screen = Screen::DGenDetail;
    }

    /// `GUIDGenPilotDetail`: the logbook as a table of Date, Plane, Mission, Flight Time and
    /// Notes (the entry's events), rows as tall as their wrapped text.
    pub(super) fn draw_dgen_detail(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        let fs = (h / 768.0) * 0.62;
        self.fs = fs;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let brass = [99.0 / 255.0, 89.0 / 255.0, 74.0 / 255.0, 1.0];
        let (tx, ty, tw, th) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(960.0),
            y1024(560.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let lh = self.hud.line_height() * fs;
        let heads = [
            self.s("dgendetail.Date", "Date"),
            self.s("dgendetail.Plane", "Plane"),
            self.s("dgendetail.Mission", "Mission"),
            self.s("dgendetail.FlightTime", "Flight Time"),
            self.s("dgendetail.Notes", "Notes"),
        ];
        // Column shares (OpenIL2's).
        let shares = [0.12, 0.16, 0.30, 0.10, 0.32];
        let inner = tw - 8.0;
        let mut x = tx + 4.0;
        let mut cols = Vec::new();
        for (k, s) in shares.iter().enumerate() {
            let cw = inner * s;
            cols.push((x, cw));
            self.hud.text_sized(x + 2.0, ty + 4.0, &heads[k], fs, black);
            x += cw;
        }
        let top = ty + lh + 10.0;
        self.hud
            .rect(tx + 4.0, top - 3.0, tx + tw - 4.0, top - 2.0, brass);
        let planes = self.planes.clone();
        let rows: Vec<[Vec<String>; 5]> = self
            .pilot_view
            .log
            .iter()
            .map(|e| {
                let class = format!("air.{}", e.plane);
                let plane = planes
                    .iter()
                    .find(|p| p.class.eq_ignore_ascii_case(&class))
                    .map_or(e.plane.clone(), |p| p.name.clone());
                let wrap = |t: &str, k: usize| self.wrap(t, (cols[k].1 - 4.0) / fs);
                [
                    wrap(&e.date, 0),
                    wrap(&plane, 1),
                    wrap(&e.mission, 2),
                    wrap(&e.flight_time, 3),
                    e.events.iter().flat_map(|v| wrap(v, 4)).collect(),
                ]
            })
            .collect();
        let (cx, cy) = self.cursor;
        let inside = cx >= tx && cx <= tx + tw && cy >= ty && cy <= ty + th;
        if inside && self.wheel != 0.0 {
            let s = self.pilot_view.scroll as i64 - self.wheel.signum() as i64;
            self.pilot_view.scroll = s.clamp(0, rows.len().saturating_sub(1) as i64) as usize;
        }
        let mut y = top;
        for r in rows.iter().skip(self.pilot_view.scroll) {
            let n = r.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let rh = n as f32 * lh + 4.0;
            if y + rh > ty + th - 4.0 {
                break;
            }
            for (k, cell) in r.iter().enumerate() {
                for (i, l) in cell.iter().enumerate() {
                    self.hud
                        .text_sized(cols[k].0 + 2.0, y + i as f32 * lh, l, fs, black);
                }
            }
            y += rh;
            self.hud
                .rect(tx + 4.0, y - 2.0, tx + tw - 4.0, y - 1.0, brass);
        }
        self.sep1024(px, py, w, h, [32.0, 624.0, 960.0, 2.0]);
        let t = self.s("camps.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(658.0),
            x1024(288.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(682.0), size, 96.0, true);
        if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::DGenPilot;
        }
    }

    /// Opens the documents of the roster shown.
    pub(super) fn open_documents(&mut self) {
        let dir = self.shown_roster_dir();
        self.pilot_view.docs = documents(&dir);
        self.select_document(0);
        self.screen = Screen::DGenDocs;
    }

    fn select_document(&mut self, i: usize) {
        self.pilot_view.doc = i;
        self.pilot_view.scroll = 0;
        self.pilot_view.doc_text = self
            .pilot_view
            .docs
            .get(i)
            .and_then(|(_, f)| std::fs::read(f).ok())
            .map(|d| {
                let t: String = d.iter().map(|&b| b as char).collect();
                t.lines()
                    .filter(|l| !l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
    }

    /// `GUIDGenDocs`: the documents' titles (a table at 48,48 928×132) and the chosen one's
    /// text (a sheet at 48,212 928×396), Back.
    pub(super) fn draw_dgen_docs(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        let fs = (h / 768.0) * 0.62;
        self.fs = fs;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let lh = self.hud.line_height() * fs;
        let (lx, ly, lw, lhh) = (
            px + x1024(48.0),
            py + y1024(48.0),
            x1024(928.0),
            y1024(132.0),
        );
        self.bevel("combo_down", lx, ly, lw, lhh);
        let titles: Vec<String> = self.pilot_view.docs.iter().map(|d| d.0.clone()).collect();
        let (cx, cy) = self.cursor;
        let mut pick = None;
        for (i, t) in titles.iter().enumerate() {
            let y = ly + 4.0 + i as f32 * (lh + 2.0);
            if y + lh > ly + lhh {
                break;
            }
            if i == self.pilot_view.doc {
                self.hud.rect(
                    lx + 3.0,
                    y,
                    lx + lw - 3.0,
                    y + lh + 2.0,
                    [0.0, 0.0, 0.0, 1.0],
                );
                self.hud.text_sized(lx + 6.0, y, t, fs, [1.0; 4]);
            } else {
                self.hud.text_sized(lx + 6.0, y, t, fs, black);
            }
            if self.clicked && cx >= lx && cx <= lx + lw && cy >= y && cy < y + lh + 2.0 {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.select_document(i);
        }
        let (dx, dy, dw, dh) = (
            px + x1024(48.0),
            py + y1024(212.0),
            x1024(928.0),
            y1024(396.0),
        );
        self.bevel("combo_down", dx, dy, dw, dh);
        let lines = self.wrap(&self.pilot_view.doc_text.clone(), (dw - 12.0) / fs);
        let fits = ((dh - 8.0) / lh).max(1.0) as usize;
        if cx >= dx && cx <= dx + dw && cy >= dy && cy <= dy + dh && self.wheel != 0.0 {
            let s = self.pilot_view.scroll as i64 - self.wheel.signum() as i64 * 3;
            self.pilot_view.scroll = s.clamp(0, lines.len().saturating_sub(fits) as i64) as usize;
        }
        for (i, l) in lines
            .iter()
            .skip(self.pilot_view.scroll)
            .take(fits)
            .enumerate()
        {
            self.hud
                .text_sized(dx + 6.0, dy + 4.0 + i as f32 * lh, l, fs, black);
        }
        self.sep1024(px, py, w, h, [32.0, 640.0, 962.0, 2.0]);
        let t = self.s("camps.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(656.0),
            x1024(320.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true);
        if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::Roster;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logbook_round_trip() {
        let e = LogEntry {
            date: "12.07.1943".into(),
            plane: "LA_5FN".into(),
            mission: "Kursk: escort".into(),
            events: vec!["Shot down a Bf 109".into(), "Landed".into()],
            flight_time: flight_time(65.4),
        };
        let text = write_log_entry(&e) + &write_log_entry(&LogEntry::default());
        assert_eq!(e.flight_time, "1:05");
        assert_eq!(parse_logbook(&text), vec![e]);
    }
}
