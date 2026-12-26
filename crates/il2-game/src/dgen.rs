//! Dynamic campaign missions from the install's DGen data (`docs/behavior/campaign.md`, "Dynamic
//! campaigns"). OpenIL2's own generator: the runtime ships the original generator only as a
//! Windows program (`DGen.exe`).

use il2_formats::SectFile;
use il2_vfs::Vfs;
use std::collections::HashMap;
use std::path::Path;

/// A flight of an operation: count and role letters (`2Y`, `6Bx`, `4F`).
#[derive(Clone, Debug)]
pub struct Flight {
    pub n: u32,
    pub role: String,
}

#[derive(Clone, Debug)]
pub struct Op {
    pub name: String,
    /// The days it runs (`start:end`, `yMMDD`), if given.
    pub window: Option<(u32, u32)>,
    /// The operation line it comes from: Pacific operations have one entry per line of their
    /// macro, and one of them is flown.
    pub group: usize,
    /// Red's flights, blue's flights.
    pub sides: [Vec<Flight>; 2],
}

pub struct Theater {
    pub name: String,
    /// The map folder (`maps/<map>/`).
    pub map: String,
    /// The prefix of the forces files (`<files>Red.mis`, `Blue`, `Topo`): the `.DB`'s first line
    /// is `map` or `map:files`, and `files` defaults to the theater's name.
    pub files: String,
    /// (weight, name)
    pub towns: Vec<(u32, String)>,
    /// Dates (`yMMDD`, year 194y) of the campaign's days.
    pub dates: Vec<u32>,
    /// The front's movement: points per date (`[Schedule]`).
    pub schedule: Vec<(u32, i32)>,
    /// Pacific theaters: the sorties flown on each `dates` entry (`[Schedule]`'s third
    /// number, at least 1).
    pub per_day: Vec<u32>,
    /// Planes in service: (count, class without `air.`).
    pub planes: Vec<(u32, String)>,
    pub ops: Vec<Op>,
    /// `[Links]`: (operation flown, next after success, next after failure); `None` for
    /// `oNone`, the normal choice.
    pub links: Vec<(String, Option<String>, Option<String>)>,
}

/// DGen's options from the install's `conf.ini`: every line not starting with `;` is searched
/// for the option's name, wherever it stands (DGen reads them so).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// `CampaignLength`: `=Long` 1, `=Medium` 2, `=Short` 5, `=VeryShort` 9 schedule dates
    /// folded into each kept one; 0 (no such line, or another value) keeps them all.
    pub length: usize,
    /// `NoBadWeather`: cloud types above 3 become 3.
    pub no_bad_weather: bool,
    /// `RandomFlights=<n>`: background flights, 0 to 5 (negative: 1); 2 by default.
    pub random_flights: usize,
    /// `MaxFLAK=<n>`: the enemy's heavy anti-aircraft guns kept, 0 to 100; 10 by default.
    pub max_flak: u32,
    /// `AirIntensity=Low|Medium|High`: 0, 1 (default) or 2; the size of the flights.
    pub air_intensity: u8,
    /// `HistoricalRanks` (the key anywhere on a line): the ranks of replacement pilots.
    pub historical_ranks: bool,
    /// `UseParachutes` (the key anywhere on a line): blue crews keep their parachutes before
    /// July 1942 too.
    pub use_parachutes: bool,
    /// `CampaignDifficulty=` / `CampaignAI=` `Easy|Normal|Hard`: 0, 1 (default) or 2; the AI's
    /// skill, one level up for the player's side and down for the enemy's when easy, the other
    /// way when hard (`CampaignAI` sets only this; DGen's mission part does nothing).
    pub campaign_ai: u8,
    /// `MissionDistance=<km>`: the preferred distance of European places from the home
    /// airfield, in metres; 60 001 ("Any") by default.
    pub mission_distance: f64,
    /// `GroundIntensity=Low|Medium|High`: 0, 1 (default) or 2.
    pub ground_intensity: u8,
    /// `NoActiveFrontline` (the key anywhere on a line).
    pub no_active_frontline: bool,
    /// `NoAirfieldHighlight`: the light anti-aircraft guns by the airfields are left out too.
    pub no_airfield_highlight: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            length: 0,
            no_bad_weather: false,
            random_flights: 2,
            max_flak: 10,
            air_intensity: 1,
            historical_ranks: false,
            use_parachutes: false,
            campaign_ai: 1,
            mission_distance: ANY_DISTANCE,
            ground_intensity: 1,
            no_active_frontline: false,
            no_airfield_highlight: false,
        }
    }
}

impl Options {
    pub fn parse(conf: &str) -> Options {
        let mut o = Options::default();
        for l in conf.lines().filter(|l| !l.starts_with(';')) {
            if l.contains("CampaignLength") {
                o.length = if l.contains("=Long") {
                    1
                } else if l.contains("=Medium") {
                    2
                } else if l.contains("=Short") {
                    5
                } else if l.contains("=VeryShort") {
                    9
                } else {
                    0
                };
            }
            if l.contains("NoBadWeather") {
                o.no_bad_weather = true;
            }
            if l.contains("HistoricalRanks") {
                o.historical_ranks = true;
            }
            if l.contains("UseParachutes") {
                o.use_parachutes = true;
            }
            if l.contains("NoActiveFrontline") {
                o.no_active_frontline = true;
            }
            if l.contains("NoAirfieldHighlight") {
                o.no_airfield_highlight = true;
            }
            if l.contains("GroundIntensity") {
                for (word, v) in [("High", 2), ("Medium", 1), ("Low", 0)] {
                    if l.contains(word) {
                        o.ground_intensity = v;
                        break;
                    }
                }
            }
            for key in ["CampaignDifficulty", "CampaignAI"] {
                if l.contains(key) {
                    for (word, v) in [("Hard", 2), ("Normal", 1), ("Easy", 0)] {
                        if l.contains(word) {
                            o.campaign_ai = v;
                            break;
                        }
                    }
                }
            }
            // `sscanf(line, "Key=%ld")`: the number right after the key at the line's start.
            let num = |key: &str| -> Option<i64> {
                let rest = l.strip_prefix(key)?;
                let end = rest
                    .char_indices()
                    .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
                    .map_or(rest.len(), |(i, _)| i);
                rest[..end].parse().ok()
            };
            if let Some(v) = num("RandomFlights=") {
                o.random_flights = if v < 0 { 1 } else { v.min(5) as usize };
            }
            if let Some(v) = num("MissionDistance=") {
                o.mission_distance = if v > 0 {
                    v as f64 * 1000.0
                } else {
                    ANY_DISTANCE
                };
            }
            if let Some(v) = num("MaxFLAK=") {
                o.max_flak = v.clamp(0, 100) as u32;
            }
            // The value anywhere on the key's line, `High` first.
            if l.contains("AirIntensity") {
                for (word, v) in [("High", 2), ("Medium", 1), ("Low", 0)] {
                    if l.contains(word) {
                        o.air_intensity = v;
                        break;
                    }
                }
            }
        }
        o
    }

    pub fn read(root: &Path) -> Options {
        Options::parse(&latin1(
            &std::fs::read(root.join("conf.ini")).unwrap_or_default(),
        ))
    }
}

/// `CampaignLength`: DGen writes a condensed copy of the `[Schedule]` keeping dates 0, n + 1,
/// 2(n + 1)…, each with the points of the dates since the last one kept (its own included);
/// what is left after the last kept date goes on the last date.
pub fn condense(schedule: &[(u32, i32)], n: usize) -> Vec<(u32, i32)> {
    if n == 0 {
        return schedule.to_vec();
    }
    let mut out = Vec::new();
    let mut sum = 0;
    for (i, &(d, p)) in schedule.iter().enumerate() {
        sum += p;
        if i % (n + 1) == 0 {
            out.push((d, sum));
            sum = 0;
        }
    }
    if sum != 0 {
        if let Some(&(d, _)) = schedule.last() {
            out.push((d, sum));
        }
    }
    out
}

fn latin1(d: &[u8]) -> String {
    d.iter().map(|&b| b as char).collect()
}

/// Theaters: the `*.DB` files of `DGen/`.
pub fn theaters(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(root.join("DGen"))
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("db")) {
                        Some(p.file_stem()?.to_string_lossy().into_owned())
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

pub fn load(root: &Path, name: &str) -> Result<Theater, String> {
    let dir = root.join("DGen");
    let text = latin1(&std::fs::read(dir.join(format!("{name}.DB"))).map_err(|e| e.to_string())?);
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim();
    let (map, files) = match first.split_once(':') {
        Some((m, f)) => (m.trim().to_owned(), f.trim().to_owned()),
        None => (first.to_owned(), name.to_owned()),
    };
    let mut t = Theater {
        name: name.to_owned(),
        map,
        files,
        towns: Vec::new(),
        dates: Vec::new(),
        schedule: Vec::new(),
        per_day: Vec::new(),
        planes: Vec::new(),
        ops: Vec::new(),
        links: Vec::new(),
    };
    let mut sect = String::new();
    for line in lines {
        let l = line.trim();
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        if l.starts_with('[') {
            sect = l[1..l.find(']').unwrap_or(l.len())].to_owned();
            if sect == "Operations" {
                // `[Operations] <<normal.dat easy.dat hard.dat`: the first (normal) file.
                if let Some(file) = l
                    .split("<<")
                    .nth(1)
                    .and_then(|f| f.split_whitespace().next())
                {
                    if let Ok(d) = std::fs::read(dir.join(file)) {
                        t.ops.extend(ops(&latin1(&d)));
                    }
                }
            }
            continue;
        }
        let mut tok = l.split_whitespace();
        match sect.as_str() {
            "Towns" => {
                if let (Some(w), Some(n)) = (tok.next().and_then(|w| w.parse().ok()), tok.next()) {
                    t.towns.push((w, n.to_owned()));
                }
            }
            "Schedule" => {
                if let Some(d) = tok.next().and_then(|d| d.parse().ok()) {
                    t.dates.push(d);
                    let p = tok.next().and_then(|p| p.parse().ok()).unwrap_or(0);
                    t.schedule.push((d, p));
                    let n = tok.next().and_then(|n| n.parse().ok()).unwrap_or(1u32);
                    t.per_day.push(n.max(1));
                }
            }
            "Planes" => {
                if let (Some(n), Some(c)) = (tok.next().and_then(|n| n.parse().ok()), tok.next()) {
                    t.planes.push((n, c.to_owned()));
                }
            }
            "Operations" => t.ops.extend(ops(l)),
            "Links" => {
                let f: Vec<&str> = l.split_whitespace().collect();
                if f.len() >= 4 && f[0].starts_with('o') {
                    let op = |n: &str| (n != "oNone").then(|| n.to_owned());
                    t.links.push((f[0].to_owned(), op(f[1]), op(f[3])));
                }
            }
            _ => {}
        }
    }
    if t.ops.is_empty() {
        return Err(format!("{name}: no operations"));
    }
    // DGen condenses European campaigns only (its Pacific branches skip it).
    let pacific = t.ops.iter().any(|o| pacific_rule(&o.name).is_some());
    let n = Options::read(root).length;
    if !pacific && n > 0 {
        t.schedule = condense(&t.schedule, n);
        t.dates = t.schedule.iter().map(|s| s.0).collect();
    }
    Ok(t)
}

/// `oRuRecon 10622:50509 VVS 2Y LW 2F`: name, date range, then each side's label and flights.
/// Whether a flight is the player's: `Y`, or `N` (Pacific navy squadrons; `n…` flights are
/// other naval aircraft).
pub fn is_player(role: &str) -> bool {
    role.contains('Y') || role.starts_with('N')
}

/// The window and both sides' flights of `LABEL flights… LABEL flights…` tokens.
fn flights<'a>(tok: impl Iterator<Item = &'a str>) -> (Option<(u32, u32)>, [Vec<Flight>; 2]) {
    let mut sides: [Vec<Flight>; 2] = [Vec::new(), Vec::new()];
    let mut side: i32 = -1;
    let mut window = None;
    for t in tok {
        if t.contains(':') {
            // `start:end`, Pacific `start:end:modes`.
            let mut it = t.split(':');
            if let (Some(Ok(a)), Some(Ok(b))) = (
                it.next().map(str::parse::<u32>),
                it.next().map(str::parse::<u32>),
            ) {
                window = Some((a, b));
            }
            continue;
        }
        let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            side += 1;
            continue;
        }
        if (0..2).contains(&side) {
            sides[side as usize].push(Flight {
                n: digits.parse().unwrap_or(0),
                role: t[digits.len()..].to_owned(),
            });
        }
    }
    (window, sides)
}

/// Operation lines. European files: `oName start:end LABEL flights… LABEL flights…`. Pacific
/// files: `[Macros]` lines `Name start:end:modes LABEL flights…` and `[Operations]` lines
/// `oName {Name}`, one entry per macro line.
fn ops(text: &str) -> Vec<Op> {
    let mut out = Vec::new();
    let mut macros: HashMap<String, Vec<(Option<(u32, u32)>, [Vec<Flight>; 2])>> = HashMap::new();
    let mut sect = String::new();
    for (group, line) in text.lines().enumerate() {
        let l = line.split("//").next().unwrap_or("").trim();
        if let Some(n) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            sect = n.to_ascii_lowercase();
            continue;
        }
        let mut tok = l.split_whitespace();
        let Some(name) = tok.next() else { continue };
        if sect == "macros" {
            macros
                .entry(name.to_owned())
                .or_default()
                .push(flights(tok));
            continue;
        }
        if !name.starts_with('o') {
            continue;
        }
        let rest: Vec<&str> = tok.collect();
        if let Some(m) = rest
            .first()
            .and_then(|t| t.strip_prefix('{'))
            .and_then(|t| t.strip_suffix('}'))
        {
            for (window, sides) in macros.get(m).into_iter().flatten() {
                out.push(Op {
                    name: name.to_owned(),
                    window: *window,
                    group,
                    sides: sides.clone(),
                });
            }
            continue;
        }
        let (window, sides) = flights(rest.into_iter());
        out.push(Op {
            name: name.to_owned(),
            window,
            group,
            sides,
        });
    }
    out
}

/// DGen's choice of the statics a mission includes (`docs/behavior/campaign.md`, "Statics in
/// the mission"): those within 15 km of the player's route from `from` to `to`, without the
/// light anti-aircraft guns, and at most 10 heavy anti-aircraft guns of the enemy
/// (`heavy_aa` counts them). `line` is a `[NStationary]` entry, `name class army x y …`.
fn keep_static(
    line: &str,
    me: u8,
    from: (f64, f64),
    to: (f64, f64),
    heavy_aa: &mut u32,
    max_flak: u32,
) -> bool {
    let f: Vec<&str> = line.split_whitespace().collect();
    let (Some(class), Some(army), Some(x), Some(y)) = (
        f.get(1),
        f.get(2).and_then(|a| a.parse::<u8>().ok()),
        f.get(3).and_then(|a| a.parse::<f64>().ok()),
        f.get(4).and_then(|a| a.parse::<f64>().ok()),
    ) else {
        return false;
    };
    const HEAVY: [&str; 3] = [
        "vehicles.artillery.Artillery$Flak18_88mm",
        "vehicles.artillery.Artillery$Zenit85mm_1939",
        "vehicles.artillery.Artillery$Wirbelwind",
    ];
    if LIGHT_AA.contains(class) || segment_dist((x, y), from, to) >= 15_000.0 {
        return false;
    }
    if army != me && HEAVY.contains(class) {
        *heavy_aa += 1;
        return *heavy_aa <= max_flak;
    }
    true
}

/// The light anti-aircraft guns DGen leaves out, but for those by their side's airfields.
const LIGHT_AA: [&str; 2] = [
    "vehicles.artillery.Artillery$Flak30_20mm",
    "vehicles.artillery.Artillery$Zenit25mm_1940",
];

/// DGen's airfield highlight: a light anti-aircraft gun (`line` a `[NStationary]` entry)
/// within 2.5 km of an airfield its side holds. `fields` are the airfields with their side's
/// army (1 red, 2 blue).
fn airfield_flak(line: &str, fields: &[(f64, f64, u8)]) -> bool {
    let f: Vec<&str> = line.split_whitespace().collect();
    let (Some(class), Some(army), Some(x), Some(y)) = (
        f.get(1),
        f.get(2).and_then(|a| a.parse::<u8>().ok()),
        f.get(3).and_then(|a| a.parse::<f64>().ok()),
        f.get(4).and_then(|a| a.parse::<f64>().ok()),
    ) else {
        return false;
    };
    LIGHT_AA.contains(class)
        && fields
            .iter()
            .any(|&(fx, fy, a)| a == army && (fx - x).hypot(fy - y) < 2_500.0)
}

