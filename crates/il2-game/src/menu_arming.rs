//! The Arming screen of a single or career mission (`GUIAirArming` states 0 and 1,
//! docs/behavior/arming.md): the player's aircraft, its loadout and fuel, the pilot's gun
//! convergence, rocket lifetime, bomb delay and tactical number. Loadout and fuel go into a copy
//! of the mission that the flight is started with; the rest into `arming.ini`.

use super::{Menu, Screen};
use crate::arming::{fuel_index, set_key, Arming};
use il2_formats::mission::Mission;
use il2_formats::SectFile;
use std::path::PathBuf;
use winit::keyboard::KeyCode;

/// What the screen works on.
pub(super) struct ArmScreen {
    back: Screen,
    /// The mission text with the changes so far.
    text: String,
    changed: bool,
    wing: String,
    plane: String,
    country: String,
    regiment: String,
    loadouts: Vec<String>,
    shown: Vec<String>,
    /// Per loadout: what it carries, for the preview box.
    contents: Vec<Vec<String>>,
    weapon: usize,
    fuel: usize,
    /// The aircraft's `air.ini` key, its custom skins and the chosen one (0: Default).
    air: String,
    skins: Vec<String>,
    skin: usize,
    /// Loadout and fuel may change (`bEnableWeaponChange`): not with `WEAPONSCONSTANT 1`, and
    /// in a career only for the flight leader.
    can_change: bool,
    /// The numeric field being typed in, and its text.
    focus: Option<usize>,
    buf: String,
}

/// The numeric fields: (label key, fallback, unit key, x, y, range).
const FIELDS: [(&str, &str, &str, f32, f32, f32, f32); 5] = [
    (
        "neta.MachineGuns",
        "Machine Guns",
        "neta.m.",
        24.0,
        537.0,
        100.0,
        1000.0,
    ),
    (
        "neta.Cannons",
        "Cannons",
        "neta.m.",
        333.0,
        537.0,
        100.0,
        1000.0,
    ),
    (
        "neta.Rockets",
        "Rockets",
        "neta.m.",
        24.0,
        590.0,
        100.0,
        1000.0,
    ),
    (
        "neta.RocketDelay",
        "Rocket Delay",
        "neta.sec.",
        333.0,
        590.0,
        1.0,
        60.0,
    ),
    (
        "neta.BombDelay",
        "Bomb Delay",
        "neta.sec.",
        659.0,
        537.0,
        0.0,
        10.0,
    ),
];

fn get(a: &Arming, i: usize) -> f32 {
    [a.mg, a.cannon, a.rocket, a.rocket_delay, a.bomb_delay][i]
}

fn put(a: &mut Arming, i: usize, v: f32) {
    *[
        &mut a.mg,
        &mut a.cannon,
        &mut a.rocket,
        &mut a.rocket_delay,
        &mut a.bomb_delay,
    ][i] = v;
}

