//! The Quick Mission Builder (`docs/behavior/menus.md`, "Quick Mission Builder"): the runtime's
//! `GUIQuick` choices and how it turns a `Missions/Quick` template into the mission flown.

use std::path::Path;

/// Target kinds, as they appear in template names.
pub const TARGETS: [&str; 5] = ["None", "Armor", "Bridge", "Airbase", "Scramble"];
/// The level suffixes of the `None` target (`=`, `+`, `-`).
pub const LEVELS: [&str; 3] = ["N", "A", "D"];
pub const ALTITUDES: [u32; 20] = [
    100, 150, 200, 250, 300, 400, 500, 750, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 7000, 7500,
    8000, 9000, 10000,
];
pub const DIFFS: [u32; 8] = [0, 100, 250, 500, 750, 1000, 2000, 3000];
pub const CLOUDS: [u32; 11] = [
    500, 750, 1000, 1250, 1500, 1750, 2000, 2250, 2500, 2750, 3000,
];

/// One of the 16 flights.
#[derive(Clone, Debug, PartialEq)]
pub struct Wing {
    pub planes: u32,
    pub skill: u8,
    /// The `air.ini` key of the aircraft.
    pub plane: String,
    /// The loadout (weapon set name).
    pub weapon: String,
    /// The arming screen's choices (`ItemWing`): fuel %, the regiment the flight flies for
    /// (`None`: the template's), and per aircraft the skin, nose art and pilot files (`None`:
    /// default) and whether it shows its number.
    pub fuel: u32,
    pub regiment: Option<String>,
    pub skin: [Option<String>; 4],
    pub noseart: [Option<String>; 4],
    pub pilot: [Option<String>; 4],
    pub number_on: [bool; 4],
}

impl Wing {
    pub fn new(planes: u32, plane: &str) -> Wing {
        Wing {
            planes,
            skill: 1,
            plane: plane.to_owned(),
            weapon: "default".into(),
            fuel: 100,
            regiment: None,
            skin: Default::default(),
            noseart: Default::default(),
            pilot: Default::default(),
            number_on: [true; 4],
        }
    }
}

/// Everything the builder's two pages set.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The player flies for the Allies (red).
    pub red: bool,
    pub map: String,
    pub target: usize,
    pub level: usize,
    pub defence: usize,
    pub altitude: usize,
    pub situation: usize,
    pub diff: usize,
    pub hour: u32,
    pub mins: u32,
    pub weather: usize,
    pub cloud: usize,
    pub pos_in_flight: usize,
    pub wings: Vec<Wing>,
}

impl Setup {
    /// `setDefaultValues`, with every flight on `plane` / `ai_plane` and its first loadout.
    pub fn new(plane: &str, ai_plane: &str) -> Self {
        Setup {
            red: true,
            map: String::new(),
            target: 0,
            level: 0,
            defence: 1,
            altitude: 8,
            situation: 0,
            diff: 0,
            hour: 12,
            mins: 0,
            weather: 0,
            cloud: 6,
            pos_in_flight: 0,
            wings: (0..16)
                .map(|i| Wing::new(u32::from(i == 0), if i == 0 { plane } else { ai_plane }))
                .collect(),
        }
    }
}

/// An `air.ini` entry the builder offers.
#[derive(Clone, Debug)]
pub struct Air {
    pub key: String,
    pub class: String,
    /// The side it flies for: 1 red (Allies), 2 blue (Axis), from the column after the class.
    pub army: u8,
    /// Its default regiment's country (`r01`, `g01`, `usa01`, …), the column before the
    /// season; empty when not given.
    pub country: String,
}

/// `air.ini` entries in file order, without those marked `NOQUICK`.
/// A custom plane list (`Missions/Quick/QMBair_<n>.ini`, `fillArrayPlanes`): the keys of all
/// its sections that `air` offers, in the file's order. `None` when the file's first section
/// names no aircraft of `air.ini` (`checkCustomAirIni`).
pub fn custom_list(f: &il2_formats::SectFile, air: &[Air]) -> Option<Vec<String>> {
    let known = |k: &str| air.iter().any(|a| a.key == k);
    if !f
        .sections
        .first()?
        .entries
        .iter()
        .any(|(k, _)| known(k.trim()))
    {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for s in &f.sections {
        for (k, _) in &s.entries {
            let k = k.trim();
            if known(k) && !out.iter().any(|o| o == k) {
                out.push(k.to_owned());
            }
        }
    }
    Some(out)
}

pub fn air_list(air_ini: &il2_formats::SectFile) -> Vec<Air> {
    let mut out = Vec::new();
    for s in &air_ini.sections {
        for (key, v) in &s.entries {
            let mut t = v.split_whitespace();
            let Some(class) = t.next() else { continue };
            let rest: Vec<&str> = t.collect();
            if rest.contains(&"NOQUICK") {
                continue;
            }
            out.push(Air {
                key: key.clone(),
                class: class.to_owned(),
                army: rest.first().and_then(|a| a.parse().ok()).unwrap_or(0),
                country: rest
                    .len()
                    .checked_sub(2)
                    .filter(|&i| i > 0)
                    .map(|i| rest[i])
                    .filter(|c| c.parse::<f64>().is_err() && *c != "NOINFO")
                    .unwrap_or("")
                    .to_owned(),
            });
        }
    }
    out
}

/// Countries whose aircraft historically met those of `country` (by default regiment), so that
/// a dogfight pairs aircraft of the same theatre where it can.
fn foes(country: &str) -> &'static [&'static str] {
    match country {
        "r01" | "pl01" => &["g01", "i01", "ro01", "h01"],
        "g01" | "ro01" | "h01" => &["r01", "usa01", "gb01", "pl01"],
        "i01" => &["gb01", "usa01", "r01"],
        "usa01" | "gb01" | "du01" | "1830sq" | "f01" => &["g01", "i01", "ja01"],
        "ja01" => &["usa01", "gb01", "du01", "1830sq"],
        _ => &[],
    }
}