/// Distance from `p` to the segment `a`–`b`.
fn segment_dist(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// A static object of the theater's files: class, army, position.
struct Static {
    class: String,
    army: u8,
    pos: (f64, f64),
}

/// The target kinds of DGen's static clusters, by cluster type.
const CLUSTER_KINDS: [&str; 7] = ["Station", "Port", "Depot", "Battery", "HQ", "Troops", "Con"];

/// A DGen target cluster: a group of statics of one side.
struct Cluster {
    pos: (f64, f64),
    army: u8,
    /// Index into `CLUSTER_KINDS`.
    kind: u8,
}

/// DGen's static clusters (`docs/behavior/campaign.md`, "Target clusters"). Each static, in
/// file order, may start one: when it is at least 3 km from every airfield and 2 km from every
/// cluster, and at least 10 statics of its side (counting itself twice, as DGen does) stand
/// within 1 km. Its type follows what they include.
fn clusters(
    statics: &[Static],
    fields: &[(f64, f64)],
    is_tank: &dyn Fn(&str) -> bool,
) -> Vec<Cluster> {
    let has = |c: &str, k: &str| c.contains(k);
    let gun = |c: &str| {
        has(c, "vehicles.artillery.Artillery") && !has(c, "Zenit") && !has(c, "Flak") && !is_tank(c)
    };
    let mut out: Vec<Cluster> = Vec::new();
    for s in statics {
        if fields.iter().any(|&f| dist(f, s.pos) < 3000.0)
            || out.iter().any(|c| dist(c.pos, s.pos) < 2000.0)
        {
            continue;
        }
        let tally = |c: &str| {
            [
                1,
                has(c, "vehicles.stationary.Stationary") as u32,
                gun(c) as u32,
                has(c, "Wagon") as u32,
                has(c, "radio") as u32,
                has(c, "ships.Ship") as u32,
            ]
        };
        let mut n = tally(&s.class);
        for o in statics {
            if o.army == s.army && dist(o.pos, s.pos) < 1000.0 {
                for (a, b) in n.iter_mut().zip(tally(&o.class)) {
                    *a += b;
                }
            }
        }
        let [total, stationary, guns, wagons, radios, ships] = n;
        if total < 10 {
            continue;
        }
        let kind = if ships > 0 {
            1
        } else if wagons > 0 {
            0
        } else if radios > 0 {
            4
        } else if guns >= 4 {
            3
        } else if stationary >= 5 {
            2
        } else {
            5
        };
        out.push(Cluster {
            pos: s.pos,
            army: s.army,
            kind,
        });
        if out.len() >= 400 {
            break;
        }
    }
    out
}

/// DGen's paradrop zones: `Campfire` statics with no other static within 5 km and no zone
/// within 2 km, of the side of the nearest front marker (`front`: position, army).
fn camp_zones(statics: &[Static], front: &[((f64, f64), u8)]) -> Vec<((f64, f64), u8)> {
    let mut out: Vec<((f64, f64), u8)> = Vec::new();
    for s in statics.iter().filter(|s| s.class.contains("Campfire")) {
        let lonely = !statics
            .iter()
            .any(|o| !o.class.contains("Campfire") && dist(o.pos, s.pos) < 5000.0);
        if !lonely || out.iter().any(|z| dist(z.0, s.pos) < 2000.0) {
            continue;
        }
        let near = |a: u8| {
            front
                .iter()
                .filter(|m| m.1 == a)
                .map(|m| dist(m.0, s.pos))
                .fold(f64::MAX, f64::min)
        };
        out.push((s.pos, if near(1) < near(2) { 1 } else { 2 }));
    }
    out
}

/// What a slot of DGen's European draw counts at the place (targets of the place's holder).
#[derive(Clone, Copy)]
enum Need {
    /// Nothing: the place itself is the target.
    Place,
    /// Targets of this kind within 20 km.
    Near(&'static str),
    /// Within 10 km.
    Close(&'static str),
}

/// A slot of DGen's European draw: what it needs, and for the acting side and the other side
/// the role bit and the action (`o{side}{action}`); `None` when that side has no part.
struct Slot {
    need: Need,
    act: Option<(u8, &'static str)>,
    other: Option<(u8, &'static str)>,
}

const fn slot(
    need: Need,
    act: Option<(u8, &'static str)>,
    other: Option<(u8, &'static str)>,
) -> Slot {
    Slot { need, act, other }
}

/// DGen's European draw (`docs/behavior/campaign.md`, "European operations"): 34 slots when
/// the Russians act (the place is not held by red), 35 when the Germans act. The first 15 and
/// the last 18 are the same for both; `None` slots are empty.
fn euro_slots(germans_act: bool) -> Vec<Option<Slot>> {
    use Need::*;
    let mut v = vec![
        Some(slot(
            Near("Cars"),
            Some((4, "AttackSoft")),
            Some((2, "DefendSoft")),
        )),
        Some(slot(
            Near("Train"),
            Some((4, "AttackSoft")),
            Some((2, "DefendSoft")),
        )),
        Some(slot(
            Near("Cars"),
            Some((2, "BombSoft")),
            Some((2, "PatrolSoft")),
        )),
        Some(slot(
            Near("Train"),
            Some((2, "BombSoft")),
            Some((2, "PatrolSoft")),
        )),
        Some(slot(Place, Some((2, "BombTown")), Some((2, "PatrolTown")))),
        Some(slot(Near("Armor"), Some((8, "AttackArmor")), None)),
        Some(slot(
            Near("Armor"),
            Some((2, "BombArmor")),
            Some((2, "PatrolArmor")),
        )),
        Some(slot(
            Near("AF"),
            Some((4, "AttackAF")),
            Some((2, "DefendAF")),
        )),
        Some(slot(Near("AF"), Some((2, "BombAF")), Some((2, "PatrolAF")))),
        Some(slot(
            Near("Bridge"),
            Some((2, "BombBridge")),
            Some((2, "PatrolBridge")),
        )),
        Some(slot(Near("Bridge"), Some((16, "AttackBridge")), None)),
        Some(slot(Place, Some((2, "FreeHunt")), Some((2, "Patrol")))),
        Some(slot(
            Place,
            Some((2, "ReconEscort")),
            Some((2, "ReconIntercept")),
        )),
        Some(slot(Near("Ships"), Some((16, "AttackShips")), None)),
        Some(slot(
            Near("Ships"),
            Some((2, "BombShips")),
            Some((2, "PatrolShips")),
        )),
    ];
    let para = Some(slot(
        Near("Para"),
        Some((2, "ParadropEscort")),
        Some((2, "ParadropIntercept")),
    ));
    if germans_act {
        v.push(Some(slot(Near("AF"), Some((2, "TranIntercept")), None)));
        v.push(para);
    } else {
        v.push(para);
        v.push(None);
    }
    for kind in ["Battery", "Station", "Depot", "Port", "HQ", "Troops"] {
        let attack = if kind == "Troops" { 8 } else { 4 };
        v.push(Some(slot(
            Near(kind),
            Some((attack, "AttackCluster")),
            Some((2, "DefendCluster")),
        )));
        v.push(Some(slot(
            Near(kind),
            Some((2, "BombCluster")),
            Some((2, "PatrolCluster")),
        )));
    }
    v.push(Some(slot(Close("HQ"), Some((1, "Recon")), None)));
    v.push(Some(slot(Close("Battery"), Some((1, "Recon")), None)));
    v.push(Some(slot(Close("Depot"), Some((1, "Recon")), None)));
    v.push(Some(slot(
        Close("Para"),
        Some((1, "Rescue")),
        Some((1, "Verify")),
    )));
    v.push(Some(slot(Near("AF"), Some((1, "ReconAF")), None)));
    if germans_act {
        v.push(None);
    }
    v
}

/// DGen's choice of the European place: the theater's places at the preferred distance
/// (60 km) from the player's home airfield, widened 1 km at a time up to 120 km until there
/// are 7, then from 0 up to 400 km if there are none. A place counts when the aircraft escorts
/// (role 2) and the draw allows any place (two times in three), or when the enemy holds it
/// and the aircraft escorts or there are targets there.
fn euro_place(
    roles: u8,
    me: u8,
    pref: f64,
    home: (f64, f64),
    places: &[((f64, f64), u8)],
    targets: &[PacTarget],
    rng: &mut Rng,
) -> Option<((f64, f64), u8)> {
    let any_place = rng.below(3) != 1;
    let escort = roles & 2 != 0;
    let counted = [
        "Station", "Port", "Depot", "Battery", "HQ", "Troops", "Con", "Train", "Cars", "AF",
    ];
    let ok = |&(p, holder): &((f64, f64), u8)| {
        let has_targets = targets
            .iter()
            .any(|t| t.army == holder && counted.contains(&t.kind) && dist(t.pos, p) < 20_000.0);
        (any_place && escort) || (holder != me && (escort || has_targets))
    };
    let fit: Vec<_> = places.iter().filter(|p| ok(p)).collect();
    // "Any" spreads from 0 to twice the distance; a set distance ±30 %.
    let var = if pref == ANY_DISTANCE {
        pref
    } else {
        0.3 * pref
    };
    let within = |r: f64, low: f64| -> Vec<((f64, f64), u8)> {
        fit.iter()
            .filter(|p| dist(p.0, home) < r && dist(p.0, home) > low)
            .map(|p| **p)
            .collect()
    };
    let mut cands = Vec::new();
    let mut r = pref;
    while r <= pref + var {
        cands = within(r, pref - var);
        if cands.len() >= 7 {
            break;
        }
        r += 1000.0;
    }
    if cands.is_empty() {
        let mut r = pref;
        while r <= 400_000.0 && !(!cands.is_empty() && r > 2.0 * pref) {
            cands = within(r, f64::NEG_INFINITY);
            if cands.len() >= 7 {
                break;
            }
            r += 1000.0;
        }
    }
    (!cands.is_empty()).then(|| cands[rng.below(cands.len())])
}

/// DGen's European operation at a place held by `holder`: slots are drawn until one fits the
/// player's side, its role, the theater's operations (`available`) and the targets. Returns
/// the operation's name and its target.
fn euro_operation(
    roles: u8,
    me: u8,
    place: ((f64, f64), u8),
    targets: &[PacTarget],
    available: &dyn Fn(&str) -> bool,
    rng: &mut Rng,
) -> Option<(String, Option<String>, (f64, f64))> {
    let (p, holder) = place;
    let germans_act = holder == 1;
    let (actor, other) = if germans_act {
        ("De", "Ru")
    } else {
        ("Ru", "De")
    };
    let acting = if germans_act { 2 } else { 1 };
    let slots = euro_slots(germans_act);
    let fits = |s: &Slot| -> Option<(String, Vec<(Option<String>, (f64, f64))>)> {
        let ((role, action), side) = if me == acting {
            (s.act?, actor)
        } else {
            (s.other?, other)
        };
        let name = format!("o{side}{action}");
        if roles & role == 0 || !available(&name) {
            return None;
        }
        let found: Vec<(Option<String>, (f64, f64))> = match s.need {
            Need::Place => vec![(None, p)],
            Need::Near(k) | Need::Close(k) => {
                let r = if matches!(s.need, Need::Near(_)) {
                    20_000.0
                } else {
                    10_000.0
                };
                targets
                    .iter()
                    .filter(|t| t.kind == k && t.army == holder && dist(t.pos, p) < r)
                    .map(|t| (t.chief.clone(), t.pos))
                    .collect()
            }
        };
        (!found.is_empty()).then_some((name, found))
    };
    // DGen draws until a slot fits; this is the same as a uniform choice among those that do.
    let fitting: Vec<_> = slots.iter().flatten().filter_map(fits).collect();
    if fitting.is_empty() {
        return None;
    }
    let (name, found) = &fitting[rng.below(fitting.len())];
    let (chief, pos) = found[rng.below(found.len())].clone();
    Some((name.clone(), chief, pos))
}

/// A target DGen's Pacific rules look for near a place.
struct PacTarget {
    kind: &'static str,
    army: u8,
    pos: (f64, f64),
    chief: Option<String>,
}

/// What a Pacific operation needs: its side (1 US, 2 Japan), where (`Some(true)` a place the
/// side holds, `Some(false)` one the enemy holds, `None` any), the role bit, and the target
/// kind within reach (none: no target needed).
#[derive(Debug, PartialEq)]
struct PacRule {
    side: u8,
    own: Option<bool>,
    role: u8,
    target: Option<&'static str>,
}

/// DGen's rule for `o{Us|Jp}{Action}{Target}` (`docs/behavior/campaign.md`, "Pacific
/// operations"); `None` for other names.
/// Whether a campaign follows DGen's Pacific rules (its rank ladder, no condensing): the
/// theater's operations are Pacific ones, or the country is one DGen always treats so.
pub fn pacific_campaign(t: &Theater, country: &str) -> bool {
    const ALWAYS: [&str; 7] = ["ja", "rn", "un", "um", "in", "du", "rz"];
    let cc = country.to_ascii_lowercase();
    ALWAYS.iter().any(|c| cc.starts_with(c))
        || t.ops.iter().any(|o| pacific_rule(&o.name).is_some())
}

fn pacific_rule(name: &str) -> Option<PacRule> {
    let rest = name.strip_prefix('o')?;
    let (side, rest) = if let Some(r) = rest.strip_prefix("Us") {
        (1, r)
    } else if let Some(r) = rest.strip_prefix("Jp") {
        (2, r)
    } else {
        return None;
    };
    const TARGETS: [&str; 17] = [
        "Train",
        "Cars",
        "Armor",
        "AF",
        "Bridge",
        "Ships",
        "Station",
        "Port",
        "Depot",
        "HQ",
        "Battery",
        "Troops",
        "Carrier",
        "Convoy",
        "Amph",
        "Sub",
        "PearlHarbor",
    ];
    let (action, target) = TARGETS
        .iter()
        .find_map(|t| rest.strip_suffix(t).map(|a| (a, Some(*t))))
        .unwrap_or((rest, None));
    let target = match target {
        Some("Sub") => Some("Near40"),
        Some("PearlHarbor") => Some("Port"),
        t => t,
    };
    let heavy = matches!(
        target,
        Some("Armor" | "Bridge" | "Ships" | "Carrier" | "Convoy" | "Amph" | "Near40")
    );
    let (own, role, target) = match action {
        "Attack" => (Some(false), if heavy { 16 } else { 4 }, target),
        "Bomb" | "KamikazeEscort" => (Some(false), 2, target.or(Some("Carrier"))),
        "Recon" if target == Some("Near40") => (None, 1, target),
        "Recon" => (Some(false), 1, target),
        "Defend" | "Patrol" => (Some(true), 2, target),
        "ParadropEscort" | "ParadropIntercept" => (Some(false), 2, Some("Para")),
        "Intercept" | "ReconIntercept" | "KamikazeIntercept" => (Some(true), 2, None),
        "Scramble" => (Some(true), 1, target),
        "Rescue" => (None, 1, Some("Near40")),
        "Reinforce" | "FTransfer" | "BTransfer" => (None, 2, None),
        _ => return None,
    };
    Some(PacRule {
        side,
        own,
        role,
        target,
    })
}

/// The player aircraft's DGen role bits from `DGen/PacificPlanes.txt` and `EuroPlanes.txt`
/// (lines `alliance country role class …`): 1 reconnaissance, 2 escort and patrol, 4 attack,
/// 8 attack on armour and troops, 16 heavy attack and bombing.
fn plane_roles(root: &Path, class: &str) -> u8 {
    let short = class.trim_start_matches("air.");
    let mut bits = 0;
    for f in ["PacificPlanes.txt", "EuroPlanes.txt"] {
        let Ok(d) = std::fs::read(root.join("DGen").join(f)) else {
            continue;
        };
        for l in latin1(&d).lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() < 4 || !t[3].eq_ignore_ascii_case(short) {
                continue;
            }
            bits |= match t[2] {
                "Fighter" | "Interceptor" | "CFighter" | "AFighter" | "FighterLR" => 1 | 2,
                "Reconplane" | "FRecon" | "HyRecon" => 1,
                "FBomber" | "FBomberL" | "FBomberM" => 1 | 2 | 4,
                "aSoft" => 4,
                "FAttack" | "aTank" => 4 | 8,
                "Attack" => 4 | 8 | 16,
                "LBomber" | "HBomber" | "MBomber" | "DBomber" | "CBomber" | "TBomber"
                | "CTBomber" | "Antiship" | "aShip" | "aHeavy" | "Kamikaze" => 16,
                _ => 0,
            };
        }
    }
    if bits == 0 {
        1 | 2
    } else {
        bits
    }
}

/// DGen's landing craft: a ship group with more than four is an amphibious group.
const LANDING_CRAFT: [&str; 4] = ["LVT_2WAT", "LCVP", "DUKW_WAT", "DaihatsuLC"];

struct ShipChief {
    army: u8,
    pos: (f64, f64),
    name: String,
    carrier: bool,
    landing: bool,
}

/// DGen's ship groups (`docs/behavior/campaign.md`, "Ship groups"): (leader, kind) with kind 0
/// convoy, 1 carrier group, 2 amphibious group.
fn ship_groups(ships: &[ShipChief]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, s) in ships.iter().enumerate() {
        if out.len() >= 20 {
            break;
        }
        if out.iter().any(|g| dist(ships[g.0].pos, s.pos) < 5000.0) {
            continue;
        }
        let members: Vec<&ShipChief> = ships
            .iter()
            .filter(|o| o.army == s.army && dist(o.pos, s.pos) < 15_000.0)
            .collect();
        if members.len() < 3 {
            continue;
        }
        let kind = if members.iter().filter(|m| m.landing).count() > 4 {
            2
        } else if members.iter().any(|m| m.carrier) {
            1
        } else {
            0
        };
        out.push((i, kind));
    }
    out
}

/// The map's ini for the sortie's month and whether it counts as winter (`campaign.md`, "Map,
/// time and weather").
fn season_map(map: &str, month: u32) -> (String, bool) {
    let summer = (3..=10).contains(&month);
    match map {
        "Moscow" if summer => ("Moscow/sload.ini".into(), false),
        "Moscow" => ("Moscow/load.ini".into(), true),
        "Balaton" if summer => ("Balaton/load.ini".into(), false),
        "Balaton" => ("Balaton/load_w.ini".into(), true),
        _ => (format!("{map}/load.ini"), false),
    }
}

/// DGen's time (hours), cloud type and cloud height.
/// Whether DGen runs a theater in its Pacific day mode (`docs/behavior/campaign.md`,
/// "Pacific days").
fn pacific_days(theater: &str) -> bool {
    [
        "Hawaii",
        "Wake",
        "Singapore",
        "CoralSea",
        "Midway",
        "NewGuinea",
        "Guadal",
        "SantaCruz",
        "Tarawa",
        "Palau",
        "Marianas",
        "Iwo",
        "Chichi",
        "Okinawa",
        "Japan1",
    ]
    .iter()
    .any(|n| theater.contains(n))
}

/// The date index of a sortie in a Pacific theater, the sorties already flown that date and
/// the date's sorties.
fn pacific_day(per_day: &[u32], sortie: u32) -> (usize, u32, u32) {
    let mut left = sortie;
    for (i, &n) in per_day.iter().enumerate() {
        let n = n.max(1);
        if left < n {
            return (i, left, n);
        }
        left -= n;
    }
    let i = per_day.len().saturating_sub(1);
    let n = per_day.last().copied().unwrap_or(1).max(1);
    (i, n - 1, n)
}

/// The Pacific day mode's time of a sortie: `flown` of the date's `n` sorties gone.
fn pacific_time(flown: u32, n: u32, op: &str, rng: &mut Rng) -> f64 {
    let n = n.max(1);
    let spread = (10 / n).max(1) as usize;
    let r = rng.below(spread) as u32;
    let quarter = rng.below(4) as f64 * 0.25;
    match op {
        "oJpAttackPearlHarbor" | "oJpBombPearlHarbor" => 5.9,
        "oUsScramblePearlHarbor" => 8.0,
        _ => (7 + flown * 10 / n + r) as f64 + quarter,
    }
}

fn weather(
    map: &str,
    winter: bool,
    night: bool,
    no_bad_weather: bool,
    rng: &mut Rng,
) -> (f64, u32, f64) {
    let quarter = rng.below(4) as f64 * 0.25;
    let time = if night {
        rng.below(5) as f64 + quarter
    } else {
        let w = if winter { 2 } else { 0 };
        5.0 + w as f64 + rng.below(2 * (6 - w)) as f64 + quarter
    };
    // Counts of cloud types 0..=6 out of 40.
    let table: [u32; 7] = match (map, winter) {
        ("Crimea" | "Kuban", _) => [12, 16, 8, 1, 1, 1, 1],
        ("Kurland", _) => [6, 7, 6, 12, 5, 3, 1],
        ("Moscow" | "Berlin" | "Smolensk", true) => [12, 14, 8, 2, 2, 2, 0],
        ("Moscow" | "Berlin" | "Smolensk", false) => [12, 14, 8, 2, 2, 1, 1],
        (_, true) => [12, 15, 8, 2, 1, 2, 0],
        (_, false) => [12, 15, 8, 2, 1, 1, 1],
    };
    let mut r = rng.below(40) as u32;
    let mut cloud = 0;
    for (k, n) in table.iter().enumerate() {
        if r < *n {
            cloud = k as u32;
            break;
        }
        r -= n;
    }
    if no_bad_weather {
        cloud = cloud.min(3);
    }
    let mut height = (rng.below(11) + 5) as f64 * 100.0;
    if map.contains("Hawaii") {
        cloud = 0;
        height = 1500.0;
    }
    (time, cloud, height)
}

/// Every class's DGen roles (`Fighter`, `Reconplane`, …) from the planes files, by lower-case
/// class name without `air.`.
fn dgen_roles(root: &Path) -> std::collections::HashMap<String, Vec<String>> {
    let mut out: std::collections::HashMap<String, Vec<String>> = Default::default();
    for f in ["PacificPlanes.txt", "EuroPlanes.txt"] {
        let Ok(d) = std::fs::read(root.join("DGen").join(f)) else {
            continue;
        };
        for l in latin1(&d).lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() >= 4 {
                out.entry(t[3].to_ascii_lowercase())
                    .or_default()
                    .push(t[2].to_owned());
            }
        }
    }
    out
}

/// DGen's split of an operation flight's count into flights of up to four, by `AirIntensity`
/// (`docs/behavior/campaign.md`, "Flight sizes").
pub fn split_flight(n: u32, intensity: u8) -> Vec<u32> {
    if n > 12 {
        let n = match (intensity, n) {
            (0, 26) => 13,
            (0, n) => n / 2,
            (2, 26) => 39,
            (_, n) => n,
        };
        return match n {
            0..=4 => vec![n],
            5..=7 => vec![3, n - 3],
            8 => vec![4, 4],
            9..=11 => vec![3; 3],
            12 | 13 => vec![4; 3],
            14 | 15 => vec![3; 5],
            16 => vec![4; 4],
            17..=19 => vec![3; 6],
            20 => vec![2, 4, 4, 2, 4, 4],
            21 | 22 => vec![4; 5],
            _ => vec![4; 6],
        };
    }
    let n = match (intensity, n) {
        (0, 4) => return vec![2],
        (0, 6) => return vec![4],
        (0, 8 | 9 | 12) => 6,
        (2, 2 | 3) => return vec![4],
        (2, 4) => return vec![4, 4],
        (2, 6) => return vec![3, 3, 3],
        (_, n) => n,
    };
    match n {
        0..=4 => vec![n],
        5 => vec![3, 2],
        6 => vec![3, 3],
        7 => vec![4, 3],
        8 => vec![4, 4],
        12 => vec![4; 3],
        // 9; DGen leaves 10 and 11 unsplit and unset, OpenIL2 makes them 9.
        _ => vec![3; 3],
    }
}

/// What the random flights need from the sortie.
struct RandomCtx<'a> {
    me: usize,
    pools: &'a [Vec<(String, bool, Option<String>)>; 2],
    roles: &'a std::collections::HashMap<String, Vec<String>>,
    fields: &'a [(f64, f64, f64)],
    centre: [(f64, f64); 2],
    /// Each side's airfield in this sortie.
    base: [(f64, f64); 2],
    target: (f64, f64),
    /// How many (`RandomFlights`).
    count: usize,
    /// The blue side flies without parachutes (`parachute_line`).
    blue_no_chutes: bool,
    /// `CampaignAI`.
    ai: u8,
    /// A class's speed, cruise height and attack height (`plane_perf`).
    perf: &'a dyn Fn(&str) -> (f64, f64, f64),
    /// Flights of the operation that took off from an airfield (DGen counts on from there).
    before: usize,
    /// A night sortie: kinds 2 to 6 add no flight.
    night: bool,
}

/// DGen's wings of the blue side have no parachutes (`Parachute 0`) in missions before 1 July
/// 1942, unless `UseParachutes` is set.
/// DGen's "Any" mission distance.
const ANY_DISTANCE: f64 = 60_001.0;

/// A plane's skill under `CampaignAI` (0 easy, 1 normal, 2 hard): one level up on the player's
/// side and down on the enemy's when easy, the reverse when hard, within 0…3.
fn ai_skill(skill: i32, own_side: bool, ai: u8) -> i32 {
    let d = match (ai, own_side) {
        (0, true) | (2, false) => 1,
        (0, false) | (2, true) => -1,
        _ => 0,
    };
    (skill + d).clamp(0, 3)
}

fn no_chutes(side: usize, date: u32, opts: &Options) -> bool {
    side == 1 && date < 20701 && !opts.use_parachutes
}

fn parachute_line(off: bool) -> &'static str {
    if off {
        "  Parachute 0\n"
    } else {
        ""
    }
}

const FIGHTERS: &[&str] = &[
    "Fighter",
    "Interceptor",
    "CFighter",
    "AFighter",
    "FighterLR",
];
const RECON: &[&str] = &["Reconplane", "FRecon"];
const STAFF: &[&str] = &["Staff"];
const TRANSPORT: &[&str] = &["Transport", "Transfer", "Paradrop", "Staff"];
const BOMBERS: &[&str] = &["LBomber", "DBomber"];
const STRIKE: &[&str] = &[
    "FBomber", "FBomberL", "FBomberM", "Attack", "LBomber", "DBomber",
];

/// DGen's background flights (`docs/behavior/campaign.md`, "Random flights"), added to `wings`.
fn random_flights(wings: &mut Vec<(String, String)>, rng: &mut Rng, c: &RandomCtx) {
    let me = c.me;
    let enemy = 1 - me;
    // A side's second airfield: its other field nearest the first.
    let second = |side: usize| -> (f64, f64) {
        let b = c.base[side];
        c.fields
            .iter()
            .map(|f| (f.0, f.1))
            .filter(|f| dist(*f, c.centre[side]) < dist(*f, c.centre[1 - side]))
            .filter(|f| dist(*f, b) > 1000.0)
            .min_by(|a, b2| dist(*a, b).total_cmp(&dist(*b2, b)))
            .unwrap_or(b)
    };
    let planes_of = |side: usize, wings: &[(String, String)]| -> u32 {
        let pre = ["r0", "g0"][side];
        wings
            .iter()
            .filter(|(n, _)| n.starts_with(pre))
            .filter_map(|(_, b)| {
                b.lines()
                    .find_map(|l| l.trim().strip_prefix("Planes "))
                    .and_then(|v| v.trim().parse::<u32>().ok())
            })
            .sum()
    };
    let mut serial = 0;
    let mut field_flights = 0;
    for i in 1..=c.count {
        let weaker_is_me = planes_of(me, wings) < planes_of(enemy, wings);
        // The first random flight, when the player's side has more aircraft, half the time: an
        // enemy airfield within 10 km of the player's way to the target sends fighters to meet
        // it halfway, starting when the player could have flown that far.
        if i == 1 && planes_of(me, wings) > planes_of(enemy, wings) && rng.below(2) == 1 {
            let home = c.base[me];
            let field = c
                .fields
                .iter()
                .map(|f| (f.0, f.1))
                .filter(|f| dist(*f, c.centre[enemy]) < dist(*f, c.centre[me]))
                .find(|f| segment_dist(*f, home, c.target) < 10_000.0);
            if let Some(f) = field {
                if let Some((class, _)) = pick_class(c, rng, enemy, FIGHTERS) {
                    let speed = (c.perf)(&class).0.max(1.0);
                    let km = (dist(home, f) as i64 / 1000) as f64;
                    let start = (km * 60.0 / speed) as i64;
                    let m = ((home.0 + f.0) * 0.5, (home.1 + f.1) * 0.5);
                    let alt = 1000.0 + 500.0 * rng.below(5) as f64;
                    let n = 2 + 2 * rng.below(2);
                    let name = format!("{}{}{}", ["r02", "g02"][enemy], serial / 4, serial % 4);
                    serial += 1;
                    let way = [
                        format!("TAKEOFF {:.2} {:.2} 0 0", f.0, f.1),
                        format!("NORMFLY {:.2} {:.2} {alt:.0} {speed:.0}", m.0, m.1),
                        format!("LANDING {:.2} {:.2} 0 0", f.0, f.1),
                    ];
                    wings.push((
                        name.clone(),
                        format!(
                            "[{name}]\n  Planes {n}\n{}  Skill {}\n  Class {class}\n  Fuel 100\n  weapons default\n  StartTime {start}\n[{name}_Way]\n{}\n",
                            parachute_line(enemy == 1 && c.blue_no_chutes),
                            ai_skill(1 + rng.below(2) as i32, false, c.ai),
                            way.iter().map(|w| format!("  {w}")).collect::<Vec<_>>().join("\n")
                        ),
                    ));
                    continue;
                }
            }
        }
        // (side, roles, from, to, lands at `to`, attack at `to`, escort roles)
        let plan: Option<(
            usize,
            &[&str],
            (f64, f64),
            (f64, f64),
            bool,
            bool,
            Option<&[&str]>,
        )> = match rng.below(11) {
            2..=6 if c.night => None,
            0 | 5 if i == 1 => Some((
                enemy,
                FIGHTERS,
                c.base[me],
                c.base[enemy],
                true,
                false,
                None,
            )),
            1 => Some((me, TRANSPORT, c.base[me], second(me), true, false, None)),
            2 => Some((enemy, RECON, c.base[enemy], c.base[me], false, false, None)),
            3 => Some((me, RECON, c.base[me], c.base[enemy], false, false, None)),
            4 => Some((me, STAFF, c.base[me], second(me), true, false, None)),
            6 if i == 1 && weaker_is_me => {
                let mid = (
                    (c.base[0].0 + c.base[1].0) / 2.0,
                    (c.base[0].1 + c.base[1].1) / 2.0,
                );
                Some((enemy, FIGHTERS, c.base[enemy], mid, false, false, None))
            }
            7 => Some((
                me,
                STRIKE,
                c.base[me],
                c.base[enemy],
                false,
                true,
                Some(FIGHTERS),
            )),
            8 => Some((
                enemy,
                BOMBERS,
                c.base[enemy],
                c.base[me],
                false,
                true,
                Some(FIGHTERS),
            )),
            9 | 10 => Some((me, STRIKE, c.base[me], c.base[enemy], false, true, None)),
            _ => None,
        };
        let Some((side, roles, from, to, lands_there, attacks, escort)) = plan else {
            continue;
        };
        if dist(from, to) < 5000.0 {
            continue;
        }
        let Some(main) = pick_class(c, rng, side, roles) else {
            continue;
        };
        let sweep = roles == FIGHTERS && from == c.base[me] && side == enemy && lands_there;
        let heading_of = |p: (f64, f64)| {
            c.fields
                .iter()
                .min_by(|a, b| dist((a.0, a.1), p).total_cmp(&dist((b.0, b.1), p)))
                .map_or(0.0, |f| f.2)
        };
        let mut flights = vec![(main, attacks)];
        if let Some(e) = escort.and_then(|r| pick_class(c, rng, side, r)) {
            flights.push((e, false));
        }
        let mut lead_alt = None;
        for (k, ((class, bombs), attacking)) in flights.into_iter().enumerate() {
            let name = format!("{}{}{}", ["r02", "g02"][side], serial / 4, serial % 4);
            serial += 1;
            let n = if sweep {
                2
            } else if k == 0 && roles == STAFF {
                1
            } else {
                2 + rng.below(3)
            };
            let perf = (c.perf)(&class);
            let behind = |p: (f64, f64)| {
                let h = heading_of(p);
                (p.0 - 3000.0 * h.cos(), p.1 - 3000.0 * h.sin())
            };
            let (pts, special, height, ground) = if sweep {
                // Enemy fighters over the player's airfield: an air start 11–16 km past it
                // along its runway, home to their own airfield.
                let h = heading_of(from);
                let far = 11_000.0 + rng.below(5000) as f64;
                let start = (from.0 + far * h.cos(), from.1 + far * h.sin());
                let alt = ((rng.below(5) + 1) * 500) as f64;
                (vec![start, from, behind(to), to], None, Some(alt), false)
            } else {
                let h = heading_of(from);
                let far = 9000.0 + 400.0 * (c.before + field_flights) as f64;
                field_flights += 1;
                let out = (from.0 + far * h.cos(), from.1 + far * h.sin());
                let mut pts = vec![from, out];
                pts.extend(turn_towards(out, h, to));
                let special = if lands_there {
                    pts.push(behind(to));
                    pts.push(to);
                    None
                } else {
                    let at = pts.len();
                    pts.push(to);
                    pts.push(behind(from));
                    pts.push(from);
                    (attacking && bombs.is_some()).then_some(at)
                };
                (pts, special, lead_alt.map(|a: f64| a + 500.0), true)
            };
            let (route, special) = finish_route(&pts, special, perf, height, ground, rng);
            if k == 0 {
                lead_alt = route.get(2).map(|q| q.z);
            }
            let way: Vec<String> = route
                .iter()
                .enumerate()
                .map(|(i, q)| match q.kind {
                    0 => format!("TAKEOFF {:.2} {:.2} 0 0", q.x, q.y),
                    2 => format!("LANDING {:.2} {:.2} 0 0", q.x, q.y),
                    3 if special == Some(i) => {
                        format!("GATTACK {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v)
                    }
                    _ => format!("NORMFLY {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v),
                })
                .collect();
            let weapons = bombs
                .filter(|_| attacking)
                .unwrap_or_else(|| "default".into());
            wings.push((
                name.clone(),
                format!(
                    "[{name}]\n  Planes {n}\n{}  Skill {}\n  Class {class}\n  Fuel 100\n  weapons {weapons}\n[{name}_Way]\n{}\n",
                    parachute_line(side == 1 && c.blue_no_chutes),
                    ai_skill(1 + rng.below(2) as i32, side == me, c.ai),
                    way.iter().map(|w| format!("  {w}")).collect::<Vec<_>>().join("\n")
                ),
            ));
        }
    }
}

/// A class's speed (km/h), cruise height and attack height (m) from `DGen/PacificPlanes.txt` or
/// `EuroPlanes.txt` (the first line of the class); 350, 3000, 3000 without one.
fn plane_perf(root: &Path, class: &str) -> (f64, f64, f64) {
    let short = class.trim_start_matches("air.");
    for f in ["PacificPlanes.txt", "EuroPlanes.txt"] {
        let Ok(d) = std::fs::read(root.join("DGen").join(f)) else {
            continue;
        };
        for l in latin1(&d).lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            if t.len() < 7 || !t[3].eq_ignore_ascii_case(short) {
                continue;
            }
            let n = |i: usize| t[i].parse::<f64>().ok();
            if let (Some(v), Some(h), Some(a)) = (n(4), n(5), n(6)) {
                return (v, h, a);
            }
        }
    }
    (350.0, 3000.0, 3000.0)
}

/// Whether `class` is an Allied USA heavy bomber in `PacificPlanes.txt`; its speed and height.
fn us_heavy_bomber(root: &Path, class: &str) -> Option<(f64, f64)> {
    let short = class.trim_start_matches("air.");
    let d = std::fs::read(root.join("DGen").join("PacificPlanes.txt")).ok()?;
    latin1(&d).lines().find_map(|l| {
        let t: Vec<&str> = l.split_whitespace().collect();
        (t.len() >= 6
            && t[0] == "Allies"
            && t[1] == "USA"
            && t[2] == "HBomber"
            && t[3].eq_ignore_ascii_case(short))
        .then(|| Some((t[4].parse().ok()?, t[5].parse().ok()?)))
        .flatten()
    })
}

/// DGen's height of a route for a class whose cruise height is `h`.
fn route_height(h: f64, rng: &mut Rng) -> f64 {
    let steps = 1 + (h / 1000.0) as usize;
    if h <= 1000.0 {
        h
    } else if h <= 2000.0 {
        ((rng.below(steps) + 2) * 500) as f64
    } else {
        h * 0.5 + (rng.below(steps) * 500) as f64
    }
}

/// A point of a DGen route: kind 0 takeoff, 1 flight, 2 landing, 3 attack.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RoutePoint {
    x: f64,
    y: f64,
    z: f64,
    v: f64,
    kind: u8,
}

/// DGen's last step of every route (`docs/behavior/campaign.md`, "Pacific random flights"):
/// height, merged points, long legs, speeds and heights, climb and descent. `attack` is the
/// index of the point attacked; `height` the height when the builder gives one; `ground` a
/// takeoff (else an air start). Returns the points and the attacked point's index.
fn finish_route(
    pts: &[(f64, f64)],
    attack: Option<usize>,
    perf: (f64, f64, f64),
    height: Option<f64>,
    ground: bool,
    rng: &mut Rng,
) -> (Vec<RoutePoint>, Option<usize>) {
    let (speed, h, _) = perf;
    let alt = height.unwrap_or_else(|| route_height(h, rng));
    // Points at the place of the one before are dropped.
    let mut special = attack;
    let mut p: Vec<(f64, f64)> = Vec::new();
    for (i, &q) in pts.iter().enumerate() {
        if p.last() == Some(&q) {
            if let Some(s) = special.as_mut().filter(|s| **s >= i) {
                *s -= 1;
            }
            continue;
        }
        p.push(q);
    }
    if p.len() < 2 {
        return (Vec::new(), None);
    }
    // Long legs get points every 10 km; only those near the ends and the destination stay.
    let orig_sp = special.filter(|s| *s < p.len()).unwrap_or(p.len() / 2);
    let mut sp = orig_sp;
    let mut full: Vec<((f64, f64), bool)> = Vec::new();
    for i in 0..p.len() {
        full.push((p[i], false));
        if i + 1 == p.len() {
            break;
        }
        let (a, b) = (p[i], p[i + 1]);
        let d = dist(a, b);
        if d > 10_000.0 {
            let n = (d * 0.0001) as usize;
            for k in 1..=n {
                let f = k as f64 / (n + 1) as f64;
                full.push(((a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f), true));
            }
            if i < orig_sp {
                sp += n;
            }
        }
    }
    let len = full.len();
    let sp_full = sp;
    let keep = |i: usize| -> bool {
        let off = i as isize - sp_full as isize;
        i < 3 || i + 4 > len || (1..=2).contains(&off.abs())
    };
    let mut out: Vec<RoutePoint> = Vec::new();
    for (i, &(q, new)) in full.iter().enumerate() {
        if new && !keep(i) {
            if i < sp {
                sp -= 1;
            }
            continue;
        }
        out.push(RoutePoint {
            x: q.0,
            y: q.1,
            z: alt,
            v: speed,
            kind: 1,
        });
    }
    let n = out.len();
    let special = attack.map(|_| sp);
    if ground {
        out[0].z = 0.0;
        out[0].v = 0.0;
        out[0].kind = 0;
    } else {
        out[0].z = if alt > 1000.0 {
            (alt - 1000.0) * 0.5 + 1000.0
        } else {
            alt.max(300.0)
        };
    }
    for (i, q) in out.iter_mut().enumerate().take(n - 1).skip(1) {
        q.z = if alt <= 0.0 { 50.0 } else { alt };
        q.kind = if special == Some(i) { 3 } else { 1 };
    }
    out[n - 1] = RoutePoint {
        z: 0.0,
        v: 0.0,
        kind: 2,
        ..out[n - 1]
    };
    // Climbs of more than 8 % going forward, descents of more than 20 % going backward.
    let leg = |a: &RoutePoint, b: &RoutePoint| {
        let d = (a.x - b.x).hypot(a.y - b.y);
        if d == 0.0 {
            1.0
        } else {
            d
        }
    };
    for i in 0..n.saturating_sub(2) {
        let d = leg(&out[i], &out[i + 1]);
        let rise = out[i + 1].z - out[i].z;
        if rise > 0.0 && rise / d > 0.08 {
            out[i + 1].z = (d * 0.08 * 0.01).floor() * 100.0 + out[i].z;
        }
    }
    for i in (1..n.saturating_sub(1)).rev() {
        let d = leg(&out[i + 1], &out[i]);
        let drop = out[i].z - out[i + 1].z;
        if drop > 0.0 && drop / d > 0.2 {
            out[i].z = (d * 0.2 * 0.01).floor() * 100.0 + out[i + 1].z;
        }
    }
    for q in out.iter_mut().take(n - 1).skip(1) {
        if q.z < 25.0 && q.kind != 2 && q.kind != 0 {
            q.z = 100.0;
        }
    }
    (out, special)
}

/// `v` turned by `deg` degrees (counter-clockwise, as DGen's rotation).
fn turned(v: (f64, f64), deg: f64) -> (f64, f64) {
    let (s, c) = deg.to_radians().sin_cos();
    (c * v.0 - s * v.1, s * v.0 + c * v.1)
}

/// `v` scaled to length `len`.
fn scaled(v: (f64, f64), len: f64) -> (f64, f64) {
    let d = v.0.hypot(v.1);
    if d == 0.0 {
        (0.0, 0.0)
    } else {
        (v.0 / d * len, v.1 / d * len)
    }
}

/// What the Pacific random flights need from the sortie.
struct PacRandomCtx<'a> {
    me: usize,
    /// Per side, the operation's classes (with the loadout): land fighter, land bomber,
    /// carrier fighter, carrier bomber.
    classes: &'a [[Option<(String, Option<String>)>; 4]; 2],
    perf: &'a dyn Fn(&str) -> (f64, f64, f64),
    /// Per side, its carriers: mission name, position, later position.
    carriers: &'a [Vec<(String, (f64, f64), (f64, f64))>; 2],
    /// Each side's airfield in this sortie.
    field: [Option<(f64, f64)>; 2],
    /// The player's wing.
    player_wing: &'a str,
    /// Per side, the static objects the mission includes: mission name and class, position.
    statics: &'a [Vec<(String, (f64, f64))>; 2],
    target: (f64, f64),
    /// Where the player's flight starts.
    player_from: (f64, f64),
    /// `AirIntensity`.
    intensity: u8,
    blue_no_chutes: bool,
    ai: u8,
    /// Per side, the seaplane class of the operation's `Hr` flight (Hydro flights).
    seaplane: &'a [Option<(String, Option<String>)>; 2],
    /// Per side, the forces files' route marks: seaplane routes (take-off, landing) and
    /// patrol lines (two points).
    sea_routes: &'a [Vec<((f64, f64), (f64, f64))>; 2],
    patrols: &'a [Vec<((f64, f64), (f64, f64))>; 2],
}

/// The route marks in a side's forces file (`<files>Red.mis`, `<files>Blue.mis`): each wing's
/// first two waypoints. A take-off followed by a landing within 10 km is a seaplane route;
/// any other pair a patrol line. A mark belongs to the side holding the nearest town.
pub fn route_marks(
    texts: &[String],
    fronts: &[(usize, (f64, f64))],
) -> (
    [Vec<((f64, f64), (f64, f64))>; 2],
    [Vec<((f64, f64), (f64, f64))>; 2],
) {
    let mut sea: [Vec<((f64, f64), (f64, f64))>; 2] = Default::default();
    let mut patrol: [Vec<((f64, f64), (f64, f64))>; 2] = Default::default();
    for text in texts {
        let mut lines = text.lines().map(str::trim);
        while let Some(l) = lines.next() {
            if !(l.starts_with('[') && l.ends_with("_Way]")) {
                continue;
            }
            let pt = |l: Option<&str>| -> Option<(String, (f64, f64))> {
                let f: Vec<&str> = l?.split_whitespace().collect();
                Some((
                    f.first()?.to_string(),
                    (f.get(1)?.parse().ok()?, f.get(2)?.parse().ok()?),
                ))
            };
            let (Some(a), Some(b)) = (pt(lines.next()), pt(lines.next())) else {
                continue;
            };
            let side = fronts
                .iter()
                .min_by(|x, y| dist(x.1, a.1).total_cmp(&dist(y.1, a.1)))
                .map_or(0, |f| f.0.min(1));
            if a.0 == "TAKEOFF" && b.0 == "LANDING" && dist(a.1, b.1) < 10_000.0 {
                sea[side].push((a.1, b.1));
            } else if a.0 != "TAKEOFF" || b.0 != "LANDING" {
                patrol[side].push((a.1, b.1));
            }
        }
    }
    (sea, patrol)
}

/// The Hydro route (`docs/behavior/campaign.md`): air start `far` + 1 km for each Hydro
/// flight before from the operation's target `p`, on the bearing from `p` to the landing point
/// turned at random; then `p`, the seaplane route's take-off and its landing.
fn hydro_route(
    route: ((f64, f64), (f64, f64)),
    p: (f64, f64),
    far: f64,
    before: usize,
    rng: &mut Rng,
) -> Vec<(f64, f64)> {
    let (a, b) = route;
    let v = turned((b.0 - p.0, b.1 - p.1), rng.below(360) as f64 - 180.0);
    let len = if far >= 15_000.0 {
        before as f64 * 1000.0 + far
    } else {
        ((before * 5 + 75) * 200) as f64
    };
    let s = scaled(v, len);
    vec![(p.0 + s.0, p.1 + s.1), p, a, b]
}

/// The anti-submarine bomber's route: from patrol point `x`, a point 10 km short of the
/// destination `d` (or halfway when nearer than 15 km), `d` (attacked), patrol point `y`, and
/// on 100 km beyond `y` away from `d`.
fn patrol_route(x: (f64, f64), y: (f64, f64), d: (f64, f64)) -> Vec<(f64, f64)> {
    let near = if dist(x, d) >= 15_000.0 {
        let s = scaled((d.0 - x.0, d.1 - x.1), 10_000.0);
        (d.0 - s.0, d.1 - s.1)
    } else {
        ((x.0 + d.0) * 0.5, (x.1 + d.1) * 0.5)
    };
    let on = scaled((y.0 - d.0, y.1 - d.1), 100_000.0);
    vec![x, near, d, y, (y.0 + on.0, y.1 + on.1)]
}

/// DGen's Pacific random flights (`docs/behavior/campaign.md`, "Pacific random flights").
fn pacific_random_flights(wings: &mut Vec<(String, String)>, rng: &mut Rng, c: &PacRandomCtx) {
    let total = [6, 9, 12][c.intensity.min(2) as usize];
    let planes_of = |side: usize, wings: &[(String, String)]| -> u32 {
        let pre = ["r0", "g0"][side];
        wings
            .iter()
            .filter(|(n, _)| n.starts_with(pre) || side == c.me && n == c.player_wing)
            .filter_map(|(_, b)| {
                b.lines()
                    .find_map(|l| l.trim().strip_prefix("Planes "))
                    .and_then(|v| v.trim().parse::<u32>().ok())
            })
            .sum()
    };
    let mut serial = 0;
    let mut airfield_flights = 0;
    let mut hydro = 0;
    for _ in 0..20 {
        if wings.len() >= total {
            break;
        }
        let side = if planes_of(1, wings) <= planes_of(0, wings) {
            1
        } else {
            0
        };
        let other = 1 - side;
        let dest = {
            let s: Vec<&(String, (f64, f64))> = c.statics[other]
                .iter()
                .filter(|(n, _)| {
                    let l = n.to_ascii_lowercase();
                    !l.contains("smoke") && !l.contains("campfire") && !l.contains("siren")
                })
                .collect();
            s.get(rng.below(s.len())).map(|x| (*x).clone())
        };
        let found = dest.is_some();
        let (dest_name, d) = dest.unwrap_or_else(|| (String::new(), c.target));
        // The mission name of the static (its class follows it).
        let dest_name = dest_name
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        let carrier = c.carriers[side].get(usize::from(side == c.me));
        let cls = &c.classes[side];
        let (af_f, af_b, cv_f, cv_b) = (&cls[0], &cls[1], &cls[2], &cls[3]);
        let start = 5 + rng.below(8);
        // (class, planes, route points, attacked index, height, ground start, deck)
        type Plan<'p> = (
            &'p (String, Option<String>),
            u32,
            Vec<(f64, f64)>,
            Option<usize>,
            Option<f64>,
            bool,
            Option<&'p str>,
        );
        let mut kind = rng.below(8);
        let plan: Option<Plan> = loop {
            match kind {
                0 => match (&c.seaplane[side], c.sea_routes[side].is_empty()) {
                    (Some(cl), false) => {
                        let r = c.sea_routes[side][rng.below(c.sea_routes[side].len())];
                        let pts = hydro_route(r, c.target, 40_000.0, hydro, rng);
                        hydro += 1;
                        let h = (c.perf)(&cl.0).1 + 300.0 * (hydro - 1) as f64;
                        break Some((cl, 1, pts, Some(1), Some(h), false, None));
                    }
                    _ => kind = 1,
                },
                1 => match (carrier, cv_f) {
                    (None, _) => kind = 3,
                    (_, None) => kind = 2,
                    (Some(cv), Some(cl)) => break Some(carrier_route(cv, d, cl, 2, false)),
                },
                2 => match (carrier, cv_b) {
                    (Some(cv), Some(cl)) if found => {
                        break Some(carrier_route(cv, d, cl, 3, true));
                    }
                    _ => kind = 3,
                },
                3 => match (c.field[side], af_f) {
                    (None, _) => kind = 8,
                    (_, None) => kind = 4,
                    (Some(f), Some(cl)) => {
                        break Some(field_route(f, d, cl, 2, false, airfield_flights));
                    }
                },
                4 => match (c.field[side], af_b) {
                    (Some(f), Some(cl)) if found => {
                        break Some(field_route(f, d, cl, 3, true, airfield_flights));
                    }
                    _ => kind = 8,
                },
                // The anti-submarine bomber.
                8 => match (af_b, c.patrols[side].is_empty()) {
                    (Some(cl), false) => {
                        let (x, y) = c.patrols[side][rng.below(c.patrols[side].len())];
                        break Some((cl, 3, patrol_route(x, y, d), Some(2), None, false, None));
                    }
                    _ => kind = 5,
                },
                5 => match (carrier, cv_b) {
                    (None, _) => kind = 7,
                    (_, None) => kind = 6,
                    (Some(cv), Some(cl)) => {
                        let h = (c.perf)(&cl.0).1;
                        let extra = if h <= 300.0 { 25.0 } else { 300.0 };
                        break Some(intercept_route(cv.2, d, 22_000.0, cl, h + extra));
                    }
                },
                6 => match (carrier, cv_f) {
                    (Some(cv), Some(cl)) => {
                        let mid = ((d.0 + c.player_from.0) * 0.5, (d.1 + c.player_from.1) * 0.5);
                        break Some(intercept_route(cv.2, mid, 20_000.0, cl, (c.perf)(&cl.0).1));
                    }
                    _ => kind = 7,
                },
                7 => match (c.field[side], af_f) {
                    (Some(field), Some(cl)) => {
                        let p = (
                            (2.0 * d.0 + c.player_from.0) / 3.0,
                            (2.0 * d.1 + c.player_from.1) / 3.0,
                        );
                        let ang = rng.below(360) as f64 - 180.0;
                        let v = turned((field.0 - p.0, field.1 - p.1), ang);
                        let mut far = dist(p, d);
                        if far < 15_000.0 {
                            far = 15_000.0 + rng.below(5000) as f64;
                        }
                        let a = scaled(v, far);
                        let b = scaled(v, 10_000.0);
                        let h = ((rng.below(5) + 3) * 500) as f64;
                        break Some((
                            cl,
                            1,
                            vec![(p.0 + a.0, p.1 + a.1), (p.0 + b.0, p.1 + b.1), p, field],
                            None,
                            Some(h),
                            false,
                            None,
                        ));
                    }
                    _ => break None,
                },
                _ => break None,
            }
        };
        let Some((cl, n, pts, attack, height, ground, deck)) = plan else {
            continue;
        };
        if kind == 3 || kind == 4 {
            airfield_flights += 1;
        }
        let perf = (c.perf)(&cl.0);
        let (route, special) = finish_route(&pts, attack, perf, height, ground, rng);
        if route.is_empty() {
            continue;
        }
        let name = format!("{}{}{}", ["r02", "g02"][side], serial / 4, serial % 4);
        serial += 1;
        let deck_ref = deck.map(|c| format!(" {c} 0")).unwrap_or_default();
        let way: Vec<String> = route
            .iter()
            .enumerate()
            .map(|(i, q)| match q.kind {
                0 => format!("TAKEOFF {:.2} {:.2} 0 0{deck_ref}", q.x, q.y),
                2 => format!("LANDING {:.2} {:.2} 0 0{deck_ref}", q.x, q.y),
                3 if special == Some(i) && !dest_name.is_empty() => format!(
                    "GATTACK {:.2} {:.2} {:.2} {:.2} {dest_name} 0",
                    q.x, q.y, q.z, q.v
                ),
                3 => format!("GATTACK {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v),
                _ => format!("NORMFLY {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v),
            })
            .collect();
        let weapons =
            cl.1.clone()
                .filter(|_| attack.is_some())
                .unwrap_or_else(|| "default".into());
        wings.push((
            name.clone(),
            format!(
                "[{name}]\n  Planes {n}\n{}  Skill {}\n  Class {}\n  Fuel 100\n  weapons {weapons}\n  StartTime {start}\n[{name}_Way]\n{}\n",
                parachute_line(side == 1 && c.blue_no_chutes),
                ai_skill(1 + rng.below(2) as i32, side == c.me, c.ai),
                cl.0,
                way.iter().map(|w| format!("  {w}")).collect::<Vec<_>>().join("\n")
            ),
        ));
    }
}

/// The Hawaii random flight (`docs/behavior/campaign.md`, "Hawaii random flight"): one
/// flight of four US heavy bombers arriving at red's airfield. `planes`: the theater's
/// `[Planes]` (count, class); `us_heavy`: whether a class is an Allied USA `HBomber`;
/// `field`: red's airfield (x, y, runway heading).
fn hawaii_random_flight(
    wings: &mut Vec<(String, String)>,
    rng: &mut Rng,
    planes: &[(u32, String)],
    us_heavy: &dyn Fn(&str) -> Option<(f64, f64)>,
    field: Option<(f64, f64, f64)>,
    me: usize,
    ai: u8,
) {
    let Some((bx, by, hd)) = field else {
        return;
    };
    // The class: drawn by the number in service among the US heavy bombers.
    let pool: Vec<(u32, &String, (f64, f64))> = planes
        .iter()
        .filter_map(|(n, c)| us_heavy(c).map(|p| (*n, c, p)))
        .filter(|(n, _, _)| *n > 0)
        .collect();
    let total: u32 = pool.iter().map(|p| p.0).sum();
    if total == 0 {
        return;
    }
    let mut r = rng.below(total as usize) as u32;
    let (class, (speed, height)) = pool
        .iter()
        .find_map(|(n, c, p)| {
            if r < *n {
                Some(((*c).clone(), *p))
            } else {
                r -= n;
                None
            }
        })
        .unwrap();
    // The approach point 3 km before the landing point; the air start 30 km out from it,
    // the runway's direction turned by 0–9°.
    let (fx, fy) = (hd.cos(), hd.sin());
    let a = (bx - 3000.0 * fx, by - 3000.0 * fy);
    let turn = (rng.below(10) as f64).to_radians();
    let (dx, dy) = (-fx, -fy);
    let (rx, ry) = (
        dx * turn.cos() - dy * turn.sin(),
        dx * turn.sin() + dy * turn.cos(),
    );
    let start = (a.0 + 30_000.0 * rx, a.1 + 30_000.0 * ry);
    let name = "r0200";
    let way = format!(
        "  NORMFLY {:.2} {:.2} {height:.2} {speed:.2}\n  NORMFLY {:.2} {:.2} 100.00 {speed:.2}\n  LANDING {bx:.2} {by:.2} 0 0",
        start.0, start.1, a.0, a.1
    );
    wings.push((
        name.into(),
        format!(
            "[{name}]\n  Planes 4\n  Skill {}\n  Class air.{}\n  Fuel 100\n  weapons default\n[{name}_Way]\n{way}\n",
            ai_skill(1 + rng.below(2) as i32, me == 0, ai),
            class.trim_start_matches("air."),
        ),
    ));
}

/// What an operation flight's route depends on (`docs/behavior/campaign.md`, "Operation
/// routes").
struct OpShape<'a> {
    /// The flight's side (0 red) and the threat areas (`threat_areas`).
    side: usize,
    threats: &'a [((f64, f64), usize)],
    /// The airfield's take-off spot or the carrier's position, and the carrier's later one.
    home: (f64, f64),
    /// The runway's heading (radians) at an airfield.
    heading: f64,
    later: Option<(f64, f64)>,
    target: (f64, f64),
    /// Of the side starting the operation; carrying bombs for the target.
    attacker: bool,
    bombs: bool,
    fighter: bool,
    /// The side's first bombing flight going out: start, speed, height.
    escorted: Option<((f64, f64), f64, f64)>,
    speed: f64,
    /// Flights that took off from this side's airfield before.
    before: usize,
}

/// An operation flight's route points, the attacked point, the height when the shape sets
/// one, and whether it starts on the ground.
fn op_route(s: &OpShape, rng: &mut Rng) -> (Vec<(f64, f64)>, Option<usize>, Option<f64>, bool) {
    let (h, t) = (s.home, s.target);
    // Defending fighters intercept: an air start 15–20 km out from the target on a random
    // bearing, 10 km out, the target, and home.
    if !s.attacker && s.fighter {
        if let Some(l) = s.later {
            let v = turned((l.0 - t.0, l.1 - t.1), 200.0);
            let a = scaled(v, 20_000.0);
            let b = scaled(v, 10_000.0);
            return (
                vec![(t.0 + a.0, t.1 + a.1), (t.0 + b.0, t.1 + b.1), t, l],
                None,
                None,
                false,
            );
        }
        let v = turned((h.0 - t.0, h.1 - t.1), rng.below(360) as f64 - 180.0);
        let far = 15_000.0 + rng.below(5000) as f64;
        let a = scaled(v, far);
        let b = scaled(v, 10_000.0);
        let height = ((rng.below(5) + 3) * 500) as f64;
        let back = (-3000.0 * s.heading.cos(), -3000.0 * s.heading.sin());
        return (
            vec![
                (t.0 + a.0, t.1 + a.1),
                (t.0 + b.0, t.1 + b.1),
                t,
                (h.0 + back.0, h.1 + back.1),
                h,
            ],
            None,
            Some(height),
            false,
        );
    }
    // From a carrier: the carrier route (three turning points out when the target is far).
    if let Some(l) = s.later {
        let cv = (String::new(), h, l);
        let cl = (String::new(), None);
        let (_, _, pts, attack, height, ground, _) = carrier_route(&cv, t, &cl, 1, s.bombs);
        return (pts, attack, height, ground);
    }
    // From the airfield: out 9 km (400 m more for each airfield flight before), the target,
    // the approach and the landing. Escorts meet their bombers on the way when they would
    // otherwise be there first.
    // Out along the runway past the field; the approach 3 km behind the runway's start.
    let far = 9000.0 + 400.0 * s.before as f64;
    let out = (far * s.heading.cos(), far * s.heading.sin());
    let back = (-3000.0 * s.heading.cos(), -3000.0 * s.heading.sin());
    let mut pts = vec![h, (h.0 + out.0, h.1 + out.1)];
    pts.extend(turn_towards(pts[1], s.heading, t));
    let mut height = None;
    let around = |from: (f64, f64), to: (f64, f64), stop: f64, rng: &mut Rng| {
        around_threats(from, to, stop, s.side, s.threats, rng)
    };
    if let (true, Some((e0, ev, eh))) = (s.attacker && s.fighter, s.escorted) {
        if (s.speed / ev.max(1.0)) * dist(e0, t) > dist(h, t) {
            pts.push(((2.0 * e0.0 + h.0) / 3.0, (2.0 * e0.1 + h.1) / 3.0));
        }
        height = Some(eh + 500.0);
    }
    let last = *pts.last().unwrap();
    pts.extend(around(last, t, 7500.0, rng));
    let at = pts.len();
    pts.push(t);
    let a = (h.0 + back.0, h.1 + back.1);
    // The way in, built backwards from the approach point: away from the runway, turning
    // towards the target in 5 km steps; the flight comes around threats to its end.
    let inbound = turn_steps(a, s.heading + std::f64::consts::PI, t, 5000.0);
    let join = inbound.last().copied().unwrap_or(a);
    pts.extend(around(t, join, 10_000.0, rng));
    pts.extend(inbound.iter().rev().copied());
    pts.push(a);
    pts.push(h);
    (pts, s.bombs.then_some(at), height, true)
}

/// The decoy points: the theater's `Topo.mis` `[NStationary]` entries whose class has `Ship`.
fn decoy_points(topo: &str) -> Vec<(f64, f64)> {
    let mut on = false;
    let mut out = Vec::new();
    for l in topo.lines().map(str::trim) {
        if l.starts_with('[') {
            on = l.eq_ignore_ascii_case("[NStationary]");
            continue;
        }
        let f: Vec<&str> = l.split_whitespace().collect();
        if on && f.get(1).is_some_and(|c| c.contains("Ship")) {
            if let (Some(x), Some(y)) = (
                f.get(3).and_then(|v| v.parse().ok()),
                f.get(4).and_then(|v| v.parse().ok()),
            ) {
                out.push((x, y));
            }
        }
    }
    out
}

/// DGen's decoy ship for `side` (0 red) when it has no statics: a decoy point within 40 km of
/// the target drawn at random, the ship up to 10 km from it in a random direction, with a random
/// heading; red's a tramp, tanker or destroyer, blue's a tramp, tanker or motor boat.
fn decoy(
    marks: &[(f64, f64)],
    target: (f64, f64),
    side: usize,
    rng: &mut Rng,
) -> Option<(&'static str, (f64, f64), f64)> {
    let near: Vec<&(f64, f64)> = marks
        .iter()
        .filter(|m| dist(**m, target) < 40_000.0)
        .collect();
    let m = **near.get(rng.below(near.len().max(1)))?;
    let heading = rng.below(360) as f64 - 180.0;
    let off = scaled(turned((1000.0, 0.0), heading), rng.below(10_000) as f64);
    let class = match (side, rng.below(3)) {
        (_, 0) => "ships.Ship$Tramp",
        (_, 1) => "ships.Ship$Tanker",
        (0, _) => "ships.Ship$Destroyer_USSR_Type7_44",
        _ => "ships.Ship$MBoat",
    };
    Some((class, (m.0 + off.0, m.1 + off.1), heading))
}

/// DGen's dangerous areas: a static whose class has `Zenit`, `Flak` or `ships.Ship`, with at
/// least three such statics of its side within 1 km (itself included), and no area within
/// 3 km yet; at most 100. `statics`: (side, class, position).
fn threat_areas(statics: &[(usize, String, (f64, f64))]) -> Vec<((f64, f64), usize)> {
    let armed = |c: &str| c.contains("Zenit") || c.contains("Flak") || c.contains("ships.Ship");
    let mut out: Vec<((f64, f64), usize)> = Vec::new();
    for (side, class, p) in statics {
        if !armed(class) || out.iter().any(|a| dist(a.0, *p) < 3000.0) {
            continue;
        }
        let near = statics
            .iter()
            .filter(|(s2, c2, q)| s2 == side && armed(c2) && dist(*p, *q) < 1000.0)
            .count();
        if near > 2 && out.len() < 100 {
            out.push((*p, *side));
        }
    }
    out
}

/// DGen's leg around threats: from `from` towards `to` in 1 km steps until within `stop`; a
/// step within 5 km of another side's area moves 10 km aside (one side, drawn once) when that
/// point is clear, at most twice. When the last point is still over 20 km from `to`, a point
/// 10 km short of it follows. Returns the added points (not `to`).
fn around_threats(
    from: (f64, f64),
    to: (f64, f64),
    stop: f64,
    side: usize,
    areas: &[((f64, f64), usize)],
    rng: &mut Rng,
) -> Vec<(f64, f64)> {
    let danger = |p: (f64, f64)| areas.iter().any(|a| a.1 != side && dist(a.0, p) < 5000.0);
    let turn = if rng.below(2) == 0 { -90.0 } else { 90.0 };
    let mut out = Vec::new();
    let mut p = from;
    let mut aside = 0;
    let mut step = scaled((to.0 - p.0, to.1 - p.1), 1000.0);
    let mut off = turned(scaled((to.0 - p.0, to.1 - p.1), 10_000.0), turn);
    let mut guard = 0;
    while dist(p, to) > stop && guard < 2000 {
        guard += 1;
        p = (p.0 + step.0, p.1 + step.1);
        if aside < 2 && danger(p) {
            let c = (p.0 + off.0, p.1 + off.1);
            if !danger(c) {
                aside += 1;
                out.push(c);
                p = c;
                step = scaled((to.0 - p.0, to.1 - p.1), 1000.0);
                off = turned(scaled((to.0 - p.0, to.1 - p.1), 10_000.0), turn);
            }
        }
    }
    let last = out.last().copied().unwrap_or(from);
    if dist(last, to) > 20_000.0 {
        let v = scaled((to.0 - last.0, to.1 - last.1), 10_000.0);
        out.push((to.0 - v.0, to.1 - v.1));
    }
    out
}

/// DGen's way out of an airfield: from `at`, heading `heading` (radians), while the target lies
/// more than 120° off the heading, the heading turns 120° towards it and the flight flies 4 km.
fn turn_towards(at: (f64, f64), heading: f64, t: (f64, f64)) -> Vec<(f64, f64)> {
    turn_steps(at, heading, t, 4000.0)
}

/// `turn_towards` with steps of `step` metres.
fn turn_steps(at: (f64, f64), heading: f64, t: (f64, f64), step: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let (mut p, mut d) = (at, (heading.cos(), heading.sin()));
    let angle = |a: (f64, f64), b: (f64, f64)| {
        let c = (a.0 * b.0 + a.1 * b.1) / (a.0.hypot(a.1) * b.0.hypot(b.1)).max(1e-9);
        c.clamp(-1.0, 1.0).acos().to_degrees()
    };
    while out.len() < 3 && angle(d, (t.0 - p.0, t.1 - p.1)) > 120.0 {
        let (l, r) = (turned(d, 120.0), turned(d, -120.0));
        let to = (t.0 - p.0, t.1 - p.1);
        d = if angle(r, to) <= angle(l, to) { r } else { l };
        p = (p.0 + step * d.0, p.1 + step * d.1);
        out.push(p);
    }
    out
}

/// The route of a CV fighter or CV bomber (`carrier`: name, position, later position).
fn carrier_route<'p>(
    carrier: &'p (String, (f64, f64), (f64, f64)),
    d: (f64, f64),
    cl: &'p (String, Option<String>),
    n: u32,
    bomber: bool,
) -> (
    &'p (String, Option<String>),
    u32,
    Vec<(f64, f64)>,
    Option<usize>,
    Option<f64>,
    bool,
    Option<&'p str>,
) {
    let (name, at, later) = (&carrier.0, carrier.1, carrier.2);
    let mut pts = vec![at];
    let far = dist(at, d) > 15_000.0;
    if far {
        let mut v = scaled((later.0 - at.0, later.1 - at.1), 5000.0);
        let mut p = at;
        for _ in 0..3 {
            v = turned(v, 120.0);
            p = (p.0 + v.0, p.1 + v.1);
            pts.push(p);
        }
    }
    if bomber && far {
        let v = scaled((d.0 - at.0, d.1 - at.1), 10_000.0);
        pts.push((d.0 - v.0, d.1 - v.1));
    }
    let special = pts.len();
    pts.push(d);
    pts.push(((later.0 + d.0) * 0.5, (later.1 + d.1) * 0.5));
    pts.push(later);
    (
        cl,
        n,
        pts,
        bomber.then_some(special),
        None,
        true,
        Some(name.as_str()),
    )
}

