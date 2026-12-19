//! The mission editor (`docs/behavior/editor.md`): flights with their routes, ground and naval
//! columns, placed objects, objectives, the mission's time and weather and its briefing, on the
//! map's picture. Missions are written the way the original's Full Mission Builder writes them
//! (`il2_formats::mission_doc`), into `Missions/Builder/` of the install.

use super::{properties_file, Menu, Screen, MAP2D};
use il2_formats::mission_doc::{ChiefDoc, MissionDoc, StaticDoc, WayPoint, WingDoc};
use il2_formats::SectFile;
use std::path::{Path, PathBuf};
use winit::keyboard::KeyCode;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub(super) enum Tab {
    #[default]
    Mission,
    Air,
    Ground,
    Objects,
    Targets,
    /// Born places of dogfight missions.
    Bases,
}

/// What is selected: a flight (and one of its waypoints), a column (and a road point), an object
/// or an objective.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub(super) enum Sel {
    #[default]
    None,
    Wing(usize, Option<usize>),
    Chief(usize, Option<usize>),
    Static(usize),
    Target(usize),
    Born(usize),
    /// A front marker (`[FrontMarker]` line).
    Front(usize),
    /// A static camera (`[StaticCamera]` line).
    Camera(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Name,
    Description,
}

/// An objective line of `[Target]` (`docs/formats/mission.md`, "Objectives").
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TargetLine {
    pub kind: u8,
    pub importance: u8,
    pub minutes: Option<u32>,
    /// Required share in percent, and the inspect objective's landing flag.
    pub percent: u32,
    pub land: bool,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    /// The flight, column or bridge it is about, the waypoint index and that point's position.
    pub object: Option<(String, u32, f64, f64)>,
}

/// The kinds of objects with a respawn time in dogfights (`[RespawnTime]`).
const RESPAWN_KINDS: [&str; 5] = [
    "Bigship",
    "Ship",
    "Aeroanchored",
    "Artillery",
    "Searchlight",
];

/// Objective kinds: those with an area, and those about a named flight or column.
pub(super) const TARGET_KINDS: [&str; 8] = [
    "Destroy",
    "Destroy ground",
    "Destroy bridge",
    "Recon",
    "Escort",
    "Cover",
    "Defend ground",
    "Defend bridge",
];

fn area_kind(k: u8) -> bool {
    matches!(k, 1 | 3 | 6)
}

pub(super) fn parse_target(line: &str) -> TargetLine {
    let t: Vec<&str> = line.split_whitespace().collect();
    let n = |i: usize, d: f64| t.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(d);
    let flags = n(4, 0.0) as i64;
    TargetLine {
        kind: n(0, 0.0).clamp(0.0, 7.0) as u8,
        importance: n(1, 0.0).clamp(0.0, 2.0) as u8,
        minutes: (n(2, 0.0) as i64 == 1).then(|| n(3, 0.0).clamp(0.0, 720.0) as u32),
        percent: (flags / 10).clamp(0, 100) as u32,
        land: flags & 1 == 1,
        x: n(5, 0.0),
        y: n(6, 0.0),
        radius: n(7, 1000.0),
        object: t
            .get(9)
            .map(|name| (name.to_string(), n(8, 0.0) as u32, n(10, 0.0), n(11, 0.0))),
    }
}

pub(super) fn target_text(t: &TargetLine) -> String {
    let mut s = format!(
        "{} {} {} {} {} {} {} {}",
        t.kind,
        t.importance,
        t.minutes.is_some() as u8,
        t.minutes.unwrap_or(0),
        t.percent * 10 + t.land as u32,
        t.x.round() as i64,
        t.y.round() as i64,
        t.radius.round() as i64
    );
    if let Some((name, i, x, y)) = &t.object {
        s += &format!(" {i} {name} {} {}", x.round() as i64, y.round() as i64);
    }
    s
}

/// A `.properties` value: `\n` for line breaks, `\uXXXX` beyond ASCII.
fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\n' => o.push_str("\\n"),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {}
            c if (c as u32) < 0x7f => o.push(c),
            c => o += &format!("\\u{:04x}", c as u32),
        }
    }
    o
}

/// A file name from a mission name: letters, digits, `-` and `_`.
pub(super) fn file_stem(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "mission".into()
    } else {
        s
    }
}

pub(super) struct Editor {
    /// Choosing a map or a mission (no document yet).
    start: bool,
    doc: MissionDoc,
    name: String,
    description: String,
    path: Option<PathBuf>,
    dirty: bool,
    world: (f64, f64),
    /// The map picture's size in the atlas.
    map_px: (u32, u32),
    /// The map's runways (polylines) and parking spots (where aircraft stand).
    runways: Vec<Vec<[f32; 2]>>,
    parking: Vec<[f32; 2]>,
    /// The map's roads and bridges, for column routes.
    roads: Option<crate::pathfind::RoadNet>,
    /// Centre (metres) and the world width across the map box.
    view: (f64, f64, f64),
    tab: Tab,
    sel: Sel,
    /// Clicks on the map add waypoints, road points, objects or objectives.
    adding: bool,
    /// Bases tab: clicks place front markers rather than born places.
    adding_front: bool,
    /// Placing static cameras (Bases tab).
    adding_cam: bool,
    dragging: Option<Sel>,
    panning: bool,
    focus: Option<Field>,
    /// The map list (`maps/all.ini`: title, `load.ini` path) and the missions to open.
    maps: Vec<(String, String)>,
    files: Vec<PathBuf>,
    map_sel: usize,
    file_sel: usize,
    /// The side of new flights, columns and objects (1 red, 2 blue).
    army: u8,
    plane: usize,
    chief_types: Vec<(String, bool, Vec<String>)>,
    chief_cat: usize,
    chief_pick: usize,
    static_types: Vec<(String, Vec<(String, String)>)>,
    static_cat: usize,
    static_pick: usize,
    static_yaw: f64,
    target_kind: u8,
    target_importance: u8,
    /// The last write's message.
    note: String,
}

/// The editor's folder in the install.
pub(super) fn builder_dir(root: &Path) -> PathBuf {
    root.join("Missions/Builder")
}

fn mission_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        v.sort();
        for p in v {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mis")) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&builder_dir(root), &mut out);
    let mut rest = Vec::new();
    walk(&root.join("Missions"), &mut rest);
    let bd = builder_dir(root);
    out.extend(rest.into_iter().filter(|p| !p.starts_with(&bd)));
    out
}