/// The one-on-one dogfight's start (OpenIL2): the `enemy` flight starts `dist` metres ahead of
/// the `player` flight's start along its first leg (300 m to the right, at the player's height)
/// and heads back at it.
pub fn duel_start(
    doc: &mut il2_formats::mission_doc::MissionDoc,
    player: &str,
    enemy: &str,
    dist: f64,
) {
    let Some(pw) = doc.wings.iter().find(|w| w.name == player) else {
        return;
    };
    let (Some(a), Some(b)) = (pw.way.first(), pw.way.get(1)) else {
        return;
    };
    let (x0, y0, z) = (a.x, a.y, a.z);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    // Right of the heading (x east, y north).
    let (rx, ry) = (uy, -ux);
    let Some(ew) = doc.wings.iter_mut().find(|w| w.name == enemy) else {
        return;
    };
    let start = (x0 + ux * dist + rx * 300.0, y0 + uy * dist + ry * 300.0);
    let past = (x0 - ux * 4000.0 + rx * 300.0, y0 - uy * 4000.0 + ry * 300.0);
    for (i, (x, y)) in [start, past].into_iter().enumerate() {
        if let Some(w) = ew.way.get_mut(i).filter(|w| w.base() != "LANDING") {
            w.x = x;
            w.y = y;
            w.z = z;
        } else if let Some(model) = ew.way.first().cloned() {
            let mut w = model;
            w.kind = "NORMFLY".into();
            (w.x, w.y, w.z) = (x, y, z);
            ew.way.insert(i, w);
        }
    }
}

/// The opponent for a one-on-one dogfight (OpenIL2): a dogfighter of the other side, from a
/// country the player's aircraft met historically where there is one, the one whose service year
/// is nearest (the first in list order on a tie). `info` tells of a class whether it is a
/// dogfighter (a fighter, not a fighter-bomber or heavy fighter) and its first year of service.
pub fn dogfight_enemy(
    air: &[Air],
    player: &str,
    info: &dyn Fn(&str) -> Option<(bool, f64)>,
) -> Option<String> {
    let me = air.iter().find(|a| a.key == player)?;
    let year = info(&me.class).map_or(1943.0, |i| i.1);
    let other = if me.army == 2 { 1 } else { 2 };
    let theatre = foes(&me.country);
    let mut best: Option<(&Air, (bool, f64))> = None;
    for a in air.iter().filter(|a| a.army == other) {
        let Some((true, y)) = info(&a.class) else {
            continue;
        };
        // Off-theatre opponents only when no historical one is left.
        let key = (!theatre.contains(&a.country.as_str()), (y - year).abs());
        if best.is_none_or(|(_, b)| key.0 < b.0 || (key.0 == b.0 && key.1 < b.1)) {
            best = Some((a, key));
        }
    }
    best.map(|(a, _)| a.key.clone())
}

fn army(red: bool) -> &'static str {
    if red {
        "Red"
    } else {
        "Blue"
    }
}

fn files(root: &Path, map: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join("Missions/Quick").join(map))
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The templates of `map` whose names start with `prefix` (`getAvailableMissionsS`).
pub fn templates(root: &Path, map: &str, prefix: &str) -> Vec<String> {
    files(root, map)
        .into_iter()
        .filter(|f| f.starts_with(prefix) && f.ends_with(".mis"))
        .collect()
}

/// The maps with a template for the side.
pub fn maps(root: &Path, red: bool) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join("Missions/Quick"))
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.retain(|m| !templates(root, m, &format!("{m}{}", army(red))).is_empty());
    v
}

/// The template name prefix of a setup.
pub fn prefix(s: &Setup) -> String {
    let mut p = format!("{}{}{}", s.map, army(s.red), TARGETS[s.target]);
    if s.target == 0 {
        p += LEVELS[s.level];
    }
    p
}