/// The route of an AF fighter or AF bomber; `before` such flights so far.
fn field_route<'p>(
    field: (f64, f64),
    d: (f64, f64),
    cl: &'p (String, Option<String>),
    n: u32,
    bomber: bool,
    before: usize,
) -> (
    &'p (String, Option<String>),
    u32,
    Vec<(f64, f64)>,
    Option<usize>,
    Option<f64>,
    bool,
    Option<&'p str>,
) {
    let v = scaled(
        (d.0 - field.0, d.1 - field.1),
        9000.0 + 400.0 * before as f64,
    );
    let pts = vec![field, (field.0 + v.0, field.1 + v.1), d, field];
    (cl, n, pts, bomber.then_some(2), None, true, None)
}

/// The route of a CV bomber (re) or CV interceptor: an air start `far` from `d`, away from the
/// carrier's later position `later` turned 200°.
fn intercept_route(
    later: (f64, f64),
    d: (f64, f64),
    far: f64,
    cl: &(String, Option<String>),
    height: f64,
) -> (
    &(String, Option<String>),
    u32,
    Vec<(f64, f64)>,
    Option<usize>,
    Option<f64>,
    bool,
    Option<&str>,
) {
    let v = turned((later.0 - d.0, later.1 - d.1), 200.0);
    let a = scaled(v, far);
    let b = scaled(v, 10_000.0);
    let pts = vec![(d.0 + a.0, d.1 + a.1), (d.0 + b.0, d.1 + b.1), d, later];
    (cl, 2, pts, None, Some(height), false, None)
}
/// A class of `side` with one of `roles`, at random.
fn pick_class(
    c: &RandomCtx,
    rng: &mut Rng,
    side: usize,
    roles: &[&str],
) -> Option<(String, Option<String>)> {
    let fit: Vec<&(String, bool, Option<String>)> = c.pools[side]
        .iter()
        .filter(|p| {
            c.roles
                .get(&p.0.trim_start_matches("air.").to_ascii_lowercase())
                .is_some_and(|r| r.iter().any(|x| roles.contains(&x.as_str())))
        })
        .collect();
    let p = fit.get(rng.below(fit.len()))?;
    Some((p.0.clone(), p.2.clone()))
}