impl Menu {
    /// Opens the screen for the briefing's mission (`stateId` 1 for a career, else 0).
    pub(super) fn open_arming(&mut self, back: Screen) {
        let Some(b) = self.brief.as_ref() else {
            return;
        };
        let file = b.armed.clone().unwrap_or_else(|| {
            let p = std::path::Path::new(&b.mission);
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                self.root.join(p)
            }
        });
        let career = b.career || b.dgen;
        let already = b.armed.is_some();
        let Ok(data) = std::fs::read(&file) else {
            return;
        };
        // One char per byte, so that the mission's own code page comes back unchanged.
        let text: String = data.iter().map(|&b| b as char).collect();
        let m = Mission::parse(&data);
        let Some(w) = m.player() else {
            self.status = "No player aircraft in this mission".into();
            return;
        };
        let mis = SectFile::parse(&data);
        let constant = mis
            .section_ci("MAIN")
            .and_then(|sec| {
                sec.entries
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("WEAPONSCONSTANT"))
            })
            .and_then(|(_, v)| v.trim().parse::<i32>().ok())
            == Some(1);
        let can_change = !constant && (!career || m.player_num == 0);
        let class = w.class.clone();
        let mut loadouts = self.qmb_weapons(&class);
        if !loadouts.iter().any(|l| *l == w.weapons) && !can_change {
            loadouts.insert(0, w.weapons.clone());
        }
        let weapon = loadouts.iter().position(|l| *l == w.weapons).unwrap_or(0);
        // Names: the plane's from i18n/plane by its air.ini key, loadouts from i18n/weapons.
        let lang = super::language();
        let key = self
            .vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&SectFile::parse(&d)))
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.class.eq_ignore_ascii_case(&class))
            .map_or_else(|| class.trim_start_matches("air.").to_owned(), |a| a.key);
        let planes = super::properties_vfs(&self.vfs, "i18n/plane", &lang);
        let skins = crate::skins::list(self.vfs.root(), &key);
        let skin = crate::skins::chosen(&crate::pilots::pilot_dir(), &key)
            .and_then(|c| skins.iter().position(|s| *s == c))
            .map_or(0, |i| i + 1);
        let weapons = super::properties_vfs(&self.vfs, "i18n/weapons", &lang);
        let shown = loadouts
            .iter()
            .map(|l| {
                weapons
                    .get(&format!("{key}.{l}"))
                    .cloned()
                    .unwrap_or(l.clone())
            })
            .collect();
        let contents = self.loadout_contents(&class, &loadouts);
        let reg_id = &w.name[..w.name.len().saturating_sub(2)];
        let reg = il2_data::markings::Regiment::load(&self.vfs, reg_id);
        let countries = super::properties_vfs(&self.vfs, "i18n/country", &lang);
        let country = reg
            .as_ref()
            .map(|r| {
                countries
                    .get(&r.branch)
                    .cloned()
                    .unwrap_or(r.branch.clone())
            })
            .unwrap_or_default();
        self.arm = Some(ArmScreen {
            back,
            changed: already,
            wing: w.name.clone(),
            plane: planes.get(&key).cloned().unwrap_or(key.clone()),
            country,
            regiment: reg_id.to_owned(),
            weapon,
            skins: skins.clone(),
            skin,
            air: key.clone(),
            fuel: fuel_index(w.fuel_percent.round() as i32),
            loadouts,
            shown,
            contents,
            can_change,
            text,
            focus: None,
            buf: String::new(),
        });
        self.combo_open = None;
        self.screen = Screen::Arming;
    }

    /// What each loadout carries: weapon class (without its package) × count, per slot kind.
    fn loadout_contents(&mut self, class: &str, loadouts: &[String]) -> Vec<Vec<String>> {
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let Some(w) = self
            .fms
            .as_ref()
            .and_then(|f| il2_data::Classes::new(&self.vfs, &f.keys).aircraft_weapons(class))
        else {
            return vec![Vec::new(); loadouts.len()];
        };
        loadouts
            .iter()
            .map(|name| {
                let Some((_, slots)) = w.loadouts.iter().find(|(n, _)| n == name) else {
                    return Vec::new();
                };
                // Same weapon and count in several slots: one line with the number of slots.
                let mut lines: Vec<(String, i32, usize)> = Vec::new();
                for (gun, count) in slots.iter().flatten() {
                    let g = gun.rsplit('.').next().unwrap_or(gun);
                    if g.starts_with("Pylon") || g.starts_with("Fuel") && *count == 0 {
                        continue;
                    }
                    match lines.iter_mut().find(|l| l.0 == g && l.1 == *count) {
                        Some(l) => l.2 += 1,
                        None => lines.push((g.to_owned(), *count, 1)),
                    }
                }
                lines
                    .into_iter()
                    .map(|(g, c, n)| {
                        if n > 1 {
                            format!("{n} × {g}  ({c})")
                        } else {
                            format!("{g}  ({c})")
                        }
                    })
                    .collect()
            })
            .collect()
    }

    pub(super) fn draw_arming(&mut self, w: f32, h: f32) {
        let Some(mut st) = self.arm.take() else {
            self.screen = Screen::Briefing;
            return;
        };
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let lh = self.hud.line_height() * self.fs;
        let fh = 1.7 * lh;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let dim = [0.55, 0.55, 0.55, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        let at = |x: f32, y: f32| (px + x1024(x), py + y1024(y));
        let (cx, cy) = self.cursor;
        let mut a = self.arming;

        // The preview: the aircraft and what the chosen loadout carries.
        let (bx, by) = at(32.0, 32.0);
        let (bw, bh) = (x1024(564.0), y1024(367.0));
        self.bevel("combo_down", bx, by, bw, bh);
        let mut y = by + 8.0;
        self.hud
            .text_sized(bx + 10.0, y, &st.plane, self.fs * 1.3, black);
        y += lh * 1.8;
        for l in st.contents.get(st.weapon).cloned().unwrap_or_default() {
            if y + lh > by + bh - 6.0 {
                break;
            }
            self.hud.text_sized(bx + 10.0, y, &l, self.fs, black);
            y += lh;
        }

        // The right column: country, regiment, skin, pilot, number.
        let fixed = [
            ("neta.Country", "Country", 12.0, st.country.clone(), black),
            (
                "neta.Regiment",
                "Regiment",
                76.0,
                st.regiment.clone(),
                black,
            ),
            // Pilot faces are not ported: the default only.
            (
                "neta.Pilot",
                "Pilot",
                204.0,
                self.s("neta.Default", "Default"),
                dim,
            ),
        ];
        for (k, d, ly, v, col) in fixed {
            let t = self.s(k, d);
            let (lx, lyy) = at(628.0, ly);
            self.label(lx, lyy, x1024(344.0), 2.0 * lh, 1, &t, gray);
            let (fx, fy) = at(628.0, ly + 32.0);
            self.bevel("combo_down", fx, fy, x1024(364.0), fh);
            let ty = fy + (fh - lh) * 0.5;
            self.hud.text_sized(fx + 6.0, ty, &v, self.fs, col);
        }
        // Skin: Default and the aircraft's custom skins.
        let default = self.s("neta.Default", "Default");
        let skin_items: Vec<String> = std::iter::once(default)
            .chain(st.skins.iter().cloned())
            .collect();
        let t = self.s("neta.Skin", "Skin");
        let (lx, lyy) = at(628.0, 140.0);
        self.label(lx, lyy, x1024(344.0), 2.0 * lh, 1, &t, gray);
        let (sx, sy) = at(628.0, 172.0);
        let sw = x1024(364.0);
        if st.skins.is_empty() {
            self.bevel("combo_down", sx, sy, sw, fh);
            let ty = sy + (fh - lh) * 0.5;
            self.hud
                .text_sized(sx + 6.0, ty, &skin_items[0], self.fs, dim);
        } else {
            self.combo(
                2,
                sx,
                sy,
                sw,
                fh,
                &skin_items[st.skin.min(skin_items.len() - 1)],
            );
        }
        let t = self.s("neta.NumberOn", "Number On");
        let (lx, ly) = at(628.0, 291.0);
        self.label(lx, ly, x1024(243.0), 2.0 * lh, 2, &t, gray);
        // `GUISwitchBox3` centred at 916, 306 + 5 px.
        let (sw, sh) = (x1024(112.0), y1024(54.0));
        let (sx, sy) = (
            px + x1024(916.0) - sw / 2.0,
            py + y1024(306.0) + 5.0 - sh / 2.0,
        );
        let src = if a.number_on {
            [80.0, 172.0, 112.0, 54.0]
        } else {
            [80.0, 116.0, 112.0, 54.0]
        };
        self.hud
            .image("static", src, sx, sy, sx + sw, sy + sh, [1.0; 4]);
        if self.clicked && cx >= sx && cx <= sx + sw && cy >= sy && cy <= sy + sh {
            a.number_on = !a.number_on;
        }

        // Aircraft, loadout.
        let t = self.s("neta.Aircraft", "Aircraft");
        let (lx, ly) = at(32.0, 399.0);
        self.label(lx, ly, x1024(278.0), 2.0 * lh, 1, &t, gray);
        let t = self.s("neta.WeaponLoadout", "Weapon Loadout");
        let (lx, ly) = at(410.0, 399.0);
        self.label(lx, ly, x1024(562.0), 2.0 * lh, 1, &t, gray);
        let (fx, fy) = at(32.0, 431.0);
        self.bevel("combo_down", fx, fy, x1024(368.0), fh);
        self.hud
            .text_sized(fx + 6.0, fy + (fh - lh) * 0.5, &st.plane, self.fs, black);
        let (wx, wy) = at(410.0, 431.0);
        let wv = st.shown.get(st.weapon).cloned().unwrap_or_default();
        if st.can_change {
            self.combo(0, wx, wy, x1024(582.0), fh, &wv);
        } else {
            self.bevel("combo_down", wx, wy, x1024(582.0), fh);
            self.hud
                .text_sized(wx + 6.0, wy + (fh - lh) * 0.5, &wv, self.fs, dim);
        }

        // Convergence and the timers.
        let t = self.s("neta.WeaponConver", "Weapon Convergence");
        let (lx, ly) = at(42.0, 484.0);
        self.label(lx, ly, x1024(576.0), 2.0 * lh, 1, &t, gray);
        let commit = |st: &mut ArmScreen, a: &mut Arming| {
            if let Some(i) = st.focus.take() {
                if let Ok(v) = st.buf.trim().parse::<f32>() {
                    let (.., lo, hi) = FIELDS[i];
                    put(a, i, v.clamp(lo, hi));
                }
                st.buf.clear();
            }
        };
        let enter =
            self.keys.contains(&KeyCode::Enter) || self.keys.contains(&KeyCode::NumpadEnter);
        let back_key = self.keys.contains(&KeyCode::Backspace);
        let typed: String = self
            .typed
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if st.focus.is_some() {
            st.buf.push_str(&typed);
            if back_key {
                st.buf.pop();
            }
            if enter {
                commit(&mut st, &mut a);
            }
        }
        for (i, (k, d, unit, x, fy, ..)) in FIELDS.iter().enumerate() {
            let t = self.s(k, d);
            let (lx, ly) = at(*x, *fy);
            self.label(lx, ly, x1024(160.0), 2.0 * lh, 2, &format!("{t} "), gray);
            let (ex, ey) = at(*x + 162.0, *fy + 4.0);
            let ew = x1024(80.0);
            self.bevel("combo_down", ex, ey, ew, fh);
            let focused = st.focus == Some(i);
            let v = if focused {
                format!("{}_", st.buf)
            } else {
                format!("{}", get(&a, i))
            };
            self.hud
                .text_sized(ex + 6.0, ey + (fh - lh) * 0.5, &v, self.fs, black);
            let u = self.s(unit, unit.trim_start_matches("neta."));
            let (ux, uy) = at(*x + 242.0, *fy);
            self.label(ux, uy, x1024(48.0), 2.0 * lh, 0, &format!(" {u}"), gray);
            if self.clicked && cx >= ex && cx <= ex + ew && cy >= ey && cy <= ey + fh {
                commit(&mut st, &mut a);
                st.focus = Some(i);
                st.buf.clear();
                self.clicked = false;
            }
        }
        if self.clicked && st.focus.is_some() {
            commit(&mut st, &mut a);
        }

        // Fuel.
        let t = self.s("neta.FuelQuantity", "Fuel Quantity");
        let (lx, ly) = at(607.0, 590.0);
        self.label(lx, ly, x1024(212.0), 2.0 * lh, 2, &format!("{t} "), gray);
        let fuels: Vec<String> = (1..=10).map(|i| (i * 10).to_string()).collect();
        let (fx, fy) = at(822.0, 594.0);
        if st.can_change {
            self.combo(1, fx, fy, x1024(80.0), fh, &fuels[st.fuel]);
        } else {
            self.bevel("combo_down", fx, fy, x1024(80.0), fh);
            self.hud.text_sized(
                fx + 6.0,
                fy + (fh - lh) * 0.5,
                &fuels[st.fuel],
                self.fs,
                dim,
            );
        }

        // Back (`neta.Apply`).
        self.sep1024(px, py, w, h, [32.0, 640.0, 962.0, 2.0]);
        let t = self.s("neta.Apply", "Apply");
        let (lx, ly) = at(96.0, 656.0);
        self.label(lx, ly, x1024(320.0), y1024(48.0), 0, &t, gray);
        let size = 48.0 * h / 768.0;
        let (bx, by) = at(56.0, 680.0);
        let back = self.lamp(bx, by, size, 96.0, true);

        // Open lists last, over the rest.
        if let Some(slot) = open {
            let (x, y, wd, items, sel) = match slot {
                0 => (wx, wy, x1024(582.0), st.shown.clone(), st.weapon),
                2 => (sx, sy, sw, skin_items.clone(), st.skin),
                _ => (fx, fy, x1024(200.0), fuels.clone(), st.fuel),
            };
            match self.combo_list(x, y, fh, wd, &items, &[], sel, click, 14, h) {
                Some(i) if slot == 2 => {
                    st.skin = i;
                    let file = i.checked_sub(1).and_then(|k| st.skins.get(k));
                    crate::skins::choose(
                        &crate::pilots::pilot_dir(),
                        &st.air,
                        file.map(|s| s.as_str()),
                    );
                    self.combo_open = None;
                }
                Some(i) => {
                    if slot == 0 {
                        st.weapon = i;
                        let l = st.loadouts[i].clone();
                        st.text = set_key(&st.text, &st.wing, "weapons", &l);
                    } else {
                        st.fuel = i;
                        st.text = set_key(&st.text, &st.wing, "Fuel", &((i + 1) * 10).to_string());
                    }
                    st.changed = true;
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }

        if a != self.arming {
            self.arming = a;
            a.save(&crate::pilots::pilot_dir());
        }
        let esc = self.keys.contains(&KeyCode::Escape);
        if back || (esc && st.focus.is_none()) {
            commit(&mut st, &mut self.arming);
            self.arming.save(&crate::pilots::pilot_dir());
            if st.changed {
                let path: PathBuf = crate::pilots::pilot_dir().join("armed.mis");
                let bytes: Vec<u8> = st.text.chars().map(|c| c as u32 as u8).collect();
                if std::fs::write(&path, bytes).is_ok() {
                    if let Some(b) = self.brief.as_mut() {
                        b.armed = Some(path);
                    }
                }
            }
            self.screen = st.back;
            return;
        }
        if esc {
            st.focus = None;
            st.buf.clear();
        }
        self.arm = Some(st);
    }
}