/// Which targets, and which levels of `None`, have templates.
pub fn available(root: &Path, map: &str, red: bool) -> ([bool; 5], [bool; 3]) {
    let base = format!("{map}{}", army(red));
    let t =
        std::array::from_fn(|i| !templates(root, map, &format!("{base}{}", TARGETS[i])).is_empty());
    let l = std::array::from_fn(|i| {
        !templates(root, map, &format!("{base}None{}", LEVELS[i])).is_empty()
    });
    (t, l)
}

/// A mission file as `SectFile` keeps it: sections in order, each with its trimmed lines.
pub struct Mis {
    pub sections: Vec<(String, Vec<String>)>,
}

impl Mis {
    pub fn parse(text: &str) -> Mis {
        let mut sections: Vec<(String, Vec<String>)> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                sections.push((t[1..t.len() - 1].to_owned(), Vec::new()));
            } else if !t.is_empty() {
                if let Some(s) = sections.last_mut() {
                    s.1.push(t.to_owned());
                }
            }
        }
        Mis { sections }
    }

    pub fn write(&self) -> String {
        let mut out = String::new();
        for (name, lines) in &self.sections {
            out += &format!("[{name}]\n");
            for l in lines {
                out += &format!("  {l}\n");
            }
        }
        out
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.0 == name)
    }

    pub fn lines(&self, name: &str) -> &[String] {
        self.index(name)
            .map(|i| self.sections[i].1.as_slice())
            .unwrap_or_default()
    }

    fn lines_mut(&mut self, name: &str) -> &mut Vec<String> {
        let i = self.index(name).unwrap_or_else(|| {
            self.sections.push((name.to_owned(), Vec::new()));
            self.sections.len() - 1
        });
        &mut self.sections[i].1
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.lines(section).iter().find_map(|l| {
            let (k, v) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            (k == key).then(|| v.trim())
        })
    }

    /// `SectFile.set`: replaces the key's line, or adds one.
    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let line = format!("{key} {value}");
        let lines = self.lines_mut(section);
        match lines
            .iter()
            .position(|l| l.split_whitespace().next() == Some(key))
        {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }

    fn remove(&mut self, name: &str) {
        self.sections.retain(|s| s.0 != name);
    }

    fn rename(&mut self, from: &str, to: &str) {
        if let Some(i) = self.index(from) {
            self.sections[i].0 = to.to_owned();
        }
    }
}

/// The old builder's map numbers (saves of eight flights).
const OLD_MAPS: [&str; 11] = [
    "Okinawa",
    "CoralSeaOnline",
    "Net8Islands",
    "Smolensk",
    "Moscow",
    "Crimea",
    "Kuban",
    "Bessarabia",
    "MTO",
    "Slovakia_winter",
    "Slovakia_summer",
];