/// The places where a Pacific operation is possible, one entry each, with its target: the
/// nearest of the kind within 20 km (40 km for points of pilots in the water) of the place,
/// belonging to the place's holder (any side for those points).
fn pacific_targets(
    rule: &PacRule,
    roles: u8,
    places: &[((f64, f64), u8)],
    targets: &[PacTarget],
) -> Vec<(Option<String>, (f64, f64))> {
    if roles & rule.role == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &(p, holder) in places {
        let fits = match rule.own {
            Some(true) => holder == rule.side,
            Some(false) => holder != 0 && holder != rule.side,
            None => true,
        };
        if !fits {
            continue;
        }
        match rule.target {
            None => out.push((None, p)),
            Some(kind) => {
                let reach = if kind == "Near40" { 40_000.0 } else { 20_000.0 };
                let near = targets
                    .iter()
                    .filter(|t| t.kind == kind && (kind == "Near40" || t.army == holder))
                    .map(|t| (t, dist(t.pos, p)))
                    .filter(|(_, d)| *d < reach)
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((t, _)) = near {
                    out.push((t.chief.clone(), t.pos));
                }
            }
        }
    }
    out
}

/// Who starts an operation (0 red: `oRu…`, `oUs…`, `oGb…`; else 1 blue), whether it is over the
/// other side's ground, and the kind of target its name ends in.
fn op_shape(name: &str) -> (usize, bool, &'static str) {
    let initiator = if name.starts_with("oRu") || name.starts_with("oUs") || name.starts_with("oGb")
    {
        0
    } else {
        1
    };
    let attack = [
        "Attack",
        "Bomb",
        "Recon",
        "Verify",
        "FreeHunt",
        "Intercept",
        "Rescue",
    ]
    .iter()
    .any(|k| name.contains(k));
    let kind = [
        "AF", "Armor", "Soft", "Cluster", "Bridge", "Town", "Carrier", "Convoy", "Ships", "Amph",
        "Train", "Cars", "Battery", "Station", "Port", "Depot", "HQ", "Troops",
    ]
    .iter()
    .find(|k| name.ends_with(*k))
    .copied()
    .unwrap_or("Area");
    (initiator, attack, kind)
}

