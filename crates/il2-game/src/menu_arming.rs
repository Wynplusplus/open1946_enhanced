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
    /// The Quick Mission Builder's flight (state 4), else `None`.
    qmb: Option<QmbArm>,
    /// A co-op place chosen in the lobby (state 3): loadout and fuel are the pilot's own
    /// (`netarm.ini`), not the mission's.
    net: bool,
    /// The faces and nose art offered, worked out when first drawn (again after the aircraft
    /// or regiment changes).
    looks: Option<Looks>,
    /// A dogfight's born place (state 2): the aircraft it offers and the one shown.
    df: Option<DfArm>,
    /// The fuze types the chosen loadout's bombs offer with Bomb Fuzes (`populateFuzes`), for
    /// the aircraft and loadout they were worked out for.
    fuzes: Option<(String, usize, Vec<i32>)>,
}

/// State 2: the aircraft of the born place picked in a dogfight's briefing.
pub(super) struct DfArm {
    born: usize,
    /// `air.ini` key, class and name.
    planes: Vec<(String, String, String)>,
    plane: usize,
    /// Countries by shown name and their regiments (name, shown), as state 4; the choices.
    countries: Vec<String>,
    regs: Vec<Vec<(String, String)>>,
    country: usize,
    regiment: usize,
    /// Squadron 0–3 and tactical number 1–99 (`netSquadron`, `netTacticalNumber`).
    squadron: u32,
    number: u32,
}

/// The Number field's index in `ArmScreen::focus` (after the convergence fields).
const NUMBER_FIELD: usize = 100;

/// The Pilot and Noseart lists (`fillPilots`, `fillNoseart`) and the choices (0: Default /
/// None).
pub(super) struct Looks {
    faces: Vec<String>,
    face: usize,
    arts: Vec<String>,
    art: usize,
    /// The aircraft may wear nose art (`selectNoseart`): the Noseart list shows.
    art_ok: bool,
}

/// State 4: one flight of the Quick Mission Builder.
pub(super) struct QmbArm {
    flight: usize,
    /// The player's place in the flight, for flight 0.
    player_pos: Option<usize>,
    wing: crate::quick::Wing,
    /// The flight's aircraft shown (`cPlane`), 0…planes−1.
    cur: usize,
    /// Countries of the side (shown), and per country its regiments (name, shown).
    countries: Vec<String>,
    regs: Vec<Vec<(String, String)>>,
    country: usize,
    regiment: usize,
    /// The aircraft offered: (`air.ini` key, class, shown).
    planes: Vec<(String, String, String)>,
    plane: usize,
}