impl Editor {
    pub(super) fn new(vfs: &il2_vfs::Vfs, root: &Path) -> Self {
        let read = |p: &str| vfs.read(p).map(|d| SectFile::parse(&d)).unwrap_or_default();
        let maps = read("maps/all.ini")
            .section_ci("all")
            .map(|s| {
                s.entries
                    .iter()
                    .filter(|(_, v)| !v.trim().is_empty())
                    .map(|(k, v)| (k.clone(), v.trim().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let chief = read("com/maddox/il2/objects/chief.ini");
        let chief_types = chief
            .sections
            .iter()
            .map(|s| {
                let ship = s
                    .get_ci("moveType")
                    .is_some_and(|m| m.trim().eq_ignore_ascii_case("SHIP"));
                let items = s
                    .entries
                    .iter()
                    .filter(|(k, v)| !k.eq_ignore_ascii_case("moveType") && !v.is_empty())
                    .map(|(k, _)| format!("{}.{k}", s.name))
                    .collect();
                (s.name.clone(), ship, items)
            })
            .filter(|(_, _, i): &(String, bool, Vec<String>)| !i.is_empty())
            .collect();
        let st = read("com/maddox/il2/objects/stationary.ini");
        let static_types = st
            .sections
            .iter()
            .map(|s| {
                let items = s
                    .entries
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.split_whitespace().next()?.to_owned())))
                    .collect();
                (s.name.clone(), items)
            })
            .filter(|(_, i): &(String, Vec<(String, String)>)| !i.is_empty())
            .collect();
        Editor {
            start: true,
            doc: MissionDoc::default(),
            name: String::new(),
            description: String::new(),
            path: None,
            dirty: false,
            world: (100_000.0, 100_000.0),
            map_px: (0, 0),
            runways: Vec::new(),
            roads: None,
            parking: Vec::new(),
            view: (50_000.0, 50_000.0, 100_000.0),
            tab: Tab::Mission,
            sel: Sel::None,
            adding: false,
            adding_front: false,
            adding_cam: false,
            dragging: None,
            panning: false,
            focus: None,
            maps,
            files: mission_files(root),
            map_sel: 0,
            file_sel: 0,
            army: 1,
            plane: 0,
            chief_types,
            chief_cat: 0,
            chief_pick: 0,
            static_types,
            static_cat: 0,
            static_pick: 0,
            static_yaw: 0.0,
            target_kind: 1,
            target_importance: 0,
            note: String::new(),
        }
    }

    fn targets(&self) -> Vec<TargetLine> {
        self.doc
            .section("Target")
            .map(|s| {
                s.entries
                    .iter()
                    .map(|(k, v)| parse_target(&format!("{k} {v}")))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The born places: army, radius, position (`[BornPlace]`: `army radius x y …`).
    fn born(&self) -> Vec<(u8, f64, f64, f64)> {
        self.doc
            .section("BornPlace")
            .map(|s| {
                s.entries
                    .iter()
                    .map(|(k, v)| {
                        let n: Vec<f64> = v
                            .split_whitespace()
                            .map(|t| t.parse().unwrap_or(0.0))
                            .collect();
                        let at = |i: usize, d: f64| n.get(i).copied().unwrap_or(d);
                        (
                            k.parse().unwrap_or(1),
                            at(0, 1000.0),
                            at(1, 0.0),
                            at(2, 0.0),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Tests: the Bases tab with the first born place selected.
    /// Tests: the last flight's second waypoint selected.
    pub(super) fn shot_select_waypoint(&mut self) {
        self.start = false;
        // Or the first static camera, with `IL2_SHOT_CAMERA`.
        if std::env::var("IL2_SHOT_CAMERA").is_ok() {
            if let Some(&(x, y, _, _)) = self.cameras().first() {
                self.tab = Tab::Bases;
                self.sel = Sel::Camera(0);
                self.view = (x, y, 20_000.0);
                return;
            }
        }
        self.tab = Tab::Air;
        if let Some(i) = self.doc.wings.len().checked_sub(1) {
            self.sel = Sel::Wing(
                i,
                Some(1.min(self.doc.wings[i].way.len().saturating_sub(1))),
            );
            if let Some(p) = self.doc.wings[i].way.get(1) {
                self.view = (p.x, p.y, 40_000.0);
            }
        }
    }

    /// Tests: the first column's road routed again along the map's roads, and in view.
    pub(super) fn shot_route_column(&mut self) {
        self.start = false;
        self.tab = Tab::Ground;
        if self.doc.chiefs.is_empty() {
            return;
        }
        self.sel = Sel::Chief(0, Some(0));
        let p = self.doc.chiefs[0].road[0].clone();
        Menu::builder_road_edit(self, 0, |_| {
            crate::pathfind::RoadEdit::Move(0, glam::DVec2::new(p.x, p.y))
        });
        let r = &self.doc.chiefs[0].road;
        eprintln!("route: {} points: {}", r.len(), self.note);
        let (x0, x1) = r
            .iter()
            .fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q.x), a.1.max(q.x)));
        let (y0, y1) = r
            .iter()
            .fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q.y), a.1.max(q.y)));
        self.view = (
            (x0 + x1) / 2.0,
            (y0 + y1) / 2.0,
            ((x1 - x0).max(y1 - y0) * 1.3).max(5000.0),
        );
    }

    pub(super) fn shot_select_base(&mut self) {
        self.start = false;
        self.tab = Tab::Bases;
        self.sel = Sel::Born(0);
        if let Some(&(_, _, x, y)) = self.born().first() {
            self.view = (x, y, 60_000.0);
        }
    }

    /// The front markers: position and side (`[FrontMarker]`: `FrontMarker<n> x y army`).
    fn fronts(&self) -> Vec<(f64, f64, u8)> {
        self.doc
            .section("FrontMarker")
            .map(|s| {
                s.entries
                    .iter()
                    .filter_map(|(_, v)| {
                        let n: Vec<f64> = v
                            .split_whitespace()
                            .filter_map(|t| t.parse().ok())
                            .collect();
                        (n.len() >= 2).then(|| (n[0], n[1], n.get(2).copied().unwrap_or(1.0) as u8))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Writes the front markers, numbered from 0 as the original builder does.
    fn set_fronts(&mut self, f: &[(f64, f64, u8)]) {
        if f.is_empty() {
            self.doc.remove_section("FrontMarker");
        } else {
            let s = self.doc.section_mut("FrontMarker");
            s.entries = f
                .iter()
                .enumerate()
                .map(|(i, (x, y, a))| (format!("FrontMarker{i}"), format!("{x:.2} {y:.2} {a}")))
                .collect();
        }
        self.dirty = true;
    }

    /// The static cameras: position, height over the ground and side (`[StaticCamera]`:
    /// `x y height army`, height 100 when left out, kept within 2–10000; army 0 for everyone;
    /// `Mission.loadViewPoint`).
    fn cameras(&self) -> Vec<(f64, f64, f64, u8)> {
        self.doc
            .section("StaticCamera")
            .map(|s| {
                s.entries
                    .iter()
                    .filter_map(|(k, v)| {
                        let n: Vec<f64> = std::iter::once(k.as_str())
                            .chain(v.split_whitespace())
                            .filter_map(|t| t.parse().ok())
                            .collect();
                        (n.len() >= 2).then(|| {
                            (
                                n[0],
                                n[1],
                                n.get(2).copied().unwrap_or(100.0).clamp(2.0, 10_000.0),
                                n.get(3).copied().unwrap_or(0.0).clamp(0.0, 2.0) as u8,
                            )
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Writes the static cameras, whole metres as the shipped missions have them.
    fn set_cameras(&mut self, c: &[(f64, f64, f64, u8)]) {
        if c.is_empty() {
            self.doc.remove_section("StaticCamera");
        } else {
            let s = self.doc.section_mut("StaticCamera");
            s.entries = c
                .iter()
                .map(|(x, y, h, a)| {
                    (
                        format!("{}", x.round() as i64),
                        format!("{} {} {a}", y.round() as i64, h.round() as i64),
                    )
                })
                .collect();
        }
        self.dirty = true;
    }

    /// The aircraft allowed at born place `i` (`[BornPlace<i>]`, `air.ini` keys); empty: all.
    fn born_planes(&self, i: usize) -> Vec<String> {
        self.doc
            .section(&format!("BornPlace{i}"))
            .map(|s| s.entries.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default()
    }

    fn set_born_planes(&mut self, i: usize, keys: &[String]) {
        let name = format!("BornPlace{i}");
        if keys.is_empty() {
            self.doc.remove_section(&name);
        } else {
            self.doc.section_mut(&name).entries =
                keys.iter().map(|k| (k.clone(), String::new())).collect();
        }
        self.dirty = true;
    }

    /// Respawn time of a kind of object (`[RespawnTime]`, seconds; 1800 without it).
    fn respawn(&self, kind: &str) -> u32 {
        self.doc
            .get("RespawnTime", kind)
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1800)
    }

    /// Changes born place `i`, keeping what follows the position on its line.
    fn set_born(&mut self, i: usize, army: u8, r: f64, x: f64, y: f64) {
        let s = self.doc.section_mut("BornPlace");
        if let Some(e) = s.entries.get_mut(i) {
            let rest: Vec<String> = e.1.split_whitespace().skip(3).map(str::to_owned).collect();
            e.0 = army.to_string();
            e.1 = format!(
                "{} {} {}",
                r.round() as i64,
                x.round() as i64,
                y.round() as i64
            );
            for t in rest {
                e.1.push(' ');
                e.1.push_str(&t);
            }
        }
        self.dirty = true;
    }

    fn set_targets(&mut self, t: &[TargetLine]) {
        let s = self.doc.section_mut("Target");
        s.entries = t
            .iter()
            .map(|t| {
                let text = target_text(t);
                let (k, v) = text.split_once(' ').unwrap_or((&text, ""));
                (k.to_owned(), v.to_owned())
            })
            .collect();
        self.dirty = true;
    }

    /// The regiment of new flights on a side.
    fn regiment(army: u8) -> &'static str {
        if army == 2 {
            "g01"
        } else {
            "r01"
        }
    }

    fn wing_army(w: &WingDoc) -> u8 {
        match w.name.chars().next() {
            Some('g') | Some('G') => 2,
            _ => 1,
        }
    }

    /// The briefing's file: the mission's with `.properties`.
    fn properties_path(path: &Path) -> PathBuf {
        path.with_extension("properties")
    }

    /// Writes the mission and its briefing; returns the mission's path.
    fn save(&mut self, root: &Path) -> Result<PathBuf, String> {
        if self.name.trim().is_empty() {
            self.name = "New mission".into();
        }
        let dir = builder_dir(root);
        let path = match &self.path {
            Some(p) if p.starts_with(&dir) => p.clone(),
            _ => dir.join(format!("{}.mis", file_stem(&self.name))),
        };
        // Road points before the last carry the wait, the leg's node count and its speed (m/s),
        // as the original builder writes them.
        // Routed roads have them already; a road without (every point its own) gets them.
        for c in &mut self.doc.chiefs {
            let ship = c.kind().starts_with("Ships.");
            let n = c.road.len();
            if n < 2 || !c.road[0].tail.is_empty() {
                continue;
            }
            for (k, r) in c.road.iter_mut().enumerate() {
                if k + 1 < n && r.tail.is_empty() {
                    r.tail = format!("0 2 {}", if ship { "5.0" } else { "8.0" });
                }
            }
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::write(&path, self.doc.to_bytes())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let short = self.description.lines().next().unwrap_or("").to_owned();
        let props = format!(
            "Name {}\nShort {}\nDescription {}\n",
            escape(&self.name),
            escape(&short),
            escape(&self.description)
        );
        std::fs::write(Self::properties_path(&path), props.as_bytes())
            .map_err(|e| format!("{e}"))?;
        self.path = Some(path.clone());
        self.dirty = false;
        Ok(path)
    }
}

/// A screen rectangle and the view's mapping between it and the world.
#[derive(Clone, Copy)]
struct View {
    r: [f32; 4],
    vx: f64,
    vy: f64,
    mpp: f64,
}

impl View {
    fn to_screen(&self, x: f64, y: f64) -> [f32; 2] {
        let (bw, bh) = (
            (self.r[2] - self.r[0]) as f64,
            (self.r[3] - self.r[1]) as f64,
        );
        [
            (self.r[0] as f64 + bw / 2.0 + (x - self.vx) / self.mpp) as f32,
            (self.r[1] as f64 + bh / 2.0 - (y - self.vy) / self.mpp) as f32,
        ]
    }

    fn to_world(&self, p: (f32, f32)) -> (f64, f64) {
        let (bw, bh) = (
            (self.r[2] - self.r[0]) as f64,
            (self.r[3] - self.r[1]) as f64,
        );
        (
            self.vx + (p.0 as f64 - self.r[0] as f64 - bw / 2.0) * self.mpp,
            self.vy - (p.1 as f64 - self.r[1] as f64 - bh / 2.0) * self.mpp,
        )
    }

    fn inside(&self, p: (f32, f32)) -> bool {
        p.0 >= self.r[0] && p.0 <= self.r[2] && p.1 >= self.r[1] && p.1 <= self.r[3]
    }
}

fn army_color(army: u8) -> [f32; 4] {
    match army {
        1 => [0.85, 0.12, 0.1, 1.0],
        2 => [0.1, 0.3, 0.9, 1.0],
        _ => [0.3, 0.3, 0.3, 1.0],
    }
}

/// The selection's colour (magenta reads on every map's yellows, greens and blues).
const YELLOW: [f32; 4] = [0.95, 0.0, 0.85, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const CLOUDS: [&str; 7] = [
    "Clear",
    "Good",
    "Hazy",
    "Poor",
    "Blind",
    "Rain/Snow",
    "Thunderstorm",
];
const SKILLS: [&str; 4] = ["Rookie", "Average", "Veteran", "Ace"];
const KINDS: [&str; 4] = ["NORMFLY", "TAKEOFF", "LANDING", "GATTACK"];

/// Each kind's subtypes (`Way.load`; docs/behavior/editor.md, "Waypoint subtypes"): suffix and
/// label.
const SUBTYPES: [(&str, &[(&str, &str)]); 3] = [
    (
        "TAKEOFF",
        &[
            ("", "Normal"),
            ("_001", "Normal, delayed"),
            ("_002", "Pairs"),
            ("_003", "Line abreast"),
            ("_004", "Taxi out"),
            ("_005", "Taxi on runway"),
        ],
    ),
    (
        "NORMFLY",
        &[
            ("", "None"),
            ("_401", "Triangle"),
            ("_402", "Square"),
            ("_403", "Pentagon"),
            ("_404", "Hexagon"),
            ("_405", "Random"),
        ],
    ),
    (
        "LANDING",
        &[
            ("", "Right circuit"),
            ("_101", "Left circuit"),
            ("_102", "Short right"),
            ("_103", "Short left"),
            ("_104", "Straight in"),
        ],
    ),
];

/// A waypoint's `TRIGGERS` numbers, if it has the line.
fn triggers(p: &WayPoint) -> Option<Vec<f64>> {
    p.extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("TRIGGERS"))
        .map(|(_, v)| {
            v.split_whitespace()
                .map(|t| t.parse().unwrap_or(0.0))
                .collect()
        })
}

/// Sets (or, with `None`, removes) a waypoint's `TRIGGERS` line.
fn set_triggers(p: &mut WayPoint, v: Option<&[f64]>) {
    p.extra.retain(|(k, _)| !k.eq_ignore_ascii_case("TRIGGERS"));
    if let Some(v) = v {
        let line = v
            .iter()
            .map(|n| format!("{}", *n as i64))
            .collect::<Vec<_>>()
            .join(" ");
        p.extra.insert(0, ("TRIGGERS".into(), line));
    }
}

impl Menu {
    /// A label on the map: text on a light backdrop.
    fn map_label(&mut self, x: f32, y: f32, s: &str, c: [f32; 4]) {
        let w = self.hud.text_width(s) * self.fs;
        let h = self.elh();
        self.hud.rect(
            x - 2.0,
            y - 1.0,
            x + w + 2.0,
            y + h + 1.0,
            [1.0, 1.0, 1.0, 0.75],
        );
        self.et(x, y, s, c);
    }

    /// The editor's text, at its scale.
    fn et(&mut self, x: f32, y: f32, s: &str, c: [f32; 4]) {
        self.hud.text_sized(x, y, s, self.fs, c);
    }

    fn elh(&self) -> f32 {
        self.hud.line_height() * self.fs
    }

    /// A button at the editor's scale (the look-and-feel's bevel, as `Menu::button`).
    fn eb(&mut self, x: f32, y: f32, w: f32, label: &str) -> bool {
        let h = self.elh() + 8.0;
        let (cx, cy) = self.cursor;
        let hover = cx >= x && cx <= x + w && cy >= y && cy <= y + h;
        let c = if hover {
            [0.96, 0.86, 0.56, 1.0]
        } else {
            [0.86, 0.87, 0.88, 1.0]
        };
        self.hud.rect(x, y, x + w, y + h, [0.25, 0.27, 0.3, 1.0]);
        self.hud.rect(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, c);
        let mut text = label.to_owned();
        while self.hud.text_width(&text) * self.fs > w - 6.0 && text.chars().count() > 2 {
            text.pop();
        }
        let tw = self.hud.text_width(&text) * self.fs;
        let d = if hover { 1.0 } else { 0.0 };
        self.hud
            .text_sized(x + (w - tw) * 0.5 + d, y + 4.0 + d, &text, self.fs, BLACK);
        hover && self.clicked
    }

    pub(super) fn open_builder(&mut self) {
        if self.editor.is_none() {
            self.editor = Some(Editor::new(&self.vfs, &self.root));
        }
        self.scroll = [0; 5];
        self.screen = Screen::Builder;
    }

    /// Loads a mission (or a new one) into the editor, with its map's picture.
    pub(super) fn builder_load(&mut self, e: &mut Editor, doc: MissionDoc, path: Option<PathBuf>) {
        let (world, image) = crate::briefing::map_picture(&self.vfs, doc.map(), MAP2D);
        if let Some(img) = &image {
            self.hud.blit_image("map2d", img);
            self.atlas_dirty = true;
        }
        e.world = world;
        e.map_px = image.as_ref().map_or((0, 0), |i| (i.width, i.height));
        let st = crate::net_actors::first_static(&self.vfs, &format!("maps/{}", doc.map()));
        e.runways = st.as_ref().map(|s| s.runways.clone()).unwrap_or_default();
        e.roads = crate::pathfind::RoadNet::load(&self.vfs, &format!("maps/{}", doc.map()));
        e.parking = st
            .map(|s| s.parking.iter().filter_map(|l| l.last().copied()).collect())
            .unwrap_or_default();
        e.view = (world.0 / 2.0, world.1 / 2.0, world.0.max(world.1));
        // Start on the flights, when there are any.
        let pts: Vec<(f64, f64)> = doc
            .wings
            .iter()
            .flat_map(|w| w.way.iter().map(|p| (p.x, p.y)))
            .collect();
        if !pts.is_empty() {
            let (x0, x1) = pts
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (y0, y1) = pts
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            e.view = (
                (x0 + x1) / 2.0,
                (y0 + y1) / 2.0,
                ((x1 - x0).max(y1 - y0) * 1.4).max(20_000.0),
            );
        }
        let (name, description) = match &path {
            Some(p) => {
                let props = properties_file(&p.with_extension(""), &crate::menu::language());
                (
                    props.get("Name").cloned().unwrap_or_else(|| {
                        p.file_stem()
                            .map_or(String::new(), |s| s.to_string_lossy().into_owned())
                    }),
                    props.get("Description").cloned().unwrap_or_default(),
                )
            }
            None => ("New mission".into(), String::new()),
        };
        e.doc = doc;
        e.path = path;
        e.name = name;
        e.description = description;
        e.dirty = false;
        e.sel = Sel::None;
        e.adding = false;
        e.start = false;
        e.tab = Tab::Mission;
        e.note.clear();
    }

    pub(super) fn draw_builder(&mut self, w: f32, h: f32) {
        let Some(mut e) = self.editor.take() else {
            self.screen = Screen::Main;
            return;
        };
        self.fs = (h / 1100.0).clamp(0.5, 0.8);
        self.hud.rect(0.0, 0.0, w, h, [0.62, 0.65, 0.66, 1.0]);
        if e.start {
            self.builder_start(&mut e, w, h);
            if self.keys.contains(&KeyCode::Escape) {
                self.screen = Screen::Main;
            }
        } else {
            self.builder_edit(&mut e, w, h);
        }
        // Leaving keeps the editor (and its document) for the next visit.
        self.editor = Some(e);
    }

    /// The first page: a map for a new mission, or a mission to open.
    fn builder_start(&mut self, e: &mut Editor, w: f32, h: f32) {
        let lh = self.elh() + 4.0;
        self.et(24.0, 16.0, "Mission Editor", BLACK);
        let col = ((w - 72.0) / 2.0).max(200.0);
        let rows = (((h - 150.0) / lh) as usize).max(4);
        self.et(24.0, 52.0, "New mission on the map:", BLACK);
        let titles: Vec<String> = e.maps.iter().map(|m| m.0.clone()).collect();
        if let Some(i) = self.list(24.0, 80.0, col, rows, &titles, e.map_sel, 0) {
            e.map_sel = i;
        }
        let x2 = 48.0 + col;
        self.et(x2, 52.0, "Open a mission:", BLACK);
        let root = self.root.join("Missions");
        let names: Vec<String> = e
            .files
            .iter()
            .map(|p| {
                p.strip_prefix(&root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        if let Some(i) = self.list(x2, 80.0, col, rows, &names, e.file_sel, 1) {
            e.file_sel = i;
        }
        let by = 80.0 + lh * rows as f32 + 16.0;
        if self.eb(24.0, by, 160.0, "New") {
            if let Some((_, map)) = e.maps.get(e.map_sel).cloned() {
                self.builder_load(e, MissionDoc::new(&map), None);
            }
        }
        if self.eb(x2, by, 160.0, "Open") {
            if let Some(p) = e.files.get(e.file_sel).cloned() {
                match std::fs::read(&p) {
                    Ok(d) => self.builder_load(e, MissionDoc::parse(&d), Some(p)),
                    Err(err) => e.note = format!("{}: {err}", p.display()),
                }
            }
        }
        if self.eb(w - 184.0, by, 160.0, &self.s("main.info", "Main Menu")) {
            self.screen = Screen::Main;
        }
        if !e.note.is_empty() {
            let n = e.note.clone();
            self.et(24.0, h - 28.0, &n, [0.5, 0.0, 0.0, 1.0]);
        }
    }

    fn builder_edit(&mut self, e: &mut Editor, w: f32, h: f32) {
        let bar = self.elh() + 18.0;
        // The tool bar.
        let mut x = 8.0;
        let mut tool = |m: &mut Menu, label: &str, width: f32| {
            let hit = m.eb(x, 4.0, width, label);
            x += width + 6.0;
            hit
        };
        let new = tool(self, "Close", 80.0);
        let save = tool(self, "Save", 80.0);
        let fly = tool(self, "Fly", 80.0);
        let menu = tool(self, "Main Menu", 120.0);
        let title = format!(
            "{}{}  ({})",
            e.name,
            if e.dirty { " *" } else { "" },
            e.doc.map()
        );
        self.et(x + 12.0, 10.0, &title, BLACK);
        if new {
            e.start = true;
            e.files = mission_files(&self.root);
            return;
        }
        if menu {
            self.screen = Screen::Main;
        }
        if save || fly {
            match e.save(&self.root) {
                Ok(p) => {
                    e.note = format!("saved {}", p.display());
                    e.files = mission_files(&self.root);
                    if fly {
                        self.launch(&["--mission".into(), p.to_string_lossy().into_owned()]);
                    }
                }
                Err(err) => e.note = format!("cannot save: {err}"),
            }
        }
        let status_h = self.elh() + 8.0;
        let panel = (w * 0.38).clamp(290.0, 440.0);
        let view = self.builder_map(e, [0.0, bar, w - panel, h - status_h]);
        self.builder_panel(e, w - panel, bar, panel, h - bar - status_h, view);
        self.builder_keys(e);
        // The status line: the cursor's position and what clicks do.
        let mut s = String::new();
        if view.inside(self.cursor) {
            let (x, y) = view.to_world(self.cursor);
            s = format!("{:.0} m, {:.0} m   ", x, y);
        }
        s += &if e.adding {
            match e.tab {
                Tab::Air => "click: add a waypoint after the selected one   Esc: done".to_owned(),
                Tab::Ground => "click: add a road point   Esc: done".to_owned(),
                Tab::Objects => "click: place the object   Esc: done".to_owned(),
                Tab::Targets => "click: place the objective (on a flight or column for those about one)   Esc: done".to_owned(),
                Tab::Bases if e.adding_cam => "click: place a static camera   Esc: done".to_owned(),
                Tab::Bases if e.adding_front => {
                    "click: place a front marker   Esc: done".to_owned()
                }
                Tab::Bases => "click: place a born place   Esc: done".to_owned(),
                Tab::Mission => String::new(),
            }
        } else {
            "click: select   drag: move or pan   wheel: zoom   Del: delete".to_owned()
        };
        if !e.note.is_empty() {
            s = format!("{s}   | {}", e.note);
        }
        self.et(8.0, h - status_h + 3.0, &s, BLACK);
    }

    /// The map box: the picture, flights, columns, objects and objectives, and mouse handling.
    fn builder_map(&mut self, e: &mut Editor, r: [f32; 4]) -> View {
        self.hud
            .rect(r[0], r[1], r[2], r[3], [0.12, 0.16, 0.2, 1.0]);
        let bw = (r[2] - r[0]) as f64;
        let (mut vx, mut vy, mut span) = e.view;
        let cur = self.cursor;
        let inside = cur.0 >= r[0] && cur.0 <= r[2] && cur.1 >= r[1] && cur.1 <= r[3];
        let max_span = e.world.0.max(e.world.1) * 1.5;
        if inside && self.wheel != 0.0 {
            // Zoom about the cursor.
            let before = View {
                r,
                vx,
                vy,
                mpp: span / bw,
            }
            .to_world(cur);
            span = (span * 0.8f64.powf(self.wheel as f64)).clamp(500.0, max_span);
            let after = View {
                r,
                vx,
                vy,
                mpp: span / bw,
            }
            .to_world(cur);
            vx += before.0 - after.0;
            vy += before.1 - after.1;
        }
        let mpp = span / bw;
        if e.panning && self.held {
            vx -= (cur.0 - self.last_cursor.0) as f64 * mpp;
            vy += (cur.1 - self.last_cursor.1) as f64 * mpp;
        }
        vx = vx.clamp(0.0, e.world.0);
        vy = vy.clamp(0.0, e.world.1);
        e.view = (vx, vy, span);
        let v = View { r, vx, vy, mpp };
        // The picture.
        let (bh, wx0, wx1) = (
            (r[3] - r[1]) as f64,
            (vx - bw / 2.0 * mpp).max(0.0),
            (vx + bw / 2.0 * mpp).min(e.world.0),
        );
        let wy0 = (vy - bh / 2.0 * mpp).max(0.0);
        let wy1 = (vy + bh / 2.0 * mpp).min(e.world.1);
        if e.map_px.0 > 0 && wx0 < wx1 && wy0 < wy1 {
            let (tw, th) = (e.map_px.0 as f64 / e.world.0, e.map_px.1 as f64 / e.world.1);
            let src = [
                (wx0 * tw) as f32,
                ((e.world.1 - wy1) * th) as f32,
                ((wx1 - wx0) * tw) as f32,
                ((wy1 - wy0) * th) as f32,
            ];
            let a = v.to_screen(wx0, wy1);
            let c = v.to_screen(wx1, wy0);
            self.hud
                .image("map2d", src, a[0], a[1], c[0], c[1], [1.0; 4]);
        }
        // A 10 km grid when zoomed in.
        if span < 200_000.0 {
            let step = if span < 30_000.0 { 1_000.0 } else { 10_000.0 };
            let grid = [1.0, 1.0, 1.0, 0.18];
            let mut gx = (wx0 / step).ceil() * step;
            while gx < wx1 {
                let a = v.to_screen(gx, wy0);
                let c = v.to_screen(gx, wy1);
                self.hud.line(a, c, 1.0, grid);
                gx += step;
            }
            let mut gy = (wy0 / step).ceil() * step;
            while gy < wy1 {
                let a = v.to_screen(wx0, gy);
                let c = v.to_screen(wx1, gy);
                self.hud.line(a, c, 1.0, grid);
                gy += step;
            }
        }
        // Runways, and parking spots when zoomed in.
        for rw in &e.runways {
            let pts: Vec<[f32; 2]> = rw
                .iter()
                .map(|p| v.to_screen(p[0] as f64, p[1] as f64))
                .collect();
            for s2 in pts.windows(2) {
                if let Some((a, b)) = crate::briefing::clip(s2[0], s2[1], r) {
                    self.hud.line(a, b, 3.0, [0.2, 0.2, 0.22, 0.9]);
                }
            }
        }
        if mpp < 20.0 {
            for p in &e.parking {
                let q = v.to_screen(p[0] as f64, p[1] as f64);
                if v.inside((q[0], q[1])) {
                    self.hud.rect(
                        q[0] - 1.5,
                        q[1] - 1.5,
                        q[0] + 1.5,
                        q[1] + 1.5,
                        [0.2, 0.2, 0.22, 0.9],
                    );
                }
            }
        }
        self.builder_draw_items(e, &v);
        // Mouse: select, drag, pan, add.
        if self.clicked && inside && e.focus.is_some() {
            e.focus = None;
        }
        if self.clicked && inside {
            let hit = self.builder_hit(e, &v, cur);
            if e.adding {
                self.builder_add(e, &v, cur, hit);
            } else if let Some(h) = hit {
                e.sel = h;
                e.dragging = matches!(
                    h,
                    Sel::Wing(_, Some(_))
                        | Sel::Chief(_, Some(_))
                        | Sel::Static(_)
                        | Sel::Target(_)
                        | Sel::Born(_)
                        | Sel::Front(_)
                        | Sel::Camera(_)
                )
                .then_some(h);
                e.tab = match h {
                    Sel::Wing(..) => Tab::Air,
                    Sel::Chief(..) => Tab::Ground,
                    Sel::Static(_) => Tab::Objects,
                    Sel::Target(_) => Tab::Targets,
                    Sel::Born(_) | Sel::Front(_) | Sel::Camera(_) => Tab::Bases,
                    Sel::None => e.tab,
                };
            } else {
                e.panning = true;
            }
        }
        if !self.held {
            // A column's point let go: its legs follow the roads to it.
            if let Some(Sel::Chief(i, Some(j))) = e.dragging {
                Self::builder_road_edit(e, i, |p| crate::pathfind::RoadEdit::Move(j, p));
            }
            e.dragging = None;
            e.panning = false;
        }
        if let Some(d) = e.dragging {
            if self.held && cur != self.last_cursor {
                let (x, y) = v.to_world(cur);
                let (x, y) = (x.clamp(0.0, e.world.0), y.clamp(0.0, e.world.1));
                match d {
                    Sel::Wing(i, Some(j)) => {
                        if let Some(p) = e.doc.wings.get_mut(i).and_then(|w| w.way.get_mut(j)) {
                            (p.x, p.y) = (x, y);
                        }
                    }
                    Sel::Chief(i, Some(j)) => {
                        if let Some(p) = e.doc.chiefs.get_mut(i).and_then(|c| c.road.get_mut(j)) {
                            (p.x, p.y) = (x, y);
                        }
                    }
                    Sel::Static(i) => {
                        if let Some(s) = e.doc.statics.get_mut(i) {
                            (s.x, s.y) = (x, y);
                        }
                    }
                    Sel::Target(i) => {
                        let mut t = e.targets();
                        if let Some(t) = t.get_mut(i) {
                            (t.x, t.y) = (x, y);
                        }
                        e.set_targets(&t);
                    }
                    Sel::Born(i) => {
                        if let Some(&(army, r, _, _)) = e.born().get(i) {
                            e.set_born(i, army, r, x, y);
                        }
                    }
                    Sel::Front(i) => {
                        let mut f = e.fronts();
                        if let Some(m) = f.get_mut(i) {
                            (m.0, m.1) = (x, y);
                        }
                        e.set_fronts(&f);
                    }
                    Sel::Camera(i) => {
                        let mut c = e.cameras();
                        if let Some(m) = c.get_mut(i) {
                            (m.0, m.1) = (x, y);
                        }
                        e.set_cameras(&c);
                    }
                    _ => {}
                }
                e.dirty = true;
            }
        }
        v
    }

    fn builder_draw_items(&mut self, e: &Editor, v: &View) {
        let r = v.r;
        let isz = 18.0;
        let in_box = |p: [f32; 2]| p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3];
        let lh = self.elh();
        // Born places: their circle and number.
        for (i, (army, rad, x, y)) in e.born().into_iter().enumerate() {
            let q = v.to_screen(x, y);
            let sel = e.sel == Sel::Born(i);
            let c = if sel { YELLOW } else { army_color(army) };
            let rp = (rad / v.mpp) as f32;
            if rp > 3.0 && rp < 4000.0 {
                self.hud.circle(q, rp, 2.0, c);
            }
            if in_box(q) {
                self.hud
                    .rect(q[0] - 4.0, q[1] - 4.0, q[0] + 4.0, q[1] + 4.0, c);
                self.map_label(q[0] + 7.0, q[1] - lh / 2.0, &format!("Base {}", i + 1), c);
            }
        }
        // Static cameras: a small square with a lens, in the side's colour (grey for everyone).
        for (i, (x, y, _, army)) in e.cameras().into_iter().enumerate() {
            let q = v.to_screen(x, y);
            if !in_box(q) {
                continue;
            }
            let c = if e.sel == Sel::Camera(i) {
                YELLOW
            } else if army == 0 {
                [0.3, 0.3, 0.3, 1.0]
            } else {
                army_color(army)
            };
            self.hud
                .rect(q[0] - 6.0, q[1] - 4.0, q[0] + 3.0, q[1] + 4.0, c);
            self.hud
                .rect(q[0] + 3.0, q[1] - 2.0, q[0] + 7.0, q[1] + 2.0, c);
            self.map_label(q[0] + 9.0, q[1] - lh / 2.0, &format!("Camera {}", i + 1), c);
        }
        // Front markers: a diamond in the side's colour.
        for (i, (x, y, army)) in e.fronts().into_iter().enumerate() {
            let q = v.to_screen(x, y);
            if !in_box(q) {
                continue;
            }
            let c = if e.sel == Sel::Front(i) {
                YELLOW
            } else {
                army_color(army)
            };
            for d in 0..6 {
                let h = 6.0 - d as f32;
                self.hud.rect(
                    q[0] - h,
                    q[1] - (6.0 - h) - 0.5,
                    q[0] + h,
                    q[1] - (6.0 - h) + 0.5,
                    c,
                );
                self.hud.rect(
                    q[0] - h,
                    q[1] + (6.0 - h) - 0.5,
                    q[0] + h,
                    q[1] + (6.0 - h) + 0.5,
                    c,
                );
            }
        }
        // Objectives: their area, or a ring on what they are about.
        for (i, t) in e.targets().iter().enumerate() {
            let q = v.to_screen(t.x, t.y);
            let sel = e.sel == Sel::Target(i);
            let c = if sel { YELLOW } else { [0.1, 0.8, 0.2, 1.0] };
            if area_kind(t.kind) {
                let rad = (t.radius / v.mpp) as f32;
                if rad > 3.0 && rad < 4000.0 {
                    self.hud.circle(q, rad, 2.0, c);
                }
            }
            if in_box(q) {
                let icon = crate::briefing::ICONS[4 + t.kind.min(8) as usize];
                let hs = isz / 2.0 + 2.0;
                self.hud.image(
                    &format!("i_{icon}"),
                    [0.0, 0.0, 1e4, 1e4],
                    q[0] - hs,
                    q[1] - hs,
                    q[0] + hs,
                    q[1] + hs,
                    c,
                );
            }
        }
        // Columns.
        for (i, c) in e.doc.chiefs.iter().enumerate() {
            let sel = matches!(e.sel, Sel::Chief(k, _) if k == i);
            let col = if sel { YELLOW } else { army_color(c.army()) };
            let pts: Vec<[f32; 2]> = c.road.iter().map(|p| v.to_screen(p.x, p.y)).collect();
            for s in pts.windows(2) {
                if let Some((a, b)) = crate::briefing::clip(s[0], s[1], r) {
                    self.hud.line(a, b, 2.0, col);
                }
            }
            for (j, q) in pts.iter().enumerate() {
                if in_box(*q) && crate::pathfind::is_node(&c.road, j) {
                    let big = e.sel == Sel::Chief(i, Some(j));
                    let s = if big { 5.0 } else { 3.0 };
                    self.hud.rect(q[0] - s, q[1] - s, q[0] + s, q[1] + s, col);
                }
            }
            if let Some(q) = pts.first().filter(|q| in_box(**q)) {
                let label = c.kind().rsplit('.').next().unwrap_or("").to_owned();
                self.map_label(q[0] + 8.0, q[1] - lh / 2.0, &label, col);
            }
        }
        // Objects: a square with a tick along the heading.
        for (i, s) in e.doc.statics.iter().enumerate() {
            let q = v.to_screen(s.x, s.y);
            if !in_box(q) {
                continue;
            }
            let sel = e.sel == Sel::Static(i);
            let col = if sel {
                YELLOW
            } else {
                army_color(s.army as u8)
            };
            let z = if sel { 5.0 } else { 3.5 };
            self.hud.rect(q[0] - z, q[1] - z, q[0] + z, q[1] + z, col);
            let a = s.yaw.to_radians();
            let t = [
                q[0] + (a.cos() * 10.0) as f32,
                q[1] + (a.sin() * 10.0) as f32,
            ];
            self.hud.line(q, t, 2.0, col);
            if sel || v.mpp < 15.0 {
                let label = s.class.rsplit('$').next().unwrap_or("").to_owned();
                self.map_label(q[0] + 8.0, q[1] - lh / 2.0, &label, col);
            }
        }
        // Flights: their routes with the waypoint icons, the name at the first.
        let player = e.doc.player().map(str::to_owned);
        for (i, w) in e.doc.wings.iter().enumerate() {
            let sel = matches!(e.sel, Sel::Wing(k, _) if k == i);
            let col = if sel {
                YELLOW
            } else {
                army_color(Editor::wing_army(w))
            };
            let pts: Vec<[f32; 2]> = w.way.iter().map(|p| v.to_screen(p.x, p.y)).collect();
            for s in pts.windows(2) {
                if let Some((a, b)) = crate::briefing::clip(s[0], s[1], r) {
                    self.hud.line(a, b, if sel { 3.0 } else { 2.0 }, col);
                }
            }
            // Flight patterns: their polygon, thin (a random one: its largest circle).
            for p in &w.way {
                let n = match p.kind.get(p.base().len()..) {
                    Some("_401") => 3,
                    Some("_402") => 4,
                    Some("_403") => 5,
                    Some("_404") => 6,
                    Some("_405") => 24,
                    _ => continue,
                };
                let t = triggers(p).unwrap_or_default();
                let size = 1000.0 * t.get(3).copied().unwrap_or(5.0);
                let turn = if n == 24 {
                    0.0
                } else {
                    t.get(2).copied().unwrap_or(0.0).to_radians()
                };
                let radius = if n == 24 {
                    size / 3f64.sqrt()
                } else {
                    size / (2.0 * (std::f64::consts::PI / n as f64).sin())
                };
                let corner = |k: usize| {
                    let a = turn + std::f64::consts::TAU * k as f64 / n as f64;
                    v.to_screen(p.x + radius * a.cos(), p.y + radius * a.sin())
                };
                for k in 0..n {
                    if let Some((a, b)) = crate::briefing::clip(corner(k), corner(k + 1), r) {
                        self.hud.line(a, b, 1.0, col);
                    }
                }
            }
            for (j, (p, q)) in w.way.iter().zip(&pts).enumerate() {
                if !in_box(*q) {
                    continue;
                }
                let icon = match p.base() {
                    "TAKEOFF" => "takeoff",
                    "LANDING" => "landing",
                    "GATTACK" => "gattack",
                    _ => "normfly",
                };
                let big = e.sel == Sel::Wing(i, Some(j));
                let hs = if big { isz * 0.75 } else { isz / 2.0 };
                self.hud.image(
                    &format!("i_{icon}"),
                    [0.0, 0.0, 1e4, 1e4],
                    q[0] - hs,
                    q[1] - hs,
                    q[0] + hs,
                    q[1] + hs,
                    col,
                );
                // A link to the waypoint's target.
                if let Some((name, k)) = p.target() {
                    let to = e
                        .doc
                        .wings
                        .iter()
                        .find(|x| x.name == name)
                        .and_then(|x| x.way.get(k as usize).map(|p| (p.x, p.y)))
                        .or_else(|| {
                            e.doc
                                .chiefs
                                .iter()
                                .find(|c| c.name == name)
                                .and_then(|c| c.road.first().map(|p| (p.x, p.y)))
                        })
                        .or_else(|| {
                            e.doc
                                .statics
                                .iter()
                                .find(|s| s.name == name)
                                .map(|s| (s.x, s.y))
                        });
                    if let Some(t) = to {
                        let b = v.to_screen(t.0, t.1);
                        if let Some((a, b)) = crate::briefing::clip(*q, b, r) {
                            self.hud.line(a, b, 1.0, [1.0, 1.0, 1.0, 0.7]);
                        }
                    }
                }
            }
            if let Some(q) = pts.first().filter(|q| in_box(**q)) {
                let mut label = format!(
                    "{} {}x{}",
                    w.name,
                    w.planes(),
                    w.class().trim_start_matches("air.")
                );
                if player.as_deref() == Some(&w.name) {
                    label += " (player)";
                }
                self.map_label(q[0] + 12.0, q[1] - lh, &label, col);
            }
        }
    }

    /// What is under the cursor: waypoints and road points first, then objects and objectives.
    fn builder_hit(&self, e: &Editor, v: &View, p: (f32, f32)) -> Option<Sel> {
        let near = |q: [f32; 2], d: f32| (q[0] - p.0).powi(2) + (q[1] - p.1).powi(2) <= d * d;
        // The selected flight's waypoints win.
        if let Sel::Wing(i, _) = e.sel {
            if let Some(w) = e.doc.wings.get(i) {
                for (j, q) in w.way.iter().enumerate().rev() {
                    if near(v.to_screen(q.x, q.y), 9.0) {
                        return Some(Sel::Wing(i, Some(j)));
                    }
                }
            }
        }
        for (i, w) in e.doc.wings.iter().enumerate().rev() {
            for (j, q) in w.way.iter().enumerate().rev() {
                if near(v.to_screen(q.x, q.y), 9.0) {
                    return Some(Sel::Wing(i, Some(j)));
                }
            }
        }
        for (i, c) in e.doc.chiefs.iter().enumerate().rev() {
            for (j, q) in c.road.iter().enumerate().rev() {
                if crate::pathfind::is_node(&c.road, j) && near(v.to_screen(q.x, q.y), 7.0) {
                    return Some(Sel::Chief(i, Some(j)));
                }
            }
        }
        for (i, s) in e.doc.statics.iter().enumerate().rev() {
            if near(v.to_screen(s.x, s.y), 7.0) {
                return Some(Sel::Static(i));
            }
        }
        for (i, t) in e.targets().iter().enumerate().rev() {
            if near(v.to_screen(t.x, t.y), 11.0) {
                return Some(Sel::Target(i));
            }
        }
        for (i, b) in e.born().iter().enumerate().rev() {
            if near(v.to_screen(b.2, b.3), 9.0) {
                return Some(Sel::Born(i));
            }
        }
        for (i, f) in e.fronts().iter().enumerate().rev() {
            if near(v.to_screen(f.0, f.1), 8.0) {
                return Some(Sel::Front(i));
            }
        }
        for (i, c) in e.cameras().iter().enumerate().rev() {
            if near(v.to_screen(c.0, c.1), 8.0) {
                return Some(Sel::Camera(i));
            }
        }
        None
    }

    /// A click in adding mode.
    fn builder_add(&mut self, e: &mut Editor, v: &View, cur: (f32, f32), hit: Option<Sel>) {
        let (x, y) = v.to_world(cur);
        match e.tab {
            Tab::Air => {
                let Sel::Wing(i, j) = e.sel else {
                    e.note = "choose an aircraft and press New flight first".into();
                    return;
                };
                let Some(w) = e.doc.wings.get_mut(i) else {
                    return;
                };
                let after = j.unwrap_or(w.way.len().saturating_sub(1));
                let prev = w.way.get(after);
                let (z, speed) = prev
                    .filter(|p| p.z > 0.0)
                    .map_or((500.0, 300.0), |p| (p.z, p.speed.max(200.0)));
                let mut p = WayPoint {
                    kind: "NORMFLY".into(),
                    x,
                    y,
                    z,
                    speed,
                    tail: "&0".into(),
                    extra: vec![],
                };
                // A click on another flight's or a column's point makes it this waypoint's target.
                match hit {
                    Some(Sel::Wing(k, Some(n))) if k != i => {
                        let name = e.doc.wings[k].name.clone();
                        p.set_target(Some((&name, n as u32)));
                    }
                    Some(Sel::Chief(k, _)) => {
                        let name = e.doc.chiefs[k].name.clone();
                        p.kind = "GATTACK".into();
                        p.set_target(Some((&name, 0)));
                    }
                    Some(Sel::Static(k)) => {
                        let name = e.doc.statics[k].name.clone();
                        p.kind = "GATTACK".into();
                        p.set_target(Some((&name, 0)));
                    }
                    _ => {}
                }
                let w = &mut e.doc.wings[i];
                let at = if w.way.is_empty() { 0 } else { after + 1 };
                w.way.insert(at, p);
                e.sel = Sel::Wing(i, Some(at));
            }
            Tab::Ground => {
                let Sel::Chief(i, j) = e.sel else {
                    e.note = "choose a type and press New column first".into();
                    return;
                };
                let Some(c) = e.doc.chiefs.get(i) else {
                    return;
                };
                let after = j.or(c.road.len().checked_sub(1));
                Self::builder_road_edit(e, i, |_| {
                    crate::pathfind::RoadEdit::Insert(after, glam::DVec2::new(x, y))
                });
            }
            Tab::Objects => {
                let Some((_, class)) = e
                    .static_types
                    .get(e.static_cat)
                    .and_then(|c| c.1.get(e.static_pick))
                    .cloned()
                else {
                    return;
                };
                let tail = if class.starts_with("vehicles.planes.") {
                    format!("0.0 {} 1 1.0 null 1", if e.army == 2 { "de" } else { "ru" })
                } else if class.starts_with("ships.") {
                    "0.0 0 2 1.0".into()
                } else if class.starts_with("vehicles.artillery.") {
                    "0.0 0 2 1".into()
                } else {
                    "0.0".into()
                };
                let name = e.doc.free_static_name();
                e.doc.statics.push(StaticDoc {
                    name,
                    class,
                    army: e.army as i32,
                    x,
                    y,
                    yaw: e.static_yaw,
                    tail,
                });
                e.sel = Sel::Static(e.doc.statics.len() - 1);
            }
            Tab::Targets => {
                let kind = e.target_kind;
                let mut t = TargetLine {
                    kind,
                    importance: e.target_importance,
                    minutes: None,
                    percent: if kind == 3 { 0 } else { 50 },
                    land: false,
                    x,
                    y,
                    radius: if area_kind(kind) { 1000.0 } else { 0.0 },
                    object: None,
                };
                if !area_kind(kind) {
                    let obj = match hit {
                        Some(Sel::Wing(k, j)) => {
                            let w = &e.doc.wings[k];
                            let j = j.unwrap_or(0);
                            w.way.get(j).map(|p| (w.name.clone(), j as u32, p.x, p.y))
                        }
                        Some(Sel::Chief(k, _)) => {
                            let c = &e.doc.chiefs[k];
                            c.road.first().map(|p| (c.name.clone(), 0, p.x, p.y))
                        }
                        _ => None,
                    };
                    let Some(o) = obj else {
                        e.note = format!(
                            "{}: click on a flight or a column",
                            TARGET_KINDS[kind as usize]
                        );
                        return;
                    };
                    (t.x, t.y) = (o.2, o.3);
                    t.percent = if matches!(kind, 4 | 5) { 50 } else { 100 };
                    t.object = Some(o);
                }
                let mut all = e.targets();
                all.push(t);
                e.set_targets(&all);
                e.sel = Sel::Target(all.len() - 1);
            }
            Tab::Bases if e.adding_cam => {
                let mut c = e.cameras();
                c.push((x, y, 100.0, 0));
                e.set_cameras(&c);
                e.sel = Sel::Camera(c.len() - 1);
            }
            Tab::Bases if e.adding_front => {
                let mut f = e.fronts();
                f.push((x, y, e.army));
                e.set_fronts(&f);
                e.sel = Sel::Front(f.len() - 1);
            }
            Tab::Bases => {
                let s = e.doc.section_mut("BornPlace");
                s.entries.push((
                    e.army.to_string(),
                    format!("1000 {} {}", x.round() as i64, y.round() as i64),
                ));
                e.sel = Sel::Born(s.entries.len() - 1);
            }
            Tab::Mission => {}
        }
        e.dirty = true;
    }

    /// Keys: Delete removes the selection, Escape ends adding, typing goes to the focused field.
    fn builder_keys(&mut self, e: &mut Editor) {
        let keys = std::mem::take(&mut self.keys);
        let typed = std::mem::take(&mut self.typed);
        if let Some(f) = e.focus {
            let text = match f {
                Field::Name => &mut e.name,
                Field::Description => &mut e.description,
            };
            for c in typed.chars() {
                if !c.is_control() {
                    text.push(c);
                    e.dirty = true;
                }
            }
            for k in &keys {
                match k {
                    KeyCode::Backspace => {
                        text.pop();
                        e.dirty = true;
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter if f == Field::Description => {
                        text.push('\n');
                        e.dirty = true;
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape => e.focus = None,
                    _ => {}
                }
            }
            return;
        }
        for k in keys {
            match k {
                KeyCode::Escape => {
                    if e.adding {
                        e.adding = false;
                    } else {
                        e.sel = Sel::None;
                    }
                }
                KeyCode::Delete => self.builder_delete(e, false),
                _ => {}
            }
        }
    }

    /// Changes column `i`'s road (`pathfind::edit_road`), selecting the point it returns; a
    /// change the column can't make is noted.
    fn builder_road_edit(
        e: &mut Editor,
        i: usize,
        edit: impl FnOnce(glam::DVec2) -> crate::pathfind::RoadEdit,
    ) {
        let Some(c) = e.doc.chiefs.get_mut(i) else {
            return;
        };
        let kind = c.kind().to_owned();
        let ship = kind.starts_with("Ships.");
        let pos = match e.sel {
            Sel::Chief(k, Some(j)) if k == i => c
                .road
                .get(j)
                .map_or(glam::DVec2::ZERO, |p| glam::DVec2::new(p.x, p.y)),
            _ => glam::DVec2::ZERO,
        };
        let m = crate::pathfind::Mover::of(&kind);
        let speed = if ship { 5.0 } else { 8.0 };
        match crate::pathfind::edit_road(&mut c.road, edit(pos), e.roads.as_ref(), m, speed) {
            Ok(sel) => {
                e.sel = Sel::Chief(i, sel);
                e.note.clear();
            }
            Err(why) => e.note = why.into(),
        }
        e.dirty = true;
    }

    /// Removes the selected waypoint, road point, object or objective; `all`: the whole flight
    /// or column.
    fn builder_delete(&mut self, e: &mut Editor, all: bool) {
        match e.sel {
            Sel::Wing(i, j) => {
                let Some(w) = e.doc.wings.get_mut(i) else {
                    return;
                };
                match j {
                    Some(j) if !all && w.way.len() > 1 => {
                        w.way.remove(j);
                        e.sel = Sel::Wing(i, j.checked_sub(1).or(Some(0)));
                    }
                    _ => {
                        let name = w.name.clone();
                        e.doc.remove_wing(&name);
                        let mut t = e.targets();
                        let before = t.len();
                        t.retain(|t| t.object.as_ref().is_none_or(|o| o.0 != name));
                        if t.len() != before {
                            e.set_targets(&t);
                        }
                        e.sel = Sel::None;
                    }
                }
            }
            Sel::Chief(i, j) => {
                let Some(c) = e.doc.chiefs.get_mut(i) else {
                    return;
                };
                match j {
                    Some(j) if !all && c.road.len() > 1 => {
                        Self::builder_road_edit(e, i, |_| crate::pathfind::RoadEdit::Remove(j));
                    }
                    _ => {
                        e.doc.chiefs.remove(i);
                        e.sel = Sel::None;
                    }
                }
            }
            Sel::Static(i) => {
                if i < e.doc.statics.len() {
                    e.doc.statics.remove(i);
                }
                e.sel = Sel::None;
            }
            Sel::Target(i) => {
                let mut t = e.targets();
                if i < t.len() {
                    t.remove(i);
                    e.set_targets(&t);
                }
                e.sel = Sel::None;
            }
            Sel::Born(i) => {
                e.doc.remove_born_place(i);
                e.sel = Sel::None;
            }
            Sel::Front(i) => {
                let mut f = e.fronts();
                if i < f.len() {
                    f.remove(i);
                    e.set_fronts(&f);
                }
                e.sel = Sel::None;
            }
            Sel::Camera(i) => {
                let mut c = e.cameras();
                if i < c.len() {
                    c.remove(i);
                    e.set_cameras(&c);
                }
                e.sel = Sel::None;
            }
            Sel::None => return,
        }
        e.dirty = true;
    }

    /// A row: a label, `-`, the value, `+`; returns −1, 0 or 1.
    fn stepper(&mut self, x: f32, y: f32, w: f32, label: &str, value: &str) -> i32 {
        self.et(x, y + 5.0, label, BLACK);
        let bx = x + w - 170.0;
        let mut d = 0;
        if self.eb(bx, y, 30.0, "-") {
            d = -1;
        }
        let tw = self.hud.text_width(value) * self.fs;
        self.et(bx + 30.0 + (110.0 - tw) / 2.0, y + 5.0, value, BLACK);
        if self.eb(bx + 140.0, y, 30.0, "+") {
            d = 1;
        }
        d
    }

    /// A text box; returns whether it was clicked.
    fn text_box(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, focused: bool) -> bool {
        self.hud.rect(
            x,
            y,
            x + w,
            y + h,
            if focused {
                [1.0; 4]
            } else {
                [0.9, 0.9, 0.88, 1.0]
            },
        );
        let lh = self.elh();
        let lines = self.wrap(text, (w - 12.0) / self.fs);
        let rows = ((h - 6.0) / lh).max(1.0) as usize;
        let skip = lines.len().saturating_sub(rows);
        let mut ty = y + 3.0;
        let n = lines.len();
        for (k, l) in lines.iter().enumerate().skip(skip) {
            let mut l = l.clone();
            if focused && k + 1 == n {
                l.push('_');
            }
            self.et(x + 6.0, ty, &l, BLACK);
            ty += lh;
        }
        if lines.is_empty() && focused {
            self.et(x + 6.0, ty, "_", BLACK);
        }
        let (cx, cy) = self.cursor;
        self.clicked && cx >= x && cx <= x + w && cy >= y && cy <= y + h
    }

    fn builder_panel(&mut self, e: &mut Editor, x: f32, y: f32, w: f32, h: f32, _v: View) {
        self.hud.rect(x, y, x + w, y + h, [0.74, 0.76, 0.77, 1.0]);
        let lh = self.elh() + 10.0;
        // Tabs.
        let tabs = [
            (Tab::Mission, "Mission"),
            (Tab::Air, "Air"),
            (Tab::Ground, "Ground"),
            (Tab::Objects, "Objects"),
            (Tab::Targets, "Goals"),
            (Tab::Bases, "Bases"),
        ];
        let tw = (w - 12.0) / tabs.len() as f32;
        for (k, (t, label)) in tabs.iter().enumerate() {
            let tx = x + 6.0 + tw * k as f32;
            if e.tab == *t {
                self.hud.rect(
                    tx,
                    y + 4.0,
                    tx + tw - 2.0,
                    y + 4.0 + lh,
                    [1.0, 1.0, 1.0, 0.6],
                );
            }
            if self.eb(tx, y + 4.0, tw - 4.0, label) {
                e.tab = *t;
                e.adding = false;
                self.scroll[2] = 0;
            }
        }
        let x0 = x + 10.0;
        let iw = w - 20.0;
        let mut cy = y + lh + 16.0;
        match e.tab {
            Tab::Mission => self.builder_mission_tab(e, x0, &mut cy, iw, y + h),
            Tab::Air => self.builder_air_tab(e, x0, &mut cy, iw, y + h),
            Tab::Ground => self.builder_ground_tab(e, x0, &mut cy, iw, y + h),
            Tab::Objects => self.builder_objects_tab(e, x0, &mut cy, iw, y + h),
            Tab::Targets => self.builder_targets_tab(e, x0, &mut cy, iw, y + h),
            Tab::Bases => self.builder_bases_tab(e, x0, &mut cy, iw, y + h),
        }
    }

    fn builder_mission_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, bottom: f32) {
        let lh = self.elh() + 14.0;
        self.et(x, *cy + 5.0, "Name", BLACK);
        let name = e.name.clone();
        if self.text_box(
            x + 80.0,
            *cy,
            w - 80.0,
            lh - 4.0,
            &name,
            e.focus == Some(Field::Name),
        ) {
            e.focus = Some(Field::Name);
        }
        *cy += lh;
        let d = &mut e.doc;
        let t = d.get_f64("MAIN", "TIME", 12.0);
        let tt = format!("{:02}:{:02}", t as u32, ((t.fract()) * 60.0).round() as u32);
        let s = self.stepper(x, *cy, w, "Time", &tt);
        if s != 0 {
            let v = (t + s as f64 * 0.25).rem_euclid(24.0);
            d.set("MAIN", "TIME", format!("{v}"));
            e.dirty = true;
        }
        *cy += lh;
        let ymd = |d: &MissionDoc, k: &str, def: f64| d.get_f64("SEASON", k, def) as i32;
        for (key, label, def, lo, hi) in [
            ("Year", "Year", 1942, 1930, 1950),
            ("Month", "Month", 6, 1, 12),
            ("Day", "Day", 15, 1, 31),
        ] {
            let v = ymd(d, key, def as f64);
            let s = self.stepper(x, *cy, w, label, &v.to_string());
            if s != 0 {
                d.set("SEASON", key, (v + s).clamp(lo, hi).to_string());
                e.dirty = true;
            }
            *cy += lh;
        }
        let ct = d.get_f64("MAIN", "CloudType", 0.0) as i32;
        let s = self.stepper(x, *cy, w, "Weather", CLOUDS[ct.clamp(0, 6) as usize]);
        if s != 0 {
            d.set("MAIN", "CloudType", (ct + s).clamp(0, 6).to_string());
            e.dirty = true;
        }
        *cy += lh;
        let ch = d.get_f64("MAIN", "CloudHeight", 1000.0);
        let s = self.stepper(x, *cy, w, "Clouds at", &format!("{ch:.0} m"));
        if s != 0 {
            d.set(
                "MAIN",
                "CloudHeight",
                format!("{:.1}", (ch + s as f64 * 100.0).clamp(500.0, 1500.0)),
            );
            e.dirty = true;
        }
        *cy += lh;
        let wd = d.get_f64("WEATHER", "WindDirection", 0.0);
        let s = self.stepper(x, *cy, w, "Wind from", &format!("{wd:.0}°"));
        if s != 0 {
            d.set(
                "WEATHER",
                "WindDirection",
                format!("{:.1}", (wd + s as f64 * 15.0).rem_euclid(360.0)),
            );
            e.dirty = true;
        }
        *cy += lh;
        let ws = d.get_f64("WEATHER", "WindSpeed", 0.0);
        let s = self.stepper(x, *cy, w, "Wind", &format!("{ws:.0} m/s"));
        if s != 0 {
            d.set(
                "WEATHER",
                "WindSpeed",
                format!("{:.1}", (ws + s as f64).clamp(0.0, 15.0)),
            );
            e.dirty = true;
        }
        *cy += lh;
        let p = d.player().unwrap_or("none (dogfight)").to_owned();
        self.et(x, *cy + 5.0, &format!("Player flight: {p}"), BLACK);
        *cy += lh;
        self.et(x, *cy, "Briefing", BLACK);
        *cy += self.elh() + 4.0;
        let desc = e.description.clone();
        let bh = (bottom - *cy - 10.0).max(60.0);
        if self.text_box(x, *cy, w, bh, &desc, e.focus == Some(Field::Description)) {
            e.focus = Some(Field::Description);
        }
    }

    fn army_toggle(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32) -> bool {
        let lh = self.elh() + 14.0;
        let label = if e.army == 2 {
            "Side: Blue"
        } else {
            "Side: Red"
        };
        let hit = self.eb(x, *cy, w, label);
        if hit {
            e.army = 3 - e.army.clamp(1, 2);
            self.scroll[2] = 0;
        }
        *cy += lh;
        hit
    }

    fn builder_air_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, bottom: f32) {
        let lh = self.elh() + 14.0;
        self.army_toggle(e, x, cy, w);
        let planes: Vec<usize> = (0..self.planes.len())
            .filter(|&i| self.planes[i].army == e.army || !(1..=2).contains(&self.planes[i].army))
            .collect();
        let names: Vec<String> = planes
            .iter()
            .map(|&i| self.planes[i].name.clone())
            .collect();
        let cur = planes
            .iter()
            .position(|&i| i == e.plane)
            .unwrap_or(usize::MAX);
        let rows = 8;
        if let Some(k) = self.list(x, *cy, w, rows, &names, cur, 2) {
            e.plane = planes[k];
        }
        *cy += (self.elh() + 4.0) * rows as f32 + 10.0;
        let half = (w - 6.0) / 2.0;
        if self.eb(x, *cy, half, "New flight") {
            if let Some(p) = self.planes.get(e.plane) {
                let class = p.class.clone();
                let weapons = self
                    .qmb_weapons(&class)
                    .first()
                    .cloned()
                    .unwrap_or("default".into());
                let name = e.doc.free_wing_name(Editor::regiment(e.army));
                e.doc.wings.push(WingDoc {
                    name,
                    lines: vec![
                        ("Planes".into(), "2".into()),
                        ("Skill".into(), "1".into()),
                        ("Class".into(), class),
                        ("Fuel".into(), "100".into()),
                        ("weapons".into(), weapons),
                    ],
                    way: Vec::new(),
                });
                e.sel = Sel::Wing(e.doc.wings.len() - 1, None);
                e.adding = true;
                e.dirty = true;
            }
        }
        let Sel::Wing(i, j) = e.sel else {
            *cy += lh;
            self.et(x, *cy, "Choose an aircraft and press", BLACK);
            self.et(x, *cy + 20.0, "New flight, then click the route.", BLACK);
            return;
        };
        let label = if e.adding {
            "Adding points"
        } else {
            "Add points"
        };
        if self.eb(x + half + 6.0, *cy, half, label) {
            e.adding = !e.adding;
        }
        *cy += lh;
        if i >= e.doc.wings.len() {
            e.sel = Sel::None;
            return;
        }
        let name = e.doc.wings[i].name.clone();
        let is_player = e.doc.player() == Some(name.as_str());
        if self.eb(
            x,
            *cy,
            half,
            if is_player {
                "Player: yes"
            } else {
                "Player: no"
            },
        ) {
            e.doc.set_player(if is_player { None } else { Some(&name) });
            if !is_player {
                let army = Editor::wing_army(&e.doc.wings[i]);
                e.doc.set("MAIN", "army", army.to_string());
            }
            e.dirty = true;
        }
        if self.eb(x + half + 6.0, *cy, half, "Delete flight") {
            self.builder_delete(e, true);
            return;
        }
        *cy += lh;
        let w8 = &e.doc.wings[i];
        let class = w8.class().to_owned();
        let pretty = self
            .planes
            .iter()
            .find(|p| p.class == class)
            .map_or(class.clone(), |p| p.name.clone());
        self.et(x, *cy, &format!("{name}: {pretty}"), BLACK);
        *cy += self.elh() + 8.0;
        if self.eb(x, *cy, w, "Use the chosen aircraft") {
            if let Some(p) = self.planes.get(e.plane) {
                let c = p.class.clone();
                let weapons = self
                    .qmb_weapons(&c)
                    .first()
                    .cloned()
                    .unwrap_or("default".into());
                let wg = &mut e.doc.wings[i];
                wg.set("Class", c);
                wg.set("weapons", weapons);
                e.dirty = true;
            }
        }
        *cy += lh;
        let n = e.doc.wings[i].planes() as i32;
        let s = self.stepper(x, *cy, w, "Planes", &n.to_string());
        if s != 0 {
            e.doc.wings[i].set("Planes", (n + s).clamp(1, 4).to_string());
            e.dirty = true;
        }
        *cy += lh;
        let sk = e.doc.wings[i].skill() as i32;
        let s = self.stepper(x, *cy, w, "Skill", SKILLS[sk.clamp(0, 3) as usize]);
        if s != 0 {
            e.doc.wings[i].set_skill((sk + s).clamp(0, 3) as u8);
            e.dirty = true;
        }
        *cy += lh;
        let fuel = e.doc.wings[i]
            .get("Fuel")
            .and_then(|f| f.parse::<i32>().ok())
            .unwrap_or(100);
        let s = self.stepper(x, *cy, w, "Fuel", &format!("{fuel}%"));
        if s != 0 {
            e.doc.wings[i].set("Fuel", (fuel + s * 10).clamp(10, 100).to_string());
            e.dirty = true;
        }
        *cy += lh;
        let loadouts = self.qmb_weapons(&class);
        let cur_w = e.doc.wings[i]
            .get("weapons")
            .unwrap_or("default")
            .to_owned();
        let k = loadouts.iter().position(|l| *l == cur_w).unwrap_or(0) as i32;
        let s = self.stepper(x, *cy, w, "Arms", &cur_w);
        if s != 0 && !loadouts.is_empty() {
            let n = loadouts.len() as i32;
            e.doc.wings[i].set("weapons", loadouts[(k + s).rem_euclid(n) as usize].clone());
            e.dirty = true;
        }
        *cy += lh;
        let start = e.doc.wings[i]
            .get("StartTime")
            .and_then(|f| f.parse::<i32>().ok())
            .unwrap_or(0);
        let s = self.stepper(x, *cy, w, "Start after", &format!("{start} min"));
        if s != 0 {
            let v = (start + s).max(0);
            if v == 0 {
                e.doc.wings[i].remove("StartTime");
            } else {
                e.doc.wings[i].set("StartTime", v.to_string());
            }
            e.dirty = true;
        }
        *cy += lh;
        // The selected waypoint.
        let Some(j) = j.filter(|&j| j < e.doc.wings[i].way.len()) else {
            return;
        };
        if *cy + lh * 4.0 > bottom {
            return;
        }
        self.hud.rect(x, *cy, x + w, *cy + 1.0, BLACK);
        *cy += 6.0;
        let p = e.doc.wings[i].way[j].clone();
        let k = KINDS.iter().position(|k| *k == p.base()).unwrap_or(0) as i32;
        let s = self.stepper(x, *cy, w, &format!("Waypoint {}", j + 1), KINDS[k as usize]);
        if s != 0 {
            let kind = KINDS[(k + s).rem_euclid(4) as usize];
            let q = &mut e.doc.wings[i].way[j];
            q.kind = kind.to_owned();
            set_triggers(q, None);
            if matches!(kind, "TAKEOFF" | "LANDING") {
                (q.z, q.speed) = (0.0, 0.0);
                // Onto the nearest runway end within 3 km.
                let near = e
                    .runways
                    .iter()
                    .flat_map(|r| [r.first(), r.last()])
                    .flatten()
                    .map(|p| (p[0] as f64, p[1] as f64))
                    .min_by(|a, b| {
                        let d = |p: &(f64, f64)| (p.0 - q.x).powi(2) + (p.1 - q.y).powi(2);
                        d(a).total_cmp(&d(b))
                    })
                    .filter(|p| (p.0 - q.x).hypot(p.1 - q.y) < 3000.0);
                if let Some(p) = near {
                    (q.x, q.y) = p;
                }
            } else if q.z == 0.0 {
                (q.z, q.speed) = (500.0, 300.0);
            }
            e.dirty = true;
        }
        *cy += lh;
        // The subtype, and its `TRIGGERS` numbers.
        if let Some((_, subs)) = SUBTYPES.iter().find(|(b, _)| *b == p.base()) {
            let suffix = &p.kind[p.base().len()..];
            let at = subs.iter().position(|(sfx, _)| *sfx == suffix).unwrap_or(0) as i32;
            let s = self.stepper(x, *cy, w, "Type", subs[at as usize].1);
            if s != 0 {
                let (sfx, _) = subs[(at + s).rem_euclid(subs.len() as i32) as usize];
                let q = &mut e.doc.wings[i].way[j];
                q.kind = format!("{}{sfx}", p.base());
                let defaults: Option<&[f64]> = match (p.base(), sfx) {
                    (_, "") | ("LANDING", _) => None,
                    ("TAKEOFF", _) => Some(&[0.0, 0.0, 20.0, 0.0]),
                    _ => Some(&[0.0, 10.0, 0.0, 5.0, 0.0]),
                };
                // Keep the numbers when staying within take-offs or patterns.
                let keep = triggers(q).filter(|t| defaults.is_some_and(|d| d.len() == t.len()));
                set_triggers(q, keep.as_deref().or(defaults));
                e.dirty = true;
            }
            *cy += lh;
            let t = triggers(&e.doc.wings[i].way[j]);
            // Take-offs: delay and spacing; patterns: rounds, delay, turn, size, climb.
            let fields: &[(usize, &str, f64, f64, f64, &str)] = match t.as_ref().map(Vec::len) {
                Some(4) => &[
                    (1, "Delay", 1.0, 0.0, 600.0, "min"),
                    (2, "Spacing", 5.0, 0.0, 500.0, "m"),
                ],
                Some(5) => &[
                    (0, "Rounds", 1.0, 0.0, 50.0, ""),
                    (1, "Time", 1.0, 0.0, 600.0, "min"),
                    (2, "Turn", 15.0, 0.0, 345.0, "deg"),
                    (3, "Size", 1.0, 1.0, 100.0, "km"),
                    (4, "Climb", 100.0, -5000.0, 5000.0, "m"),
                ],
                _ => &[],
            };
            for &(n, label, step, lo, hi, unit) in fields {
                let Some(mut t) = t.clone() else { break };
                let s = self.stepper(x, *cy, w, label, &format!("{} {unit}", t[n]));
                if s != 0 {
                    t[n] = if label == "Turn" {
                        (t[n] + step * s as f64).rem_euclid(360.0)
                    } else {
                        (t[n] + step * s as f64).clamp(lo, hi)
                    };
                    set_triggers(&mut e.doc.wings[i].way[j], Some(&t));
                    e.dirty = true;
                }
                *cy += lh;
            }
        }
        if !matches!(p.base(), "TAKEOFF" | "LANDING") {
            let s = self.stepper(x, *cy, w, "Altitude", &format!("{:.0} m", p.z));
            if s != 0 {
                e.doc.wings[i].way[j].z = (p.z + s as f64 * 100.0).clamp(50.0, 15_000.0);
                e.dirty = true;
            }
            *cy += lh;
            let s = self.stepper(x, *cy, w, "Speed", &format!("{:.0} km/h", p.speed));
            if s != 0 {
                e.doc.wings[i].way[j].speed = (p.speed + s as f64 * 10.0).clamp(100.0, 1000.0);
                e.dirty = true;
            }
            *cy += lh;
        }
        if let Some((t, k)) = p.target() {
            self.et(x, *cy + 5.0, &format!("Target: {t} ({})", k + 1), BLACK);
            if self.eb(x + w - 90.0, *cy, 90.0, "Clear") {
                e.doc.wings[i].way[j].set_target(None);
                e.dirty = true;
            }
        }
    }

    fn builder_ground_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, _bottom: f32) {
        let lh = self.elh() + 14.0;
        self.army_toggle(e, x, cy, w);
        if e.chief_types.is_empty() {
            return;
        }
        e.chief_cat = e.chief_cat.min(e.chief_types.len() - 1);
        let cat = e.chief_types[e.chief_cat].0.clone();
        let s = self.stepper(x, *cy, w, "Kind", &cat);
        if s != 0 {
            let n = e.chief_types.len() as i32;
            e.chief_cat = (e.chief_cat as i32 + s).rem_euclid(n) as usize;
            e.chief_pick = 0;
            self.scroll[2] = 0;
        }
        *cy += lh;
        let items: Vec<String> = e.chief_types[e.chief_cat]
            .2
            .iter()
            .map(|t| t.split_once('.').map_or(t.clone(), |(_, n)| n.to_owned()))
            .collect();
        let rows = 10;
        if let Some(k) = self.list(x, *cy, w, rows, &items, e.chief_pick, 2) {
            e.chief_pick = k;
        }
        *cy += (self.elh() + 4.0) * rows as f32 + 10.0;
        let half = (w - 6.0) / 2.0;
        if self.eb(x, *cy, half, "New column") {
            let (_, ship, list) = &e.chief_types[e.chief_cat];
            if let Some(kind) = list.get(e.chief_pick) {
                let value = if *ship {
                    format!("{kind} {} 0 2 1.0", e.army)
                } else {
                    format!("{kind} {}", e.army)
                };
                let name = e.doc.free_chief_name();
                e.doc.chiefs.push(ChiefDoc {
                    name,
                    value,
                    road: Vec::new(),
                });
                e.sel = Sel::Chief(e.doc.chiefs.len() - 1, None);
                e.adding = true;
                e.dirty = true;
            }
        }
        let Sel::Chief(i, _) = e.sel else {
            return;
        };
        if i >= e.doc.chiefs.len() {
            e.sel = Sel::None;
            return;
        }
        let label = if e.adding {
            "Adding points"
        } else {
            "Add points"
        };
        if self.eb(x + half + 6.0, *cy, half, label) {
            e.adding = !e.adding;
        }
        *cy += lh;
        let c = &e.doc.chiefs[i];
        let text = format!("{}: {}", c.name, c.kind());
        let army = c.army();
        self.et(x, *cy + 5.0, &text, BLACK);
        *cy += lh;
        if self.eb(x, *cy, half, if army == 2 { "Blue" } else { "Red" }) {
            e.doc.chiefs[i].set_army(3 - army.clamp(1, 2));
            e.dirty = true;
        }
        if self.eb(x + half + 6.0, *cy, half, "Delete column") {
            self.builder_delete(e, true);
            return;
        }
        *cy += lh;
        if e.doc.chiefs[i].road.len() < 2 {
            self.et(x, *cy, "A column needs two points.", BLACK);
        }
    }

    fn builder_objects_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, _bottom: f32) {
        let lh = self.elh() + 14.0;
        self.army_toggle(e, x, cy, w);
        if e.static_types.is_empty() {
            return;
        }
        e.static_cat = e.static_cat.min(e.static_types.len() - 1);
        let cat = e.static_types[e.static_cat].0.clone();
        let s = self.stepper(x, *cy, w, "Kind", &cat);
        if s != 0 {
            let n = e.static_types.len() as i32;
            e.static_cat = (e.static_cat as i32 + s).rem_euclid(n) as usize;
            e.static_pick = 0;
            self.scroll[2] = 0;
        }
        *cy += lh;
        let items: Vec<String> = e.static_types[e.static_cat]
            .1
            .iter()
            .map(|t| t.0.clone())
            .collect();
        let rows = 10;
        if let Some(k) = self.list(x, *cy, w, rows, &items, e.static_pick, 2) {
            e.static_pick = k;
        }
        *cy += (self.elh() + 4.0) * rows as f32 + 10.0;
        let s = self.stepper(x, *cy, w, "Heading", &format!("{:.0}°", e.static_yaw));
        if s != 0 {
            e.static_yaw = (e.static_yaw + s as f64 * 15.0).rem_euclid(360.0);
            if let Sel::Static(i) = e.sel {
                if let Some(o) = e.doc.statics.get_mut(i) {
                    o.yaw = e.static_yaw;
                    e.dirty = true;
                }
            }
        }
        *cy += lh;
        let half = (w - 6.0) / 2.0;
        let label = if e.adding { "Placing" } else { "Place" };
        if self.eb(x, *cy, half, label) {
            e.adding = !e.adding;
        }
        let Sel::Static(i) = e.sel else {
            return;
        };
        if i >= e.doc.statics.len() {
            e.sel = Sel::None;
            return;
        }
        if self.eb(x + half + 6.0, *cy, half, "Delete") {
            self.builder_delete(e, false);
            return;
        }
        *cy += lh;
        let o = &e.doc.statics[i];
        let text = format!("{}: {}", o.name, o.class.rsplit('$').next().unwrap_or(""));
        let army = o.army;
        self.et(x, *cy + 5.0, &text, BLACK);
        *cy += lh;
        if self.eb(x, *cy, half, if army == 2 { "Blue" } else { "Red" }) {
            e.doc.statics[i].army = 3 - army.clamp(1, 2);
            e.dirty = true;
        }
    }

    /// Born places: where players of a dogfight start (at airfields within the radius).
    fn builder_bases_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, bottom: f32) {
        let lh = self.elh() + 14.0;
        self.army_toggle(e, x, cy, w);
        let half = (w - 6.0) / 2.0;
        let base_label = if e.adding && !e.adding_front && !e.adding_cam {
            "Placing base"
        } else {
            "Place base"
        };
        if self.eb(x, *cy, half, base_label) {
            e.adding = !(e.adding && !e.adding_front && !e.adding_cam);
            e.adding_front = false;
            e.adding_cam = false;
        }
        let front_label = if e.adding && e.adding_front {
            "Placing front"
        } else {
            "Front marker"
        };
        if self.eb(x + half + 6.0, *cy, half, front_label) {
            e.adding = !(e.adding && e.adding_front);
            e.adding_front = true;
            e.adding_cam = false;
        }
        *cy += lh;
        let cam_label = if e.adding && e.adding_cam {
            "Placing camera"
        } else {
            "Static camera"
        };
        if self.eb(x, *cy, half, cam_label) {
            e.adding = !(e.adding && e.adding_cam);
            e.adding_cam = true;
            e.adding_front = false;
        }
        *cy += lh;
        if let Sel::Camera(i) = e.sel {
            let mut c = e.cameras();
            if let Some(&(cx, cy_, h, army)) = c.get(i) {
                self.et(x, *cy + 5.0, &format!("Static camera {}", i + 1), BLACK);
                if self.eb(x + half + 6.0, *cy, half, "Delete") {
                    self.builder_delete(e, false);
                    return;
                }
                *cy += lh;
                // Who may use it: everyone, red or blue.
                let side = ["Everyone", "Red", "Blue"][army.min(2) as usize];
                let s = self.stepper(x, *cy, w, "Side", side);
                if s != 0 {
                    c[i].3 = (army as i32 + s).rem_euclid(3) as u8;
                    e.set_cameras(&c);
                }
                *cy += lh;
                let s = self.stepper(x, *cy, w, "Height", &format!("{h:.0} m"));
                if s != 0 {
                    let step = if h + s as f64 * 1.0 < 20.0 || (h < 20.0 && s > 0) {
                        1.0
                    } else if h < 200.0 || (h == 200.0 && s < 0) {
                        10.0
                    } else {
                        100.0
                    };
                    c[i] = (cx, cy_, (h + s as f64 * step).clamp(2.0, 10_000.0), army);
                    e.set_cameras(&c);
                }
                *cy += lh;
            }
        }
        if let Sel::Front(i) = e.sel {
            let mut f = e.fronts();
            if let Some(&(fx, fy, army)) = f.get(i) {
                self.et(x, *cy + 5.0, &format!("Front marker {}", i + 1), BLACK);
                if self.eb(x + half + 6.0, *cy, half, "Delete") {
                    self.builder_delete(e, false);
                    return;
                }
                *cy += lh;
                if self.eb(x, *cy, half, if army == 2 { "Blue" } else { "Red" }) {
                    f[i] = (fx, fy, 3 - army.clamp(1, 2));
                    e.set_fronts(&f);
                }
                *cy += lh;
            }
        }
        let born = e.born();
        if let Sel::Born(i) = e.sel {
            if let Some(&(army, r, bx, by)) = born.get(i) {
                self.et(x, *cy + 5.0, &format!("Base {}", i + 1), BLACK);
                if self.eb(x + half + 6.0, *cy, half, "Delete") {
                    self.builder_delete(e, false);
                    return;
                }
                *cy += lh;
                if self.eb(x, *cy, half, if army == 2 { "Blue" } else { "Red" }) {
                    e.set_born(i, 3 - army.clamp(1, 2), r, bx, by);
                }
                *cy += lh;
                let s = self.stepper(x, *cy, w, "Radius", &format!("{r:.0} m"));
                if s != 0 {
                    e.set_born(
                        i,
                        army,
                        (r + s as f64 * 100.0).clamp(500.0, 10_000.0),
                        bx,
                        by,
                    );
                }
                *cy += lh;
                // The aircraft allowed there: a click adds or removes one; none listed is all.
                let allowed = e.born_planes(i);
                let is_on = |k: usize| {
                    allowed
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(&self.planes[k].key))
                };
                // The allowed first, then the rest of the side's aircraft.
                let mut side: Vec<usize> = (0..self.planes.len())
                    .filter(|&k| {
                        is_on(k)
                            || self.planes[k].army == army
                            || !(1..=2).contains(&self.planes[k].army)
                    })
                    .collect();
                side.sort_by_key(|&k| !is_on(k));
                let items: Vec<String> = side
                    .iter()
                    .map(|&k| {
                        let p = &self.planes[k];
                        let on = allowed.iter().any(|a| a.eq_ignore_ascii_case(&p.key));
                        format!("{} {}", if on { "[x]" } else { "[  ]" }, p.name)
                    })
                    .collect();
                self.et(
                    x,
                    *cy + 2.0,
                    if allowed.is_empty() {
                        "Aircraft: all (click to limit)"
                    } else {
                        "Aircraft allowed:"
                    },
                    BLACK,
                );
                *cy += self.elh() + 6.0;
                let rows = 8;
                if let Some(k) = self.list(x, *cy, w, rows, &items, usize::MAX, 2) {
                    let key = self.planes[side[k]].key.clone();
                    let mut list = allowed.clone();
                    match list.iter().position(|a| a.eq_ignore_ascii_case(&key)) {
                        Some(p) => {
                            list.remove(p);
                        }
                        None => list.push(key),
                    }
                    e.set_born_planes(i, &list);
                }
                *cy += (self.elh() + 4.0) * rows as f32 + 10.0;
            }
        }
        // Respawn times of destroyed objects in dogfights (`[RespawnTime]`, seconds).
        if *cy + lh * 6.0 < bottom {
            self.et(x, *cy + 2.0, "Respawn of destroyed objects:", BLACK);
            *cy += self.elh() + 8.0;
            for kind in RESPAWN_KINDS {
                let t = e.respawn(kind);
                let label = if t % 60 == 0 {
                    format!("{} min", t / 60)
                } else {
                    format!("{t} s")
                };
                let st = self.stepper(x, *cy, w, kind, &label);
                if st != 0 {
                    // 5-minute steps from 1 minute up to 1000 hours; the original builder
                    // writes all five kinds.
                    let m = ((t / 60) as i32 + st * 5).clamp(1, 60_000);
                    let m = if st < 0 && t / 60 <= 5 { 1 } else { m };
                    let all: Vec<u32> = RESPAWN_KINDS
                        .iter()
                        .map(|k| {
                            if *k == kind {
                                m as u32 * 60
                            } else {
                                e.respawn(k)
                            }
                        })
                        .collect();
                    for (k, v) in RESPAWN_KINDS.iter().zip(all) {
                        e.doc.set("RespawnTime", k, v.to_string());
                    }
                    e.dirty = true;
                }
                *cy += lh;
            }
        }
    }

    fn builder_targets_tab(&mut self, e: &mut Editor, x: f32, cy: &mut f32, w: f32, _bottom: f32) {
        let lh = self.elh() + 14.0;
        let kinds: Vec<String> = TARGET_KINDS.iter().map(|s| s.to_string()).collect();
        let rows = kinds.len();
        if let Some(k) = self.list(x, *cy, w, rows, &kinds, e.target_kind as usize, 2) {
            e.target_kind = k as u8;
        }
        *cy += (self.elh() + 4.0) * rows as f32 + 10.0;
        const IMP: [&str; 3] = ["Primary", "Secondary", "Hidden"];
        let s = self.stepper(
            x,
            *cy,
            w,
            "Importance",
            IMP[e.target_importance.min(2) as usize],
        );
        if s != 0 {
            e.target_importance = (e.target_importance as i32 + s).rem_euclid(3) as u8;
        }
        *cy += lh;
        let half = (w - 6.0) / 2.0;
        let label = if e.adding { "Placing" } else { "Place" };
        if self.eb(x, *cy, half, label) {
            e.adding = !e.adding;
        }
        let Sel::Target(i) = e.sel else {
            return;
        };
        let mut all = e.targets();
        if i >= all.len() {
            e.sel = Sel::None;
            return;
        }
        if self.eb(x + half + 6.0, *cy, half, "Delete") {
            self.builder_delete(e, false);
            return;
        }
        *cy += lh;
        let t = all[i].clone();
        let what = match &t.object {
            Some((n, ..)) => format!("{}: {n}", TARGET_KINDS[t.kind as usize]),
            None => TARGET_KINDS[t.kind as usize].to_owned(),
        };
        self.et(x, *cy + 5.0, &what, BLACK);
        *cy += lh;
        let mut changed = false;
        let s = self.stepper(x, *cy, w, "Importance", IMP[t.importance.min(2) as usize]);
        if s != 0 {
            all[i].importance = (t.importance as i32 + s).rem_euclid(3) as u8;
            changed = true;
        }
        *cy += lh;
        if area_kind(t.kind) {
            let s = self.stepper(x, *cy, w, "Radius", &format!("{:.0} m", t.radius));
            if s != 0 {
                all[i].radius = (t.radius + s as f64 * 100.0).clamp(100.0, 3000.0);
                changed = true;
            }
            *cy += lh;
        }
        if t.kind != 3 {
            let s = self.stepper(x, *cy, w, "Share", &format!("{}%", t.percent));
            if s != 0 {
                all[i].percent = (t.percent as i32 + s * 10).clamp(0, 100) as u32;
                changed = true;
            }
            *cy += lh;
        } else if self.eb(
            x,
            *cy,
            w,
            if t.land {
                "Land there: yes"
            } else {
                "Land there: no"
            },
        ) {
            all[i].land = !t.land;
            changed = true;
        }
        if t.kind == 3 {
            *cy += lh;
        }
        let m = t.minutes.unwrap_or(0) as i32;
        let s = self.stepper(
            x,
            *cy,
            w,
            "Time limit",
            &if m == 0 {
                "none".to_owned()
            } else {
                format!("{m} min")
            },
        );
        if s != 0 {
            let v = (m + s * 5).clamp(0, 720);
            all[i].minutes = (v > 0).then_some(v as u32);
            changed = true;
        }
        if changed {
            e.set_targets(&all);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn objective_lines() {
        for line in [
            "1 0 0 0 250 131683 84266 900",
            "0 2 0 0 1000 136017 86795 0 1 IJN_AG_763z11 135929 87051",
            "3 0 1 330 501 286523 30161 3000",
        ] {
            assert_eq!(target_text(&parse_target(line)), line);
        }
        let t = parse_target("3 0 1 330 501 286523 30161 3000");
        assert_eq!((t.minutes, t.percent, t.land), (Some(330), 50, true));
        // What the runtime reads back.
        let m = il2_formats::mission::Mission::parse(
            format!("[Target]\n  {}\n", target_text(&t)).as_bytes(),
        );
        assert_eq!(m.objectives[0].timeout, Some(330));
        assert!(m.objectives[0].land);
    }

    #[test]
    fn names_and_escapes() {
        assert_eq!(file_stem(" My mission! "), "My_mission_");
        assert_eq!(escape("a\nb ä"), "a\\nb \\u00e4");
        let p = il2_formats::properties::parse(
            format!("Description {}\n", escape("x\ny ä")).as_bytes(),
        );
        assert_eq!(p.get("Description").map(String::as_str), Some("x\ny ä"));
    }
}
