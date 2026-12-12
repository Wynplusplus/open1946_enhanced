//! An editable mission (`docs/formats/mission.md`, "Writing missions"): the mission editor's
//! document. Flights with their routes, moving columns with their roads and placed objects are
//! structured; every other section, and every key the editor does not know, is kept as it was
//! read and written back in its place.

use crate::sectfile::{atof, decode_8bit, SectFile, Section};

/// A waypoint: kind (`NORMFLY`, `TAKEOFF_002`, …), position, altitude (m), speed (km/h), the
/// rest of its line (target, radio silence `&0`, formation `F2`), and the lines that follow it
/// (`TRIGGERS …`).
#[derive(Clone, Debug, PartialEq)]
pub struct WayPoint {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub speed: f64,
    pub tail: String,
    pub extra: Vec<(String, String)>,
}

impl WayPoint {
    /// The kind without its suffix: `TAKEOFF`, `NORMFLY`, `LANDING` or `GATTACK`.
    pub fn base(&self) -> &str {
        self.kind.split('_').next().unwrap_or(&self.kind)
    }

    /// The target named after the numbers (a flight and its waypoint, or an object), if any.
    pub fn target(&self) -> Option<(String, u32)> {
        let mut t = self.tail.split_whitespace();
        let name = t
            .next()
            .filter(|n| !n.starts_with('&') && !n.starts_with('F'))?;
        Some((
            name.to_owned(),
            t.next().and_then(|i| i.parse().ok()).unwrap_or(0),
        ))
    }

    /// Sets or clears the target, keeping radio silence and formation.
    pub fn set_target(&mut self, target: Option<(&str, u32)>) {
        let keep: Vec<&str> = self
            .tail
            .split_whitespace()
            .filter(|t| t.starts_with('&') || (t.starts_with('F') && t.len() > 1))
            .collect();
        let mut tail = target.map_or(String::new(), |(n, i)| format!("{n} {i}"));
        for k in keep {
            if !tail.is_empty() {
                tail.push(' ');
            }
            tail.push_str(k);
        }
        if !tail.contains('&') {
            tail = if tail.is_empty() {
                "&0".into()
            } else {
                format!("{tail} &0")
            };
        }
        self.tail = tail;
    }
}

/// A flight: its section's lines in order (`Planes`, `Skill`, `Class`, `Fuel`, `weapons`, …)
/// and its route.
#[derive(Clone, Debug, PartialEq)]
pub struct WingDoc {
    pub name: String,
    pub lines: Vec<(String, String)>,
    pub way: Vec<WayPoint>,
}

impl WingDoc {
    pub fn get(&self, key: &str) -> Option<&str> {
        get(&self.lines, key)
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        set(&mut self.lines, key, value.into());
    }

    pub fn remove(&mut self, key: &str) {
        self.lines.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
    }

    pub fn class(&self) -> &str {
        self.get("Class").unwrap_or("")
    }

    pub fn planes(&self) -> u32 {
        self.get("Planes").and_then(atof).map_or(1, |v| v as u32)
    }

    /// The flight's skill (0 rookie … 3 ace); per-plane skills are dropped when it is set.
    pub fn skill(&self) -> u8 {
        self.get("Skill")
            .or_else(|| self.get("Skill0"))
            .and_then(atof)
            .map_or(1, |v| v as u8)
    }

    pub fn set_skill(&mut self, s: u8) {
        for i in 0..4 {
            self.remove(&format!("Skill{i}"));
        }
        self.set("Skill", s.to_string());
    }

    /// The regiment, squadron and wing digits of the name (`g0112` → `g01`, 1, 2).
    pub fn parts(&self) -> Option<(&str, u8, u8)> {
        let n = &self.name;
        let b = n.as_bytes();
        if b.len() < 3 || !b[b.len() - 1].is_ascii_digit() || !b[b.len() - 2].is_ascii_digit() {
            return None;
        }
        Some((
            &n[..n.len() - 2],
            b[b.len() - 2] - b'0',
            b[b.len() - 1] - b'0',
        ))
    }
}