impl QmbArm {
    /// The aircraft shown is the player's own: the convergence fields show.
    fn own(&self) -> bool {
        self.player_pos == Some(self.cur)
    }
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
            regiment: super::properties_vfs(&self.vfs, "i18n/regShort", &lang)
                .get(reg_id)
                .cloned()
                .unwrap_or_else(|| reg_id.to_owned()),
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
            qmb: None,
            net: false,
            looks: None,
            fuzes: None,
            df: None,
        });
        self.combo_open = None;
        self.screen = Screen::Arming;
    }

    /// Opens the screen for a co-op place chosen in the lobby (`stateId` 3): its aircraft,
    /// country and regiment as they are, the pilot's own loadout for the type and fuel.
    /// State 2 (`GUINetClientDBrief` Arming): the aircraft the born place picked offers (all
    /// the player may fly when its list is empty), the pilot's loadout per type and fuel.
    /// Countries by shown name and their regiments (name, shown), for the sides given, in the
    /// list's order (`Regiment.getAll`); countries without a name are left out.
    #[allow(clippy::type_complexity)]
    fn regiment_lists(&self, armies: &[u8]) -> (Vec<String>, Vec<Vec<(String, String)>>) {
        let lang = super::language();
        let country_names = super::properties_vfs(&self.vfs, "i18n/country", &lang);
        let short = super::properties_vfs(&self.vfs, "i18n/regShort", &lang);
        let mut by: std::collections::BTreeMap<String, Vec<(String, String)>> = Default::default();
        for &army in armies {
            for r in il2_data::markings::Regiment::all(&self.vfs, army) {
                let Some(c) = country_names.get(&r.branch) else {
                    continue;
                };
                let shown = short.get(&r.name).cloned().unwrap_or(r.name.clone());
                by.entry(c.clone()).or_default().push((r.name, shown));
            }
        }
        by.into_iter().unzip()
    }

    pub(super) fn open_arming_df(&mut self) {
        self.ensure_qmb();
        let Some((born, list, prev)) = self.net_df.as_ref().and_then(|d| {
            let s = d.sel?;
            Some((
                s,
                d.lists.get(s).cloned().unwrap_or_default(),
                d.air.clone(),
            ))
        }) else {
            return;
        };
        let name = |a: &crate::quick::Air| {
            (
                a.key.clone(),
                a.class.clone(),
                self.qmb.names.get(&a.key).cloned().unwrap_or(a.key.clone()),
            )
        };
        let planes: Vec<(String, String, String)> = if list.is_empty() {
            self.qmb_planes(true)
                .into_iter()
                .map(|i| name(&self.qmb.air[i]))
                .collect()
        } else {
            list.iter()
                .filter_map(|k| self.qmb.air.iter().find(|a| &a.key == k).map(name))
                .collect()
        };
        if planes.is_empty() {
            self.status = self.s("brief.NoPlanesLeft", "No planes left");
            return;
        }
        let plane = prev
            .filter(|p| p.0 == born)
            .and_then(|p| planes.iter().position(|x| x.0 == p.1))
            .unwrap_or(0);
        let (key, class, shown) = planes[plane].clone();
        let (loadouts, names, contents, skins) = self.arm_plane(&key, &class);
        let dir = crate::pilots::pilot_dir();
        let weapon = crate::arming::net::loadout(&dir, &key)
            .and_then(|l| loadouts.iter().position(|x| *x == l))
            .unwrap_or(0);
        let skin = crate::skins::chosen(&dir, &key)
            .and_then(|c| skins.iter().position(|s| *s == c))
            .map_or(0, |i| i + 1);
        if let Some(d) = self.net_df.as_mut() {
            d.air = Some((born, key.clone()));
        }
        // Every regiment of both sides (`Regiment.getAll`); the pilot's, else the first
        // (selected with notification, so it is kept).
        let (countries, regs) = self.regiment_lists(&[1, 2]);
        let found = crate::arming::net::regiment(&dir).and_then(|name| {
            regs.iter().enumerate().find_map(|(c, list)| {
                list.iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(&name))
                    .map(|r| (c, r))
            })
        });
        let (country, regiment) = found.unwrap_or((0, 0));
        if found.is_none() {
            if let Some(r) = regs.first().and_then(|l| l.first()) {
                crate::arming::net::set_regiment(&dir, &r.0);
            }
        }
        self.arm = Some(ArmScreen {
            back: Screen::Briefing,
            changed: false,
            wing: String::new(),
            plane: shown,
            country: String::new(),
            regiment: String::new(),
            weapon,
            skins,
            skin,
            air: key,
            fuel: fuel_index(crate::arming::net::fuel(&dir) as i32),
            loadouts,
            shown: names,
            contents,
            can_change: true,
            text: String::new(),
            focus: None,
            buf: String::new(),
            qmb: None,
            net: true,
            looks: None,
            fuzes: None,
            df: Some(DfArm {
                born,
                planes,
                plane,
                countries,
                regs,
                country,
                regiment,
                squadron: crate::arming::net::squadron(&dir),
                number: crate::arming::net::number(&dir),
            }),
        });
        self.combo_open = None;
        self.screen = Screen::Arming;
    }

    pub(super) fn open_arming_net(&mut self, place: &crate::net::Place) {
        let class = place.class.clone();
        let lang = super::language();
        let key = self
            .vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&SectFile::parse(&d)))
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.class.eq_ignore_ascii_case(&class))
            .map_or_else(|| class.trim_start_matches("air.").to_owned(), |a| a.key);
        let (loadouts, shown, contents, skins) = self.arm_plane(&key, &class);
        let dir = crate::pilots::pilot_dir();
        let weapon = crate::arming::net::loadout(&dir, &key)
            .and_then(|l| loadouts.iter().position(|x| *x == l))
            .unwrap_or(0);
        let skin = crate::skins::chosen(&dir, &key)
            .and_then(|c| skins.iter().position(|s| *s == c))
            .map_or(0, |i| i + 1);
        let planes = super::properties_vfs(&self.vfs, "i18n/plane", &lang);
        let reg_id = place.wing[..place.wing.len().saturating_sub(2)].to_owned();
        let countries = super::properties_vfs(&self.vfs, "i18n/country", &lang);
        let country = il2_data::markings::Regiment::load(&self.vfs, &reg_id)
            .map(|r| {
                countries
                    .get(&r.branch)
                    .cloned()
                    .unwrap_or(r.branch.clone())
            })
            .unwrap_or_default();
        self.arm = Some(ArmScreen {
            back: Screen::NetLobby,
            changed: false,
            wing: place.wing.clone(),
            plane: planes.get(&key).cloned().unwrap_or(key.clone()),
            country,
            regiment: super::properties_vfs(&self.vfs, "i18n/regShort", &lang)
                .get(&reg_id)
                .cloned()
                .unwrap_or(reg_id),
            weapon,
            skins,
            skin,
            air: key,
            fuel: fuel_index(crate::arming::net::fuel(&dir) as i32),
            loadouts,
            shown,
            contents,
            can_change: true,
            text: String::new(),
            focus: None,
            buf: String::new(),
            qmb: None,
            net: true,
            looks: None,
            fuzes: None,
            df: None,
        });
        self.combo_open = None;
        self.screen = Screen::Arming;
    }

    /// The faces and nose art for the screen's aircraft, with the pilot's choices: nose art
    /// only when the aircraft may wear it (its class says so and its regiment is American).
    fn looks_for(&mut self, st: &ArmScreen) -> Looks {
        let root = self.vfs.root().to_path_buf();
        let dir = crate::pilots::pilot_dir();
        let faces = crate::faces::faces(&root);
        let face = crate::faces::chosen::face(&dir)
            .and_then(|f| faces.iter().position(|x| *x == f))
            .map_or(0, |i| i + 1);
        let class = self
            .vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&SectFile::parse(&d)))
            .unwrap_or_default()
            .into_iter()
            .find(|a| a.key.eq_ignore_ascii_case(&st.air))
            .map(|a| a.class);
        let reg = match (&st.qmb, &st.df) {
            (Some(q), _) => q.wing.regiment.clone(),
            (None, Some(d)) => d
                .regs
                .get(d.country)
                .and_then(|l| l.get(d.regiment))
                .map(|r| r.0.clone()),
            _ => Some(st.wing[..st.wing.len().saturating_sub(2)].to_owned()),
        };
        let country = reg
            .and_then(|r| il2_data::markings::Regiment::load(&self.vfs, &r))
            .map(|r| r.country);
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let art_ok = match (class, self.fms.as_ref()) {
            (Some(c), Some(f)) => crate::faces::nose_art_allowed(
                &il2_data::Classes::new(&self.vfs, &f.keys),
                &c,
                country.as_deref(),
            ),
            _ => false,
        };
        let arts = if art_ok {
            crate::faces::nose_arts(&root)
        } else {
            Vec::new()
        };
        let art = crate::faces::chosen::nose_art(&dir, &st.air)
            .and_then(|f| arts.iter().position(|x| *x == f))
            .map_or(0, |i| i + 1);
        Looks {
            faces,
            face,
            arts,
            art,
            art_ok,
        }
    }

    /// The fuze types offered for the loadout shown (`populateFuzes`): of its bombs' fuzes,
    /// those in service on the mission's date.
    fn fuze_types(&mut self, st: &ArmScreen) -> Vec<i32> {
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let (Some(fms), Some(class), Some(loadout)) = (
            self.fms.as_ref(),
            self.air_class(&st.air),
            st.loadouts.get(st.weapon),
        ) else {
            return Vec::new();
        };
        let classes = il2_data::Classes::new(&self.vfs, &fms.keys);
        let Some(w) = classes.aircraft_weapons(&class) else {
            return Vec::new();
        };
        let mis = SectFile::parse(st.text.as_bytes());
        let season = |k: &str, d: u32| {
            mis.section_ci("SEASON")
                .and_then(|s| s.get_ci(k))
                .and_then(il2_formats::sectfile::atof)
                .map_or(d, |v| v as u32)
        };
        let date = season("Year", 1940) * 10_000 + season("Month", 6) * 100 + season("Day", 15);
        let mut out: Vec<i32> = crate::weapons::mount_stores(&classes, &w, loadout, &[])
            .iter()
            .filter(|s| s.trigger == 3)
            .flat_map(|s| crate::weapons::fuze_types(&s.spec.fuzes, date))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// An aircraft's loadouts (registered sets), their shown names and contents, and its skins.
    #[allow(clippy::type_complexity)]
    fn arm_plane(
        &mut self,
        key: &str,
        class: &str,
    ) -> (Vec<String>, Vec<String>, Vec<Vec<String>>, Vec<String>) {
        let loadouts = self.qmb_weapons(class);
        let lang = super::language();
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
        let contents = self.loadout_contents(class, &loadouts);
        let skins = crate::skins::list(self.vfs.root(), key);
        (loadouts, shown, contents, skins)
    }

    /// Opens the screen for Quick Mission Builder flight `f` (`WButtonArming`, state 4): its
    /// side's countries and regiments, the aircraft the flight may take, and per aircraft of
    /// the flight its skin and number.
    pub(super) fn open_arming_qmb(&mut self, f: usize) {
        let Some(setup) = self.qmb.setup.clone() else {
            return;
        };
        let wing = setup.wings[f].clone();
        if wing.planes == 0 {
            return;
        }
        let ours = f <= 7;
        let army = if ours == setup.red { 1 } else { 2 };
        let (countries, regs) = self.regiment_lists(&[army]);
        let mut wing = wing;
        let found = wing.regiment.as_ref().and_then(|name| {
            regs.iter().enumerate().find_map(|(c, list)| {
                list.iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(name))
                    .map(|r| (c, r))
            })
        });
        let (country, regiment) = found.unwrap_or((0, 0));
        if found.is_none() {
            wing.regiment = regs.first().and_then(|l| l.first()).map(|r| r.0.clone());
        }
        let planes: Vec<(String, String, String)> = self
            .qmb_planes(f == 0)
            .into_iter()
            .map(|i| {
                let a = &self.qmb.air[i];
                (
                    a.key.clone(),
                    a.class.clone(),
                    self.qmb.names.get(&a.key).cloned().unwrap_or(a.key.clone()),
                )
            })
            .collect();
        let plane = planes.iter().position(|p| p.0 == wing.plane).unwrap_or(0);
        let Some((key, class, shown_plane)) = planes.get(plane).cloned() else {
            return;
        };
        let (loadouts, shown, contents, skins) = self.arm_plane(&key, &class);
        let weapon = loadouts.iter().position(|l| *l == wing.weapon).unwrap_or(0);
        let skin = wing.skin[0]
            .as_ref()
            .and_then(|c| skins.iter().position(|s| s == c))
            .map_or(0, |i| i + 1);
        let fuel = fuel_index(wing.fuel as i32);
        let player_pos = (f == 0).then_some(setup.pos_in_flight);
        self.arm = Some(ArmScreen {
            back: Screen::Quick,
            text: String::new(),
            changed: false,
            wing: String::new(),
            plane: shown_plane,
            country: String::new(),
            regiment: String::new(),
            loadouts,
            shown,
            contents,
            weapon,
            fuel,
            air: key,
            skins,
            skin,
            can_change: true,
            focus: None,
            buf: String::new(),
            qmb: Some(QmbArm {
                flight: f,
                player_pos,
                wing,
                cur: 0,
                countries,
                regs,
                country,
                regiment,
                planes,
                plane,
            }),
            net: false,
            looks: None,
            fuzes: None,
            df: None,
        });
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
        ];
        let quick = st.qmb.is_some() || st.df.is_some();
        // State 4: the side's countries and the country's regiments to choose from.
        let (cxx, cyy) = at(628.0, 44.0);
        let (rx, ry) = at(628.0, 108.0);
        let cw = x1024(364.0);
        // (country, regiment) chosen.
        let q_sel = match (&st.qmb, &st.df) {
            (Some(q), _) => (q.country, q.regiment),
            (None, Some(d)) => (d.country, d.regiment),
            _ => (0, 0),
        };
        let (q_countries, q_regs): (Vec<String>, Vec<String>) = match (&st.qmb, &st.df) {
            (Some(q), _) => (
                q.countries.clone(),
                q.regs
                    .get(q.country)
                    .map(|l| l.iter().map(|r| r.1.clone()).collect())
                    .unwrap_or_default(),
            ),
            (None, Some(d)) => (
                d.countries.clone(),
                d.regs
                    .get(d.country)
                    .map(|l| l.iter().map(|r| r.1.clone()).collect())
                    .unwrap_or_default(),
            ),
            _ => (Vec::new(), Vec::new()),
        };
        for (k, d, ly, v, col) in fixed {
            if quick && ly < 200.0 {
                let t = self.s(k, d);
                let (lx, lyy) = at(628.0, ly);
                self.label(lx, lyy, x1024(344.0), 2.0 * lh, 1, &t, gray);
                if ly < 50.0 {
                    let v = q_countries.get(q_sel.0).cloned().unwrap_or_default();
                    self.combo(3, cxx, cyy, cw, fh, &v);
                } else {
                    let v = q_regs.get(q_sel.1).cloned().unwrap_or_default();
                    self.combo(4, rx, ry, cw, fh, &v);
                }
                continue;
            }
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
        // Pilot (a face for every aircraft) and, for aircraft that may wear it, Noseart (per
        // type). In the builder only the player's own aircraft has them.
        if st.looks.is_none() {
            st.looks = Some(self.looks_for(&st));
        }
        let own = st.qmb.as_ref().is_none_or(|q| q.own());
        let looks = st.looks.as_ref().unwrap();
        let none = self.s("neta.None", "None");
        let face_items: Vec<String> = std::iter::once(self.s("neta.Default", "Default"))
            .chain(looks.faces.iter().cloned())
            .collect();
        let art_items: Vec<String> = std::iter::once(none)
            .chain(looks.arts.iter().cloned())
            .collect();
        let (face, art, art_ok) = (looks.face, looks.art, looks.art_ok && own);
        let t = self.s("neta.Pilot", "Pilot");
        let (lx, lyy) = at(628.0, 204.0);
        self.label(lx, lyy, x1024(344.0), 2.0 * lh, 1, &t, gray);
        let (pfx, pfy) = at(628.0, 236.0);
        if own && face_items.len() > 1 {
            self.combo(7, pfx, pfy, x1024(364.0), fh, &face_items[face]);
        } else {
            self.bevel("combo_down", pfx, pfy, x1024(364.0), fh);
            let ty = pfy + (fh - lh) * 0.5;
            self.hud
                .text_sized(pfx + 6.0, ty, &face_items[0], self.fs, dim);
        }
        let (nax, nay) = at(628.0, 359.0);
        if art_ok {
            let t = self.s("neta.Noseart", "Noseart");
            let (lx, lyy) = at(628.0, 329.0);
            self.label(lx, lyy, x1024(344.0), 2.0 * lh, 1, &t, gray);
            self.combo(8, nax, nay, x1024(364.0), fh, &art_items[art]);
        }
        // State 2: Number and Squadron in place of Number On.
        let (sqx, sqy) = at(928.0, 295.0);
        let squadrons: Vec<String> = (1..=4).map(|n| n.to_string()).collect();
        let squadron = st.df.as_ref().map_or(0, |d| d.squadron as usize);
        let mut number_hit = false;
        if let Some(d) = &st.df {
            let t = self.s("neta.Number", "Number");
            let (lx, ly) = at(628.0, 295.0);
            self.label(lx, ly, x1024(71.0), 2.0 * lh, 0, &t, gray);
            let t = self.s("neta.Squadron", "Squadron");
            let (lx, ly) = at(773.0, 295.0);
            self.label(lx, ly, x1024(150.0), 2.0 * lh, 2, &t, gray);
            let (ex, ey) = at(704.0, 295.0);
            let ew = x1024(64.0);
            self.bevel("combo_down", ex, ey, ew, fh);
            let v = if st.focus == Some(NUMBER_FIELD) {
                format!("{}_", st.buf)
            } else {
                d.number.to_string()
            };
            let tw = self.hud.text_width(&v) * self.fs;
            self.hud.text_sized(
                ex + (ew - tw) * 0.5,
                ey + (fh - lh) * 0.5,
                &v,
                self.fs,
                black,
            );
            number_hit = self.clicked && cx >= ex && cx <= ex + ew && cy >= ey && cy <= ey + fh;
            if number_hit {
                self.clicked = false;
            }
            self.combo(9, sqx, sqy, x1024(64.0), fh, &squadrons[squadron]);
        }
        if st.df.is_none() {
            let t = self.s("neta.NumberOn", "Number On");
            let (lx, ly) = at(628.0, 291.0);
            self.label(lx, ly, x1024(243.0), 2.0 * lh, 2, &t, gray);
            // `GUISwitchBox3` centred at 916, 306 + 5 px.
            let (sw, sh) = (x1024(112.0), y1024(54.0));
            let (sx, sy) = (
                px + x1024(916.0) - sw / 2.0,
                py + y1024(306.0) + 5.0 - sh / 2.0,
            );
            let num_on = match &st.qmb {
                Some(q) => q.wing.number_on[q.cur],
                None => a.number_on,
            };
            let src = if num_on {
                [80.0, 172.0, 112.0, 54.0]
            } else {
                [80.0, 116.0, 112.0, 54.0]
            };
            self.hud
                .image("static", src, sx, sy, sx + sw, sy + sh, [1.0; 4]);
            if self.clicked && cx >= sx && cx <= sx + sw && cy >= sy && cy <= sy + sh {
                match &mut st.qmb {
                    Some(q) => {
                        q.wing.number_on[q.cur] = !q.wing.number_on[q.cur];
                        if q.own() {
                            a.number_on = q.wing.number_on[q.cur];
                        }
                    }
                    None => a.number_on = !a.number_on,
                }
            }
        }

        // Aircraft, loadout.
        let t = self.s("neta.Aircraft", "Aircraft");
        let (lx, ly) = at(32.0, 399.0);
        self.label(lx, ly, x1024(278.0), 2.0 * lh, 1, &t, gray);
        let t = self.s("neta.WeaponLoadout", "Weapon Loadout");
        let (lx, ly) = at(410.0, 399.0);
        self.label(lx, ly, x1024(562.0), 2.0 * lh, 1, &t, gray);
        let (fx, fy) = at(32.0, 431.0);
        let (nx, ny) = at(340.0, 431.0);
        let q_planes: Vec<String> = match (&st.qmb, &st.df) {
            (Some(q), _) => q.planes.iter().map(|p| p.2.clone()).collect(),
            (None, Some(d)) => d.planes.iter().map(|p| p.2.clone()).collect(),
            _ => Vec::new(),
        };
        let q_nums: Vec<String> = st
            .qmb
            .as_ref()
            .map(|q| (1..=q.wing.planes).map(|n| format!(" {n}")).collect())
            .unwrap_or_default();
        if let Some(q) = &st.qmb {
            // State 4: the aircraft (298 wide) and which of the flight's is shown.
            let cur = q.cur;
            self.combo(5, fx, fy, x1024(298.0), fh, &st.plane);
            self.combo(
                6,
                nx,
                ny,
                x1024(60.0),
                fh,
                &q_nums[cur.min(q_nums.len() - 1)],
            );
        } else if st.df.is_some() {
            // State 2: the born place's aircraft.
            self.combo(5, fx, fy, x1024(368.0), fh, &st.plane);
        } else {
            self.bevel("combo_down", fx, fy, x1024(368.0), fh);
            self.hud
                .text_sized(fx + 6.0, fy + (fh - lh) * 0.5, &st.plane, self.fs, black);
        }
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
                    if i == NUMBER_FIELD {
                        if let Some(d) = st.df.as_mut() {
                            d.number = (v as u32).clamp(1, 99);
                            crate::arming::net::set_number(&crate::pilots::pilot_dir(), d.number);
                        }
                    } else {
                        let (.., lo, hi) = FIELDS[i];
                        put(a, i, v.clamp(lo, hi));
                    }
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
        let show_conv = st.qmb.as_ref().is_none_or(|q| q.own());
        for (i, (k, d, unit, x, fy, ..)) in FIELDS.iter().enumerate() {
            if !show_conv {
                break;
            }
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
        if number_hit {
            commit(&mut st, &mut a);
            st.focus = Some(NUMBER_FIELD);
            st.buf.clear();
        }
        if self.clicked && st.focus.is_some() {
            commit(&mut st, &mut a);
        }

        // Bomb fuze type (`cFuzeType`), with Bomb Fuzes and a loadout whose bombs list fuzes.
        let fresh = st
            .fuzes
            .as_ref()
            .is_some_and(|(air, w, _)| *air == st.air && *w == st.weapon);
        if !fresh {
            let types = self.fuze_types(&st);
            st.fuzes = Some((st.air.clone(), st.weapon, types));
        }
        let fuze_types = st.fuzes.as_ref().map(|f| f.2.clone()).unwrap_or_default();
        let fuzes_on = show_conv
            && !fuze_types.is_empty()
            && self.difficulty.has(crate::difficulty::Flag::BombFuzes);
        let fuze_items: Vec<String> = fuze_types
            .iter()
            .map(|t| self.s(&format!("arming.FuzeType_{t}"), &format!("Fuze type {t}")))
            .collect();
        let fuze_sel = fuze_types
            .iter()
            .position(|&t| t == a.fuze_type)
            .unwrap_or(0);
        let (fzx, fzy) = at(822.0, 484.0);
        if fuzes_on {
            let t = self.s("neta.BombFuze", "Bomb Fuze");
            let (lx, ly) = at(659.0, 484.0);
            self.label(lx, ly, x1024(160.0), 2.0 * lh, 2, &format!("{t} "), gray);
            self.combo(10, fzx, fzy, x1024(170.0), fh, &fuze_items[fuze_sel]);
        }

        // Fuel.
        let t = self.s("neta.FuelQuantity", "Fuel Quantity");
        let (lx, ly) = at(607.0, 590.0);
        self.label(lx, ly, x1024(212.0), 2.0 * lh, 2, &format!("{t} "), gray);
        let fuels: Vec<String> = (1..=10).map(|i| (i * 10).to_string()).collect();
        let (ffx, ffy) = at(822.0, 594.0);
        if st.can_change {
            self.combo(1, ffx, ffy, x1024(80.0), fh, &fuels[st.fuel]);
        } else {
            self.bevel("combo_down", ffx, ffy, x1024(80.0), fh);
            self.hud.text_sized(
                ffx + 6.0,
                ffy + (fh - lh) * 0.5,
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
            let q = st.qmb.as_ref();
            let (x, y, wd, items, sel) = match slot {
                0 => (wx, wy, x1024(582.0), st.shown.clone(), st.weapon),
                2 => (sx, sy, sw, skin_items.clone(), st.skin),
                7 => (pfx, pfy, x1024(364.0), face_items.clone(), face),
                8 => (nax, nay, x1024(364.0), art_items.clone(), art),
                3 => (cxx, cyy, cw, q_countries.clone(), q_sel.0),
                4 => (rx, ry, cw, q_regs.clone(), q_sel.1),
                9 => (sqx, sqy, x1024(64.0), squadrons.clone(), squadron),
                5 => (
                    fx,
                    fy,
                    x1024(if st.df.is_some() { 368.0 } else { 298.0 }),
                    q_planes.clone(),
                    q.map_or(st.df.as_ref().map_or(0, |d| d.plane), |q| q.plane),
                ),
                6 => (nx, ny, x1024(60.0), q_nums.clone(), q.map_or(0, |q| q.cur)),
                10 => (fzx, fzy, x1024(170.0), fuze_items.clone(), fuze_sel),
                _ => (ffx, ffy, x1024(200.0), fuels.clone(), st.fuel),
            };
            match self.combo_list(x, y, fh, wd, &items, &[], sel, click, 14, h) {
                Some(i) if slot == 10 => {
                    if let Some(&t) = fuze_types.get(i) {
                        a.fuze_type = t;
                    }
                    self.combo_open = None;
                }
                Some(i) if slot == 7 || slot == 8 => {
                    // The pilot's own choices (`UserCfg.netPilot`, `setNoseart`).
                    let dir = crate::pilots::pilot_dir();
                    if let Some(l) = st.looks.as_mut() {
                        if slot == 7 {
                            l.face = i;
                            let f = i.checked_sub(1).and_then(|k| l.faces.get(k));
                            crate::faces::chosen::set_face(&dir, f.map(|s| s.as_str()));
                        } else {
                            l.art = i;
                            let f = i.checked_sub(1).and_then(|k| l.arts.get(k));
                            crate::faces::chosen::set_nose_art(
                                &dir,
                                &st.air,
                                f.map(|s| s.as_str()),
                            );
                        }
                    }
                    self.combo_open = None;
                }
                Some(i) if slot == 2 => {
                    st.skin = i;
                    let file = i.checked_sub(1).and_then(|k| st.skins.get(k)).cloned();
                    let own = st.qmb.as_ref().is_none_or(|q| q.own());
                    if let Some(q) = &mut st.qmb {
                        q.wing.skin[q.cur] = file.clone();
                    }
                    // The player's own aircraft: the pilot's choice for the type (`toUserCfg`).
                    if own {
                        crate::skins::choose(&crate::pilots::pilot_dir(), &st.air, file.as_deref());
                    }
                    self.combo_open = None;
                }
                Some(i) if slot == 5 && st.df.is_some() => {
                    // State 2: another of the born place's aircraft, with the pilot's loadout
                    // for it.
                    self.combo_open = None;
                    let d = st.df.as_mut().unwrap();
                    d.plane = i;
                    let born = d.born;
                    let (key, class, shown) = d.planes[i].clone();
                    let (loadouts, names, contents, skins) = self.arm_plane(&key, &class);
                    let dir = crate::pilots::pilot_dir();
                    st.weapon = crate::arming::net::loadout(&dir, &key)
                        .and_then(|l| loadouts.iter().position(|x| *x == l))
                        .unwrap_or(0);
                    st.skin = crate::skins::chosen(&dir, &key)
                        .and_then(|c| skins.iter().position(|s| *s == c))
                        .map_or(0, |k| k + 1);
                    st.plane = shown;
                    st.air = key.clone();
                    st.loadouts = loadouts;
                    st.shown = names;
                    st.contents = contents;
                    st.skins = skins;
                    st.looks = None;
                    if let Some(df) = self.net_df.as_mut() {
                        df.air = Some((born, key));
                    }
                }
                Some(i) if (slot == 3 || slot == 4 || slot == 9) && st.df.is_some() => {
                    // State 2: the pilot's regiment and squadron (`UserCfg.netRegiment`).
                    self.combo_open = None;
                    let dir = crate::pilots::pilot_dir();
                    let d = st.df.as_mut().unwrap();
                    match slot {
                        3 => {
                            d.country = i;
                            d.regiment = 0;
                        }
                        4 => d.regiment = i,
                        _ => {
                            d.squadron = i as u32;
                            crate::arming::net::set_squadron(&dir, d.squadron);
                        }
                    }
                    if let Some(r) = d.regs.get(d.country).and_then(|l| l.get(d.regiment)) {
                        crate::arming::net::set_regiment(&dir, &r.0);
                    }
                    st.looks = None;
                }
                Some(i) if (3..=6).contains(&slot) => {
                    self.combo_open = None;
                    let Some(mut q) = st.qmb.take() else {
                        return;
                    };
                    match slot {
                        3 => {
                            q.country = i;
                            q.regiment = 0;
                            q.wing.regiment = q.regs[i].first().map(|r| r.0.clone());
                        }
                        4 => {
                            q.regiment = i;
                            q.wing.regiment = q.regs[q.country].get(i).map(|r| r.0.clone());
                        }
                        5 => {
                            q.plane = i;
                            let (key, class, shown) = q.planes[i].clone();
                            let (loadouts, names, contents, skins) = self.arm_plane(&key, &class);
                            q.wing.plane = key.clone();
                            q.wing.weapon = loadouts.first().cloned().unwrap_or_default();
                            q.wing.skin = Default::default();
                            st.plane = shown;
                            st.air = key;
                            st.loadouts = loadouts;
                            st.shown = names;
                            st.contents = contents;
                            st.skins = skins;
                            st.weapon = 0;
                            st.skin = 0;
                        }
                        _ => {
                            q.cur = i;
                            st.skin = q.wing.skin[i]
                                .as_ref()
                                .and_then(|c| st.skins.iter().position(|s| s == c))
                                .map_or(0, |k| k + 1);
                        }
                    }
                    st.qmb = Some(q);
                    st.looks = None;
                }
                Some(i) => {
                    if slot == 0 {
                        st.weapon = i;
                        let l = st.loadouts[i].clone();
                        match &mut st.qmb {
                            Some(q) => q.wing.weapon = l,
                            None => st.text = set_key(&st.text, &st.wing, "weapons", &l),
                        }
                    } else {
                        st.fuel = i;
                        let v = (i + 1) * 10;
                        match &mut st.qmb {
                            Some(q) => q.wing.fuel = v as u32,
                            None => st.text = set_key(&st.text, &st.wing, "Fuel", &v.to_string()),
                        }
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
            // State 3: the pilot's own loadout for the type and fuel.
            if st.net {
                let dir = crate::pilots::pilot_dir();
                if let Some(l) = st.loadouts.get(st.weapon) {
                    crate::arming::net::set_loadout(&dir, &st.air, l);
                }
                crate::arming::net::set_fuel(&dir, (st.fuel as u32 + 1) * 10);
                self.screen = st.back;
                return;
            }
            // State 4: the flight takes the choices (`fromAirArming`).
            if let Some(q) = st.qmb.take() {
                if let Some(s) = self.qmb.setup.as_mut() {
                    s.wings[q.flight] = q.wing;
                }
                self.screen = st.back;
                return;
            }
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