/// DGen's choice: every (operation, target) pair alike, except that the previous operation is
/// not flown twice running while another is possible. `weights`: each operation's number of
/// targets. Returns the operation and the target (none when no operation has one: then any
/// operation, alike).
fn choose_operation(
    names: &[&str],
    weights: &[usize],
    previous: &str,
    rng: &mut Rng,
) -> (usize, Option<usize>) {
    let pick = |rng: &mut Rng, skip_prev: bool| -> Option<(usize, usize)> {
        let w = |i: usize| {
            if skip_prev && names[i] == previous {
                0
            } else {
                weights[i]
            }
        };
        let total: usize = (0..names.len()).map(w).sum();
        if total == 0 {
            return None;
        }
        let mut r = rng.below(total);
        for i in 0..names.len() {
            if r < w(i) {
                return Some((i, r));
            }
            r -= w(i);
        }
        None
    };
    match pick(rng, true).or_else(|| pick(rng, false)) {
        Some((i, t)) => (i, Some(t)),
        None => (rng.below(names.len()), None),
    }
}

/// DGen's `[Links]`: the operation that follows `previous`, when the theater links one to it
/// and it is possible somewhere. One of the links of `previous` is drawn; its next operation is
/// the one after success (`won`, the primary target complete) or after failure.
fn linked_operation(
    links: &[(String, Option<String>, Option<String>)],
    previous: &str,
    won: bool,
    names: &[&str],
    weights: &[usize],
    rng: &mut Rng,
) -> Option<usize> {
    let mine: Vec<_> = links.iter().filter(|l| l.0 == previous).collect();
    if mine.is_empty() {
        return None;
    }
    let l = mine[rng.below(mine.len())];
    let next = if won { l.1.as_ref() } else { l.2.as_ref() }?;
    names
        .iter()
        .zip(weights)
        .position(|(n, &w)| *n == next.as_str() && w > 0)
}

/// A small deterministic generator for one sortie.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Everything about the world a mission needs.
pub struct World<'a> {
    pub vfs: &'a Vfs,
    pub root: &'a Path,
    /// Class → (army, fighter, bomb loadout).
    pub plane_info: &'a dyn Fn(&str) -> (u8, bool, Option<String>),
    /// The player's squadron (`dgen/squadrons<country><prefix>.dat`, chosen on `GUIDGenNew`):
    /// the player's flight takes its name.
    pub regiment: Option<&'a str>,
    /// DGen's front counter from the campaign's sorties, added to the schedule's points.
    pub front: i32,
}

struct Base {
    /// Sections to copy: (header, lines).
    chiefs: Vec<(String, String, Vec<String>)>,
    stationary: Vec<String>,
    /// Where its forces are.
    points: Vec<(f64, f64)>,
}

/// Reads `DGen/<Theater><Red|Blue>.mis`.
fn base(root: &Path, theater: &str, side: &str) -> Base {
    let text = std::fs::read(root.join("DGen").join(format!("{theater}{side}.mis")))
        .map(|d| latin1(&d))
        .unwrap_or_default();
    let f = SectFile::parse(text.as_bytes());
    let mut b = Base {
        chiefs: Vec::new(),
        stationary: Vec::new(),
        points: Vec::new(),
    };
    if let Some(s) = f.section_ci("Chiefs") {
        for (name, v) in &s.entries {
            let road: Vec<String> = f
                .section(&format!("{name}_Road"))
                .map(|r| r.entries.iter().map(|(k, v)| format!("{k} {v}")).collect())
                .unwrap_or_default();
            if let Some(p) = road.first() {
                let n: Vec<f64> = p
                    .split_whitespace()
                    .take(2)
                    .filter_map(|t| t.parse().ok())
                    .collect();
                if n.len() == 2 {
                    b.points.push((n[0], n[1]));
                }
            }
            b.chiefs.push((name.clone(), v.clone(), road));
        }
    }
    if let Some(s) = f.section_ci("NStationary") {
        for (k, v) in &s.entries {
            let n: Vec<f64> = v
                .split_whitespace()
                .skip(2)
                .take(2)
                .filter_map(|t| t.parse().ok())
                .collect();
            if n.len() == 2 {
                b.points.push((n[0], n[1]));
            }
            b.stationary.push(format!("{k} {v}"));
        }
    }
    b
}

fn centroid(p: &[(f64, f64)]) -> (f64, f64) {
    let n = p.len().max(1) as f64;
    (
        p.iter().map(|q| q.0).sum::<f64>() / n,
        p.iter().map(|q| q.1).sum::<f64>() / n,
    )
}