/// A point of a column's road: position, the third number (road width, or a bridge's segment
/// as a negative number) and the rest (wait, the builder's figures, speed).
#[derive(Clone, Debug, PartialEq)]
pub struct RoadDoc {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub tail: String,
}

/// A moving column (`[Chiefs]`): its name, its line (`Armor.1-BT5 1`, ships with sleep, skill
/// and slow fire after the army) and its road.
#[derive(Clone, Debug, PartialEq)]
pub struct ChiefDoc {
    pub name: String,
    pub value: String,
    pub road: Vec<RoadDoc>,
}

impl ChiefDoc {
    /// `Category.Type` in `chief.ini`.
    pub fn kind(&self) -> &str {
        self.value.split_whitespace().next().unwrap_or("")
    }

    pub fn army(&self) -> u8 {
        self.value
            .split_whitespace()
            .nth(1)
            .and_then(|a| a.parse().ok())
            .unwrap_or(1)
    }

    pub fn set_army(&mut self, army: u8) {
        let mut t: Vec<String> = self.value.split_whitespace().map(str::to_owned).collect();
        if t.len() < 2 {
            t.resize(2, String::new());
        }
        t[1] = army.to_string();
        self.value = t.join(" ");
    }
}

/// A placed object (`[NStationary]`): class relative to `com.maddox.il2.objects.`, army,
/// position, yaw (degrees clockwise from east) and the class-specific rest of the line.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticDoc {
    pub name: String,
    pub class: String,
    pub army: i32,
    pub x: f64,
    pub y: f64,
    pub yaw: f64,
    pub tail: String,
}

/// Where the structured parts go among the sections.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    Section(usize),
    Wings,
    Chiefs,
    Statics,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MissionDoc {
    /// Every section that is not a flight, a route, a column, a road or `[NStationary]`.
    pub sections: Vec<Section>,
    pub wings: Vec<WingDoc>,
    pub chiefs: Vec<ChiefDoc>,
    pub statics: Vec<StaticDoc>,
    order: Vec<Slot>,
}

fn get<'a>(lines: &'a [(String, String)], key: &str) -> Option<&'a str> {
    lines
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim())
}

fn set(lines: &mut Vec<(String, String)>, key: &str, value: String) {
    match lines.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        Some(l) => l.1 = value,
        None => lines.push((key.to_owned(), value)),
    }
}

fn num(t: Option<&str>) -> f64 {
    t.and_then(|t| t.parse::<f64>().ok().or_else(|| atof(t).map(f64::from)))
        .unwrap_or(0.0)
}

/// A coordinate as the original builder writes it: two decimals.
pub fn fmt(v: f64) -> String {
    format!("{v:.2}")
}

impl Default for MissionDoc {
    fn default() -> Self {
        Self::new("Online/load.ini")
    }
}