/// `(name=value,…)` as `SectFile.set` writes an object's fields, split at the top-level
/// commas (arrays are `[n,a,b,…]`).
fn fields(v: &str) -> Vec<(&str, &str)> {
    let v = v.trim();
    let v = v
        .strip_prefix('(')
        .and_then(|v| v.strip_suffix(')'))
        .unwrap_or(v);
    let mut out = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (i, c) in v.char_indices().chain(std::iter::once((v.len(), ','))) {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                if let Some((k, x)) = v[start..i].split_once('=') {
                    out.push((k.trim(), x.trim()));
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

/// An array field, `[4,a,b,c,d]`: its entries.
fn array(v: &str) -> Vec<&str> {
    let v = v.trim_start_matches('[').trim_end_matches(']');
    v.split(',').skip(1).collect()
}

fn nearest(list: &[u32], v: &str) -> Option<usize> {
    let v: f64 = v.trim().parse().ok()?;
    (0..list.len()).min_by(|&a, &b| {
        (list[a] as f64 - v)
            .abs()
            .total_cmp(&(list[b] as f64 - v).abs())
    })
}

impl Setup {
    /// The builder's saved state (`GUIQuick.save`, a `.quick` file of `quicks/`): `[states]`
    /// with `head` and `wing0`…`wing15`, each the fields of the original's objects in name order.
    pub fn to_quick(&self) -> String {
        let mut out = String::from("[states]\n");
        out += &format!(
            "  head (altitude={},cldheight={},defence={},map={},noneTARGET={},our={},pos={},posInFlight={},scramble={},situation={},target={},timeH={},timeM={},weather={})\n",
            ALTITUDES[self.altitude.min(ALTITUDES.len() - 1)],
            CLOUDS[self.cloud.min(CLOUDS.len() - 1)],
            self.defence,
            self.map,
            self.level,
            self.red,
            DIFFS[self.diff.min(DIFFS.len() - 1)],
            self.pos_in_flight,
            self.target == 4,
            self.situation,
            self.target,
            self.hour,
            self.mins,
            self.weather,
        );
        let arr = |v: &[Option<String>; 4]| {
            format!(
                "[4,{}]",
                v.iter()
                    .map(|x| x.as_deref().unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        };
        for (i, w) in self.wings.iter().enumerate() {
            out += &format!(
                "  wing{i} (fuel={},noseart={},numberOn=[4,{}],pilot={},plane={},planes={},regiment={},skill={},skin={},weapon={})\n",
                w.fuel,
                arr(&w.noseart),
                w.number_on.map(|b| b.to_string()).join(","),
                arr(&w.pilot),
                w.plane,
                w.planes,
                w.regiment.as_deref().unwrap_or(""),
                w.skill,
                arr(&w.skin),
                w.weapon,
            );
        }
        out
    }

    /// Reads a `.quick` file over `self` (`GUIQuick.load`). Saves of the old eight-flight
    /// builder fill flights 0–3 and 8–11 and give the map by number. `None` when it has no
    /// `head`.
    pub fn load_quick(&mut self, text: &str) -> Option<()> {
        let m = Mis::parse(text);
        let head = fields(m.get("states", "head")?);
        let old = m.get("states", "wing8").is_none();
        for (k, v) in head {
            let num = || v.parse::<usize>().ok();
            match k {
                "altitude" => self.altitude = nearest(&ALTITUDES, v).unwrap_or(self.altitude),
                "cldheight" => self.cloud = nearest(&CLOUDS, v).unwrap_or(self.cloud),
                "pos" => self.diff = nearest(&DIFFS, v).unwrap_or(self.diff),
                "defence" => self.defence = num().unwrap_or(self.defence).min(1),
                "map" => {
                    self.map = match (old, v.parse::<usize>()) {
                        (true, Ok(n)) => OLD_MAPS.get(n).copied().unwrap_or(v).to_owned(),
                        _ => v.to_owned(),
                    }
                }
                "noneTARGET" => self.level = num().unwrap_or(0).min(2),
                "our" => self.red = v == "true",
                "posInFlight" => self.pos_in_flight = num().unwrap_or(0).min(3),
                "situation" => self.situation = num().unwrap_or(0).min(2),
                "target" => self.target = num().unwrap_or(0).min(4),
                "timeH" => self.hour = v.parse().unwrap_or(12).min(23),
                "timeM" => self.mins = v.parse().unwrap_or(0).min(3),
                "weather" => self.weather = num().unwrap_or(0).min(6),
                _ => {}
            }
        }
        let n = if old { 8 } else { 16 };
        for i in 0..n {
            let Some(v) = m.get("states", &format!("wing{i}")) else {
                continue;
            };
            let at = if old && i > 3 { i + 4 } else { i };
            let w = &mut self.wings[at];
            let opt = |x: &str| (!x.is_empty() && x != "null").then(|| x.to_owned());
            for (k, v) in fields(v) {
                match k {
                    "fuel" => w.fuel = v.parse().unwrap_or(100),
                    "plane" => w.plane = v.to_owned(),
                    "planes" => w.planes = v.parse().unwrap_or(0).min(4),
                    "regiment" => w.regiment = opt(v),
                    "skill" => w.skill = v.parse().unwrap_or(1).min(3),
                    "weapon" => w.weapon = v.to_owned(),
                    "skin" | "noseart" | "pilot" => {
                        let a = array(v);
                        let dst = match k {
                            "skin" => &mut w.skin,
                            "noseart" => &mut w.noseart,
                            _ => &mut w.pilot,
                        };
                        for (j, d) in dst.iter_mut().enumerate() {
                            *d = a.get(j).and_then(|x| opt(x));
                        }
                    }
                    "numberOn" => {
                        let a = array(v);
                        for (j, d) in w.number_on.iter_mut().enumerate() {
                            *d = a.get(j).is_none_or(|x| *x != "false");
                        }
                    }
                    _ => {}
                }
            }
        }
        // The player's flight has at least one aircraft.
        self.wings[0].planes = self.wings[0].planes.max(1);
        Some(())
    }
}

/// What the builder needs to know of a flight's aircraft.
pub struct WingAir {
    pub class: String,
    /// `[Params] Vmin` and `VmaxH` of its flight model, km/h (200 and 500 without one).
    pub vmin: f64,
    pub vmax: f64,
    pub transport: bool,
}

/// Java's `Float.toString` for the values a waypoint speed takes.
fn jfloat(v: f32) -> String {
    let s = format!("{v}");
    if s.contains(['.', 'e', 'E']) {
        s
    } else {
        format!("{s}.0")
    }
}

/// `startQuickMission`: the template rewritten for the setup. `air` gives each flight with
/// aircraft its class data. `aaa` says whether a ground class is an anti-aircraft gun (`None`
/// when the class is unknown: the runtime then drops the object).
pub fn build(
    template: &str,
    s: &Setup,
    air: &[Option<WingAir>],
    aaa: &dyn Fn(&str) -> Option<bool>,
) -> Result<String, String> {
    let mut m = Mis::parse(template);
    let (r01, g01) = if m.index("r0100").is_some() {
        ("r01", "g01")
    } else {
        ("usa01", "ja01")
    };
    m.set("MAIN", "TIME", &format!("{:02}.{}", s.hour, s.mins * 25));
    m.set("MAIN", "playerNum", &s.pos_in_flight.to_string());
    for (reg, side) in [(r01, "Red"), (g01, "Blue")] {
        for i in 0..8 {
            let w = format!("{reg}{}{}", if i < 4 { 0 } else { 1 }, i % 4);
            if !m.lines("Wing").contains(&w) {
                return Err(format!("Section {side} {w} not found"));
            }
        }
    }
    m.set("MAIN", "CloudType", &s.weather.to_string());
    m.set("MAIN", "CloudHeight", &CLOUDS[s.cloud].to_string());
    let (ours, theirs) = if s.red { (r01, g01) } else { (g01, r01) };
    // `var33`: the names the runtime matches waypoint targets against (only 0–3 are right).
    let names: Vec<String> = (0..16)
        .map(|i| {
            if i < 8 {
                format!("{ours}{}{i}", if i < 4 { 0 } else { 1 })
            } else {
                format!("{theirs}{}{i}", if i < 12 { 0 } else { 1 })
            }
        })
        .collect();
    let mut wing_names: Vec<Option<String>> = Vec::new();
    for (i, w) in s.wings.iter().enumerate() {
        let reg = if i < 8 { ours } else { theirs };
        let name = format!("{reg}{}{}", if i % 8 < 4 { 0 } else { 1 }, i % 4);
        let a = air.get(i).and_then(|a| a.as_ref());
        if w.planes == 0 || a.is_none() {
            m.lines_mut("Wing").retain(|l| *l != name);
            m.remove(&name);
            m.remove(&format!("{name}_Way"));
            wing_names.push(None);
            continue;
        }
        let a = a.unwrap();
        // A regiment of the flight's own: the wing and its route take its name.
        let name = match &w.regiment {
            Some(r) => {
                let new = format!("{r}{}{}", if i % 8 < 4 { 0 } else { 1 }, i % 4);
                let wl = m.lines_mut("Wing");
                wl.retain(|l| *l != name);
                wl.push(new.clone());
                m.rename(&format!("{name}_Way"), &format!("{new}_Way"));
                m.rename(&name, &new);
                new
            }
            None => name,
        };
        let lines = m.lines_mut(&name);
        lines.clear();
        lines.push(format!("Planes {}", w.planes));
        lines.push(format!("Skill {}", w.skill));
        lines.push(format!("Class {}", a.class));
        lines.push(format!("Fuel {}", w.fuel));
        lines.push(format!("weapons {}", w.weapon));
        for k in 0..(w.planes as usize).min(4) {
            for (key, v) in [
                ("skin", &w.skin[k]),
                ("noseart", &w.noseart[k]),
                ("pilot", &w.pilot[k]),
            ] {
                if let Some(v) = v {
                    lines.push(format!("{key}{k} {v}"));
                }
            }
            if !w.number_on[k] {
                lines.push(format!("numberOn{k} 0"));
            }
        }
        wing_names.push(Some(name));
    }
    let player = wing_names[0].clone().unwrap_or_else(|| names[0].clone());
    m.set("MAIN", "player", &player);
    for (i, name) in wing_names.iter().enumerate() {
        let (Some(name), Some(Some(a))) = (name, air.get(i)) else {
            continue;
        };
        let way = format!("{name}_Way");
        let lines = m.lines(&way).to_vec();
        let mut out = Vec::new();
        for l in lines {
            let t: Vec<&str> = l.split_whitespace().collect();
            let tok = |k: usize| t.get(k).copied().unwrap_or("");
            if tok(0).starts_with("TRIGGERS") {
                out.push(format!(
                    "{} {} {} {} {}",
                    tok(0),
                    tok(1),
                    tok(2),
                    tok(3),
                    tok(4)
                ));
                continue;
            }
            let mut alt = ALTITUDES[s.altitude].to_string();
            if s.situation != 0 {
                let base = ALTITUDES[s.altitude];
                let up = (s.situation == 1 && i <= 7) || (s.situation == 2 && i > 7);
                alt = (base + if up { DIFFS[s.diff] } else { 0 }).to_string();
            }
            let avg = (a.vmin + a.vmax) / 2.0;
            let mut speed = t
                .get(4)
                .and_then(|v| v.parse::<f64>().ok())
                .map_or(avg, |v| v.clamp(a.vmin, a.vmax)) as f32;
            if tok(0).starts_with("TAKEOFF") || tok(0).starts_with("LANDING") {
                alt = "0".into();
                speed = 0.0;
            }
            let mut target = t.get(5).map(|v| v.to_string());
            let extra = t.get(6);
            if a.transport {
                target = None;
            }
            if let Some(tg) = target.clone() {
                if let Some(k) = (0..8).find(|&k| names[k] == tg) {
                    target = wing_names[k].clone();
                }
            }
            let head = format!("{} {} {} {alt} {}", tok(0), tok(1), tok(2), jfloat(speed));
            out.push(match (target, extra) {
                (Some(tg), Some(x)) => format!("{head} {tg} {x}"),
                (Some(tg), None) => format!("{head} {tg}"),
                _ => head,
            });
        }
        *m.lines_mut(&way) = out;
    }
    if s.defence == 0 {
        let our_army = if s.red { 1 } else { 2 };
        for named in [false, true] {
            let sec = if named { "NStationary" } else { "Stationary" };
            if m.index(sec).is_none() {
                continue;
            }
            let old = m.lines(sec).to_vec();
            let mut out = Vec::new();
            for l in old {
                let t: Vec<&str> = l.split_whitespace().collect();
                let skip = usize::from(named);
                let class = t.get(skip).copied().unwrap_or("");
                let side: i32 = t.get(skip + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                if side == 0 || side == our_army {
                    out.push(l);
                    continue;
                }
                match aaa(class) {
                    Some(false) if class.starts_with("ships.") => {
                        let tok = |k: usize| t.get(skip + 1 + k).copied().unwrap_or("");
                        let body = format!(
                            "{class} {} {} {} {} {} 5940 {}",
                            tok(0),
                            tok(1),
                            tok(2),
                            tok(3),
                            tok(4),
                            tok(6)
                        );
                        out.push(if named {
                            format!("{} {body}", t[0])
                        } else {
                            body
                        });
                    }
                    Some(false) => out.push(l),
                    _ => {}
                }
            }
            // `sectionRename` + `sectionAdd`: the rewritten section moves to the end.
            m.remove(sec);
            m.sections.push((sec.to_owned(), out));
        }
        if m.index("Chiefs").is_some() {
            let old = m.lines("Chiefs").to_vec();
            let mut out = Vec::new();
            for l in old {
                let t: Vec<&str> = l.split_whitespace().collect();
                let tok = |k: usize| t.get(k).copied().unwrap_or("");
                if !tok(1).starts_with("Ships.") {
                    out.push(l);
                    continue;
                }
                let side: i32 = tok(2).parse().unwrap_or(0);
                if side == 0 || side == our_army {
                    out.push(l);
                } else {
                    out.push(format!("{} {} {side} 5940 {}", tok(0), tok(1), tok(4)));
                }
            }
            m.remove("Chiefs");
            m.sections.push(("Chiefs".into(), out));
        }
    }
    Ok(m.write())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_plane_list() {
        let air = air_list(&il2_formats::SectFile::parse(
            b"[AIR]\nA air.A 1\nB air.B 2\nC air.C 1 NOQUICK\nD air.D 2\n",
        ));
        let f = il2_formats::SectFile::parse(b"[Red]\nD\nX\nA\n[Blue]\nB\nA\nC\n");
        assert_eq!(
            custom_list(&f, &air),
            Some(vec!["D".to_owned(), "A".into(), "B".into()])
        );
        let none = il2_formats::SectFile::parse(b"[Red]\nX\n[Blue]\nA\n");
        assert_eq!(custom_list(&none, &air), None);
    }

    #[test]
    fn quick_file_round_trip() {
        let mut s = Setup::new("P-51D", "Bf-109G-6");
        s.map = "Smolensk".into();
        s.red = false;
        s.target = 3;
        s.altitude = 12;
        s.diff = 5;
        s.cloud = 4;
        s.hour = 7;
        s.mins = 2;
        s.wings[0].planes = 3;
        s.wings[0].skin[1] = Some("Mine.bmp".into());
        s.wings[0].number_on[2] = false;
        s.wings[9].regiment = Some("UM_NN".into());
        s.wings[9].fuel = 50;
        let text = s.to_quick();
        let mut t = Setup::new("x", "y");
        t.load_quick(&text).unwrap();
        assert_eq!(t.to_quick(), text);
        assert_eq!(t.wings[0].skin[1].as_deref(), Some("Mine.bmp"));
        assert!(!t.wings[0].number_on[2] && t.wings[0].number_on[1]);
        assert_eq!((t.altitude, t.diff, t.cloud), (12, 5, 4));
        // The old builder's eight flights, the map by number.
        let old = "[states]\n  head (altitude=1000,map=3,our=true,target=0)\n  wing0 (plane=A,planes=2,skill=3)\n  wing4 (plane=B,planes=4,weapon=x,numberOn=[4,true,false,true,true])\n";
        let mut u = Setup::new("x", "y");
        u.load_quick(old).unwrap();
        assert_eq!(u.map, "Smolensk");
        assert_eq!(
            (
                u.wings[0].plane.as_str(),
                u.wings[0].planes,
                u.wings[0].skill
            ),
            ("A", 2, 3)
        );
        assert_eq!((u.wings[8].plane.as_str(), u.wings[8].planes), ("B", 4));
        assert!(!u.wings[8].number_on[1]);
    }

    #[test]
    fn duel_starts_ahead_of_the_player() {
        let text = "[MAIN]\n  MAP x/load.ini\n  player r0100\n[Wing]\n  r0100\n  g0100\n\
            [r0100]\n  Planes 1\n  Class air.YAK_1\n[r0100_Way]\n  NORMFLY 1000.00 1000.00 2000.00 300.00 &0\n\
            NORMFLY 11000.00 1000.00 2000.00 300.00 &0\n[g0100]\n  Planes 1\n  Class air.BF_109G2\n\
            [g0100_Way]\n  NORMFLY 50000.00 50000.00 1500.00 300.00 &0\n  NORMFLY 60000.00 50000.00 1500.00 300.00 &0\n\
            LANDING 70000.00 50000.00 0.00 0.00 &0\n";
        let mut doc = il2_formats::mission_doc::MissionDoc::parse_str(text);
        duel_start(&mut doc, "r0100", "g0100", 3000.0);
        let e = &doc.wings.iter().find(|w| w.name == "g0100").unwrap().way;
        assert_eq!((e[0].x, e[0].y, e[0].z), (4000.0, 700.0, 2000.0));
        assert_eq!((e[1].x, e[1].y), (-3000.0, 700.0));
        assert_eq!(e[2].base(), "LANDING");
    }

    const TEMPLATE: &str = "[MAIN]\n  MAP Test/load.ini\n  TIME 9.0\n[Wing]\n  r0100\n  r0101\n  r0102\n  r0103\n  r0110\n  r0111\n  r0112\n  r0113\n  g0100\n  g0101\n  g0102\n  g0103\n  g0110\n  g0111\n  g0112\n  g0113\n[r0100]\n  Planes 2\n[r0100_Way]\n  NORMFLY 10.0 20.0 500.00 900.00 g0100 1\n  TAKEOFF 1 2 0 0\n[r0101]\n  Planes 1\n[r0101_Way]\n  NORMFLY 1 2 3 100 r0100 0\n[g0100]\n  Planes 1\n[g0100_Way]\n  GATTACK 5 6 7 250 r0101 2\n[Stationary]\n  vehicles.artillery.Artillery$Flak 2 1 1 0\n  vehicles.artillery.Artillery$Tank 2 1 1 0\n  ships.Ship$Boat 2 1 1 0 0 0 0 1\n  vehicles.artillery.Artillery$Flak 1 1 1 0\n[Chiefs]\n  0_Chief Ships.Destroyer 2 0 2 1\n  1_Chief Armor.Tanks 2\n";

    #[test]
    fn rewrites_flights_and_waypoints() {
        let mut s = Setup::new("p", "q");
        s.wings[0].planes = 2;
        s.wings[8].planes = 1;
        s.situation = 1;
        s.diff = 3;
        s.defence = 0;
        s.mins = 1;
        let fighter = || {
            Some(WingAir {
                class: "air.X".into(),
                vmin: 200.0,
                vmax: 600.0,
                transport: false,
            })
        };
        let mut air: Vec<Option<WingAir>> = (0..16).map(|_| None).collect();
        air[0] = fighter();
        air[8] = fighter();
        let aaa = |c: &str| Some(c.contains("Flak"));
        let out = build(TEMPLATE, &s, &air, &aaa).unwrap();
        let m = Mis::parse(&out);
        assert_eq!(m.get("MAIN", "TIME"), Some("12.25"));
        assert_eq!(m.get("MAIN", "player"), Some("r0100"));
        assert_eq!(m.lines("Wing"), ["r0100", "g0100"]);
        assert_eq!(
            m.lines("r0100"),
            [
                "Planes 2",
                "Skill 1",
                "Class air.X",
                "Fuel 100",
                "weapons default"
            ]
        );
        // Advantage: our flight 500 m higher; speed clamped; enemy target kept.
        assert_eq!(
            m.lines("r0100_Way"),
            ["NORMFLY 10.0 20.0 1500 600.0 g0100 1", "TAKEOFF 1 2 0 0.0"]
        );
        // The enemy's target (our flight 1) is gone with that flight.
        assert_eq!(m.lines("g0100_Way"), ["GATTACK 5 6 1000 250.0"]);
        assert_eq!(
            m.lines("Stationary"),
            [
                "vehicles.artillery.Artillery$Tank 2 1 1 0",
                "ships.Ship$Boat 2 1 1 0 0 5940 0",
                "vehicles.artillery.Artillery$Flak 1 1 1 0",
            ]
        );
        assert_eq!(
            m.lines("Chiefs"),
            ["0_Chief Ships.Destroyer 2 5940 2", "1_Chief Armor.Tanks 2"]
        );
    }

    #[test]
    fn dogfight_picks_a_fighter_of_the_other_side_and_year() {
        let air = |k: &str, army: u8| Air {
            key: k.into(),
            class: format!("air.{k}"),
            army,
            country: String::new(),
        };
        let list = vec![
            air("Yak9", 1),
            air("Spit", 1),
            air("Ju87", 2),
            air("Bf109E", 2),
            air("Bf109G", 2),
        ];
        let info = |c: &str| -> Option<(bool, f64)> {
            Some(match c {
                "air.Yak9" => (true, 1943.0),
                "air.Spit" => (true, 1941.0),
                "air.Ju87" => (false, 1943.0),
                "air.Bf109E" => (true, 1939.0),
                "air.Bf109G" => (true, 1942.5),
                _ => return None,
            })
        };
        assert_eq!(
            dogfight_enemy(&list, "Yak9", &info).as_deref(),
            Some("Bf109G")
        );
        assert_eq!(
            dogfight_enemy(&list, "Bf109E", &info).as_deref(),
            Some("Spit")
        );
        assert_eq!(dogfight_enemy(&list, "nope", &info), None);
    }

    /// With the install: real pairs come out as fighters of the other side.
    #[test]
    fn dogfight_pairs_from_the_install() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let c = il2_data::Classes::new(&vfs, &fms.keys);
        let ini =
            il2_formats::SectFile::parse(&vfs.read("com/maddox/il2/objects/air.ini").unwrap());
        let air = air_list(&ini);
        let info = |class: &str| {
            let full = format!("com.maddox.il2.objects.{class}");
            let year = match c.class_properties(&full).get("yearService") {
                Some(il2_data::anim::Value::Num(y)) => *y,
                _ => 1943.0,
            };
            let i = c.interfaces(class);
            let dogfighter =
                i.iter().any(|n| n == "TypeFighter") && !i.iter().any(|n| n == "TypeStormovik");
            Some((dogfighter, year))
        };
        for p in [
            "Yak-9U",
            "Bf-109G-6",
            "SpitfireMkIXc",
            "A6M5",
            "I-16type24",
            "P-51D-20NA",
        ] {
            let e = dogfight_enemy(&air, p, &info).unwrap();
            let pa = air.iter().find(|a| a.key == p).unwrap();
            let ea = air.iter().find(|a| a.key == e).unwrap();
            eprintln!(
                "{p} ({}) vs {e} ({})",
                info(&pa.class).unwrap().1,
                info(&ea.class).unwrap().1
            );
            assert_ne!(pa.army, ea.army, "{p} vs {e}");
            assert!(
                foes(&pa.country).contains(&ea.country.as_str()),
                "{p} vs {e}: other theatre"
            );
            assert!(info(&ea.class).unwrap().0, "{e} is no fighter");
        }
    }

    /// With the install: a one-on-one setup on a "None" template comes out as the player's
    /// flight and one enemy flight of one aircraft each.
    #[test]
    fn dogfight_mission_from_a_template() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        let mut s = Setup::new("Yak-9U", "Bf-109G-6");
        let map = maps(&root, true)
            .into_iter()
            .find(|m| available(&root, m, true).0[0])
            .expect("a map with None templates");
        s.map = map.clone();
        s.level = available(&root, &map, true)
            .1
            .iter()
            .position(|&a| a)
            .unwrap();
        for (i, w) in s.wings.iter_mut().enumerate() {
            w.planes = u32::from(i == 0 || i == 8);
        }
        let list = templates(&root, &map, &prefix(&s));
        let text: String = std::fs::read(root.join("Missions/Quick").join(&map).join(&list[0]))
            .unwrap()
            .iter()
            .map(|&b| b as char)
            .collect();
        let wa = |class: &str| {
            Some(WingAir {
                class: class.into(),
                vmin: 200.0,
                vmax: 600.0,
                transport: false,
            })
        };
        let air: Vec<Option<WingAir>> = (0..16)
            .map(|i| match i {
                0 => wa("air.YAK_9U"),
                8 => wa("air.BF_109G6"),
                _ => None,
            })
            .collect();
        let out = build(&text, &s, &air, &|_| Some(false)).unwrap();
        let m = Mis::parse(&out);
        let wings = m.lines("Wing");
        assert_eq!(wings.len(), 2, "{map}/{}: {wings:?}", list[0]);
        for w in wings {
            assert_eq!(m.get(w, "Planes"), Some("1"), "{w}");
        }
        assert!(m
            .lines(wings[1].as_str())
            .iter()
            .any(|l| l.contains("BF_109G6")));
    }
}