/// Who holds each town on `date` (DGen's situation report): the schedule's points of all dates
/// up to `date` are summed, and the towns, in their `[Towns]` order, go to blue (2) one by one
/// while the points pay for their weight; the first town they cannot pay and all after it are
/// red's (1). `offset`: DGen's front counter, added to the points.
pub fn town_owners(t: &Theater, date: u32, offset: i32) -> Vec<u8> {
    let mut points: i64 = t
        .schedule
        .iter()
        .filter(|(d, _)| *d <= date)
        .map(|(_, p)| *p as i64)
        .sum::<i64>()
        + offset as i64;
    let mut red = false;
    t.towns
        .iter()
        .map(|(w, _)| {
            if !red && points >= *w as i64 {
                points -= *w as i64;
                2
            } else {
                red = true;
                1
            }
        })
        .collect()
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The sortie: the mission text and a one-line summary.
pub fn generate(
    w: &World,
    t: &Theater,
    army: u8,
    class: &str,
    sortie: u32,
    seed: u64,
    previous: &str,
    won: bool,
) -> Result<(String, String, String), String> {
    let mut rng = Rng(seed | 1);
    let opts = Options::read(w.root);
    let me = (army as usize).clamp(1, 2) - 1;
    let pac_days = pacific_days(&t.name) && t.per_day.len() == t.dates.len();
    let pac_day = if pac_days {
        pacific_day(&t.per_day, sortie)
    } else {
        (
            (sortie as usize / 2).min(t.dates.len().saturating_sub(1)),
            0,
            1,
        )
    };
    let date = t.dates.get(pac_day.0).copied().unwrap_or(10622);
    // DGen's night sorties (`campaign.md`, "Map, time and weather").
    let pac_night = pac_days
        && pac_day.1 + 1 == pac_day.2
        && class
            .trim_start_matches("air.")
            .eq_ignore_ascii_case("G4M1_11");
    let night = {
        let c = class.trim_start_matches("air.").to_ascii_uppercase();
        let map = t.map.to_ascii_lowercase();
        c.contains("TB_3")
            || c.contains("HE_111") && (date > 30000 || rng.below(2) == 1)
            || c == "JU_87D5" && (map.contains("ardennes") || map.contains("normandy"))
            || pac_night
    };
    // Operations where our side has the player's flight, running on the day (DGen drops the
    // lines whose `start:end` leaves the date out).
    let ops: Vec<&Op> = t
        .ops
        .iter()
        .filter(|o| o.sides[me].iter().any(|f| is_player(&f.role)))
        .filter(|o| o.window.is_none_or(|(a, b)| (a..=b).contains(&date)))
        .collect();
    // One line of each operation (Pacific macros have several; DGen takes one at random).
    let mut by_group: Vec<(usize, Vec<&Op>)> = Vec::new();
    for o in ops {
        match by_group.iter_mut().find(|(g, _)| *g == o.group) {
            Some((_, v)) => v.push(o),
            None => by_group.push((o.group, vec![o])),
        }
    }
    let ops: Vec<&Op> = by_group
        .into_iter()
        .map(|(_, v)| v[rng.below(v.len())])
        .collect();
    if ops.is_empty() {
        return Err("no operation for this side".into());
    }
    let red = base(w.root, &t.files, "Red");
    let blue = base(w.root, &t.files, "Blue");
    let forces = [&red, &blue];
    let centre = [centroid(&red.points), centroid(&blue.points)];
    let (map_ini, winter) = season_map(&t.map, (date / 100) % 100);
    let map = format!("maps/{map_ini}");
    let runways = crate::world::load_runways(w.vfs, &map);
    let towns: HashMap<String, (f64, f64)> = w
        .vfs
        .read(&format!("maps/{}/texts.txt", t.map))
        .map(|d| {
            latin1(&d)
                .lines()
                .filter_map(|l| {
                    let mut it = l.split_whitespace();
                    let (x, y) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?);
                    Some((it.last()?.to_owned(), (x, y)))
                })
                .collect()
        })
        .unwrap_or_default();
    // Airfields: the runways nearer each side's forces than the other's.
    let fields: Vec<(f64, f64, f64)> = runways
        .iter()
        .filter_map(|r| crate::world::takeoff_spot(&runways, r.x as f64, r.y as f64))
        .collect();
    let home = |side: usize| -> (f64, f64, f64) {
        let own = centre[side];
        let other = centre[1 - side];
        fields
            .iter()
            .copied()
            .filter(|f| dist((f.0, f.1), own) < dist((f.0, f.1), other))
            .min_by(|a, b| dist((a.0, a.1), own).total_cmp(&dist((b.0, b.1), own)))
            .or_else(|| fields.first().copied())
            .unwrap_or((own.0, own.1, 0.0))
    };
    let owners = town_owners(t, date, w.front);
    // Each operation's targets (`docs/behavior/campaign.md`, "Choosing the operation").
    let ships_ini = w
        .vfs
        .read("com/maddox/il2/objects/ships.ini")
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let is_airport = |class: &str| {
        ships_ini
            .section(class)
            .and_then(|s| s.get("IsAirport"))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .is_some_and(|v| v != 0.0)
    };
    // Pacific operations (`docs/behavior/campaign.md`, "Pacific operations"): the places, the
    // targets of each kind, and the player aircraft's roles.
    let topo = base(w.root, &t.files, "Topo");
    let technics = w
        .vfs
        .read("com/maddox/il2/objects/technics.ini")
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let is_tank = |class: &str| {
        let short = class.rsplit('$').next().unwrap_or(class);
        technics
            .section(short)
            .and_then(|s| s.get("PanzerType"))
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("Tank"))
    };
    let roles = plane_roles(w.root, class);
    let pac_targets = {
        let mut v: Vec<PacTarget> = Vec::new();
        let mut ships: Vec<ShipChief> = Vec::new();
        for (side, b) in forces.iter().enumerate() {
            for c in &b.chiefs {
                let cls = c.1.split_whitespace().next().unwrap_or("");
                let p: Vec<f64> =
                    c.2.first()
                        .map(|l| {
                            l.split_whitespace()
                                .take(2)
                                .filter_map(|t| t.parse().ok())
                                .collect()
                        })
                        .unwrap_or_default();
                if p.len() < 2 {
                    continue;
                }
                let kinds: &[&str] = if let Some(sh) = cls.strip_prefix("Ships.") {
                    ships.push(ShipChief {
                        army: side as u8 + 1,
                        pos: (p[0], p[1]),
                        name: format!("{}{}", ["r", "b"][side], c.0),
                        carrier: is_airport(sh),
                        landing: LANDING_CRAFT.iter().any(|l| sh.contains(l)),
                    });
                    &["Ships"]
                } else if cls.starts_with("Armor.") {
                    &["Armor"]
                } else if cls.starts_with("Trains.") {
                    &["Train"]
                } else {
                    &["Cars"]
                };
                for k in kinds {
                    v.push(PacTarget {
                        kind: k,
                        army: side as u8 + 1,
                        pos: (p[0], p[1]),
                        chief: Some(format!("{}{}", ["r", "b"][side], c.0)),
                    });
                }
            }
        }
        for g in ship_groups(&ships) {
            v.push(PacTarget {
                kind: ["Convoy", "Carrier", "Amph"][g.1],
                army: ships[g.0].army,
                pos: ships[g.0].pos,
                chief: Some(ships[g.0].name.clone()),
            });
        }
        let mut statics: Vec<Static> = Vec::new();
        for b in [&red, &blue, &topo] {
            for l in &b.stationary {
                let f: Vec<&str> = l.split_whitespace().collect();
                let (Some(cls), Some(army), Some(x), Some(y)) = (
                    f.get(1),
                    f.get(2).and_then(|a| a.parse::<u8>().ok()),
                    f.get(3).and_then(|a| a.parse::<f64>().ok()),
                    f.get(4).and_then(|a| a.parse::<f64>().ok()),
                ) else {
                    continue;
                };
                if cls.contains("PilotWater") {
                    v.push(PacTarget {
                        kind: "Near40",
                        army,
                        pos: (x, y),
                        chief: None,
                    });
                }
                statics.push(Static {
                    class: cls.to_string(),
                    army,
                    pos: (x, y),
                });
            }
        }
        let field_pos: Vec<(f64, f64)> = fields.iter().map(|f| (f.0, f.1)).collect();
        for c in clusters(&statics, &field_pos, &is_tank) {
            v.push(PacTarget {
                kind: CLUSTER_KINDS[c.kind as usize],
                army: c.army,
                pos: c.pos,
                chief: None,
            });
        }
        let front: Vec<((f64, f64), u8)> = t
            .towns
            .iter()
            .zip(&owners)
            .filter_map(|((_, n), &a)| towns.get(n).map(|&p| (p, a)))
            .filter(|p| p.1 != 0)
            .collect();
        for (pos, army) in camp_zones(&statics, &front) {
            v.push(PacTarget {
                kind: "Para",
                army,
                pos,
                chief: None,
            });
        }
        // Bridges belong to the holder of the nearest town.
        for (i, &pos) in crate::world::load_bridges(w.vfs, &map).iter().enumerate() {
            let holder = front
                .iter()
                .min_by(|a, b| dist(a.0, pos).total_cmp(&dist(b.0, pos)))
                .map(|f| f.1);
            if let Some(army) = holder {
                v.push(PacTarget {
                    kind: "Bridge",
                    army,
                    pos,
                    chief: Some(format!("Bridge{i}")),
                });
            }
        }
        for f in &fields {
            let army = if dist((f.0, f.1), centre[0]) < dist((f.0, f.1), centre[1]) {
                1
            } else {
                2
            };
            v.push(PacTarget {
                kind: "AF",
                army,
                pos: (f.0, f.1),
                chief: None,
            });
        }
        v
    };
    let places: Vec<((f64, f64), u8)> = t
        .towns
        .iter()
        .zip(&owners)
        .filter_map(|((_, n), &a)| towns.get(n).map(|&p| (p, a)))
        .collect();
    let cands_for = |op: &Op| -> Vec<(Option<String>, (f64, f64))> {
        if let Some(rule) = pacific_rule(&op.name) {
            return pacific_targets(&rule, roles, &places, &pac_targets);
        }
        let (initiator, attack, kind) = op_shape(&op.name);
        // The side whose ground the operation is over.
        let ground_side = if attack { 1 - initiator } else { initiator };
        let target_forces = forces[ground_side];
        let near_front = |p: (f64, f64)| dist(p, centre[1 - ground_side]);
        match kind {
            "AF" => {
                let h = home(ground_side);
                vec![(None, (h.0, h.1))]
            }
            "Armor" | "Soft" | "Cluster" => {
                let want = if kind == "Armor" {
                    "Armor."
                } else {
                    "Vehicles."
                };
                let mut cands: Vec<(Option<String>, (f64, f64), f64)> = target_forces
                    .chiefs
                    .iter()
                    .filter(|c| c.1.contains(want) || kind == "Cluster")
                    .filter_map(|c| {
                        let n: Vec<f64> =
                            c.2.first()?
                                .split_whitespace()
                                .take(2)
                                .filter_map(|t| t.parse().ok())
                                .collect();
                        let p = (*n.first()?, *n.get(1)?);
                        Some((
                            Some(format!("{}{}", ["r", "b"][ground_side], c.0)),
                            p,
                            near_front(p),
                        ))
                    })
                    .collect();
                cands.sort_by(|a, b| a.2.total_cmp(&b.2));
                cands.truncate(5);
                cands.into_iter().map(|c| (c.0, c.1)).collect()
            }
            _ => {
                // A town held by that side (`town_owners`), else one on its side of the forces;
                // the four nearest the front.
                let held: Vec<(f64, f64)> = t
                    .towns
                    .iter()
                    .zip(&owners)
                    .filter(|(_, &a)| a as usize == ground_side + 1)
                    .filter_map(|((_, n), _)| towns.get(n).copied())
                    .collect();
                let near: Vec<(f64, f64)> = if held.is_empty() {
                    t.towns
                        .iter()
                        .filter_map(|(_, n)| towns.get(n).copied())
                        .filter(|&p| {
                            dist(p, centre[ground_side]) < dist(p, centre[1 - ground_side]) + 5000.0
                        })
                        .collect()
                } else {
                    held
                };
                let mut cands: Vec<((f64, f64), f64)> =
                    near.into_iter().map(|p| (p, near_front(p))).collect();
                cands.sort_by(|a, b| a.1.total_cmp(&b.1));
                cands.truncate(4);
                cands.into_iter().map(|c| (None, c.0)).collect()
            }
        }
    };
    let options: Vec<(&Op, Vec<(Option<String>, (f64, f64))>)> =
        ops.iter().map(|&o| (o, cands_for(o))).collect();
    let weights: Vec<usize> = options.iter().map(|(_, c)| c.len()).collect();
    let names: Vec<&str> = options.iter().map(|(o, _)| o.name.as_str()).collect();
    // European theaters: DGen's place and operation draw (`docs/behavior/campaign.md`,
    // "European operations").
    let european = names
        .iter()
        .any(|n| n.starts_with("oRu") || n.starts_with("oDe"));
    let euro = if european {
        let h = home(me);
        euro_place(
            roles,
            me as u8 + 1,
            opts.mission_distance,
            (h.0, h.1),
            &places,
            &pac_targets,
            &mut rng,
        )
        .and_then(|pl| {
            euro_operation(
                roles,
                me as u8 + 1,
                pl,
                &pac_targets,
                &|n: &str| names.contains(&n),
                &mut rng,
            )
        })
        .and_then(|(n, c, pos)| names.iter().position(|x| *x == n).map(|i| (i, (c, pos))))
    } else {
        None
    };
    let (oi, ti, euro_target) = match (
        linked_operation(&t.links, previous, won, &names, &weights, &mut rng),
        euro,
    ) {
        (Some(i), _) => (i, Some(rng.below(weights[i])), None),
        (None, Some((i, target))) => (i, None, Some(target)),
        (None, None) => {
            let (i, t) = choose_operation(&names, &weights, previous, &mut rng);
            (i, t, None)
        }
    };
    let op = options[oi].0;
    let (initiator, attack, kind) = op_shape(&op.name);
    let (target_chief, target): (Option<String>, (f64, f64)) = match (euro_target, ti) {
        (Some(t), _) => t,
        (None, Some(i)) => options[oi].1[i].clone(),
        (None, None) => {
            let ground_side = if attack { 1 - initiator } else { initiator };
            (None, centre[ground_side])
        }
    };
    // Aircraft pools per side.
    let mut pools: [Vec<(String, bool, Option<String>)>; 2] = [Vec::new(), Vec::new()];
    for (_, c) in &t.planes {
        let full = format!("air.{c}");
        let (a, fighter, bombs) = (w.plane_info)(&full);
        if (1..=2).contains(&a) {
            pools[a as usize - 1].push((full, fighter, bombs));
        }
    }
    let alt = 1500.0 + 500.0 * rng.below(5) as f64;
    let mut wings: Vec<(String, String)> = Vec::new();
    let mut player_wing = String::new();
    let mut player_from = (home(me).0, home(me).1);
    let (year, month, day) = (1940 + date / 10000, (date / 100) % 100, date % 100);
    // Carriers: each side's ships whose `ships.ini` class is an airport, at their first route
    // point (the mission's chief names: `r`/`b` + the forces file's).
    let carriers: [Option<(String, (f64, f64))>; 2] = [0, 1].map(|side| {
        forces[side].chiefs.iter().find_map(|c| {
            let short = c.1.split_whitespace().next()?.strip_prefix("Ships.")?;
            let airport = ships_ini
                .section(short)
                .and_then(|s| s.get("IsAirport"))
                .and_then(|v| v.trim().parse::<f64>().ok())
                .is_some_and(|v| v != 0.0);
            let p: Vec<f64> =
                c.2.first()?
                    .split_whitespace()
                    .take(2)
                    .filter_map(|t| t.parse().ok())
                    .collect();
            airport.then(|| {
                (
                    format!("{}{}", ["r", "b"][side], c.0),
                    (*p.first().unwrap_or(&0.0), *p.get(1).unwrap_or(&0.0)),
                )
            })
        })
    });
    // DGen's airfields: the player's side flies from the player's base; the other side from
    // its airfield nearest the target, within 300 km.
    let base_for = |side: usize| -> (f64, f64, f64) {
        if side == me {
            return home(side);
        }
        let (own, other) = (centre[side], centre[1 - side]);
        fields
            .iter()
            .copied()
            .filter(|f| dist((f.0, f.1), own) < dist((f.0, f.1), other))
            .map(|f| (f, dist((f.0, f.1), target)))
            .filter(|(_, d)| *d < 300_000.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(f, _)| f)
            .unwrap_or_else(|| home(side))
    };
    // The dangerous areas the airfield legs go around.
    let threats = threat_areas(
        &forces
            .iter()
            .enumerate()
            .flat_map(|(side, b)| {
                b.stationary.iter().filter_map(move |l| {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    Some((
                        side,
                        f.get(1)?.to_string(),
                        (f.get(3)?.parse().ok()?, f.get(4)?.parse().ok()?),
                    ))
                })
            })
            .collect::<Vec<_>>(),
    );
    let mut op_classes: [[Option<(String, Option<String>)>; 4]; 2] = Default::default();
    // Per side, the first bombing flight going out (start, speed, height), which the escorts
    // meet, and how many flights took off from the side's airfield so far.
    let mut lead: [Option<((f64, f64), f64, f64)>; 2] = [None, None];
    let mut field_flights = [0usize; 2];
    // The seaplane class of each side's `Hr` flight (for the Hydro random flights).
    let mut op_seaplane: [Option<(String, Option<String>)>; 2] = Default::default();
    let class_roles = dgen_roles(w.root);
    let is_seaplane = |c: &str| {
        class_roles
            .get(&c.trim_start_matches("air.").to_ascii_lowercase())
            .is_some_and(|r| r.iter().any(|r| r == "HyRecon" || r == "Hydroplane"))
    };
    // Every carrier of each side, with a later point of its route.
    let carrier_list: [Vec<(String, (f64, f64), (f64, f64))>; 2] = [0, 1].map(|side| {
        forces[side]
            .chiefs
            .iter()
            .filter_map(|c| {
                let short = c.1.split_whitespace().next()?.strip_prefix("Ships.")?;
                let airport = ships_ini
                    .section(short)
                    .and_then(|s| s.get("IsAirport"))
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .is_some_and(|v| v != 0.0);
                let at = |i: usize| -> Option<(f64, f64)> {
                    let p: Vec<f64> =
                        c.2.get(i)?
                            .split_whitespace()
                            .take(2)
                            .filter_map(|t| t.parse().ok())
                            .collect();
                    Some((*p.first()?, *p.get(1)?))
                };
                let first = at(0)?;
                airport.then(|| {
                    (
                        format!("{}{}", ["r", "b"][side], c.0),
                        first,
                        at(1).unwrap_or(first),
                    )
                })
            })
            .collect()
    });
    for side in 0..2 {
        // Wings of the side so far: squadron `slot / 4`, wing `slot % 4`.
        let mut slot = 0;
        for f in &op.sides[side] {
            if f.n == 0 {
                continue;
            }
            // Naval flights (`n…`, the Pacific player's `N`) fly from their side's carrier.
            let deck = carriers[side]
                .as_ref()
                .filter(|_| f.role.starts_with(['n', 'N']));
            let (hx, hy) = match deck {
                Some((_, p)) => *p,
                None => {
                    let h = base_for(side);
                    (h.0, h.1)
                }
            };
            let deck_ref = deck.map(|(c, _)| format!(" {c} 0")).unwrap_or_default();
            let player_op = is_player(&f.role) && side == me && player_wing.is_empty();
            let player = player_op;
            let wants_bombs = player && kind != "Area" && attack && !f.role.contains('F')
                || ["B", "A", "T", "R", "P", "U"]
                    .iter()
                    .any(|r| f.role.trim_end_matches('x').ends_with(r));
            let (plane, loadout) = if player {
                (
                    (format!("air.{}", class.trim_start_matches("air."))),
                    (w.plane_info)(&format!("air.{}", class.trim_start_matches("air.")))
                        .2
                        .filter(|_| wants_bombs),
                )
            } else {
                let pool: Vec<&(String, bool, Option<String>)> = pools[side]
                    .iter()
                    .filter(|p| {
                        p.1 == !wants_bombs || pools[side].iter().all(|q| q.1 != !wants_bombs)
                    })
                    .collect();
                // A seaplane recon flight (`Hr`) takes a seaplane when the side has one.
                let sea: Vec<&(String, bool, Option<String>)> = pools[side]
                    .iter()
                    .filter(|p| f.role.contains('H') && is_seaplane(&p.0))
                    .collect();
                let pool = if sea.is_empty() { pool } else { sea };
                let Some(p) = pool.get(rng.below(pool.len())) else {
                    continue;
                };
                (p.0.clone(), p.2.clone().filter(|_| wants_bombs))
            };
            if f.role.contains('H') {
                op_seaplane[side] = Some((plane.clone(), loadout.clone()));
            }
            // The random flights reuse the side's classes (land or carrier, fighter or bomber).
            op_classes[side][usize::from(deck.is_some()) * 2 + usize::from(wants_bombs)] =
                Some((plane.clone(), loadout.clone()));
            // DGen splits the count into flights of up to four (`split_flight`).
            // A Pacific night sortie flies at most three of the player's flight's aircraft.
            let count = if pac_night && player_op {
                f.n.min(3)
            } else {
                f.n
            };
            for (j, &n) in split_flight(count, opts.air_intensity).iter().enumerate() {
                if slot >= 16 {
                    break;
                }
                let player = player_op && j == 0;
                let name = match w.regiment.filter(|_| player_op) {
                    Some(r) => format!("{r}0{}", slot % 4),
                    None => format!("{}{}{}", ["r01", "g01"][side], slot / 4, slot % 4),
                };
                slot += 1;
                if player {
                    player_wing = name.clone();
                    player_from = (hx, hy);
                }
                // The side whose target it is not goes to it; the other defends.
                let goes = side != if attack { 1 - initiator } else { initiator };
                let perf = plane_perf(w.root, &plane);
                let fighter_role = !wants_bombs;
                let later = deck.and_then(|(c, _)| {
                    carrier_list[side]
                        .iter()
                        .find(|k| k.0 == format!("{}{c}", ["r", "b"][side]) || k.0 == *c)
                        .map(|k| k.2)
                });
                let shape = OpShape {
                    side,
                    threats: &threats,
                    home: (hx, hy),
                    heading: base_for(side).2,
                    later,
                    target,
                    attacker: goes,
                    bombs: loadout.is_some() && goes,
                    fighter: fighter_role,
                    escorted: lead[side],
                    speed: perf.0,
                    before: field_flights[side],
                };
                let (pts, special, height, ground) = op_route(&shape, &mut rng);
                if deck.is_none() && ground {
                    field_flights[side] += 1;
                }
                let (route, special) = finish_route(&pts, special, perf, height, ground, &mut rng);
                if wants_bombs && goes && lead[side].is_none() {
                    let h = route.get(1).map_or(alt, |q| q.z);
                    lead[side] = Some(((hx, hy), perf.0, h));
                }
                let tgt = target_chief
                    .as_ref()
                    .filter(|c| !c.starts_with("Bridge"))
                    .map(|c| format!(" {c} 0"))
                    .unwrap_or_default();
                let way: Vec<String> = route
                    .iter()
                    .enumerate()
                    .map(|(i, q)| match q.kind {
                        0 => format!("TAKEOFF {:.2} {:.2} 0 0{deck_ref}", q.x, q.y),
                        2 => format!("LANDING {:.2} {:.2} 0 0{deck_ref}", q.x, q.y),
                        3 if special == Some(i) => {
                            format!("GATTACK {:.2} {:.2} {:.2} {:.2}{tgt}", q.x, q.y, q.z, q.v)
                        }
                        3 => format!("GATTACK {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v),
                        _ => format!("NORMFLY {:.2} {:.2} {:.2} {:.2}", q.x, q.y, q.z, q.v),
                    })
                    .collect();
                let skill = if player {
                    2
                } else {
                    ai_skill(1 + rng.below(2) as i32, side == me, opts.campaign_ai)
                };
                let body = format!(
                    "  Planes {n}\n{}  Skill {skill}\n  Class {plane}\n  Fuel 100\n  weapons {}\n",
                    parachute_line(no_chutes(side, date, &opts)),
                    loadout.clone().unwrap_or_else(|| "default".into())
                );
                wings.push((
                    name.clone(),
                    format!(
                        "[{name}]\n{body}[{name}_Way]\n{}\n",
                        way.iter()
                            .map(|w| format!("  {w}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                ));
            }
        }
    }
    if player_wing.is_empty() {
        return Err("the operation has no flight for the player".into());
    }
    // The statics the mission includes (written to `[NStationary]` below).
    let mut kept_statics: Vec<(usize, &String)> = Vec::new();
    // Decoy ships DGen adds for a side without statics (Pacific random flights).
    let mut decoys: Vec<(usize, String)> = Vec::new();
    {
        let mut heavy_aa = 0;
        // `GroundIntensity=Low` and `NoActiveFrontline`: DGen reads none of the sides' statics.
        let statics = opts.ground_intensity > 0 && !opts.no_active_frontline;
        // The airfields, held by the side whose forces are nearer (as `base_for`).
        let held: Vec<(f64, f64, u8)> = if opts.no_airfield_highlight {
            Vec::new()
        } else {
            fields
                .iter()
                .map(|f| {
                    let red = dist((f.0, f.1), centre[0]) < dist((f.0, f.1), centre[1]);
                    (f.0, f.1, if red { 1 } else { 2 })
                })
                .collect()
        };
        for (side, b) in forces.iter().enumerate().filter(|_| statics) {
            for s in &b.stationary {
                if airfield_flak(s, &held)
                    || keep_static(
                        s,
                        me as u8 + 1,
                        player_from,
                        target,
                        &mut heavy_aa,
                        opts.max_flak,
                    )
                {
                    kept_statics.push((side, s));
                }
            }
        }
    }
    let pacific = t.ops.iter().any(|o| pacific_rule(&o.name).is_some());
    if pacific && t.map.to_ascii_lowercase().starts_with("hawaii") {
        let root = w.root;
        let us_heavy = move |c: &str| us_heavy_bomber(root, c);
        hawaii_random_flight(
            &mut wings,
            &mut rng,
            &t.planes,
            &us_heavy,
            (!fields.is_empty()).then(|| base_for(0)),
            me,
            opts.campaign_ai,
        );
    } else if pacific {
        // The forces files' route marks, each the side's holding the nearest town.
        let fronts: Vec<(usize, (f64, f64))> = t
            .towns
            .iter()
            .zip(&owners)
            .filter_map(|((_, n), a)| Some(((*a as usize).max(1) - 1, *towns.get(n)?)))
            .collect();
        let texts: Vec<String> = ["Red", "Blue"]
            .iter()
            .filter_map(|k| {
                std::fs::read(w.root.join("DGen").join(format!("{}{k}.mis", t.files))).ok()
            })
            .map(|d| latin1(&d))
            .collect();
        let (sea_routes, patrols) = route_marks(&texts, &fronts);
        let topo = std::fs::read(w.root.join("DGen").join(format!("{}Topo.mis", t.files)))
            .map(|d| latin1(&d))
            .unwrap_or_default();
        let marks = decoy_points(&topo);
        let mut statics: [Vec<(String, (f64, f64))>; 2] = [Vec::new(), Vec::new()];
        for (side, s) in &kept_statics {
            let f: Vec<&str> = s.split_whitespace().collect();
            if let (Some(n), Some(x), Some(y)) = (
                f.first(),
                f.get(3).and_then(|v| v.parse::<f64>().ok()),
                f.get(4).and_then(|v| v.parse::<f64>().ok()),
            ) {
                // The class goes with the name, for the smoke, campfire and siren test.
                let class = f.get(1).copied().unwrap_or("");
                statics[*side].push((format!("{}{n} {class}", ["r", "b"][*side]), (x, y)));
            }
        }
        for side in 0..2 {
            if statics[side].is_empty() {
                if let Some((class, p, heading)) = decoy(&marks, target, side, &mut rng) {
                    let name = format!("{}_Static", 900 + side);
                    statics[side].push((format!("{}{name} {class}", ["r", "b"][side]), p));
                    decoys.push((
                        side,
                        format!(
                            "{name} {class} {} {:.2} {:.2} {heading:.2} 0.0 0 2",
                            side + 1,
                            p.0,
                            p.1
                        ),
                    ));
                }
            }
        }
        let root = w.root;
        let perf = move |c: &str| plane_perf(root, c);
        pacific_random_flights(
            &mut wings,
            &mut rng,
            &PacRandomCtx {
                me,
                classes: &op_classes,
                perf: &perf,
                carriers: &carrier_list,
                field: [0, 1].map(|s| (!fields.is_empty()).then(|| (base_for(s).0, base_for(s).1))),
                player_wing: &player_wing,
                statics: &statics,
                target,
                player_from,
                intensity: opts.air_intensity,
                blue_no_chutes: no_chutes(1, date, &opts),
                ai: opts.campaign_ai,
                seaplane: &op_seaplane,
                sea_routes: &sea_routes,
                patrols: &patrols,
            },
        );
    } else {
        random_flights(
            &mut wings,
            &mut rng,
            &RandomCtx {
                me,
                pools: &pools,
                roles: &dgen_roles(w.root),
                fields: &fields,
                centre,
                base: [base_for(0), base_for(1)].map(|b| (b.0, b.1)),
                target,
                count: opts.random_flights,
                blue_no_chutes: no_chutes(1, date, &opts),
                ai: opts.campaign_ai,
                perf: &|c: &str| plane_perf(w.root, c),
                before: field_flights[0] + field_flights[1],
                night,
            },
        );
    }
    let no_bad = opts.no_bad_weather;
    let (mut time, mut cloud, cloud_height) = weather(&t.map, winter, night, no_bad, &mut rng);
    if pac_days && !pac_night {
        time = pacific_time(pac_day.1, pac_day.2, &op.name, &mut rng);
    }
    if pac_days {
        cloud = cloud.min(2);
    }
    let hour = time as usize;
    let mut m = String::new();
    m += &format!("[MAIN]\n  MAP {map_ini}\n  TIME {time:.2}\n  CloudType {cloud}\n  CloudHeight {cloud_height:.1}\n  army {}\n  playerNum 0\n  player {player_wing}\n", me + 1);
    m += &format!("[SEASON]\n  Year {year}\n  Month {month}\n  Day {day}\n");
    // The front: a marker on every town, of the side holding it.
    m += "[FrontMarker]\n";
    for (i, ((_, n), a)) in t.towns.iter().zip(&owners).enumerate() {
        if let Some(p) = towns.get(n) {
            m += &format!("  FrontMarker{i} {:.2} {:.2} {a}\n", p.0, p.1);
        }
    }
    m += "[Wing]\n";
    for (n, _) in &wings {
        m += &format!("  {n}\n");
    }
    for (_, s) in &wings {
        m += s;
    }
    // DGen writes only some columns (`campaign.md`, "Columns in the mission").
    let target_side = if attack { 1 - initiator } else { initiator };
    let wings_text: String = wings.iter().map(|w| w.1.as_str()).collect();
    let gi = opts.ground_intensity;
    let route = ((base_for(me).0, base_for(me).1), target);
    let mut marked = 0;
    // Pacific: the carriers the flights use, by side (their escorts are kept too).
    let used_carriers: [Vec<(f64, f64)>; 2] = [0, 1].map(|side| {
        carrier_list[side]
            .iter()
            .filter(|c| pacific && wings_text.contains(&format!(" {} ", c.0)))
            .map(|c| c.1)
            .collect()
    });
    let mut kept: Vec<(usize, &String)> = Vec::new();
    for (side, b) in forces.iter().enumerate() {
        for (name, _, road) in &b.chiefs {
            let full = format!("{}{name}", ["r", "b"][side]);
            let end = road
                .last()
                .map(|l| {
                    let v: Vec<f64> = l
                        .split_whitespace()
                        .take(2)
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    (*v.first().unwrap_or(&0.0), *v.get(1).unwrap_or(&0.0))
                })
                .unwrap_or((f64::MAX, f64::MAX));
            let referenced = target_chief.as_deref() == Some(full.as_str())
                || wings_text.contains(&format!(" {full} "));
            let base = base_for(side);
            let near_field = dist(end, (base.0, base.1)) < 2500.0;
            let near_target = side == target_side && dist(end, target) < 2500.0;
            // The 15 km mark: columns ending near the player's route to the target.
            let mark = gi > 0
                && segment_dist(end, route.0, route.1) < 15000.0
                && (gi == 2 || side != me && marked < 5);
            if mark {
                marked += 1;
            }
            let start = road
                .first()
                .map(|l| {
                    let v: Vec<f64> = l
                        .split_whitespace()
                        .take(2)
                        .filter_map(|t| t.parse().ok())
                        .collect();
                    (*v.first().unwrap_or(&0.0), *v.get(1).unwrap_or(&0.0))
                })
                .unwrap_or((f64::MAX, f64::MAX));
            let escort = used_carriers[side]
                .iter()
                .any(|&c| dist(start, c) < 15000.0);
            let keep = referenced
                || name.contains("_ChiefS")
                || near_target
                || (near_field || mark || escort) && (kept.len() < 6 || gi == 2);
            if keep {
                kept.push((side, name));
            }
        }
    }
    m += "[Chiefs]\n";
    for (side, b) in forces.iter().enumerate() {
        for (name, v, _) in &b.chiefs {
            if kept.iter().any(|k| k.0 == side && k.1 == name) {
                m += &format!("  {}{name} {v}\n", ["r", "b"][side]);
            }
        }
    }
    for (side, b) in forces.iter().enumerate() {
        for (name, _, road) in &b.chiefs {
            if !kept.iter().any(|k| k.0 == side && k.1 == name) {
                continue;
            }
            m += &format!("[{}{name}_Road]\n", ["r", "b"][side]);
            for p in road {
                m += &format!("  {p}\n");
            }
        }
    }
    m += "[NStationary]\n";
    for (side, s) in &kept_statics {
        m += &format!("  {}{s}\n", ["r", "b"][*side]);
    }
    for (side, s) in &decoys {
        m += &format!("  {}{s}\n", ["r", "b"][*side]);
    }
    // The player's objective.
    let (tx, ty) = target;
    let bridge = target_chief.as_ref().filter(|c| c.starts_with("Bridge"));
    let objective = match (me == initiator, attack, &target_chief) {
        (true, true, _) if bridge.is_some() => {
            format!("2 0 0 0 0 {tx:.0} {ty:.0} 0 0 {}", bridge.unwrap())
        }
        (false, _, _) if bridge.is_some() => {
            format!("7 0 0 0 0 {tx:.0} {ty:.0} 0 0 {}", bridge.unwrap())
        }
        (true, true, Some(c)) if kind != "Area" => format!("0 0 0 0 500 {tx:.0} {ty:.0} 0 0 {c}"),
        (true, true, None) if kind != "Area" => format!("1 0 0 0 500 {tx:.0} {ty:.0} 1000"),
        (false, _, _) => format!("6 0 0 0 500 {tx:.0} {ty:.0} 2000"),
        _ => format!("3 0 0 0 0 {tx:.0} {ty:.0} 3000"),
    };
    m += &format!("[Target]\n  {objective}\n");
    let town = t
        .towns
        .iter()
        .filter_map(|(_, n)| Some((n, towns.get(n)?)))
        .min_by(|a, b| dist(*a.1, target).total_cmp(&dist(*b.1, target)))
        .map_or(String::new(), |(n, _)| format!(" near {n}"));
    let mut summary = format!(
        "{} {}{town}, {day}.{month}.{year}, {hour}:{:02}",
        op.name.trim_start_matches('o'),
        kind,
        ((time - hour as f64) * 60.0).round() as u32
    );
    // The situation report: towns that changed hands since the day before.
    let prev = t.dates.iter().copied().filter(|&d| d < date).max();
    if let Some(prev) = prev {
        let before = town_owners(t, prev, w.front);
        let changed: Vec<String> = t
            .towns
            .iter()
            .zip(before.iter().zip(&owners))
            .filter(|(_, (a, b))| a != b)
            .map(|((_, n), (_, &b))| {
                if b as usize == me + 1 {
                    format!("{n} taken")
                } else {
                    format!("{n} lost")
                }
            })
            .collect();
        if !changed.is_empty() {
            summary += &format!(". Front: {}", changed.join(", "));
        }
    }
    Ok((m, summary, op.name.clone()))
}

#[cfg(test)]
mod front_tests {
    #[test]
    fn towns_change_hands_with_the_schedule() {
        let t = super::Theater {
            name: "T".into(),
            map: String::new(),
            files: "T".into(),
            towns: vec![(10, "A".into()), (20, "B".into()), (5, "C".into())],
            dates: vec![10701, 10702, 10703],
            schedule: vec![(10701, 15), (10702, 20), (10703, -10)],
            per_day: Vec::new(),
            planes: Vec::new(),
            ops: Vec::new(),
            links: Vec::new(),
        };
        assert_eq!(super::town_owners(&t, 10701, 0), vec![2, 1, 1]);
        assert_eq!(super::town_owners(&t, 10702, 0), vec![2, 2, 2]);
        assert_eq!(super::town_owners(&t, 10703, 0), vec![2, 1, 1]);
        // The front counter adds to the points.
        assert_eq!(super::town_owners(&t, 10701, -100), vec![1, 1, 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_choice() {
        let names = ["oA", "oB", "oC"];
        let mut rng = Rng(9);
        let mut seen = [0usize; 3];
        for _ in 0..3000 {
            let (i, t) = choose_operation(&names, &[1, 3, 0], "oA", &mut rng);
            assert!(t.is_some_and(|t| t < [1, 3, 0][i]));
            seen[i] += 1;
        }
        // The previous operation and the one without targets never come up.
        assert_eq!((seen[0], seen[2]), (0, 0));
        // Only the previous one is possible: it is flown again.
        assert_eq!(choose_operation(&names, &[2, 0, 0], "oA", &mut rng).0, 0);
        // No targets anywhere: any operation.
        let links = vec![
            ("oA".to_string(), Some("oB".to_string()), None),
            (
                "oC".to_string(),
                Some("oA".to_string()),
                Some("oC".to_string()),
            ),
        ];
        assert_eq!(
            linked_operation(&links, "oA", true, &names, &[1, 1, 1], &mut rng),
            Some(1)
        );
        assert_eq!(
            linked_operation(&links, "oA", false, &names, &[1, 1, 1], &mut rng),
            None
        );
        // Not possible anywhere: the normal choice.
        assert_eq!(
            linked_operation(&links, "oA", true, &names, &[1, 0, 1], &mut rng),
            None
        );
        assert_eq!(
            linked_operation(&links, "oC", false, &names, &[1, 1, 1], &mut rng),
            Some(2)
        );
        assert_eq!(
            linked_operation(&links, "oB", true, &names, &[1, 1, 1], &mut rng),
            None
        );
        assert!(choose_operation(&names, &[0, 0, 0], "", &mut rng)
            .1
            .is_none());
        // The airfield highlight: light AA within 2.5 km of an airfield of its own side.
        let held = [(50_000.0, 0.0, 2), (0.0, 0.0, 1)];
        let flak = "0_Static vehicles.artillery.Artillery$Flak30_20mm 2 51000 2000 0";
        assert!(airfield_flak(flak, &held));
        assert!(!airfield_flak(
            "0_Static vehicles.artillery.Artillery$Flak30_20mm 2 52000 2000 0",
            &held
        ));
        assert!(!airfield_flak(
            "0_Static vehicles.artillery.Artillery$Flak30_20mm 1 51000 2000 0",
            &held
        ));
        assert!(!airfield_flak(
            "0_Static vehicles.stationary.Stationary$House 2 50000 0 0",
            &held
        ));
        assert!(!airfield_flak(flak, &[]));
        assert!(Options::parse("x NoAirfieldHighlight").no_airfield_highlight);
        // Statics in the mission: near the route, no light AA, at most 10 enemy heavy AA.
        let mut n = 0;
        let (a, b) = ((0.0, 0.0), (100_000.0, 0.0));
        assert!(keep_static(
            "0_Static vehicles.stationary.Stationary$House 2 50000 14000 0",
            1,
            a,
            b,
            &mut n,
            10
        ));
        assert!(!keep_static(
            "0_Static vehicles.stationary.Stationary$House 2 50000 16000 0",
            1,
            a,
            b,
            &mut n,
            10
        ));
        assert!(!keep_static(
            "0_Static vehicles.artillery.Artillery$Flak30_20mm 2 50000 0 0",
            1,
            a,
            b,
            &mut n,
            10
        ));
        let flak = "0_Static vehicles.artillery.Artillery$Flak18_88mm 2 50000 0 0";
        assert_eq!(
            (0..12)
                .filter(|_| keep_static(flak, 1, a, b, &mut n, 10))
                .count(),
            10
        );
        // The player's own side's heavy AA is not limited.
        assert!(keep_static(flak, 2, a, b, &mut n, 10));
        // Clusters: ten statics within 1 km of one side make one, typed by what they hold.
        let st = |c: &str, x: f64| Static {
            class: c.into(),
            army: 2,
            pos: (x, 0.0),
        };
        let mut statics: Vec<Static> = (0..9)
            .map(|i| {
                st(
                    "vehicles.stationary.Stationary$House",
                    50_000.0 + i as f64 * 10.0,
                )
            })
            .collect();
        statics.push(st("vehicles.stationary.Stationary$Wagon1", 50_100.0));
        let no_tank = |_: &str| false;
        let c = clusters(&statics, &[], &no_tank);
        assert_eq!(c.len(), 1);
        assert_eq!(
            (c[0].army, CLUSTER_KINDS[c[0].kind as usize]),
            (2, "Station")
        );
        // Near an airfield: none.
        assert!(clusters(&statics, &[(51_000.0, 0.0)], &no_tank).is_empty());
        // Too few: none (nine, the first counted twice).
        assert!(clusters(&statics[..8], &[], &no_tank).is_empty());
        // Campfires far from other statics are paradrop zones of the nearer front's side.
        let camps = [st("vehicles.stationary.Campfire$CampfireAirfield", 0.0)];
        let front = [((1000.0, 0.0), 1), ((9000.0, 0.0), 2)];
        assert_eq!(camp_zones(&camps, &front), vec![((0.0, 0.0), 1)]);
        // The European draw: a red Il-2 at a German-held place with a column attacks it.
        let targets = [PacTarget {
            kind: "Cars",
            army: 2,
            pos: (5000.0, 0.0),
            chief: Some("b0_Chief".into()),
        }];
        let all = |_: &str| true;
        let mut rng = Rng(7);
        for _ in 0..20 {
            let (name, chief, _) =
                euro_operation(4 | 8 | 16, 1, ((0.0, 0.0), 2), &targets, &all, &mut rng).unwrap();
            assert_eq!(name, "oRuAttackSoft");
            assert_eq!(chief.as_deref(), Some("b0_Chief"));
        }
        // A German fighter there defends.
        let (name, _, _) =
            euro_operation(1 | 2, 2, ((0.0, 0.0), 2), &targets, &all, &mut rng).unwrap();
        assert!(name.starts_with("oDe"), "{name}");
        // The operation must be in the theater's list.
        let none = |_: &str| false;
        assert!(euro_operation(1 | 2, 2, ((0.0, 0.0), 2), &targets, &none, &mut rng).is_none());
        let r = pacific_rule("oJpAttackCarrier").unwrap();
        assert_eq!(
            (r.side, r.own, r.role, r.target),
            (2, Some(false), 16, Some("Carrier"))
        );
        let r = pacific_rule("oUsPatrolStation").unwrap();
        assert_eq!(
            (r.side, r.own, r.role, r.target),
            (1, Some(true), 2, Some("Station"))
        );
        assert_eq!(pacific_rule("oUsRescue").unwrap().target, Some("Near40"));
        assert!(pacific_rule("oRuRecon").is_none());
        let carrier = PacTarget {
            kind: "Carrier",
            army: 1,
            pos: (10_000.0, 0.0),
            chief: Some("r0_Chief".into()),
        };
        let places = [((0.0, 0.0), 1), ((50_000.0, 0.0), 1), ((0.0, 0.0), 2)];
        let r = pacific_rule("oJpAttackCarrier").unwrap();
        // Only the US place near the carrier; and only for aircraft that bomb.
        let c = pacific_targets(&r, 16, &places, &[carrier]);
        assert_eq!(c, vec![(Some("r0_Chief".to_string()), (10_000.0, 0.0))]);
        let carrier = PacTarget {
            kind: "Carrier",
            army: 1,
            pos: (10_000.0, 0.0),
            chief: None,
        };
        assert!(pacific_targets(&r, 3, &places, &[carrier]).is_empty());
        let ops = ops("oRuRecon 10622:10630 VVS 2Y LW 2F\noRuPatrol VVS 2Y LW 2F\n");
        assert_eq!(ops[0].window, Some((10622, 10630)));
        assert_eq!(ops[1].window, None);
        let pac = ops_text_pacific();
        let p = super::ops(&pac);
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].group, p[1].group), (p[1].group, p[0].group));
        assert_ne!(p[2].group, p[0].group);
        assert_eq!(p[0].window, Some((10622, 50814)));
        assert!(is_player(&p[0].sides[0][0].role) && !is_player(&p[0].sides[1][0].role));
    }

    #[test]
    fn flight_splits() {
        let medium: Vec<Vec<u32>> = [2, 4, 5, 6, 7, 8, 9, 12, 13, 20, 26]
            .iter()
            .map(|&n| split_flight(n, 1))
            .collect();
        assert_eq!(
            medium,
            [
                vec![2],
                vec![4],
                vec![3, 2],
                vec![3, 3],
                vec![4, 3],
                vec![4, 4],
                vec![3, 3, 3],
                vec![4, 4, 4],
                vec![4, 4, 4],
                vec![2, 4, 4, 2, 4, 4],
                vec![4; 6],
            ]
        );
        assert_eq!(split_flight(4, 0), [2]);
        assert_eq!(split_flight(8, 0), [3, 3]);
        assert_eq!(split_flight(26, 0), [4, 4, 4]);
        assert_eq!(split_flight(3, 2), [4]);
        assert_eq!(split_flight(6, 2), [3, 3, 3]);
        assert_eq!(Options::parse("AirIntensity=High").air_intensity, 2);
        assert!(Options::parse("HistoricalRanks=1").historical_ranks);
        // Blue crews go without parachutes before 1 July 1942 unless `UseParachutes`.
        let d = Options::default();
        assert!(no_chutes(1, 20630, &d) && !no_chutes(1, 20701, &d) && !no_chutes(0, 10622, &d));
        assert!(!no_chutes(1, 10622, &Options::parse("UseParachutes=1")));
        // CampaignAI: easy lifts the player's side and lowers the enemy's, hard the reverse.
        let o = Options::parse("CampaignDifficulty=Hard\nCampaignAI=Easy\nMissionDistance=100");
        assert_eq!((o.campaign_ai, o.mission_distance), (0, 100_000.0));
        assert_eq!(Options::parse("CampaignDifficulty=Hard").campaign_ai, 2);
        let o = Options::parse("GroundIntensity=Low\nNoActiveFrontline");
        assert_eq!((o.ground_intensity, o.no_active_frontline), (0, true));
        assert_eq!((ai_skill(1, true, 0), ai_skill(0, false, 0)), (2, 0));
        assert_eq!(
            (
                ai_skill(3, false, 2),
                ai_skill(2, true, 2),
                ai_skill(2, true, 1)
            ),
            (3, 1, 2)
        );
        assert_eq!(Options::default().air_intensity, 1);
    }

    #[test]
    fn options_and_condensing() {
        let o = Options::parse("[DGen]\nHistoricalRanks=1\nCampaignLength=Medium\n");
        assert_eq!(
            o,
            Options {
                length: 2,
                historical_ranks: true,
                ..Options::default()
            }
        );
        let o = Options::parse("RandomFlights=7\nMaxFLAK=-3\n x MaxFLAK=50");
        assert_eq!((o.random_flights, o.max_flak), (5, 0));
        assert_eq!(Options::parse("RandomFlights=-2").random_flights, 1);
        assert_eq!(Options::default().max_flak, 10);
        assert_eq!(Options::parse("CampaignLength=VeryShort").length, 9);
        assert_eq!(Options::parse("CampaignLength = Long").length, 0);
        assert!(Options::parse("NoBadWeather=0").no_bad_weather);
        assert!(!Options::parse(";NoBadWeather").no_bad_weather);
        let s: Vec<(u32, i32)> = (0..8).map(|i| (50217 + i, 10 * i as i32 + 1)).collect();
        // Kept: dates 0, 3, 6; then what is left (date 7) on the last date.
        assert_eq!(
            condense(&s, 2),
            vec![
                (50217, 1),
                (50220, 11 + 21 + 31),
                (50223, 41 + 51 + 61),
                (50224, 71)
            ]
        );
        assert_eq!(condense(&s, 0), s);
        let mut rng = Rng(3);
        for _ in 0..200 {
            assert!(weather("Kurland", false, false, true, &mut rng).1 <= 3);
        }
    }

    #[test]
    fn route_marks_and_their_routes() {
        let text = "[a_Way]\n  TAKEOFF 0 0 0 0\n  LANDING 5000 0 0 0\n[b_Way]\n  NORMFLY 100000 0 500 300\n  NORMFLY 120000 0 500 300\n[c_Way]\n  TAKEOFF 0 0 0 0\n  LANDING 50000 0 0 0\n".to_string();
        let fronts = [(0, (0.0, 1.0)), (1, (110_000.0, 1.0))];
        let (sea, patrol) = super::route_marks(&[text], &fronts);
        assert_eq!(sea[0], vec![((0.0, 0.0), (5000.0, 0.0))]);
        assert!(sea[1].is_empty());
        assert_eq!(patrol[1], vec![((100_000.0, 0.0), (120_000.0, 0.0))]);
        assert!(patrol[0].is_empty());
        let r = super::hydro_route(sea[0][0], (0.0, -60_000.0), 40_000.0, 2, &mut Rng(9));
        assert_eq!(r.len(), 4);
        assert!((dist(r[0], r[1]) - 42_000.0).abs() < 1.0);
        let p = super::patrol_route((0.0, 0.0), (0.0, 50_000.0), (30_000.0, 0.0));
        assert_eq!(p[1], (20_000.0, 0.0));
        assert!((p[4].1 - (50_000.0 + 100_000.0 * 50_000.0 / 58_309.5)).abs() < 5.0);
    }

    #[test]
    fn hawaii_flight_lands_at_red_field() {
        let planes = vec![(10, "B_17D".to_string()), (100, "A6M2_21".to_string())];
        let heavy = |c: &str| (c == "B_17D").then_some((450.0, 6000.0));
        let mut wings = Vec::new();
        super::hawaii_random_flight(
            &mut wings,
            &mut Rng(3),
            &planes,
            &heavy,
            Some((1000.0, 2000.0, 0.0)),
            0,
            0,
        );
        assert_eq!(wings.len(), 1);
        let b = &wings[0].1;
        assert!(
            b.contains("Class air.B_17D") && b.contains("Planes 4"),
            "{b}"
        );
        assert!(b.contains("LANDING 1000.00 2000.00"), "{b}");
        assert!(b.contains("NORMFLY -2000.00 2000.00 100.00 450.00"), "{b}");
        let mut none = Vec::new();
        super::hawaii_random_flight(&mut none, &mut Rng(3), &planes, &heavy, None, 0, 0);
        assert!(none.is_empty());
    }

    #[test]
    fn pacific_days_spread_the_sorties() {
        assert!(super::pacific_days("Guadal1") && !super::pacific_days("Kursk"));
        let per = [3, 5];
        assert_eq!(super::pacific_day(&per, 0), (0, 0, 3));
        assert_eq!(super::pacific_day(&per, 2), (0, 2, 3));
        assert_eq!(super::pacific_day(&per, 3), (1, 0, 5));
        assert_eq!(super::pacific_day(&per, 99), (1, 4, 5));
        let mut rng = Rng(5);
        for _ in 0..50 {
            let t = super::pacific_time(2, 3, "oUsBomb", &mut rng);
            assert!((13.0..16.0).contains(&t), "{t}");
            let t = super::pacific_time(0, 1, "oUsBomb", &mut rng);
            assert!((7.0..17.0).contains(&t), "{t}");
        }
        assert_eq!(
            super::pacific_time(0, 5, "oUsScramblePearlHarbor", &mut rng),
            8.0
        );
    }

    #[test]
    fn map_time_and_weather() {
        assert_eq!(season_map("Moscow", 7), ("Moscow/sload.ini".into(), false));
        assert_eq!(season_map("Moscow", 12), ("Moscow/load.ini".into(), true));
        assert_eq!(
            season_map("Smolensk", 12),
            ("Smolensk/load.ini".into(), false)
        );
        let mut rng = Rng(7);
        for _ in 0..500 {
            let (t, c, h) = weather("Smolensk", false, false, false, &mut rng);
            assert!((5.0..=16.75).contains(&t) && c <= 6 && (500.0..=1500.0).contains(&h));
            let (t, c, _) = weather("Moscow", true, false, false, &mut rng);
            assert!((7.0..=14.75).contains(&t) && c <= 5);
            let (t, _, _) = weather("Smolensk", false, true, false, &mut rng);
            assert!(t < 5.0);
            assert_eq!(weather("Hawaii", false, false, false, &mut rng).1, 0);
        }
    }

    #[test]
    fn ships_form_groups() {
        let ship = |x: f64, carrier: bool, landing: bool| ShipChief {
            army: 1,
            pos: (x, 0.0),
            name: format!("s{x}"),
            carrier,
            landing,
        };
        // Three ships with a carrier; two lone ships far away; six landing craft.
        let mut s = vec![
            ship(0.0, false, false),
            ship(1000.0, true, false),
            ship(2000.0, false, false),
            ship(100_000.0, false, false),
            ship(101_000.0, false, false),
        ];
        s.extend((0..6).map(|i| ship(200_000.0 + i as f64 * 100.0, false, true)));
        assert_eq!(ship_groups(&s), [(0, 1), (5, 2)]);
    }

    #[test]
    fn random_flights_fly_between_airfields() {
        let pools = [
            vec![
                ("air.I16".to_owned(), true, None),
                ("air.SB".to_owned(), false, Some("bombs".to_owned())),
            ],
            vec![("air.BF109".to_owned(), true, None)],
        ];
        let mut roles = std::collections::HashMap::new();
        roles.insert("i16".to_owned(), vec!["Fighter".to_owned()]);
        roles.insert("sb".to_owned(), vec!["LBomber".to_owned()]);
        roles.insert("bf109".to_owned(), vec!["Fighter".to_owned()]);
        let fields = [(0.0, 0.0, 0.0), (10_000.0, 0.0, 0.0), (100_000.0, 0.0, 0.0)];
        let c = RandomCtx {
            me: 0,
            pools: &pools,
            roles: &roles,
            fields: &fields,
            centre: [(0.0, 0.0), (100_000.0, 0.0)],
            base: [(0.0, 0.0), (100_000.0, 0.0)],
            target: (50_000.0, 0.0),
            count: 2,
            blue_no_chutes: false,
            ai: 1,
            perf: &|c: &str| plane_perf(std::path::Path::new("/nonexistent"), c),
            before: 0,
            night: false,
        };
        let mut added = 0;
        for seed in 1..40 {
            let mut wings = Vec::new();
            random_flights(&mut wings, &mut Rng(seed), &c);
            for (name, body) in &wings {
                added += 1;
                assert!(name.len() == 5 && (name.starts_with("r02") || name.starts_with("g02")));
                // Every flight lands; only the enemy's sweep over the airfield starts in the air.
                assert!(body.contains("LANDING"));
                assert!(body.contains("TAKEOFF") || name.starts_with("g"));
                // Red flies the fighter or the bomber, blue only the fighter.
                if name.starts_with("g") {
                    assert!(body.contains("air.BF109"));
                }
                if body.contains("GATTACK") {
                    assert!(body.contains("air.SB") && body.contains("weapons bombs"));
                }
            }
        }
        assert!(added > 20);
    }

    #[test]
    fn dgen_routes_are_finished() {
        let perf = (400.0, 3000.0, 1000.0);
        // A 45 km leg: four points in it, of which those near the ends and the attack stay.
        let pts = [(0.0, 0.0), (45_000.0, 0.0), (45_000.0, 0.0), (0.0, 1.0)];
        let (r, sp) = finish_route(&pts, Some(1), perf, Some(2000.0), true, &mut Rng(3));
        assert_eq!(r[0].kind, 0);
        assert_eq!(r.last().unwrap().kind, 2);
        let s = sp.unwrap();
        assert_eq!((r[s].x, r[s].kind), (45_000.0, 3));
        // The first leg's four points: 9, 18, 27 and 36 km; 18 and 27 are near the start or
        // the attack, 9 too; all stay. The way back has its four new points near the end.
        assert!(r.iter().all(|q| q.kind == 0 || q.kind == 2 || q.v == 400.0));
        // Climbs are limited to 8 %: 9 km from a takeoff allows 700 m.
        assert_eq!(r[1].z, 700.0);
        // Heights drawn: 1500 to 3000 m in 500 m steps for a cruise height of 3000 m.
        for seed in 1..30 {
            let h = route_height(3000.0, &mut Rng(seed));
            assert!((1500.0..=3000.0).contains(&h) && h % 500.0 == 0.0, "{h}");
            assert!([1000.0, 1500.0, 2000.0].contains(&route_height(2000.0, &mut Rng(seed))));
        }
        assert_eq!(route_height(800.0, &mut Rng(1)), 800.0);
        // Air start: halfway between 1000 m and the height; descents limited to 20 %.
        let pts = [(0.0, 0.0), (5000.0, 0.0), (0.0, 0.0)];
        let (r, _) = finish_route(&pts, None, perf, Some(2600.0), false, &mut Rng(1));
        assert_eq!((r[0].z, r[1].z, r[2].z), (1800.0, 1000.0, 0.0));
    }

    #[test]
    fn pacific_random_flights_fill_the_mission() {
        let classes: [[Option<(String, Option<String>)>; 4]; 2] = [
            [
                Some(("air.F4F3".into(), None)),
                None,
                Some(("air.F4F4".into(), None)),
                Some(("air.SBD3".into(), Some("1x1000".into()))),
            ],
            [Some(("air.A6M2".into(), None)), None, None, None],
        ];
        let carriers = [
            vec![
                ("r0_Chief".to_string(), (0.0, 0.0), (0.0, 10_000.0)),
                ("r1_Chief".to_string(), (5000.0, 0.0), (5000.0, 10_000.0)),
            ],
            Vec::new(),
        ];
        let statics = [
            vec![("r1_Static Smoke".to_string(), (1.0, 1.0))],
            vec![("b2_Static ships.Ship$Tramp".to_string(), (80_000.0, 0.0))],
        ];
        let perf = |_: &str| (400.0, 3000.0, 1000.0);
        let c = PacRandomCtx {
            me: 0,
            classes: &classes,
            perf: &perf,
            carriers: &carriers,
            field: [Some((0.0, -20_000.0)), Some((100_000.0, 0.0))],
            player_wing: "r0100",
            statics: &statics,
            target: (60_000.0, 0.0),
            player_from: (0.0, 0.0),
            intensity: 1,
            blue_no_chutes: false,
            ai: 1,
            seaplane: &[None, None],
            sea_routes: &Default::default(),
            patrols: &Default::default(),
        };
        for seed in 1..30 {
            let mut wings = vec![("r0100".to_string(), "[r0100]\n  Planes 4\n".to_string())];
            pacific_random_flights(&mut wings, &mut Rng(seed), &c);
            assert_eq!(wings.len(), 9);
            for (name, body) in &wings[1..] {
                let st: u32 = body
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("StartTime "))
                    .unwrap()
                    .parse()
                    .unwrap();
                assert!((5..=12).contains(&st));
                if let Some(l) = body.lines().find(|l| l.contains("GATTACK")) {
                    // Red's carrier bombers attack blue's ship; the player's own carrier
                    // (the first) is not the one they fly from.
                    assert!(l.ends_with("b2_Static 0"), "{l}");
                    assert!(body.contains("air.SBD3") && body.contains("r1_Chief 0"));
                }
                // Blue has only the land fighter: AF fighter or AF interceptor.
                if name.starts_with('g') {
                    assert!(body.contains("air.A6M2"));
                }
            }
        }
    }

    fn ops_text_pacific() -> String {
        "[Macros]\nUsMin 10622:50814:N USN 2N IJN 0nF\nUsMin 10622:50814:N USN 4N IJN 3nF\n\
         JpMin 10622:50814:A USN 2F IJN 3Y\n[Operations]\noUsPatrol {UsMin}\noJpPatrol {JpMin}\n"
            .into()
    }
}