impl MissionDoc {
    /// An empty mission on a map (`maps/` relative, e.g. `Moscow/load.ini`): noon, clear, the
    /// red army, summer 1942.
    pub fn new(map: &str) -> Self {
        let sect = |name: &str, lines: &[(&str, &str)]| Section {
            name: name.to_owned(),
            entries: lines
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        MissionDoc {
            sections: vec![
                sect(
                    "MAIN",
                    &[
                        ("MAP", map),
                        ("TIME", "12.0"),
                        ("CloudType", "0"),
                        ("CloudHeight", "1000.0"),
                        ("army", "1"),
                        ("playerNum", "0"),
                    ],
                ),
                sect("SEASON", &[("Year", "1942"), ("Month", "6"), ("Day", "15")]),
                sect(
                    "WEATHER",
                    &[
                        ("WindDirection", "0.0"),
                        ("WindSpeed", "0.0"),
                        ("Gust", "0"),
                        ("Turbulence", "0"),
                    ],
                ),
            ],
            wings: Vec::new(),
            chiefs: Vec::new(),
            statics: Vec::new(),
            order: vec![
                Slot::Section(0),
                Slot::Section(1),
                Slot::Section(2),
                Slot::Wings,
                Slot::Chiefs,
                Slot::Statics,
            ],
        }
    }

    pub fn parse(data: &[u8]) -> Self {
        Self::parse_str(&decode_8bit(data))
    }

    pub fn parse_str(text: &str) -> Self {
        let f = SectFile::parse_str(text, true);
        let names = |sect: &str| -> Vec<String> {
            f.section_ci(sect)
                .map(|s| s.entries.iter().map(|(k, _)| k.clone()).collect())
                .unwrap_or_default()
        };
        let wing_names = names("Wing");
        let mut consumed: Vec<String> = Vec::new();
        let wings: Vec<WingDoc> = wing_names
            .iter()
            .map(|name| {
                consumed.push(name.clone());
                consumed.push(format!("{name}_Way"));
                let lines = f
                    .section(name)
                    .map(|s| s.entries.clone())
                    .unwrap_or_default();
                let mut way: Vec<WayPoint> = Vec::new();
                for (k, v) in f
                    .section(&format!("{name}_Way"))
                    .map(|s| s.entries.as_slice())
                    .unwrap_or_default()
                {
                    let first = k.as_bytes().first().copied().unwrap_or(b'0');
                    if !first.is_ascii_alphabetic() || k.eq_ignore_ascii_case("TRIGGERS") {
                        if let Some(w) = way.last_mut() {
                            w.extra.push((k.clone(), v.clone()));
                        }
                        continue;
                    }
                    let mut t = v.split_whitespace();
                    let (x, y, z, speed) =
                        (num(t.next()), num(t.next()), num(t.next()), num(t.next()));
                    way.push(WayPoint {
                        kind: k.clone(),
                        x,
                        y,
                        z,
                        speed,
                        tail: t.collect::<Vec<_>>().join(" "),
                        extra: Vec::new(),
                    });
                }
                WingDoc {
                    name: name.clone(),
                    lines,
                    way,
                }
            })
            .collect();
        let chiefs: Vec<ChiefDoc> = f
            .section_ci("Chiefs")
            .map(|s| s.entries.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|(name, value)| {
                consumed.push(format!("{name}_Road"));
                let road = f
                    .section(&format!("{name}_Road"))
                    .map(|s| {
                        s.entries
                            .iter()
                            .map(|(k, v)| {
                                let mut t = v.split_whitespace();
                                let (y, z) = (num(t.next()), num(t.next()));
                                RoadDoc {
                                    x: num(Some(k)),
                                    y,
                                    z,
                                    tail: t.collect::<Vec<_>>().join(" "),
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ChiefDoc { name, value, road }
            })
            .collect();
        let statics: Vec<StaticDoc> = f
            .section_ci("NStationary")
            .map(|s| s.entries.as_slice())
            .unwrap_or_default()
            .iter()
            .filter_map(|(name, v)| {
                let mut t = v.split_whitespace();
                let class = t.next()?.to_owned();
                let army = num(t.next()) as i32;
                let (x, y, yaw) = (num(t.next()), num(t.next()), num(t.next()));
                Some(StaticDoc {
                    name: name.clone(),
                    class,
                    army,
                    x,
                    y,
                    yaw,
                    tail: t.collect::<Vec<_>>().join(" "),
                })
            })
            .collect();
        let mut sections = Vec::new();
        let mut order = Vec::new();
        for s in &f.sections {
            let n = s.name.as_str();
            if n.eq_ignore_ascii_case("Wing") {
                if !order.contains(&Slot::Wings) {
                    order.push(Slot::Wings);
                }
            } else if n.eq_ignore_ascii_case("Chiefs") {
                if !order.contains(&Slot::Chiefs) {
                    order.push(Slot::Chiefs);
                }
            } else if n.eq_ignore_ascii_case("NStationary") {
                if !order.contains(&Slot::Statics) {
                    order.push(Slot::Statics);
                }
            } else if !consumed.iter().any(|c| c == n) {
                order.push(Slot::Section(sections.len()));
                sections.push(s.clone());
            }
        }
        for slot in [Slot::Wings, Slot::Chiefs, Slot::Statics] {
            if !order.contains(&slot) {
                order.push(slot);
            }
        }
        MissionDoc {
            sections,
            wings,
            chiefs,
            statics,
            order,
        }
    }

    /// The mission as the original writes it: `[name]` lines, then `  key value` lines.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let mut sect = |name: &str, lines: &mut dyn Iterator<Item = (String, String)>| {
            out.push('[');
            out.push_str(name);
            out.push_str("]\n");
            for (k, v) in lines {
                out.push_str("  ");
                out.push_str(&k);
                if !v.is_empty() {
                    out.push(' ');
                    out.push_str(&v);
                }
                out.push('\n');
            }
        };
        for slot in &self.order {
            match *slot {
                Slot::Section(i) => {
                    let s = &self.sections[i];
                    sect(&s.name, &mut s.entries.iter().cloned());
                }
                Slot::Wings => {
                    if self.wings.is_empty() {
                        continue;
                    }
                    sect(
                        "Wing",
                        &mut self.wings.iter().map(|w| (w.name.clone(), String::new())),
                    );
                    for w in &self.wings {
                        sect(&w.name, &mut w.lines.iter().cloned());
                        let lines = w.way.iter().flat_map(|p| {
                            let mut v =
                                format!("{} {} {} {}", fmt(p.x), fmt(p.y), fmt(p.z), fmt(p.speed));
                            if !p.tail.is_empty() {
                                v.push(' ');
                                v.push_str(&p.tail);
                            }
                            std::iter::once((p.kind.clone(), v)).chain(p.extra.iter().cloned())
                        });
                        sect(
                            &format!("{}_Way", w.name),
                            &mut lines.collect::<Vec<_>>().into_iter(),
                        );
                    }
                }
                Slot::Chiefs => {
                    if self.chiefs.is_empty() {
                        continue;
                    }
                    sect(
                        "Chiefs",
                        &mut self
                            .chiefs
                            .iter()
                            .map(|c| (c.name.clone(), c.value.clone())),
                    );
                    for c in &self.chiefs {
                        let lines = c.road.iter().map(|r| {
                            let mut v = format!("{} {}", fmt(r.y), fmt(r.z));
                            if !r.tail.is_empty() {
                                v.push(' ');
                                v.push_str(&r.tail);
                            }
                            (fmt(r.x), v)
                        });
                        sect(
                            &format!("{}_Road", c.name),
                            &mut lines.collect::<Vec<_>>().into_iter(),
                        );
                    }
                }
                Slot::Statics => {
                    let lines = self.statics.iter().map(|s| {
                        let mut v = format!(
                            "{} {} {} {} {}",
                            s.class,
                            s.army,
                            fmt(s.x),
                            fmt(s.y),
                            fmt(s.yaw)
                        );
                        if !s.tail.is_empty() {
                            v.push(' ');
                            v.push_str(&s.tail);
                        }
                        (s.name.clone(), v)
                    });
                    sect("NStationary", &mut lines.collect::<Vec<_>>().into_iter());
                }
            }
        }
        out
    }

    /// The file's bytes (Latin-1, like the runtime's section files).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.to_text()
            .chars()
            .map(|c| if (c as u32) < 256 { c as u8 } else { b'?' })
            .collect()
    }

    pub fn section(&self, name: &str) -> Option<&Section> {
        self.sections
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
    }

    /// A section, added at the end when missing.
    pub fn section_mut(&mut self, name: &str) -> &mut Section {
        if let Some(i) = self
            .sections
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
        {
            return &mut self.sections[i];
        }
        let i = self.sections.len();
        self.sections.push(Section {
            name: name.to_owned(),
            entries: Vec::new(),
        });
        self.order.push(Slot::Section(i));
        &mut self.sections[i]
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        get(&self.section(section)?.entries, key)
    }

    /// Removes a section (exact name), if present.
    pub fn remove_section(&mut self, name: &str) {
        let Some(i) = self.sections.iter().position(|s| s.name == name) else {
            return;
        };
        self.sections.remove(i);
        self.order.retain(|s| *s != Slot::Section(i));
        for s in &mut self.order {
            if let Slot::Section(k) = s {
                if *k > i {
                    *k -= 1;
                }
            }
        }
    }

    /// Removes born place `i` (`[BornPlace]` line `i`) with its aircraft list
    /// (`[BornPlace<i>]`), renumbering the later lists.
    pub fn remove_born_place(&mut self, i: usize) {
        let Some(s) = self.sections.iter_mut().find(|s| s.name == "BornPlace") else {
            return;
        };
        if i >= s.entries.len() {
            return;
        }
        s.entries.remove(i);
        let n = s.entries.len();
        self.remove_section(&format!("BornPlace{i}"));
        for k in i + 1..=n {
            if let Some(s) = self
                .sections
                .iter_mut()
                .find(|s| s.name == format!("BornPlace{k}"))
            {
                s.name = format!("BornPlace{}", k - 1);
            }
        }
    }

    pub fn get_f64(&self, section: &str, key: &str, default: f64) -> f64 {
        self.get(section, key)
            .and_then(|v| v.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl Into<String>) {
        set(&mut self.section_mut(section).entries, key, value.into());
    }

    pub fn unset(&mut self, section: &str, key: &str) {
        if let Some(s) = self
            .sections
            .iter_mut()
            .find(|s| s.name.eq_ignore_ascii_case(section))
        {
            s.entries.retain(|(k, _)| !k.eq_ignore_ascii_case(key));
        }
    }

    pub fn map(&self) -> &str {
        self.get("MAIN", "MAP").unwrap_or("")
    }

    pub fn player(&self) -> Option<&str> {
        self.get("MAIN", "player")
    }

    /// Makes a flight the player's (`None`: no player flight, as in dogfights).
    pub fn set_player(&mut self, wing: Option<&str>) {
        match wing {
            Some(w) => self.set("MAIN", "player", w),
            None => self.unset("MAIN", "player"),
        }
        self.set("MAIN", "playerNum", "0");
    }

    /// A free flight name: the regiment, then the first free squadron and wing digits.
    pub fn free_wing_name(&self, regiment: &str) -> String {
        for sq in 0..10u8 {
            for wing in 0..4u8 {
                let n = format!("{regiment}{sq}{wing}");
                if !self.wings.iter().any(|w| w.name == n) {
                    return n;
                }
            }
        }
        format!("{regiment}99")
    }

    /// A free column name (`<n>_Chief`).
    pub fn free_chief_name(&self) -> String {
        (0..)
            .map(|i| format!("{i}_Chief"))
            .find(|n| !self.chiefs.iter().any(|c| &c.name == n))
            .unwrap_or_default()
    }

    /// A free object name (`<n>_Static`).
    pub fn free_static_name(&self) -> String {
        (0..)
            .map(|i| format!("{i}_Static"))
            .find(|n| !self.statics.iter().any(|s| &s.name == n))
            .unwrap_or_default()
    }

    /// Renames a flight, with the player reference and waypoint targets that name it.
    pub fn rename_wing(&mut self, from: &str, to: &str) {
        for w in &mut self.wings {
            if w.name == from {
                w.name = to.to_owned();
            }
            for p in &mut w.way {
                if let Some((n, i)) = p.target() {
                    if n == from {
                        p.set_target(Some((to, i)));
                    }
                }
            }
        }
        if self.player() == Some(from) {
            self.set("MAIN", "player", to);
        }
    }

    /// Removes a flight and every reference to it.
    pub fn remove_wing(&mut self, name: &str) {
        self.wings.retain(|w| w.name != name);
        for w in &mut self.wings {
            for p in &mut w.way {
                if p.target().is_some_and(|(n, _)| n == name) {
                    p.set_target(None);
                }
            }
        }
        if self.player() == Some(name) {
            self.set_player(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "[MAIN]\n  MAP Kuban/load.ini\n  TIME 12.0\n  CloudType 3\n  player g0110\n  army 2\n  playerNum 0\n\
[SEASON]\n  Year 1943\n[MDS]\n  MDS_Radar_SetRadarToAdvanceMode 0\n[Wing]\n  g0110\n  r0100\n\
[g0110]\n  Planes 2\n  Skill0 3\n  Skill1 2\n  Class air.BF_109G6\n  Fuel 100\n  weapons default\n\
[g0110_Way]\n  TAKEOFF 71891.93 126377.55 0 0 &0\n  NORMFLY 79134.45 121487.21 1000.00 450.00 r0100 1 &0 F2\n  TRIGGERS 0 1 2 3 4\n\
[r0100]\n  Planes 1\n  Class air.IL_2MLate\n  Fuel 100\n  weapons default\n  StartTime 7\n\
[r0100_Way]\n  NORMFLY 110756.97 97434.25 500.00 300.00 &0\n  GATTACK 96585.73 109743.57 500.00 300.00 0_Chief 0 &0\n\
[Chiefs]\n  0_Chief Armor.1-BT5 1\n[0_Chief_Road]\n  131519.13 84182.88 120.00 15 2 1.6666667461395264\n  131537.88 84178.49 120.00\n\
[NStationary]\n  0_Static vehicles.planes.Plane$N1K2JA 2 181827.43 85422.01 474.10 0.0 ja 2\n\
[Target]\n  1 0 0 0 250 131683 84266 900\n[Bridge]\n[House]\n";

    #[test]
    fn writes_what_it_read() {
        let d = MissionDoc::parse_str(SAMPLE);
        assert_eq!(d.wings.len(), 2);
        assert_eq!(d.wings[0].way[1].extra.len(), 1);
        assert_eq!(d.wings[0].way[1].target(), Some(("r0100".into(), 1)));
        assert_eq!(d.wings[1].way[1].target(), Some(("0_Chief".into(), 0)));
        assert_eq!(d.chiefs[0].road.len(), 2);
        assert_eq!(d.statics[0].tail, "0.0 ja 2");
        let text = d.to_text();
        assert_eq!(MissionDoc::parse_str(&text), d);
        // The sections keep their order: MDS before the flights, Target after the objects.
        let at = |s: &str| text.find(s).unwrap();
        assert!(at("[MDS]") < at("[Wing]"));
        assert!(at("[NStationary]") < at("[Target]"));
        assert!(text.contains("  TRIGGERS 0 1 2 3 4\n"));
        assert!(text.contains("[Bridge]\n[House]\n"));
    }

    #[test]
    fn renames_and_removes_flights() {
        let mut d = MissionDoc::parse_str(SAMPLE);
        d.rename_wing("r0100", "r0101");
        assert_eq!(d.wings[0].way[1].target(), Some(("r0101".into(), 1)));
        assert_eq!(d.wings[0].way[1].tail, "r0101 1 &0 F2");
        d.rename_wing("g0110", "g0111");
        assert_eq!(d.player(), Some("g0111"));
        d.remove_wing("r0101");
        assert_eq!(d.wings[0].way[1].tail, "&0 F2");
        d.remove_wing("g0111");
        assert_eq!(d.player(), None);
        assert_eq!(d.free_wing_name("g01"), "g0100");
    }

    #[test]
    fn born_places_renumber() {
        let mut d = MissionDoc::parse_str(
            "[MAIN]\n  MAP a\n[BornPlace]\n  1 1000 1 1\n  2 1000 2 2\n  1 1000 3 3\n[BornPlace0]\n  A\n[BornPlace2]\n  C\n[Target]\n",
        );
        d.remove_born_place(0);
        let t = d.to_text();
        assert!(
            t.contains("[BornPlace]\n  2 1000 2 2\n  1 1000 3 3\n[BornPlace1]\n  C\n[Target]\n"),
            "{t}"
        );
        assert_eq!(MissionDoc::parse_str(&t).to_text(), t);
    }

    #[test]
    fn new_mission_parses() {
        let mut d = MissionDoc::new("Moscow/load.ini");
        let name = d.free_wing_name("r01");
        d.wings.push(WingDoc {
            name: name.clone(),
            lines: vec![
                ("Planes".into(), "2".into()),
                ("Skill".into(), "1".into()),
                ("Class".into(), "air.I_16TYPE24".into()),
                ("Fuel".into(), "100".into()),
                ("weapons".into(), "default".into()),
            ],
            way: vec![WayPoint {
                kind: "NORMFLY".into(),
                x: 1000.0,
                y: 2000.0,
                z: 500.0,
                speed: 300.0,
                tail: "&0".into(),
                extra: vec![],
            }],
        });
        d.set_player(Some(&name));
        let m = crate::mission::Mission::parse(&d.to_bytes());
        assert_eq!(m.map, "Moscow/load.ini");
        let p = m.player().unwrap();
        assert_eq!((p.planes, p.waypoints[0].z), (2, 500.0));
    }
}

#[cfg(test)]
mod install_tests {
    use super::*;
    use crate::mission::Mission;

    fn missions(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                missions(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mis")) {
                out.push(p);
            }
        }
    }

    /// Every shipped mission reads the same after a round trip through the editor's document.
    #[test]
    fn shipped_missions_survive_writing() {
        let Some(root) = std::env::var_os("IL2_ROOT") else {
            return;
        };
        let mut files = Vec::new();
        missions(&std::path::Path::new(&root).join("Missions"), &mut files);
        assert!(files.len() > 1000, "{} missions", files.len());
        let close = |a: f64, b: f64| (a - b).abs() < 0.006;
        for f in &files {
            let data = std::fs::read(f).unwrap();
            let a = Mission::parse(&data);
            let d = MissionDoc::parse(&data);
            let written = d.to_bytes();
            assert_eq!(MissionDoc::parse(&written).to_bytes(), written, "{f:?}");
            let b = Mission::parse(&written);
            let at = format!("{f:?}");
            assert_eq!(a.map, b.map, "{at}");
            assert_eq!(a.player_wing, b.player_wing, "{at}");
            assert_eq!(
                (a.time_hours, a.cloud_type),
                (b.time_hours, b.cloud_type),
                "{at}"
            );
            assert_eq!(a.wings.len(), b.wings.len(), "{at}");
            for (x, y) in a.wings.iter().zip(&b.wings) {
                assert_eq!(
                    (&x.name, &x.class, x.planes),
                    (&y.name, &y.class, y.planes),
                    "{at}"
                );
                assert_eq!((&x.weapons, &x.skills), (&y.weapons, &y.skills), "{at}");
                assert_eq!(x.waypoints.len(), y.waypoints.len(), "{at}");
                for (p, q) in x.waypoints.iter().zip(&y.waypoints) {
                    assert_eq!((&p.kind, &p.target), (&q.kind, &q.target), "{at}");
                    assert!(
                        close(p.x, q.x) && close(p.y, q.y) && close(p.z, q.z),
                        "{at}"
                    );
                    assert!(close(p.speed, q.speed), "{at}");
                }
            }
            assert_eq!(a.chiefs.len(), b.chiefs.len(), "{at}");
            for (x, y) in a.chiefs.iter().zip(&b.chiefs) {
                assert_eq!(
                    (&x.name, &x.kind, x.army),
                    (&y.name, &y.kind, y.army),
                    "{at}"
                );
                assert_eq!(x.road.len(), y.road.len(), "{at}");
                for (p, q) in x.road.iter().zip(&y.road) {
                    assert!(close(p.x, q.x) && close(p.y, q.y), "{at}");
                    assert_eq!((p.wait, p.speed), (q.wait, q.speed), "{at}");
                }
            }
            assert_eq!(a.stationary.len(), b.stationary.len(), "{at}");
            for (x, y) in a.stationary.iter().zip(&b.stationary) {
                assert_eq!(
                    (&x.name, &x.class, x.flag),
                    (&y.name, &y.class, y.flag),
                    "{at}"
                );
                assert!(
                    close(x.x, y.x) && close(x.y, y.y) && close(x.yaw, y.yaw),
                    "{at}"
                );
            }
            assert_eq!(a.buildings, b.buildings, "{at}");
            assert_eq!(a.objectives, b.objectives, "{at}");
        }
    }
}
