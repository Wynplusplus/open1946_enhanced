//! Menus (`docs/behavior/menus.md`): main menu, single missions with their briefings, and the
//! Quick Mission Builder. Labels come from the install's `i18n/gui.properties`; a flight runs as a
//! child process of the menu (`openil2 --mission …`).

#[path = "menu_arming.rs"]
mod arming_screen;
#[path = "menu_awards.rs"]
mod awards_screen;
#[path = "menu_controls.rs"]
mod controls_screen;
#[path = "menu_credits.rs"]
mod credits_screen;
#[path = "menu_dgen.rs"]
pub mod dgen_screen;
#[path = "menu_difficulty.rs"]
mod difficulty_screen;
#[path = "editor.rs"]
mod editor;
#[path = "menu_embed.rs"]
pub mod embed;
#[path = "menu_input.rs"]
mod input_screen;
#[path = "menu_loadsave.rs"]
mod loadsave_screen;
#[path = "menu_misc.rs"]
mod misc_screen;
#[path = "menu_net.rs"]
mod net_screen;
#[path = "menu_netsetup.rs"]
mod netsetup_screen;
#[path = "menu_objects.rs"]
mod objects_screen;
#[path = "menu_pilots.rs"]
mod pilots_screen;
#[path = "menu_setup.rs"]
mod setup_screen;
#[path = "menu_training.rs"]
mod training_screen;
#[path = "menu_video3d.rs"]
mod video3d_screen;

use crate::hud::Hud;
use il2_formats::SectFile;
use il2_render::Renderer;
use il2_vfs::Vfs;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// The user's language: `IL2_LANG`, else `LANG` (`de_DE.UTF-8` → `de`); English is the default.
pub fn language() -> Option<String> {
    let l = std::env::var("IL2_LANG")
        .ok()
        .or_else(|| std::env::var("LANG").ok())?;
    let l = l.split(['_', '.']).next()?.to_ascii_lowercase();
    (["de", "fr", "pl", "cs", "hu", "fi", "it", "ru", "ja"].contains(&l.as_str())).then_some(l)
}

/// A localized `.properties` file: `base_<lang>.properties` if present, else `base.properties`.
pub(crate) fn properties_vfs(
    vfs: &Vfs,
    base: &str,
    lang: &Option<String>,
) -> HashMap<String, String> {
    let localized = lang
        .as_ref()
        .and_then(|l| vfs.read(&format!("{base}_{l}.properties")).ok());
    localized
        .or_else(|| vfs.read(&format!("{base}.properties")).ok())
        .map(|d| il2_formats::properties::parse(&d))
        .unwrap_or_default()
}

fn properties_file(path_no_ext: &Path, lang: &Option<String>) -> HashMap<String, String> {
    let try_read = |p: PathBuf| std::fs::read(p).ok();
    let localized = lang.as_ref().and_then(|l| {
        let mut p = path_no_ext.as_os_str().to_owned();
        p.push(format!("_{l}.properties"));
        try_read(PathBuf::from(p))
    });
    localized
        .or_else(|| {
            let mut p = path_no_ext.as_os_str().to_owned();
            p.push(".properties");
            try_read(PathBuf::from(p))
        })
        .map(|d| il2_formats::properties::parse(&d))
        .unwrap_or_default()
}

struct MissionEntry {
    /// Path relative to the install, as `--mission` takes it.
    path: String,
    name: String,
    briefing: String,
    /// The `Short` description the mission list shows.
    short: String,
}

struct Group {
    name: String,
    items: Vec<Group>,
    missions: Vec<MissionEntry>,
    /// Campaigns: the stages, each with its alternative missions.
    stages: Vec<Vec<String>>,
}

fn sorted_dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(p)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// `Missions/Single/<country>/<aircraft>/*.mis`.
fn single_missions(root: &Path, lang: &Option<String>) -> Vec<Group> {
    let base = root.join("Missions/Single");
    let mut out = Vec::new();
    for c in sorted_dirs(&base) {
        let mut planes = Vec::new();
        for pdir in sorted_dirs(&c) {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&pdir)
                .map(|r| {
                    r.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mis")))
                        .collect()
                })
                .unwrap_or_default();
            files.sort();
            let missions: Vec<MissionEntry> = files
                .iter()
                .map(|f| {
                    let props = properties_file(&f.with_extension(""), lang);
                    let stem = f
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    MissionEntry {
                        path: f
                            .strip_prefix(root)
                            .unwrap_or(f)
                            .to_string_lossy()
                            .into_owned(),
                        name: props.get("Name").cloned().unwrap_or(stem),
                        briefing: props
                            .get("Description")
                            .or_else(|| props.get("Short"))
                            .cloned()
                            .unwrap_or_default(),
                        short: props.get("Short").cloned().unwrap_or_default(),
                    }
                })
                .collect();
            if !missions.is_empty() {
                planes.push(Group {
                    name: name_of(&pdir),
                    items: Vec::new(),
                    missions,
                    stages: Vec::new(),
                });
            }
        }
        if !planes.is_empty() {
            out.push(Group {
                name: name_of(&c),
                items: planes,
                missions: Vec::new(),
                stages: Vec::new(),
            });
        }
    }
    out
}

fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// One aircraft for the QMB lists: class (`air.BF_109G6`), display name, side.
#[derive(Clone)]
struct Plane {
    class: String,
    /// The `air.ini` key (`Bf-109E-4`), as born places' aircraft lists name it.
    key: String,
    name: String,
    army: u8,
}

fn planes(vfs: &Vfs, lang: &Option<String>) -> Vec<Plane> {
    let names = properties_vfs(vfs, "i18n/plane", lang);
    let air = vfs
        .read("com/maddox/il2/objects/air.ini")
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let mut out: Vec<Plane> = Vec::new();
    for (key, v) in air
        .section_ci("AIR")
        .map(|s| s.entries.as_slice())
        .unwrap_or_default()
    {
        let mut t = v.split_whitespace();
        let Some(class) = t.next() else { continue };
        let army = t.next().and_then(|a| a.parse().ok()).unwrap_or(1);
        if out.iter().any(|p| p.class == class) {
            continue;
        }
        out.push(Plane {
            class: class.to_owned(),
            key: key.clone(),
            name: names.get(key).cloned().unwrap_or_else(|| key.clone()),
            army,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Main,
    Single,
    Quick,
    Career,
    /// `GUICampaignNew`: a new career.
    CareerNew,
    /// A career's record (the original's Statistics).
    CareerStats,
    Tracks,
    Dynamic,
    /// `GUIBriefing` before a single or career mission.
    Briefing,
    /// `GUISingleStat` after it.
    Stats,
    /// `GUIDGenRoster`: the dynamic campaign's squadron.
    Roster,
    /// The mission editor (`editor.rs`).
    Builder,
    /// `GUIDifficulty` (`menu_difficulty.rs`).
    Difficulty,
    /// The briefing's Arming screen (`GUIAirArming`).
    Arming,
    /// Key bindings (`GUIControls`).
    Controls,
    /// `GUISetup` and its Video Modes and Sound pages.
    Setup,
    SetupVideo,
    SetupSound,
    /// `GUISetupInput`.
    SetupInput,
    /// `GUISetup3D1` (Video Options).
    SetupVideo3d,
    /// `GUISetupMisc`.
    SetupMisc,
    /// `GUISetupNet`.
    SetupNet,
    /// Multiplay: `GUINet`, `GUINetNewClient`, `GUINetNewServer`.
    Net,
    NetJoin,
    NetServer,
    /// `GUINetAircraft`: an OpenIL2 co-op host's places, to pick one.
    NetLobby,
    /// `GUITrainingSelect`.
    Training,
    /// `GUICredits`.
    Credits,
    /// `GUIPlayerSelect`.
    Pilots,
    /// View Objects: `GUIView`, `GUIObjectInspector`, `GUIObjectView`.
    ViewTypes,
    ObjInfo,
    ObjView,
    /// `GUIAwards`: a career's award pictures.
    Awards,
    /// `GUIDGenPilot`, `GUIDGenPilotDetail`, `GUIDGenDocs` (`menu_dgen.rs`).
    DGenPilot,
    DGenDetail,
    DGenDocs,
    /// `GUIQuickLoad`, `GUIQuickSave` (`menu_loadsave.rs`).
    QuickLoad,
    QuickSave,
    /// `GUIQuickStats`.
    QuickStats,
}

/// The dynamic campaign's choices and progress.
#[derive(Default)]
struct Dynamic {
    theaters: Vec<String>,
    sel: usize,
    loaded: Option<crate::dgen::Theater>,
    red: bool,
    sorties: u32,
    won: u32,
    last: String,
    /// The operation of the last sortie generated (DGen does not repeat it).
    last_op: String,
    /// The last sortie's result (the `[Links]` choice of the next operation).
    last_won: bool,
    /// DGen's front counter: one point to the side each sortie's losses favoured.
    front: i32,
    /// The squadron roster of the theater and side shown (`roster`), its key, the date of the
    /// last sortie generated, and the news from the last flight.
    roster: Vec<crate::roster::Pilot>,
    roster_key: String,
    /// The squadron table's chosen pilot, or the gone table's (newest first) when set.
    roster_sel: usize,
    roster_gone_sel: Option<usize>,
    date: String,
    news: Vec<String>,
    /// The chosen dynamic campaign's theaters (`DGen/campaigns…dat`; empty: all), the
    /// operations offered (`dgen_rows`) with their key, and the one chosen.
    ops: Vec<String>,
    /// The campaign's squadrons (regiment, shown) and the player's.
    squadrons: Vec<(String, String)>,
    squadron: Option<String>,
    rows: Vec<(String, String, String)>,
    rows_key: String,
    row: usize,
}

/// Where a dynamic campaign's roster is kept: `<data>/dgen/<theater>_<red|blue>/`.
fn roster_dir(theater: &str, red: bool) -> PathBuf {
    crate::pilots::pilot_dir()
        .join("dgen")
        .join(format!("{theater}_{}", if red { "red" } else { "blue" }))
}

/// The country of a theater's side: the prefix of the first `DGen/campaigns<Cc>…dat` that lists
/// the theater (first word of a line) for a country of that side.
fn roster_country(root: &Path, theater: &str, red: bool) -> String {
    const RED: [&str; 8] = ["ru", "gb", "ra", "rz", "rn", "us", "um", "un"];
    const MORE_RED: [&str; 3] = ["fr", "du", "pl"];
    let dir = root.join("DGen");
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                    let cc = n
                        .strip_prefix("campaigns")?
                        .strip_suffix(".dat")?
                        .to_owned();
                    (!cc.contains('_')).then_some((cc, e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    for (cc, path) in files {
        let is_red = RED.iter().chain(&MORE_RED).any(|p| cc.starts_with(p));
        if is_red != red {
            continue;
        }
        let text: String = std::fs::read(&path)
            .unwrap_or_default()
            .iter()
            .map(|&b| b as char)
            .collect();
        if text.lines().any(|l| {
            l.split_whitespace()
                .next()
                .is_some_and(|w| w.eq_ignore_ascii_case(theater))
        }) {
            return cc;
        }
    }
    if red { "ru" } else { "de" }.to_owned()
}

/// The menu font's line height at scale 1 (`hud`), for centring labels.
use crate::gui::PX_LINE;

/// The Quick Mission Builder's state (`quick.rs`).
#[derive(Default)]
struct Qmb {
    air: Vec<crate::quick::Air>,
    /// `air.ini` key → shown name.
    names: HashMap<String, String>,
    /// Per `air` entry: a player can fly it; `None` until found.
    player: Option<Vec<bool>>,
    player_rx: Option<std::sync::mpsc::Receiver<Vec<bool>>>,
    setup: Option<crate::quick::Setup>,
    page2: bool,
    /// The aircraft lists sorted by name.
    alpha: bool,
    /// Plane List (`[QMB] PlaneList`): 0 standard, 1 alphabetical, 2 and 3 the custom lists.
    list: usize,
    /// The Plane List combo's entries, as `list` values.
    list_ids: Vec<usize>,
    /// The custom lists `QMBair_2.ini` and `QMBair_3.ini`, as `air.ini` keys.
    custom: [Option<Vec<String>>; 2],
    maps: Vec<String>,
    map_names: HashMap<String, String>,
    weapon_names: HashMap<String, String>,
    /// Class → weapon sets.
    weapons: HashMap<String, Vec<String>>,
    /// Targets and `None` levels with templates.
    avail: ([bool; 5], [bool; 3]),
}

/// The original menus' art (`docs/behavior/menus.md`, "Original look"): the background of the
/// `[window] UIBackground` country (`en`, `ru`, `de`, `jp`; `rnd` picks one of the first three),
/// normal and wide, and the look-and-feel textures.
fn gui_art(vfs: &Vfs, root: &Path) -> Vec<(String, il2_render::Image)> {
    let conf = std::fs::read(root.join("conf.ini")).unwrap_or_default();
    let conf: String = conf.iter().map(|&b| b as char).collect();
    let mut country = conf
        .lines()
        .find_map(|l| l.trim().strip_prefix("UIBackground="))
        .map(|v| v.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "en".into());
    if !["en", "ru", "de", "jp"].contains(&country.as_str()) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        country = ["en", "ru", "de"][(t % 3) as usize].into();
    }
    let files = [
        ("bg", format!("GUI/gui_background_{country}.tga")),
        ("bg_wide", format!("GUI/wide_gui_background_{country}.tga")),
        ("basic", "GUI/game/basicelements.tga".into()),
        ("buttons2", "GUI/game/buttons2.tga".into()),
        ("buttons", "GUI/game/buttons.tga".into()),
        ("static", "GUI/game/staticelements.tga".into()),
        ("score", "GUI/game/score.tga".into()),
        ("score2", "GUI/game/score2.tga".into()),
        ("score3", "GUI/game/score3.tga".into()),
        ("detail", "GUI/game/detail.tga".into()),
        ("switches3", "GUI/game/switches3.tga".into()),
    ];
    // The campaign countries' icons (`Missions/Campaign/<cc>/icon.tga`).
    let mut icons: Vec<(String, il2_render::Image)> = sorted_dirs(&root.join("Missions/Campaign"))
        .iter()
        .filter_map(|d| {
            let f = d.join("icon.tga");
            let data = std::fs::read(&f).ok()?;
            let img = il2_render::scene::decode_image(&data, "icon.tga").ok()?;
            Some((format!("icon_{}", name_of(d).to_ascii_lowercase()), img))
        })
        .collect();
    let mut out: Vec<(String, il2_render::Image)> = files
        .iter()
        .filter_map(|(k, path)| Some((k.to_string(), crate::gui::load(vfs, k, path)?)))
        .collect();
    out.append(&mut icons);
    // The briefing map's place (`blit_image`) and the map icons (`icons/<name>.mat`).
    // Places for the Awards screen's pictures (`blit_image`).
    for k in 0..awards_screen::SLOTS {
        out.push((
            format!("award_slot{k}"),
            il2_render::Image {
                width: awards_screen::SLOT,
                height: awards_screen::SLOT,
                rgba: vec![0; (awards_screen::SLOT * awards_screen::SLOT * 4) as usize],
            },
        ));
    }
    out.push((
        "map2d".into(),
        il2_render::Image {
            width: MAP2D,
            height: MAP2D,
            rgba: vec![0; (MAP2D * MAP2D * 4) as usize],
        },
    ));
    // The objectives' and route's icons, the front line's tiles and the beacons'.
    let extra = [
        "front1",
        "front2",
        "front3",
        "front4",
        "beacon",
        "beaconYG",
        "ILS",
        "RadioStation",
        "born",
        "player",
    ];
    for name in crate::briefing::ICONS.iter().chain(extra.iter()) {
        if let Some(img) = crate::briefing::icon_image(vfs, name) {
            out.push((format!("i_{name}"), img));
        }
    }
    out
}

/// The briefing map's size in the atlas.
const MAP2D: u32 = 1024;

/// Writes `squadron.dat` and `archive.dat`.
fn save_roster(dir: &Path, pilots: &[crate::roster::Pilot], archive: &[crate::roster::Pilot]) {
    let _ = std::fs::create_dir_all(dir);
    let bytes = |s: String| s.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>();
    let _ = std::fs::write(
        dir.join("squadron.dat"),
        bytes(crate::roster::write(pilots)),
    );
    if !archive.is_empty() {
        let _ = std::fs::write(
            dir.join("archive.dat"),
            bytes(crate::roster::write(archive)),
        );
    }
}

/// The damage a campaign's sorties left (`docs/behavior/campaign.md`, "Saved damage").
fn damage_path(key: &str) -> PathBuf {
    crate::pilots::pilot_dir().join(format!("damage_{key}.ini"))
}

/// Keeps the bridges and houses the report lists as down for the campaign's next sortie on the
/// same map (`Campaign.saveStatics`).
fn save_damage(key: &str, map: &str, report: &str) {
    let mut s = format!("[MAIN]\n  MAP {map}\n");
    for (section, prefix) in [("AddBridge", "bridge "), ("AddHouse", "house ")] {
        s += &format!("[{section}]\n");
        for l in report.lines() {
            if let Some(b) = l.strip_prefix(prefix) {
                s += &format!("  {b}\n");
            }
        }
    }
    let _ = std::fs::create_dir_all(crate::pilots::pilot_dir());
    let _ = std::fs::write(damage_path(key), s);
}

/// DGen's debriefing: the sortie's balance from blue's side (red's planes, crews and ground
/// units lost, less blue's) moves the front counter one point toward the side it favours
/// (`docs/behavior/campaign.md`, "Front").
fn front_step(report: &str) -> i32 {
    let n: Vec<i64> = report
        .lines()
        .find_map(|l| l.strip_prefix("sides "))
        .map(|r| {
            r.split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let [planes_r, planes_b, crew_r, crew_b, ground_r, ground_b] = n[..] else {
        return 0;
    };
    let balance = ground_r - ground_b - crew_b - planes_b + crew_r + planes_r;
    balance.signum() as i32
}

fn dgen_path() -> PathBuf {
    crate::pilots::pilot_dir().join("dynamic.ini")
}

/// The stability assist the menu's flights start with (F7 cycles them in flight).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Assist {
    /// The assist flies, the pedals move the rudder directly (with an automatic rudder trim).
    RudderByHand,
    /// The assist works the rudder too.
    Full,
    Off,
}

impl Assist {
    fn load() -> Self {
        match std::fs::read_to_string(crate::pilots::pilot_dir().join("assist.txt"))
            .unwrap_or_default()
            .trim()
        {
            "full" => Assist::Full,
            "off" => Assist::Off,
            _ => Assist::RudderByHand,
        }
    }

    fn save(self) {
        let _ = std::fs::create_dir_all(crate::pilots::pilot_dir());
        let _ = std::fs::write(
            crate::pilots::pilot_dir().join("assist.txt"),
            match self {
                Assist::RudderByHand => "rudder-by-hand",
                Assist::Full => "full",
                Assist::Off => "off",
            },
        );
    }

    fn next(self) -> Self {
        match self {
            Assist::RudderByHand => Assist::Full,
            Assist::Full => Assist::Off,
            Assist::Off => Assist::RudderByHand,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Assist::RudderByHand => "Flight assist: rudder by hand",
            Assist::Full => "Flight assist: full",
            Assist::Off => "Flight assist: off",
        }
    }

    /// The flight's arguments for it.
    fn args(self) -> &'static [&'static str] {
        match self {
            Assist::RudderByHand => &[],
            Assist::Full => &["--assist-rudder"],
            Assist::Off => &["--no-assist"],
        }
    }
}

pub(crate) fn data_dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("openil2")
}

/// The files of the install's `records` folder (any letter case), sorted by name.
fn record_files(root: &Path) -> Vec<PathBuf> {
    let Some(dir) = std::fs::read_dir(root).ok().and_then(|r| {
        r.flatten()
            .find(|e| e.file_name().eq_ignore_ascii_case("records") && e.path().is_dir())
    }) else {
        return Vec::new();
    };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_file()
                        && !p
                            .file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Recorded flights, newest first.
fn tracks() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(data_dir().join("tracks"))
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "otrk"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// A campaign folder's `campaign.ini` (any letter case).
fn campaign_ini(dir: &Path) -> Option<Vec<u8>> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case("campaign.ini")
        })
        .and_then(|e| std::fs::read(e.path()).ok())
}

/// A campaign's `awardsClass` (`[Main]`).
fn awards_class(dir: &Path) -> Option<String> {
    let ini = campaign_ini(dir)?;
    let text: String = ini.iter().map(|&b| b as char).collect();
    text.lines().find_map(|l| {
        let (k, v) = l.trim().split_once(char::is_whitespace)?;
        k.eq_ignore_ascii_case("awardsClass")
            .then(|| v.trim().to_owned())
    })
}

fn campaigns(root: &Path, lang: &Option<String>) -> Vec<Group> {
    let base = root.join("Missions/Campaign");
    let mut out = Vec::new();
    for c in sorted_dirs(&base) {
        let mut items = Vec::new();
        for d in sorted_dirs(&c) {
            let Some(ini) = campaign_ini(&d) else {
                continue;
            };
            let text: String = ini.iter().map(|&b| b as char).collect();
            let mut in_list = false;
            let mut stages = Vec::new();
            for line in text.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_list = l.eq_ignore_ascii_case("[list]");
                    continue;
                }
                if in_list && !l.is_empty() {
                    stages.push(l.split_whitespace().map(str::to_owned).collect::<Vec<_>>());
                }
            }
            if stages.is_empty() {
                continue;
            }
            let info = properties_file(&d.join("info"), lang);
            let rel = d
                .strip_prefix(root)
                .unwrap_or(&d)
                .to_string_lossy()
                .into_owned();
            items.push(Group {
                name: info.get("Name").cloned().unwrap_or_else(|| name_of(&d)),
                items: Vec::new(),
                missions: vec![MissionEntry {
                    path: rel,
                    name: String::new(),
                    briefing: info.get("Description").cloned().unwrap_or_default(),
                    short: String::new(),
                }],
                stages,
            });
        }
        if !items.is_empty() {
            out.push(Group {
                name: name_of(&c),
                items,
                missions: Vec::new(),
                stages: Vec::new(),
            });
        }
    }
    out
}

/// The pilot's progress: campaign directory (install-relative) and the next stage, and the
/// runtime's campaign record (`docs/behavior/campaign.md`, "Score, rank and awards").
#[derive(Default, Clone)]
struct Career {
    campaign: String,
    stage: usize,
    flown: u32,
    won: u32,
    /// Total score, the score at the last promotion, the best score (for awards), rank 0..6.
    score: i32,
    score_rank: i32,
    score_award: i32,
    rank: i32,
    /// Enemy aircraft (shared ones half) and ground units destroyed, friends destroyed.
    air: f64,
    ground: u32,
    friendly: u32,
}

/// Score between promotions (`Campaign.rankStep`).
const RANK_STEP: i32 = 1200;

impl Career {
    /// `Campaign.currentMissionComplete` with the total score `score` after a successful
    /// mission: promotion by one rank per 1200 points over the score at the last promotion,
    /// up to rank 6.
    fn mission_complete(&mut self, score: i32, air: f64, ground: u32, friendly: u32) {
        self.score = score;
        self.air += air;
        self.ground += ground;
        self.friendly += friendly;
        if score >= self.score_rank + RANK_STEP {
            let rank = self.rank + (score - self.score_rank) / RANK_STEP;
            if rank >= 6 {
                if self.rank < 6 {
                    self.score_rank = score;
                }
                self.rank = 6;
            } else {
                self.score_rank += (rank - self.rank) * RANK_STEP;
                self.rank = rank;
            }
        }
        self.score_award = self.score_award.max(score);
    }
}

fn career_path() -> PathBuf {
    crate::pilots::pilot_dir().join("career.ini")
}

fn load_career() -> Career {
    std::fs::read_to_string(career_path())
        .map(|t| parse_career(&t))
        .unwrap_or_default()
}

fn parse_career(text: &str) -> Career {
    let mut c = Career::default();
    for line in text.lines() {
        let (k, v) = line.split_once(' ').unwrap_or((line, ""));
        match k {
            "campaign" => c.campaign = v.to_owned(),
            "stage" => c.stage = v.parse().unwrap_or(0),
            "flown" => c.flown = v.parse().unwrap_or(0),
            "won" => c.won = v.parse().unwrap_or(0),
            "score" => c.score = v.parse().unwrap_or(0),
            "score_rank" => c.score_rank = v.parse().unwrap_or(0),
            "score_award" => c.score_award = v.parse().unwrap_or(0),
            "rank" => c.rank = v.parse().unwrap_or(0),
            "air" => c.air = v.parse().unwrap_or(0.0),
            "ground" => c.ground = v.parse().unwrap_or(0),
            "friendly" => c.friendly = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    c
}

/// Saved careers, one per campaign: `<data>/careers/<key>.ini`.
fn careers_dir() -> PathBuf {
    crate::pilots::pilot_dir().join("careers")
}

/// The runtime's career key: country and campaign directory, lower case (`ruKursk` → `rukursk`).
fn career_key(campaign: &str) -> String {
    let mut parts = campaign.rsplit(['/', '\\']);
    let name = parts.next().unwrap_or("");
    let country = parts.next().unwrap_or("");
    format!("{country}{name}").to_ascii_lowercase()
}

/// All saved careers, by key. A career from the single `career.ini` of earlier versions is
/// moved into the folder first.
fn load_careers() -> Vec<Career> {
    let old = career_path();
    if old.exists() {
        let c = load_career();
        if !c.campaign.is_empty()
            && !careers_dir()
                .join(format!("{}.ini", career_key(&c.campaign)))
                .exists()
        {
            save_career(&c);
        }
        let _ = std::fs::rename(&old, old.with_extension("ini.old"));
    }
    let mut v: Vec<(String, Career)> = std::fs::read_dir(careers_dir())
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "ini"))
                .filter_map(|e| {
                    let text = std::fs::read_to_string(e.path()).ok()?;
                    let c = parse_career(&text);
                    (!c.campaign.is_empty()).then(|| (career_key(&c.campaign), c))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|c| c.1).collect()
}

fn save_career(c: &Career) {
    if c.campaign.is_empty() {
        return;
    }
    let p = careers_dir().join(format!("{}.ini", career_key(&c.campaign)));
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(
        p,
        format!(
            "campaign {}\nstage {}\nflown {}\nwon {}\nscore {}\nscore_rank {}\nscore_award {}\n\
             rank {}\nair {}\nground {}\nfriendly {}\n",
            c.campaign,
            c.stage,
            c.flown,
            c.won,
            c.score,
            c.score_rank,
            c.score_award,
            c.rank,
            c.air,
            c.ground,
            c.friendly
        ),
    );
}

/// QMB choices.
pub struct Menu {
    root: PathBuf,
    vfs: Arc<Vfs>,
    gui: HashMap<String, String>,
    single: Vec<Group>,
    planes: Vec<Plane>,
    screen: Screen,
    sel: [usize; 3],
    scroll: [usize; 5],
    /// The next `table`'s first-column colour per row (unselected rows), when set.
    first_col_tint: Vec<[f32; 4]>,
    qmb: Qmb,
    window: Option<Arc<Window>>,
    /// Pages shown over a flight (no hangar background).
    in_flight: bool,
    /// The Input page's response curves and the control shown.
    curves: crate::curves::Curves,
    curve_axis: usize,
    /// Multiplay: the server address to join, the port to host on, the dogfight missions and
    /// the one chosen, and the text field being typed in.
    net_addr: String,
    net_port: String,
    net_missions: Vec<String>,
    net_mission: usize,
    /// Multiplay Create: co-op rather than dogfight, the chosen co-op mission's flights and
    /// the one flown.
    net_coop: bool,
    net_wings: Vec<String>,
    net_wing: usize,
    net_focus: Option<u8>,
    /// The Input page's mouse sensitivity as typed (`None` when not being edited).
    mouse_edit: Option<String>,
    /// Multiplay: the password (to join with, or to host with), the server's name and its
    /// player limit (2–32).
    net_password: String,
    /// The Join screen's LAN search, while it runs.
    net_search: Option<net_screen::LanSearch>,
    /// Joining: the co-op lobby asked of the server, and its answer.
    net_lobby: Option<net_screen::Lobby>,
    /// Hosting co-op from the menu: the host's options, until it flies from its briefing
    /// (`GUINetServerCBrief`); the lobby is then the mission's places.
    net_host: Option<Vec<String>>,
    /// Join over the original protocol: the mission being fetched, then the dogfight's born
    /// places and the pilot's choices (`GUINetClientDBrief`).
    net_fetch: Option<net_screen::Fetch>,
    net_df: Option<net_screen::NetDogfight>,
    net_server_name: String,
    net_players: usize,
    /// The Misc Settings page shown (0 General, 1 HUD).
    misc_page: usize,
    renderer: Option<Renderer>,
    hud: Hud,
    cursor: (f32, f32),
    clicked: bool,
    wheel: f32,
    /// Text scale of the widgets (1 for OpenIL2's screens; the original's screens scale
    /// with the window).
    fs: f32,
    /// The drop-down list open on an original screen (its slot).
    combo_open: Option<usize>,
    /// The first item shown by the open drop-down list.
    combo_first: Option<usize>,
    child: Option<Child>,
    status: String,
    campaigns: Vec<Group>,
    /// The active career, and all saved ones.
    career: Career,
    careers: Vec<Career>,
    /// The new-career screen's choices: country, rank, campaign.
    cnew: [usize; 3],
    /// A delete or overwrite waiting for a second click (the career's key).
    confirm: Option<String>,
    /// The briefing shown (`briefing.rs`), and whether the atlas changed and must be uploaded.
    brief: Option<crate::briefing::Brief>,
    /// The debriefing shown after a flight from the briefing.
    debrief: Option<Debrief>,
    atlas_dirty: bool,
    /// The Awards screen: per award its picture's size in its atlas place and its name, and
    /// the screen Back returns to.
    awards_view: Vec<(Option<(u32, u32)>, String)>,
    awards_back: Screen,
    /// The dynamic campaign's pilot, logbook and documents screens.
    pilot_view: dgen_screen::PilotView,
    loadsave: loadsave_screen::LoadSave,
    /// The Quick Mission Builder's statistics: the mission, the session and the career.
    qmb_stats: crate::qmb_stats::Stats,
    /// The mission of the last flight started.
    flown: String,
    /// A screenshot mode placed the mouse itself.
    shot_cursor: bool,
    /// The left button is held (dragging the briefing map), and the cursor at the last frame.
    held: bool,
    last_cursor: (f32, f32),
    /// Awards per career key: (best score, count).
    award_counts: HashMap<String, (i32, usize)>,
    /// The result file of the running flight, and whether it is a career mission.
    pending: Option<(PathBuf, bool)>,
    dynamic: Dynamic,
    /// Per aircraft class: side, fighter, a loadout with bombs.
    plane_info: std::cell::RefCell<HashMap<String, (u8, bool, Option<String>)>>,
    fms: Option<il2_data::FlightModels>,
    /// The career's awards for (campaign, best score).
    awards_cache: Option<((String, i32), Vec<i32>)>,
    /// The mission editor, once opened.
    editor: Option<editor::Editor>,
    /// Print a flight's arguments instead of starting it (`--menu-shot write-dogfight`).
    dry_run: bool,
    /// The difficulty the menus' flights fly with, the screen's page and where it returns.
    difficulty: crate::difficulty::Difficulty,
    diff_page: usize,
    diff_back: Screen,
    /// The Arming screen's state, and the pilot's arming settings (`arming.ini`).
    arm: Option<arming_screen::ArmScreen>,
    arming: crate::arming::Arming,
    /// The Controls screen: the bindings, the row waiting for a key, `i18n/controls`.
    bind: crate::bindings::Bindings,
    ctrl_sel: Option<usize>,
    /// The move command waiting for an axis on the Controls screen, the stick, and where its
    /// axes stood when the row was chosen.
    ctrl_axis: Option<(usize, Vec<(String, f64)>)>,
    ctrl_joy: Option<crate::joystick::Joystick>,
    /// The stick's buttons and hat as the chosen row found them.
    ctrl_joy_start: Option<([bool; 32], Option<crate::bindings::Trigger>)>,
    /// The modifier held: 1 Shift, 2 Ctrl, 3 Alt.
    mods: u8,
    controls_labels: HashMap<String, String>,
    /// The Setup screens' settings (`setup.ini`), and Video Modes' until applied.
    setup: crate::setup::Setup,
    /// The menu music (`Main3D.menuMusicPlay`): the player, started with the window, the
    /// country playing, and the QMB map whose templates were looked at (Pacific or not).
    music: Option<(crate::audio::Audio, crate::music::Player)>,
    music_country: String,
    music_qmb: Option<(String, bool)>,
    music_last: std::time::Instant,
    /// A briefing's own music is playing (`GUISingleBriefing`: PUSH, LIST, PLAY on entering;
    /// POP, PLAY on leaving).
    brief_music: bool,
    /// Only the menu's own window plays music (not screenshots and tests).
    music_allowed: bool,
    /// The sound setup's page (`GUISetupSound.page`: General 0, Music 2).
    sound_page: usize,
    setup_edit: crate::setup::Setup,
    /// The training tracks (name, title) and the one chosen.
    training: Vec<(String, String)>,
    training_sel: usize,
    /// `i18n/credits`.
    credits: HashMap<String, String>,
    /// The pilot roster as edited, the chosen cell (row, column) and the cell being typed in.
    roster: crate::pilots::Roster,
    pilot_sel: (usize, usize),
    pilot_cell: Option<(usize, usize, String)>,
    /// View Objects: the type (`air`, `tanks`, `vehicle`, `ship`), side (0 Allies, 1 Axis),
    /// the list and the chosen object, the 3D view, the type's gap and the model's radius.
    obj_type: &'static str,
    obj_country: usize,
    obj_list: Vec<objects_screen::ObjEntry>,
    obj_sel: usize,
    obj_view: objects_screen::ObjView,
    obj_gap: f32,
    obj_radius: f32,
    /// The right mouse button is down.
    held_right: bool,
    /// Windows instead of full screen, for the menus and their flights (`--windowed`).
    windowed: bool,
    /// The flight assist for flights started here (saved in `assist.txt`).
    assist: Assist,
    /// Keys pressed and text typed since the last frame.
    keys: Vec<KeyCode>,
    typed: String,
}

impl Menu {
    pub fn new(root: PathBuf, vfs: Vfs) -> Self {
        let lang = language();
        let gui = properties_vfs(&vfs, "i18n/gui", &lang);
        let single = single_missions(&root, &lang);
        let root_for_campaigns = root.clone();
        let planes = planes(&vfs, &lang);
        let mut hud = Hud::new(&root.join("lib/fonts/LucidaSansRegular.ttf"));
        hud.add_images(&gui_art(&vfs, &root));
        Menu {
            music: None,
            music_country: "ru".into(),
            music_qmb: None,
            music_last: std::time::Instant::now(),
            brief_music: false,
            music_allowed: false,
            sound_page: 0,
            hud,
            root,
            vfs: Arc::new(vfs),
            gui,
            single,
            planes,
            screen: Screen::Main,
            sel: [0; 3],
            scroll: [0; 5],
            first_col_tint: Vec::new(),
            qmb: Qmb::default(),
            window: None,
            in_flight: false,
            curves: Default::default(),
            curve_axis: 0,
            net_addr: "127.0.0.1:21000".into(),
            net_port: "21000".into(),
            net_missions: Vec::new(),
            net_mission: 0,
            net_coop: false,
            net_wings: Vec::new(),
            net_wing: 0,
            net_focus: None,
            mouse_edit: None,
            net_password: String::new(),
            net_search: None,
            net_lobby: None,
            net_host: None,
            net_fetch: None,
            net_df: None,
            net_server_name: String::new(),
            net_players: 8,
            misc_page: 0,
            renderer: None,
            cursor: (0.0, 0.0),
            clicked: false,
            wheel: 0.0,
            fs: 1.0,
            combo_open: None,
            combo_first: None,
            child: None,
            status: String::new(),
            campaigns: campaigns(&root_for_campaigns, &lang),
            career: Career::default(),
            careers: load_careers(),
            cnew: [0; 3],
            confirm: None,
            award_counts: HashMap::new(),
            brief: None,
            debrief: None,
            atlas_dirty: false,
            awards_view: Vec::new(),
            awards_back: Screen::Main,
            pilot_view: Default::default(),
            loadsave: Default::default(),
            qmb_stats: Default::default(),
            flown: String::new(),
            shot_cursor: false,
            held: false,
            last_cursor: (0.0, 0.0),
            pending: None,
            dynamic: {
                let mut d = Dynamic {
                    theaters: crate::dgen::theaters(&root_for_campaigns),
                    ..Default::default()
                };
                if let Ok(t) = std::fs::read_to_string(dgen_path()) {
                    for l in t.lines() {
                        let (k, v) = l.split_once(' ').unwrap_or((l, ""));
                        match k {
                            "sorties" => d.sorties = v.parse().unwrap_or(0),
                            "won" => d.won = v.parse().unwrap_or(0),
                            "op" => d.last_op = v.to_owned(),
                            "last" => d.last_won = v == "won",
                            "front" => d.front = v.parse().unwrap_or(0),
                            "squadron" => d.squadron = Some(v.to_owned()).filter(|v| !v.is_empty()),
                            _ => {}
                        }
                    }
                }
                d
            },
            plane_info: Default::default(),
            fms: None,
            awards_cache: None,
            editor: None,
            dry_run: false,
            difficulty: crate::difficulty::Difficulty::load(&crate::pilots::pilot_dir()),
            diff_page: 0,
            diff_back: Screen::Main,
            arm: None,
            arming: crate::arming::Arming::load(&crate::pilots::pilot_dir()),
            bind: crate::bindings::Bindings::default(),
            ctrl_sel: None,
            ctrl_axis: None,
            ctrl_joy: None,
            ctrl_joy_start: None,
            mods: 0,
            controls_labels: HashMap::new(),
            setup: crate::setup::Setup::load(&data_dir()),
            setup_edit: crate::setup::Setup::default(),
            training: Vec::new(),
            training_sel: 0,
            credits: HashMap::new(),
            roster: crate::pilots::Roster::load(&data_dir()),
            pilot_sel: (0, 0),
            pilot_cell: None,
            obj_type: "air",
            obj_country: 0,
            obj_list: Vec::new(),
            obj_sel: 0,
            obj_view: Default::default(),
            obj_gap: 6.0,
            obj_radius: 1.0,
            held_right: false,
            windowed: false,
            assist: Assist::load(),
            keys: Vec::new(),
            typed: String::new(),
        }
    }

    fn s(&self, key: &str, fallback: &str) -> String {
        self.gui
            .get(key)
            .cloned()
            .unwrap_or_else(|| fallback.to_owned())
    }

    /// Starts a flight with these arguments as a child process; the menu hides until it ends.
    fn launch(&mut self, args: &[String]) {
        self.launch_with(args, false);
    }

    fn launch_with(&mut self, args: &[String], career: bool) {
        let mut args = args.to_vec();
        if !args.iter().any(|a| a == "--play") {
            args.extend(self.assist.args().iter().map(|a| a.to_string()));
        }
        if self.windowed {
            args.push("--windowed".into());
        }
        if !args.iter().any(|a| a == "--play" || a == "--difficulty") {
            args.push("--difficulty".into());
            args.push(self.difficulty.0.to_string());
        }
        if !args.iter().any(|a| a == "--play" || a == "--arming") {
            args.push("--arming".into());
            args.push(self.arming.arg());
        }
        let args = &args[..];
        if self.dry_run {
            println!("{}", args.join(" "));
            return;
        }
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("openil2"));
        let result = std::env::temp_dir().join("openil2_result.txt");
        let _ = std::fs::remove_file(&result);
        self.pending = Some((result.clone(), career));
        if let Some(i) = args.iter().position(|a| a == "--mission") {
            self.flown = args.get(i + 1).cloned().unwrap_or_default();
        }
        // Every flight is recorded; the last 20 tracks are kept.
        let dir = data_dir().join("tracks");
        let _ = std::fs::create_dir_all(&dir);
        for old in tracks().into_iter().skip(19) {
            let _ = std::fs::remove_file(old);
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut cmd = Command::new(exe);
        cmd.arg("--root")
            .arg(&self.root)
            .arg("--result")
            .arg(&result)
            .args(args);
        // Misc Settings' Save Track: every flight is recorded unless turned off.
        let save = crate::setup::Setup::load(&data_dir()).misc[crate::setup::SAVE_TRACKS];
        if save && !args.iter().any(|a| a == "--play") {
            cmd.arg("--record").arg(dir.join(format!("{stamp}.otrk")));
        }
        match cmd.spawn() {
            Ok(c) => {
                self.child = Some(c);
                // The mission stops the menu music (`music PUSH`, `music STOP`).
                if let Some((a, p)) = self.music.as_mut() {
                    p.push();
                    p.stop(a);
                }
                if let Some(w) = &self.window {
                    w.set_visible(false);
                }
            }
            Err(e) => self.status = format!("cannot start the flight: {e}"),
        }
    }

    fn button(&mut self, x: f32, y: f32, w: f32, label: &str) -> bool {
        let h = self.hud.line_height() + 10.0;
        let (cx, cy) = self.cursor;
        let hover = cx >= x && cx <= x + w && cy >= y && cy <= y + h;
        if self.classic() {
            // The look-and-feel's text button (`bevelButtonUP`, pressed `bevelButtonDOWN`).
            self.bevel(if hover { "button_down" } else { "button_up" }, x, y, w, h);
            let tw = self.hud.text_width(label);
            let d = if hover { 1.0 } else { 0.0 };
            self.hud.text_sized(
                x + (w - tw) * 0.5 + d,
                y + 5.0 + d,
                label,
                1.0,
                [0.0, 0.0, 0.0, 1.0],
            );
            return hover && self.clicked;
        }
        self.hud.rect(
            x,
            y,
            x + w,
            y + h,
            if hover {
                [0.85, 0.65, 0.25, 0.9]
            } else {
                [0.18, 0.2, 0.17, 0.85]
            },
        );
        let tw = self.hud.text_width(label);
        self.hud
            .text(x + (w - tw) * 0.5, y + 5.0, label, [0.97, 0.95, 0.85, 1.0]);
        hover && self.clicked
    }

    /// A scrolling list; returns the clicked index.
    #[allow(clippy::too_many_arguments)]
    fn list(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        rows: usize,
        items: &[String],
        selected: usize,
        slot: usize,
    ) -> Option<usize> {
        let lh = self.hud.line_height() * self.fs + 4.0;
        let (cx, cy) = self.cursor;
        let inside = cx >= x && cx <= x + w && cy >= y && cy <= y + lh * rows as f32;
        if inside && self.wheel != 0.0 {
            let s = self.scroll[slot] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[slot] = s.clamp(0, items.len().saturating_sub(rows) as i64) as usize;
        }
        if self.classic() {
            // A sunken field (`bevelComboDown`).
            self.bevel(
                "combo_down",
                x - 3.0,
                y - 3.0,
                w + 6.0,
                lh * rows as f32 + 6.0,
            );
        } else {
            self.hud
                .rect(x, y, x + w, y + lh * rows as f32, [0.08, 0.09, 0.08, 0.75]);
        }
        let mut hit = None;
        for (k, item) in items.iter().enumerate().skip(self.scroll[slot]).take(rows) {
            let ry = y + lh * (k - self.scroll[slot]) as f32;
            let hover = inside && cy >= ry && cy < ry + lh;
            if self.classic() {
                // Black text on the light field; the chosen row black with white text.
                if k == selected {
                    self.hud.rect(x, ry, x + w, ry + lh, [0.0, 0.0, 0.0, 1.0]);
                }
                let mut text = item.clone();
                while self.hud.text_width(&text) * self.fs > w - 12.0 && text.chars().count() > 3 {
                    text.pop();
                }
                let c = if k == selected {
                    [1.0; 4]
                } else if hover {
                    [0.0, 0.1, 0.55, 1.0]
                } else {
                    [0.0, 0.0, 0.0, 1.0]
                };
                self.hud.text_sized(x + 6.0, ry + 2.0, &text, self.fs, c);
                if hover && self.clicked {
                    hit = Some(k);
                }
                continue;
            }
            if k == selected {
                self.hud
                    .rect(x, ry, x + w, ry + lh, [0.55, 0.42, 0.18, 0.9]);
            } else if hover {
                self.hud.rect(x, ry, x + w, ry + lh, [0.3, 0.3, 0.25, 0.8]);
            }
            let mut text = item.clone();
            while self.hud.text_width(&text) > w - 12.0 && text.chars().count() > 3 {
                text.pop();
            }
            self.hud
                .text(x + 6.0, ry + 2.0, &text, [0.95, 0.93, 0.85, 1.0]);
            if hover && self.clicked {
                hit = Some(k);
            }
        }
        hit
    }

    fn wrap(&self, text: &str, width: f32) -> Vec<String> {
        let mut out = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if self.hud.text_width(&candidate) > width && !line.is_empty() {
                    out.push(std::mem::replace(&mut line, word.to_owned()));
                } else {
                    line = candidate;
                }
            }
            out.push(line);
        }
        out
    }

    /// The country whose menu music the screen asks for, if it asks.
    fn music_wanted(&mut self) -> Option<String> {
        match self.screen {
            // `GUISingleSelect`: the chosen country.
            Screen::Single => self.single.get(self.sel[0]).map(|g| g.name.clone()),
            // `GUICampaignNew`: the chosen country.
            Screen::CareerNew => {
                let countries = self.career_countries();
                countries.get(self.cnew[0]).map(|c| c.1.clone())
            }
            // `GUIQuick`: our side's or the enemy's, American and Japanese when the map's
            // templates have no Soviet and German flights.
            Screen::Quick => {
                let (map, red) = self.qmb.setup.as_ref().map(|s| (s.map.clone(), s.red))?;
                if self.music_qmb.as_ref().is_none_or(|q| q.0 != map) {
                    let pacific = quick_template_pacific(&self.root, &map);
                    self.music_qmb = Some((map, pacific));
                }
                let pacific = self.music_qmb.as_ref().is_some_and(|q| q.1);
                Some(
                    match (pacific, red) {
                        (true, true) => "us",
                        (true, false) => "ja",
                        (false, true) => "ru",
                        (false, false) => "de",
                    }
                    .into(),
                )
            }
            // `GUIObjectView`, `GUIObjectInspector`: Soviet and German by the list's side.
            Screen::ObjInfo | Screen::ObjView => None,
            _ => None,
        }
    }

    /// `Main3D.menuMusicPlay`: starts the player with the window and follows the screens'
    /// countries.
    fn menu_music(&mut self) {
        if !self.music_allowed {
            return;
        }
        if self.music.is_none() {
            let mut a = crate::audio::Audio::start();
            a.volume = 1.0;
            let mut p = crate::music::Player::new(self.setup.music_settings());
            let c = crate::music::country_of_branch(&self.vfs, &self.music_country);
            p.file(&mut a, &self.vfs, &format!("music/menu/{c}"));
            self.music = Some((a, p));
        }
        if let Some(c) = self.music_wanted() {
            let c = crate::music::country_of_branch(&self.vfs, &c);
            if c != self.music_country {
                self.music_country = c.clone();
                if let Some((a, p)) = self.music.as_mut() {
                    p.file(a, &self.vfs, &format!("music/menu/{c}"));
                }
            }
        }
        // A briefing's music; its arming and difficulty screens keep it.
        let in_brief = matches!(
            self.screen,
            Screen::Briefing | Screen::Arming | Screen::Difficulty
        );
        let sound = self
            .brief
            .as_ref()
            .filter(|_| self.screen == Screen::Briefing)
            .map(|b| b.sound.clone())
            .unwrap_or_default();
        if let Some((a, p)) = self.music.as_mut() {
            if !self.brief_music && !sound.is_empty() {
                self.brief_music = true;
                p.push();
                p.list(a, &self.vfs, &sound);
                p.play(a);
            } else if self.brief_music && !in_brief && self.child.is_none() {
                self.brief_music = false;
                p.pop(a, &self.vfs);
                p.play(a);
            }
        }
        // The sound setup's music switches and volume take effect at once.
        if let Some((a, p)) = self.music.as_mut() {
            let s = self.setup.music_settings();
            if (s.volume - p.settings.volume).abs() > 1e-6
                || s.on != p.settings.on
                || s.states != p.settings.states
            {
                p.settings = s;
                p.apply(a);
            }
        }
    }

    fn draw(&mut self, w: f32, h: f32) {
        self.menu_music();
        self.hud.begin();
        self.fs = 1.0;
        if self.screen == Screen::Builder {
            self.draw_builder(w, h);
            return;
        }
        if self.screen == Screen::Arming {
            self.draw_arming(w, h);
            return;
        }
        if self.screen == Screen::Controls {
            self.draw_controls(w, h);
            return;
        }
        self.poll_lobby();
        self.poll_fetch();
        match self.screen {
            Screen::Setup => return self.draw_setup(w, h),
            Screen::SetupVideo => return self.draw_setup_video(w, h),
            Screen::SetupSound => return self.draw_setup_sound(w, h),
            Screen::SetupInput => return self.draw_setup_input(w, h),
            Screen::SetupVideo3d => return self.draw_setup_video3d(w, h),
            Screen::SetupMisc => return self.draw_setup_misc(w, h),
            Screen::SetupNet => return self.draw_setup_net(w, h),
            Screen::Net => return self.draw_net(w, h),
            Screen::NetJoin => return self.draw_net_join(w, h),
            Screen::NetServer => return self.draw_net_server(w, h),
            Screen::NetLobby => return self.draw_net_lobby(w, h),
            Screen::Training => return self.draw_training(w, h),
            Screen::Credits => return self.draw_credits(w, h),
            Screen::Awards => return self.draw_awards(w, h),
            Screen::DGenPilot => return self.draw_dgen_pilot(w, h),
            Screen::DGenDetail => return self.draw_dgen_detail(w, h),
            Screen::DGenDocs => return self.draw_dgen_docs(w, h),
            Screen::QuickLoad | Screen::QuickSave => return self.draw_quick_files(w, h),
            Screen::QuickStats => return self.draw_quick_stats(w, h),
            Screen::Pilots => return self.draw_pilots(w, h),
            Screen::ViewTypes => return self.draw_view_types(w, h),
            Screen::ObjInfo => return self.draw_objects(w, h),
            Screen::ObjView => return self.draw_object_view(w, h),
            _ => {}
        }
        if self.screen == Screen::Difficulty {
            if self.classic() {
                self.draw_difficulty(w, h);
                return;
            }
            self.screen = self.diff_back;
        }
        if self.screen == Screen::Single && self.classic() {
            self.draw_single_classic(w, h);
            return;
        }
        if self.screen == Screen::Tracks && self.classic() {
            self.draw_tracks_classic(w, h);
            return;
        }
        if self.screen == Screen::Quick {
            self.draw_quick(w, h);
            return;
        }
        if self.screen == Screen::Briefing {
            self.draw_briefing(w, h);
            return;
        }
        if self.screen == Screen::Stats {
            self.draw_stats(w, h);
            return;
        }
        if self.screen == Screen::Roster {
            self.draw_roster(w, h);
            return;
        }
        if self.screen == Screen::Dynamic {
            self.draw_dynamic(w, h);
            return;
        }
        if matches!(
            self.screen,
            Screen::Career | Screen::CareerNew | Screen::CareerStats
        ) {
            match self.screen {
                Screen::Career => self.draw_careers(w, h),
                Screen::CareerNew => self.draw_career_new(w, h),
                _ => self.draw_career_stats(w, h),
            }
            if !self.status.is_empty() {
                let s = self.status.clone();
                self.fs = (h / 768.0) * 0.62;
                self.hud
                    .text_sized(24.0, h - 22.0, &s, self.fs, [1.0, 0.75, 0.5, 1.0]);
            }
            return;
        }
        if self.screen == Screen::Main && self.hud.has_image("buttons2") {
            self.draw_main_classic(w, h);
            if !self.status.is_empty() {
                let s = self.status.clone();
                self.hud.text(24.0, h - 36.0, &s, [1.0, 0.6, 0.4, 1.0]);
            }
            return;
        }
        if self.hud.has_image("basic") {
            // The original look's background and the full-size dialog panel
            // (`GUIDialogClient`: 20, 20, 984 × 728 on the 1024 × 768 grid).
            self.background(w, h);
            self.panel(
                w * 20.0 / 1024.0,
                h * 20.0 / 768.0,
                w * 984.0 / 1024.0,
                h * 728.0 / 768.0,
            );
        } else {
            self.hud.rect(0.0, 0.0, w, h, [0.12, 0.14, 0.12, 1.0]);
            self.hud.rect(0.0, 0.0, w, 56.0, [0.06, 0.07, 0.06, 1.0]);
        }
        let title = match self.screen {
            Screen::Main => self.s("main.info", "Main Menu"),
            Screen::Single => self.s("single.info", "Single Missions"),
            Screen::Quick => self.s("quick.info", "Quick Mission Builder"),
            Screen::Career | Screen::CareerNew | Screen::CareerStats => {
                self.s("main.PilotCareer", "Pilot Career")
            }
            Screen::Tracks => self.s("main.PlayTrack", "Play Track"),
            Screen::Dynamic => "Dynamic Campaign".to_owned(),
            Screen::Briefing => self.s("brief.info", "Briefing"),
            Screen::Stats => self.s("singleStat.info", "Statistics"),
            Screen::Roster => self.s("dgenroster.info", "Roster"),
            Screen::Builder => self.s("main.Builder", "Full Mission Builder"),
            Screen::Difficulty => self.s("diff.info", "Difficulty"),
            Screen::Arming => self.s("neta.info", "Arming"),
            Screen::Controls => self.s("ctrl.info", "Controls"),
            Screen::Net | Screen::NetJoin | Screen::NetServer => self.s("net.info", "Multiplay"),
            Screen::NetLobby => self.s("netair.info", "Select Aircraft"),
            Screen::Setup
            | Screen::SetupVideo
            | Screen::SetupSound
            | Screen::SetupInput
            | Screen::SetupVideo3d
            | Screen::SetupMisc
            | Screen::SetupNet => self.s("setup.info", "Setup"),
            Screen::Training => self.s("training.infoSelect", "Training"),
            Screen::Credits => self.s("credits.info", "Credits"),
            Screen::Awards => self.s("awards.info", "Awards"),
            Screen::DGenPilot => self.s("dgenpilot.info", "Pilot"),
            Screen::DGenDetail => self.s("dgendetail.info", "Logbook"),
            Screen::DGenDocs => self.s("dgendocs.info", "Documents"),
            Screen::QuickLoad => self.s("loadsave.quickLoadInfo", "Load Quick Mission"),
            Screen::QuickSave => self.s("loadsave.quickSaveInfo", "Save Quick Mission"),
            Screen::QuickStats => self.s("qmb.stat", "Quick Mission Statistics"),
            Screen::Pilots => self.s("player.info", "Pilots"),
            Screen::ViewTypes => self.s("view.info", "View Objects"),
            Screen::ObjInfo => self.s("obj.infoI", "Object Information"),
            Screen::ObjView => self.s("obj.infoV", "Object Viewer"),
        };
        self.hud.text(
            24.0,
            16.0,
            &format!("OpenIL2  ·  {title}"),
            [0.95, 0.8, 0.45, 1.0],
        );
        match self.screen {
            Screen::Main => self.draw_main(w, h),
            Screen::Single => self.draw_single(w, h),
            Screen::Quick => self.draw_quick(w, h),
            Screen::Career
            | Screen::CareerNew
            | Screen::CareerStats
            | Screen::Briefing
            | Screen::Stats
            | Screen::Roster
            | Screen::Builder
            | Screen::Arming
            | Screen::Controls
            | Screen::Setup
            | Screen::SetupVideo
            | Screen::SetupSound
            | Screen::SetupInput
            | Screen::SetupVideo3d
            | Screen::SetupMisc
            | Screen::SetupNet
            | Screen::Net
            | Screen::NetJoin
            | Screen::NetServer
            | Screen::NetLobby
            | Screen::Training
            | Screen::Credits
            | Screen::Awards
            | Screen::DGenPilot
            | Screen::DGenDetail
            | Screen::DGenDocs
            | Screen::QuickLoad
            | Screen::QuickSave
            | Screen::QuickStats
            | Screen::Pilots
            | Screen::ViewTypes
            | Screen::ObjInfo
            | Screen::ObjView
            | Screen::Difficulty => {}
            Screen::Tracks => self.draw_tracks(w, h),
            Screen::Dynamic => self.draw_dynamic(w, h),
        }
        if !self.status.is_empty() {
            let s = self.status.clone();
            self.hud.text(24.0, h - 36.0, &s, [1.0, 0.6, 0.4, 1.0]);
        }
    }

    fn draw_main(&mut self, _w: f32, h: f32) {
        let items = [
            ("main.SingleMissions", "Single Missions"),
            ("main.PilotCareer", "Pilot Career"),
            ("main.DynamicCampaign", "Dynamic Campaign"),
            ("main.Quick", "Quick Mission Builder"),
            ("main.PlayTrack", "Play Track"),
            ("", "Dogfight (1 on 1)"),
            ("main.Builder", "Full Mission Builder"),
            ("", self.assist.label()),
            ("main.Controls", "Controls"),
            ("main.Setup", "Setup"),
            ("main.Training", "Training"),
            ("main.Credits", "Credits"),
            ("main.Pilot", "Pilot"),
            ("main.ViewObjects", "View Objects"),
            ("main.Multiplay", "Multiplay"),
            ("main.Quit", "Quit"),
        ];
        let mut y = h * 0.3;
        for (i, (k, f)) in items.iter().enumerate() {
            let label = self.s(k, f);
            if self.button(80.0, y, 360.0, &label) {
                match i {
                    0 => self.screen = Screen::Single,
                    1 => {
                        self.screen = Screen::Career;
                        self.sel = [0; 3];
                        self.scroll = [0; 5];
                    }
                    2 => {
                        self.screen = Screen::Dynamic;
                        self.scroll = [0; 5];
                    }
                    3 => self.screen = Screen::Quick,
                    4 => {
                        self.screen = Screen::Tracks;
                        self.sel = [0; 3];
                        self.scroll = [0; 5];
                    }
                    5 => self.dogfight(),
                    6 => self.open_builder(),
                    7 => {
                        self.assist = self.assist.next();
                        self.assist.save();
                    }
                    8 => self.open_controls(),
                    9 => self.screen = Screen::Setup,
                    10 => self.open_training(),
                    11 => self.open_credits(),
                    12 => self.open_pilots(),
                    13 => self.open_view_types(),
                    14 => self.open_net(),
                    _ => std::process::exit(0),
                }
            }
            y += self.hud.line_height() + 24.0;
        }
    }

    /// The original main menu (`GUIMainMenu`) on the 1024×768 grid, scaled to the window.
    fn draw_main_classic(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        // The dialog panel (`GUIDialogClient`): bevelled frame, detail texture, bolts.
        let (px, py, pw, ph) = (x1024(144.0), y1024(80.0), x1024(720.0), y1024(624.0));
        self.panel(px, py, pw, ph);
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let m = 12.0;
        let scale = (h / 768.0).max(0.75) * 0.62;
        let label = |hud: &mut Hud, x: f32, y: f32, wd: f32, align: u8, s: &str, c: [f32; 4]| {
            let tw = hud.text_width(s) * scale;
            let tx = match align {
                0 => x,
                1 => x + (wd - tw) * 0.5,
                _ => x + wd - tw,
            };
            hud.text_sized(px + tx, py + y - 0.5 * PX_LINE * scale, s, scale, c);
        };
        for (x, y, wd, hgt) in [
            (32.0, 336.0, 336.0, 0.0),
            (32.0, 496.0, 336.0, 0.0),
            (384.0, 32.0, 0.0, 560.0),
            (400.0, 336.0, 288.0, 0.0),
            (400.0, 496.0, 288.0, 0.0),
        ] {
            let (x0, y0) = (px + x1024(x), py + y1024(y));
            let (x1, y1) = (
                x0 + if wd > 0.0 { x1024(wd) } else { 2.0 },
                y0 + if hgt > 0.0 { y1024(hgt) } else { 2.0 },
            );
            self.hud
                .image("basic", [0.0, 0.0, 1.0, 1.0], x0, y0, x1, y1, gray);
        }
        // Buttons: the up and (hovered) down pictures of `buttons2`, 48 px on the 768 grid.
        let size = 48.0 * h / 768.0;
        let (cx, cy) = self.cursor;
        let mut clicked = None;
        let left = [
            ("main.SingleMissions", 64.0, 48.0, Some(0)),
            ("main.PilotCareer", 120.0, 48.0, Some(1)),
            ("main.Multiplay", 176.0, 48.0, Some(15)),
            ("main.Quick", 232.0, 48.0, Some(3)),
            ("main.Builder", 288.0, 48.0, Some(7)),
            ("main.Training", 376.0, 192.0, Some(11)),
            ("main.PlayTrack", 457.0, 48.0, Some(4)),
        ];
        let right: [(&str, f32); 0] = [];
        let mut buttons: Vec<(f32, f32, f32, Option<usize>)> = left
            .iter()
            .map(|&(_, y, ty, act)| (56.0, y, ty, act))
            .collect();
        buttons.push((120.0, 568.0, 96.0, Some(5)));
        // OpenIL2: a one-on-one dogfight, in the free space above Quit.
        buttons.push((56.0, 524.0, 48.0, Some(6)));
        // Controls (`GUIControls`); the flight assist is cycled on its third lamp.
        buttons.push((664.0, 288.0, 48.0, Some(9)));
        buttons.extend(right.iter().map(|&(_, y)| (664.0, y, 48.0, None)));
        buttons.push((664.0, 568.0, 48.0, Some(10)));
        buttons.push((664.0, 457.0, 48.0, Some(12)));
        buttons.push((664.0, 148.0, 48.0, Some(13)));
        buttons.push((664.0, 376.0, 48.0, Some(14)));
        for (x, y, ty, act) in buttons {
            let (bx, by) = (px + x1024(x) - size / 2.0, py + y1024(y) - size / 2.0);
            let hover = act.is_some() && cx >= bx && cx <= bx + size && cy >= by && cy <= by + size;
            let tint = if act.is_some() {
                [1.0; 4]
            } else {
                [0.55, 0.55, 0.55, 1.0]
            };
            let src_x = if hover { 48.0 } else { 0.0 };
            self.hud.image(
                "buttons2",
                [src_x, ty, 48.0, 48.0],
                bx,
                by,
                bx + size,
                by + size,
                tint,
            );
            if hover && self.clicked {
                clicked = act;
            }
        }
        for (k, y, _, act) in left {
            let t = self.s(k, "");
            let c = if act.is_some() {
                gray
            } else {
                [0.6, 0.6, 0.6, 1.0]
            };
            label(
                &mut self.hud,
                x1024(104.0),
                y1024(y),
                x1024(256.0),
                0,
                &t,
                c,
            );
        }
        // Quit on its red plate.
        self.bevel(
            "red",
            px + x1024(152.0),
            py + y1024(560.0) - m,
            x1024(128.0),
            y1024(16.0) + 2.0 * m,
        );
        let quit = self.s("main.Quit", "Quit");
        label(
            &mut self.hud,
            x1024(168.0),
            y1024(568.0),
            x1024(112.0),
            0,
            &quit,
            gray,
        );
        // The pilot selector plate and the right-hand column.
        self.bevel(
            "black",
            px + x1024(416.0),
            py + y1024(40.0),
            x1024(264.0),
            y1024(64.0),
        );
        let sel = self.s("main.PilotSelector", "");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(72.0),
            x1024(272.0),
            1,
            &sel,
            gray,
        );
        label(
            &mut self.hud,
            x1024(104.0),
            y1024(524.0),
            x1024(256.0),
            0,
            "Dogfight (1 on 1)",
            gray,
        );
        let credits = self.s("main.Credits", "Credits");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(457.0),
            x1024(200.0),
            2,
            &credits,
            gray,
        );
        let setup = self.s("main.Setup", "Setup");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(568.0),
            x1024(200.0),
            2,
            &setup,
            gray,
        );
        let controls = self.s("main.Controls", "Controls");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(288.0),
            x1024(200.0),
            2,
            &controls,
            gray,
        );
        let t = self.s("main.ViewObjects", "View Objects");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(376.0),
            x1024(200.0),
            2,
            &t,
            gray,
        );
        let t = self.s("main.Pilot", "Pilot");
        label(
            &mut self.hud,
            x1024(416.0),
            y1024(148.0),
            x1024(200.0),
            2,
            &t,
            gray,
        );
        // The current pilot (`GUIPocket` at 424,204 264×32: `staticelements` 0,0 256×32, ends of
        // 9 and 7 px, the middle stretched), `Name 'Callsign' Surname`.
        let (kx, ky, kw, kh) = (
            px + x1024(424.0),
            py + y1024(204.0),
            x1024(264.0),
            y1024(32.0),
        );
        let sc = kh / 32.0;
        for (sx, sw, x0, x1) in [
            (0.0, 9.0, kx, kx + 9.0 * sc),
            (9.0, 240.0, kx + 9.0 * sc, kx + kw - 7.0 * sc),
            (249.0, 7.0, kx + kw - 7.0 * sc, kx + kw),
        ] {
            self.hud
                .image("static", [sx, 0.0, sw, 32.0], x0, ky, x1, ky + kh, [1.0; 4]);
        }
        let name = self.roster.pilot().title();
        let fs = (h / 768.0) * 0.62;
        self.hud.text_sized(
            kx + 9.0 * sc + 4.0,
            ky + (kh - self.hud.line_height() * fs) * 0.5,
            &name,
            fs,
            [0.0, 0.0, 0.0, 1.0],
        );
        for (k, y) in right {
            let t = self.s(k, "");
            label(
                &mut self.hud,
                x1024(416.0),
                y1024(y),
                x1024(200.0),
                2,
                &t,
                [0.6, 0.6, 0.6, 1.0],
            );
        }
        match clicked {
            Some(0) => self.screen = Screen::Single,
            Some(1) => {
                self.screen = Screen::Career;
                self.sel = [0; 3];
                self.scroll = [0; 5];
            }
            Some(3) => self.screen = Screen::Quick,
            Some(4) => {
                self.screen = Screen::Tracks;
                self.sel = [0; 3];
                self.scroll = [0; 5];
            }
            Some(5) => std::process::exit(0),
            Some(6) => self.dogfight(),
            Some(7) => self.open_builder(),
            Some(8) => {
                self.assist = self.assist.next();
                self.assist.save();
            }
            Some(9) => self.open_controls(),
            Some(10) => self.screen = Screen::Setup,
            Some(11) => self.open_training(),
            Some(12) => self.open_credits(),
            Some(13) => self.open_pilots(),
            Some(14) => self.open_view_types(),
            Some(15) => self.open_net(),
            _ => {}
        }
    }

    /// Whether the original look's art is loaded.
    fn classic(&self) -> bool {
        self.hud.has_image("basic")
    }

    /// The background picture, stretched over the window (the wide one above 1.5:1).
    fn background(&mut self, w: f32, h: f32) {
        // Over the flight the dialogs stand on the frozen view (`GUIMission`).
        if self.in_flight {
            return;
        }
        let bg = if w / h > 1.5 && self.hud.has_image("bg_wide") {
            "bg_wide"
        } else {
            "bg"
        };
        self.hud
            .image(bg, [0.0, 0.0, 1024.0, 512.0], 0.0, 0.0, w, h, [1.0; 4]);
    }

    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        crate::gui::panel(&mut self.hud, x, y, w, h);
    }

    fn bevel(&mut self, kind: &str, x: f32, y: f32, w: f32, h: f32) {
        crate::gui::bevel(&mut self.hud, kind, x, y, w, h);
    }

    /// A closed drop-down (`GWindowComboControl`): the sunken field with the value and the
    /// arrow button of `buttons` (128,144, pressed 160,144). Returns the field's rectangle when
    /// it was clicked.
    fn combo(&mut self, slot: usize, x: f32, y: f32, w: f32, h: f32, value: &str) {
        self.bevel("combo_down", x, y, w, h);
        let b = h - 4.0;
        let (cx, cy) = self.cursor;
        let hover = cx >= x && cx <= x + w && cy >= y && cy <= y + h;
        let open = self.combo_open == Some(slot);
        self.hud.image(
            "buttons",
            [if open { 160.0 } else { 128.0 }, 144.0, 32.0, 32.0],
            x + w - b - 2.0,
            y + 2.0,
            x + w - 2.0,
            y + 2.0 + b,
            [1.0; 4],
        );
        let ty = y + (h - self.hud.line_height() * self.fs) * 0.5;
        self.hud
            .text_sized(x + 6.0, ty, value, self.fs, [0.0, 0.0, 0.0, 1.0]);
        if hover && self.clicked {
            self.combo_open = if open { None } else { Some(slot) };
            self.combo_first = None;
            self.clicked = false;
        }
    }

    /// The open list of a drop-down (`bevelComboUp`) under its field at `y` (`fh` high), or
    /// above it when the window has no room below; returns the item clicked. At most `max_rows`
    /// show; the wheel scrolls. Items not `enabled` are grey and can't be chosen. Drawn last,
    /// over everything else.
    #[allow(clippy::too_many_arguments)]
    fn combo_list(
        &mut self,
        x: f32,
        y: f32,
        fh: f32,
        w: f32,
        items: &[String],
        enabled: &[bool],
        selected: usize,
        click: bool,
        max_rows: usize,
        screen_h: f32,
    ) -> Option<usize> {
        let lh = self.hud.line_height() * self.fs + 2.0;
        let rows = items.len().min(max_rows);
        let h = lh * rows as f32 + 8.0;
        let top = if y + fh + h > screen_h && y - h >= 0.0 {
            y - h
        } else {
            y + fh
        };
        self.bevel("combo_up", x, top, w, h);
        let (cx, cy) = self.cursor;
        let last = items.len() - rows;
        let mut first = self
            .combo_first
            .unwrap_or_else(|| selected.saturating_sub(rows / 2))
            .min(last);
        let inside = cx >= x && cx <= x + w && cy >= top && cy <= top + h;
        if inside && self.wheel != 0.0 {
            first = (first as i64 - self.wheel.signum() as i64 * 3).clamp(0, last as i64) as usize;
        }
        self.combo_first = Some(first);
        let mut hit = None;
        for (r, k) in (first..first + rows).enumerate() {
            let ry = top + 4.0 + r as f32 * lh;
            let on = enabled.get(k).copied().unwrap_or(true);
            let hover = on && cx >= x && cx <= x + w && cy >= ry && cy < ry + lh;
            let c = if hover || k == selected {
                self.hud
                    .rect(x + 4.0, ry, x + w - 4.0, ry + lh, [0.0, 0.0, 0.0, 1.0]);
                [1.0; 4]
            } else if on {
                [0.0, 0.0, 0.0, 1.0]
            } else {
                [0.45, 0.45, 0.45, 1.0]
            };
            let mut text = items[k].clone();
            while self.hud.text_width(&text) * self.fs > w - 16.0 && text.chars().count() > 3 {
                text.pop();
            }
            self.hud.text_sized(x + 8.0, ry + 1.0, &text, self.fs, c);
            if hover && click {
                hit = Some(k);
            }
        }
        hit
    }

    /// `GUISingleSelect`: country and mission-type drop-downs, the mission table and the
    /// description, on the 1024×768 grid.
    fn draw_single_classic(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (x1024(80.0), y1024(64.0));
        self.panel(px, py, x1024(848.0), y1024(672.0));
        self.fs = (h / 768.0) * 0.62;
        // `M(2)`: two lines of the font.
        let m = 2.0 * self.hud.line_height() * self.fs;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        // A click while a list is open belongs to that list only.
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        for (x, y, wd, hg) in [(432.0, 546.0, 384.0, 0.0), (416.0, 32.0, 0.0, 608.0)] {
            let (x0, y0) = (px + x1024(x), py + y1024(y));
            let x1 = x0 + if wd > 0.0 { x1024(wd) } else { 2.0 };
            let y1 = y0 + if hg > 0.0 { y1024(hg) } else { 2.0 };
            self.hud
                .image("basic", [0.0, 0.0, 1.0, 1.0], x0, y0, x1, y1, gray);
        }
        let fs = self.fs;
        let lh = self.hud.line_height() * fs;
        for (x, y, k, d) in [
            (64.0, 40.0, "singleSelect.Country", "Country"),
            (64.0, 156.0, "singleSelect.MissType", "Mission Type"),
            (64.0, 264.0, "singleSelect.Miss", "Missions"),
            (464.0, 264.0, "singleSelect.Desc", "Description"),
            (104.0, 592.0, "singleSelect.MainMenu", "Main Menu"),
        ] {
            let t = self.s(k, d);
            self.hud.text_sized(
                px + x1024(x),
                py + y1024(y) + (y1024(32.0) - lh) * 0.5,
                &t,
                fs,
                gray,
            );
        }
        let brief = self.s("singleSelect.Brief", "Briefing");
        let tw = self.hud.text_width(&brief) * fs;
        self.hud.text_sized(
            px + x1024(528.0 + 216.0) - tw,
            py + y1024(592.0) + (y1024(48.0) - lh) * 0.5,
            &brief,
            fs,
            gray,
        );
        // Lamps: back (red) and on (green).
        let size = 48.0 * h / 768.0;
        let (cx, cy) = self.cursor;
        let lamp = |me: &mut Self, x: f32, y: f32, ty: f32| {
            let (bx, by) = (px + x1024(x) - size / 2.0, py + y1024(y) - size / 2.0);
            let hover = cx >= bx && cx <= bx + size && cy >= by && cy <= by + size;
            me.hud.image(
                "buttons2",
                [if hover { 48.0 } else { 0.0 }, ty, 48.0, 48.0],
                bx,
                by,
                bx + size,
                by + size,
                [1.0; 4],
            );
            hover && me.clicked
        };
        let back = lamp(self, 56.0, 616.0, 96.0);
        let next = lamp(self, 792.0, 616.0, 192.0);
        // The mission table and the description of the chosen mission.
        let countries: Vec<String> = self.single.iter().map(|g| g.name.clone()).collect();
        let dirs: Vec<String> = self
            .single
            .get(self.sel[0])
            .map(|c| c.items.iter().map(|g| g.name.clone()).collect())
            .unwrap_or_default();
        let missions: Vec<String> = self
            .single
            .get(self.sel[0])
            .and_then(|c| c.items.get(self.sel[1]))
            .map(|p| p.missions.iter().map(|m| m.name.clone()).collect())
            .unwrap_or_default();
        let (tx, ty, tw, th) = (
            px + x1024(48.0),
            py + y1024(304.0),
            x1024(336.0),
            y1024(256.0),
        );
        let rows = ((th - 6.0) / (lh + 4.0)) as usize;
        if let Some(i) = self.list(
            tx + 3.0,
            ty + 3.0,
            tw - 6.0,
            rows,
            &missions,
            self.sel[2],
            2,
        ) {
            self.sel[2] = i;
        }
        let mission = self
            .single
            .get(self.sel[0])
            .and_then(|c| c.items.get(self.sel[1]))
            .and_then(|p| p.missions.get(self.sel[2]))
            .map(|m| (m.path.clone(), m.short.clone(), m.briefing.clone()));
        let (dx, dy, dw, dh) = (
            px + x1024(448.0),
            py + y1024(312.0),
            x1024(354.0),
            y1024(212.0),
        );
        if let Some((_, short, _)) = &mission {
            let lines = self.wrap(short, dw / fs);
            let mut y = dy;
            for l in lines {
                if y + lh > dy + dh {
                    break;
                }
                self.hud.text_sized(dx, y, &l, fs, [0.0, 0.0, 0.0, 1.0]);
                y += lh;
            }
        }
        // The drop-downs, their lists over everything else.
        let fields = [
            (0usize, 80.0, countries.clone(), self.sel[0]),
            (1usize, 192.0, dirs.clone(), self.sel[1]),
        ];
        for (slot, y, items, sel) in &fields {
            let v = items.get(*sel).cloned().unwrap_or_default();
            self.combo(*slot, px + x1024(48.0), py + y1024(*y), x1024(336.0), m, &v);
        }
        if let Some(slot) = open {
            let (_, y, items, sel) = &fields[slot];
            if !items.is_empty() {
                let at = py + y1024(*y);
                match self.combo_list(
                    px + x1024(48.0),
                    at,
                    m,
                    x1024(336.0),
                    items,
                    &[],
                    *sel,
                    click,
                    14,
                    h,
                ) {
                    Some(i) => {
                        if slot == 0 {
                            self.sel = [i, 0, 0];
                        } else {
                            self.sel[1] = i;
                            self.sel[2] = 0;
                        }
                        self.scroll[2] = 0;
                        self.combo_open = None;
                    }
                    None if click => self.combo_open = None,
                    None => {}
                }
            }
        }
        if back {
            self.screen = Screen::Main;
        }
        if next {
            if let Some((path, _, text)) = mission {
                self.open_briefing(&path, text, false);
            }
        }
    }

    fn draw_single(&mut self, w: f32, h: f32) {
        let rows = ((h - 200.0) / (self.hud.line_height() + 4.0)) as usize;
        let countries: Vec<String> = self.single.iter().map(|g| g.name.clone()).collect();
        if let Some(i) = self.list(24.0, 80.0, 120.0, rows, &countries, self.sel[0], 0) {
            self.sel = [i, 0, 0];
            self.scroll[1] = 0;
            self.scroll[2] = 0;
        }
        let Some(c) = self.single.get(self.sel[0]) else {
            return;
        };
        let planes: Vec<String> = c.items.iter().map(|g| g.name.clone()).collect();
        if let Some(i) = self.list(156.0, 80.0, 260.0, rows, &planes, self.sel[1], 1) {
            self.sel[1] = i;
            self.sel[2] = 0;
            self.scroll[2] = 0;
        }
        let Some(p) = self.single[self.sel[0]].items.get(self.sel[1]) else {
            return;
        };
        let missions: Vec<String> = p.missions.iter().map(|m| m.name.clone()).collect();
        if let Some(i) = self.list(428.0, 80.0, 360.0, rows, &missions, self.sel[2], 2) {
            self.sel[2] = i;
        }
        let Some(m) = self.single[self.sel[0]].items[self.sel[1]]
            .missions
            .get(self.sel[2])
        else {
            return;
        };
        let (path, briefing) = (m.path.clone(), m.briefing.clone());
        let bx = 804.0;
        let lines = self.wrap(&briefing, (w - bx - 24.0).max(200.0));
        let mut y = 84.0;
        for l in lines.iter().take(rows + 2) {
            self.hud.text(bx, y, l, [0.9, 0.9, 0.82, 1.0]);
            y += self.hud.line_height();
        }
        let by = h - 80.0;
        if self.button(24.0, by, 200.0, &self.s("quick.BAC", "Back")) {
            self.screen = Screen::Main;
        }
        if self.button(w - 224.0, by, 200.0, &self.s("quick.FLY", "Fly")) {
            self.launch(&["--mission".into(), path]);
        }
    }

    /// The campaign group of a career's campaign directory.
    fn campaign_of(&self, dir: &str) -> Option<&Group> {
        self.campaigns
            .iter()
            .flat_map(|g| g.items.iter())
            .find(|c| c.missions.first().is_some_and(|m| m.path == dir))
    }

    /// The country directory of a career (`Missions/Campaign/<cc>`).
    fn career_country(dir: &str) -> String {
        dir.rsplit(['/', '\\']).nth(1).unwrap_or("").to_owned()
    }

    /// Rank names of a campaign country (`rank.properties`).
    fn rank_names(&self, country: &str) -> Vec<String> {
        let props = properties_file(
            &self
                .root
                .join("Missions/Campaign")
                .join(country)
                .join("rank"),
            &language(),
        );
        (0..7)
            .map(|i| {
                props
                    .get(&i.to_string())
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_else(|| format!("{i}"))
            })
            .collect()
    }

    /// Awards a career holds (`Campaign.awards(score)`), cached per best score.
    fn award_count(&mut self, c: &Career) -> usize {
        let key = career_key(&c.campaign);
        if let Some(&(sc, n)) = self.award_counts.get(&key) {
            if sc == c.score_award {
                return n;
            }
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let n = match (&self.fms, awards_class(&self.root.join(&c.campaign))) {
            (Some(f), Some(class)) => il2_data::Classes::new(&self.vfs, &f.keys)
                .awards(&class, c.score_award)
                .map_or(0, |(_, idx)| idx.len()),
            _ => 0,
        };
        self.award_counts.insert(key, (c.score_award, n));
        n
    }

    /// Flies the active career's next mission (a random one of the stage's alternatives).
    fn career_fly(&mut self) {
        let dir = self.career.campaign.clone();
        let stages = self
            .campaign_of(&dir)
            .map(|c| c.stages.clone())
            .unwrap_or_default();
        let Some(alts) = stages.get(self.career.stage) else {
            let _ = std::fs::remove_file(damage_path(&career_key(&dir)));
            self.status = "Campaign complete".into();
            return;
        };
        let pick = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis()) as usize)
            % alts.len().max(1);
        let mission = format!("{dir}/{}", alts[pick]);
        let props = properties_file(
            &self.root.join(mission.trim_end_matches(".mis")),
            &language(),
        );
        let text = props.get("Description").cloned().unwrap_or_default();
        self.open_briefing(&mission, text, true);
    }

    /// Shows the briefing of `mission` (as `--mission` takes it).
    fn open_briefing(&mut self, mission: &str, text: String, career: bool) {
        let mut b = crate::briefing::load(&self.vfs, &self.root, mission, text, career, MAP2D);
        // The player's side's part of the text.
        b.text = crate::briefing::army_text(&b.text, b.army);
        self.brief_extras(&mut b);
        if let Some(img) = &b.image {
            self.hud.blit_image("map2d", img);
            self.atlas_dirty = true;
        }
        self.brief = Some(b);
        self.scroll[2] = 0;
        self.combo_open = None;
        self.screen = Screen::Briefing;
    }

    /// The briefing map's place names, beacons and target names.
    fn brief_extras(&mut self, b: &mut crate::briefing::Brief) {
        let file = if Path::new(&b.mission).is_absolute() {
            PathBuf::from(&b.mission)
        } else {
            self.root.join(&b.mission)
        };
        let data = std::fs::read(file).unwrap_or_default();
        let m = il2_formats::mission::Mission::parse(&data);
        let mis = SectFile::parse(&data);
        let lang = language();
        if let Some((path, folder)) = crate::briefing::text_file(&self.vfs, &m.map) {
            let names = properties_vfs(&self.vfs, &format!("i18n/{folder}"), &lang);
            if let Ok(d) = self.vfs.read(&path) {
                b.names = crate::briefing::place_names(&d, &names);
            }
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let Some(fms) = self.fms.as_ref() else {
            return;
        };
        let classes = il2_data::Classes::new(&self.vfs, &fms.keys);
        let technics = self
            .vfs
            .read("com/maddox/il2/objects/technics.ini")
            .map(|d| SectFile::parse(&d))
            .unwrap_or_default();
        b.beacons = crate::beacons::for_army(
            &m,
            &technics,
            &crate::beacons::ids(&classes),
            b.army,
            Some(&classes),
        );
        // `nameTarget`: a column by its type's names, a flight by its class's short name.
        let tech = properties_vfs(&self.vfs, "i18n/technics", &lang);
        let t = |k: &str| tech.get(k).cloned().unwrap_or_else(|| k.to_owned());
        for tg in &mut b.targets {
            let Some(obj) = tg.object.clone() else {
                continue;
            };
            let chief = mis.section_ci("Chiefs").and_then(|s| {
                s.entries
                    .iter()
                    .find(|(k, _)| k.trim() == obj)
                    .map(|(_, v)| v.clone())
            });
            tg.name = if let Some(v) = chief {
                v.split_whitespace()
                    .next()
                    .and_then(|c| c.split_once('.'))
                    .map(|(a, b)| format!("{} {}", t(a), t(b)))
            } else {
                mis.section_ci(&obj)
                    .and_then(|s| s.get_ci("Class"))
                    .map(|c| format!("com.maddox.il2.objects.{}", c.trim()))
                    .and_then(|c| {
                        match classes.class_properties(&c).get("iconFar_shortClassName") {
                            Some(il2_data::anim::Value::Str(s)) => Some(s.clone()),
                            _ => None,
                        }
                    })
            };
        }
    }

    /// Reads a finished flight's report for the debriefing (`GUISingleStat`).
    fn read_debrief(&self, report: &str, mission: &str, career: bool) -> Debrief {
        let mut d = Debrief {
            career,
            ..Default::default()
        };
        for l in report.lines() {
            let mut f = l.split_whitespace();
            match f.next() {
                Some("score") => d.score = f.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                Some("friendly") => d.friendly = f.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                Some("airkill") => {
                    let b = f.next().unwrap_or("-").to_owned();
                    let n = f.next().and_then(|v| v.parse().ok()).unwrap_or(1.0);
                    d.air.push((b, n));
                }
                Some("groundkill") => {
                    if let Some(t) = f.next().and_then(|v| v.parse().ok()) {
                        d.ground.push(t)
                    }
                }
                _ => {}
            }
        }
        // The player's country: the player wing's regiment (`Scores.playerArmy`).
        let file = if Path::new(mission).is_absolute() {
            PathBuf::from(mission)
        } else {
            self.root.join(mission)
        };
        let m = il2_formats::mission::Mission::parse(&std::fs::read(file).unwrap_or_default());
        d.country = m
            .player_wing
            .as_ref()
            .and_then(|w| {
                il2_data::markings::Regiment::load(&self.vfs, &w[..w.len().saturating_sub(2)])
            })
            .map(|r| r.country)
            .unwrap_or_default();
        d
    }

    /// `GUISingleStat`: the kill marks, score and friendly kills of the flight just flown.
    fn draw_stats(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (x1024(144.0), y1024(32.0));
        self.panel(px, py, x1024(736.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let Some(d) = self.debrief.take() else {
            self.screen = Screen::Main;
            return;
        };
        self.sep1024(px, py, w, h, [32.0, 512.0, 672.0, 2.0]);
        self.sep1024(px, py, w, h, [416.0, 529.0, 2.0, 176.0]);
        let total: f64 = d.air.iter().map(|a| a.1).sum();
        let air_t = format!(
            "{} {}",
            self.s("singleStat.airKills", "Enemy aircraft kills:"),
            kill_string(total)
        );
        self.label(
            px + x1024(48.0),
            py + y1024(32.0),
            x1024(640.0),
            y1024(32.0),
            1,
            &air_t,
            gray,
        );
        let gr_t = format!(
            "{} {}",
            self.s("singleStat.groundKills", "Enemy ground kills:"),
            d.ground.len()
        );
        self.label(
            px + x1024(48.0),
            py + y1024(176.0),
            x1024(640.0),
            y1024(32.0),
            1,
            &gr_t,
            gray,
        );
        let rows = [
            ("singleStat.score", "Score:", d.score.to_string(), 352.0),
            (
                "singleStat.friendKills",
                "Friendly kills:",
                d.friendly.to_string(),
                400.0,
            ),
            ("singleStat.diff", "Difficulty:", String::new(), 448.0),
        ];
        for (k, def, v, y) in rows {
            let t = self.s(k, def);
            self.label(
                px + x1024(32.0),
                py + y1024(y),
                x1024(352.0),
                y1024(32.0),
                2,
                &t,
                gray,
            );
            self.label(
                px + x1024(400.0),
                py + y1024(y),
                x1024(300.0),
                y1024(32.0),
                0,
                &v,
                gray,
            );
        }
        // The kill boxes: marks from 16,16, 8 apart, ten to a row.
        let gs = h / 768.0;
        for (by, marks, mh) in [
            (80.0, air_marks(&d.country, &d.air), 48.0),
            (224.0, ground_marks(&d.ground), 32.0),
        ] {
            let (bx, byy, bw, bh) = (px + x1024(32.0), py + y1024(by), x1024(672.0), y1024(80.0));
            self.bevel("combo_down", bx, byy, bw, bh);
            for (i, (tex, sx, sy)) in marks.into_iter().enumerate() {
                let (col, row) = (i % 10, i / 10);
                let x = bx + x1024(16.0 + col as f32 * 56.0);
                let y = byy + y1024(16.0 + row as f32 * (mh + 16.0));
                if y + mh * gs > byy + bh {
                    break;
                }
                self.hud.image(
                    tex,
                    [sx, sy, 48.0, mh],
                    x,
                    y,
                    x + 48.0 * gs,
                    y + mh * gs,
                    [1.0; 4],
                );
            }
        }
        // The pilot picture and the lamps.
        let (sx0, sy0) = (px + x1024(48.0), py + y1024(560.0));
        self.hud.image(
            "static",
            [0.0, 112.0, 64.0, 80.0],
            sx0,
            sy0,
            sx0 + x1024(64.0),
            sy0 + y1024(80.0),
            [1.0; 4],
        );
        let size = 48.0 * gs;
        let done_t = self.s("singleStat.Done", "Done");
        let refly_t = self.s("singleStat.Refly", "Refly");
        self.label(
            px + x1024(496.0),
            py + y1024(592.0),
            x1024(208.0),
            y1024(48.0),
            0,
            &done_t,
            gray,
        );
        self.label(
            px + x1024(496.0),
            py + y1024(656.0),
            x1024(208.0),
            y1024(48.0),
            0,
            &refly_t,
            gray,
        );
        let done = self.lamp(px + x1024(456.0), py + y1024(617.0), size, 192.0, true);
        let refly = self.lamp(
            px + x1024(456.0),
            py + y1024(680.0),
            size,
            48.0,
            self.brief.is_some() && !d.quick,
        );
        let career = d.career;
        let d_quick = d.quick;
        self.debrief = Some(d);
        if done {
            self.debrief = None;
            let dgen = self.brief.as_ref().is_some_and(|b| b.dgen);
            self.screen = if d_quick {
                Screen::Quick
            } else if dgen {
                Screen::Dynamic
            } else if career {
                Screen::Career
            } else {
                Screen::Single
            };
        } else if refly && self.brief.is_some() && !d_quick {
            self.debrief = None;
            self.screen = Screen::Briefing;
        }
    }

    /// `GUIBriefing`: the map with the player's route and the objectives, and the description.
    fn draw_briefing(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let Some(mut b) = self.brief.take() else {
            self.screen = Screen::Main;
            return;
        };
        for r in [
            [32.0, 624.0, 924.0, 2.5],
            [457.0, 686.0, 30.0, 2.0],
            [537.0, 686.0, 30.0, 2.0],
            [457.0, 640.0, 1.0, 47.0],
            [567.0, 640.0, 1.0, 47.0],
        ] {
            self.sep1024(px, py, w, h, r);
        }
        let dgen = b.dgen;
        let net = b.net;
        let host = net && self.net_host.is_some();
        let (k0, d0, k1, d1) = if dgen {
            ("brief.MainMenu", "Main Menu", "brief.Roster", "Roster")
        } else if host {
            (
                "brief.MainMenu",
                "Main Menu",
                "brief.Difficulty",
                "Difficulty",
            )
        } else if net {
            (
                "brief.Disconnect",
                "Disconnect",
                "brief.Difficulty",
                "Difficulty",
            )
        } else {
            ("brief.Back", "Back", "brief.Difficulty", "Difficulty")
        };
        let dogfight = net && self.net_df.is_some();
        let (x0, w0, k3, d3) = if dogfight {
            (5.0, 160.0, "brief.Arming", "Arming")
        } else if host {
            (15.0, 140.0, "brief.Aircraft", "Aircraft")
        } else if net {
            (5.0, 160.0, "brief.Aircraft", "Aircraft")
        } else {
            (0.0, 170.0, "brief.Arming", "Arming")
        };
        for (x, wd, k, d) in [
            (x0, w0, k0, d0),
            (194.0, 208.0, k1, d1),
            (427.0, 170.0, "brief.Fly", "Fly"),
            (680.0, 176.0, k3, d3),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(x),
                py + y1024(633.0),
                x1024(wd),
                y1024(48.0),
                1,
                &t,
                gray,
            );
        }
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(85.0), py + y1024(689.0), size, 96.0, true);
        // A co-op client's Difficulty shows the server's settings, which OpenIL2's lobby does not
        // carry: dark. The host sets its own.
        let second = self.lamp(
            px + x1024(298.0),
            py + y1024(689.0),
            size,
            48.0,
            !net || host,
        );
        let fly = self.lamp(px + x1024(512.0), py + y1024(689.0), size, 192.0, true);
        let arming = self.lamp(px + x1024(768.0), py + y1024(689.0), size, 48.0, true);
        // The map.
        let (mx, my, mw, mh) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(528.0),
            y1024(560.0),
        );
        self.bevel("combo_down", mx, my, mw, mh);
        let r = [mx + 3.0, my + 3.0, mx + mw - 3.0, my + mh - 3.0];
        self.hud
            .rect(r[0], r[1], r[2], r[3], [0.12, 0.16, 0.2, 1.0]);
        let (bw, bh) = ((r[2] - r[0]) as f64, (r[3] - r[1]) as f64);
        let (cx, cy) = self.cursor;
        let inside = cx >= r[0] && cx <= r[2] && cy >= r[1] && cy <= r[3];
        // The view: centre and the world width shown across the box.
        let (mut vx, mut vy, mut span) = b.view;
        let max_span = b.world.0.max(b.world.1) * 1.2;
        if inside && self.wheel != 0.0 {
            span = (span * 0.8f64.powf(self.wheel as f64)).clamp(2_000.0, max_span);
        }
        let mpp = span / bw;
        if inside && self.held {
            vx -= (cx - self.last_cursor.0) as f64 * mpp;
            vy += (cy - self.last_cursor.1) as f64 * mpp;
        }
        vx = vx.clamp(0.0, b.world.0);
        vy = vy.clamp(0.0, b.world.1);
        b.view = (vx, vy, span);
        let to_screen = |x: f64, y: f64| -> [f32; 2] {
            [
                (r[0] as f64 + bw / 2.0 + (x - vx) / mpp) as f32,
                (r[1] as f64 + bh / 2.0 - (y - vy) / mpp) as f32,
            ]
        };
        if b.map_px.0 > 0 {
            // The visible part of the world, as map texels and screen pixels.
            let wx0 = (vx - bw / 2.0 * mpp).max(0.0);
            let wx1 = (vx + bw / 2.0 * mpp).min(b.world.0);
            let wy0 = (vy - bh / 2.0 * mpp).max(0.0);
            let wy1 = (vy + bh / 2.0 * mpp).min(b.world.1);
            if wx0 < wx1 && wy0 < wy1 {
                let (tw, th) = (b.map_px.0 as f64 / b.world.0, b.map_px.1 as f64 / b.world.1);
                let src = [
                    (wx0 * tw) as f32,
                    ((b.world.1 - wy1) * th) as f32,
                    ((wx1 - wx0) * tw) as f32,
                    ((wy1 - wy0) * th) as f32,
                ];
                let a = to_screen(wx0, wy1);
                let c = to_screen(wx1, wy0);
                self.hud
                    .image("map2d", src, a[0], a[1], c[0], c[1], [1.0; 4]);
            }
        }
        // The scale as the original's camera has it (pixels per metre at 1024 wide) and its zoom
        // step (`curScale`, 0 nearest of 0.064, 0.032 … 0.00025).
        let ws = (1.0 / mpp) * 1024.0 / w as f64;
        let cur_scale = (0.064 / ws).log2().round().clamp(0.0, 8.0);
        // Place names (`Land2DText`): level 0 far (below 0.01), 2 near (above 0.05).
        let level = if ws < 0.01 {
            0
        } else if ws > 0.05 {
            2
        } else {
            1
        };
        let in_box = |p: [f32; 2]| p[0] >= r[0] && p[0] <= r[2] && p[1] >= r[1] && p[1] <= r[3];
        for n in &b.names {
            if n.levels & (1 << level) == 0 {
                continue;
            }
            let q = to_screen(n.x, n.y);
            let fs = self.fs * [0.8, 1.0, 1.25][n.font as usize];
            let tw = self.hud.text_width(&n.text) * fs;
            let th = self.hud.line_height() * fs;
            let x = q[0] - [0.0, tw / 2.0, tw][n.align as usize];
            if x < r[0] || x + tw > r[2] || q[1] - th < r[1] || q[1] > r[3] {
                continue;
            }
            let c = crate::briefing::TEXT_COLORS[n.color as usize];
            let col = [
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            ];
            self.hud.text_sized(x, q[1] - th, &n.text, fs, col);
        }
        // The grid, then the front line.
        crate::pad::grid(
            &mut self.hud,
            (vx, vy),
            1.0 / mpp,
            [r[0] as f64, r[1] as f64, bw, bh],
            r,
            (h / 768.0 * 0.5) as f32,
        );
        crate::pad::front_tiles(
            &mut self.hud,
            &b.front,
            (vx, vy),
            1.0 / mpp,
            [r[0] as f64, r[1] as f64, bw, bh],
            r,
        );
        // The route: black lines, yellow waypoint icons, the last one numbered.
        let pts: Vec<[f32; 2]> = b.path.iter().map(|p| to_screen(p.x, p.y)).collect();
        for s2 in pts.windows(2) {
            if let Some((a, c)) = crate::briefing::clip(s2[0], s2[1], r) {
                self.hud.line(a, c, 2.0, [0.0, 0.0, 0.0, 1.0]);
            }
        }
        let isz = 24.0 * h / 768.0;
        let yellow = [1.0, 1.0, 0.0, 1.0];
        let mut icons: Vec<(usize, [f32; 2])> =
            b.path.iter().zip(&pts).map(|(p, q)| (p.icon, *q)).collect();
        icons.extend(b.targets.iter().map(|t| (t.icon, to_screen(t.x, t.y))));
        for (icon, q) in icons {
            if in_box(q) {
                let name = format!("i_{}", crate::briefing::ICONS[icon]);
                let hs = isz / 2.0;
                self.hud.image(
                    &name,
                    [0.0, 0.0, 1e4, 1e4],
                    q[0] - hs,
                    q[1] - hs,
                    q[0] + hs,
                    q[1] + hs,
                    yellow,
                );
            }
        }
        if let Some(q) = pts.last().filter(|q| in_box(**q)) {
            let t = format!("{}.", pts.len());
            let lh = self.hud.line_height() * self.fs;
            self.hud.text_sized(
                q[0] + isz / 2.0 + 2.0,
                q[1] - isz / 2.0 - lh,
                &t,
                self.fs,
                [0.0, 0.0, 0.0, 1.0],
            );
        }
        // Each leg's number beside its waypoint, placed by the leg's course and the last one's;
        // zoomed in (`curScale` below 2) also the height, course and length of legs of 0.5 km
        // or more (`drawPlayerPath`).
        let black = [0.0, 0.0, 0.0, 1.0];
        let lh = self.hud.line_height() * self.fs;
        let mut last = 0.0f64;
        let k = 1.0 - cur_scale / 7.0;
        for i in 0..b.path.len().saturating_sub(1) {
            let (p, n) = (&b.path[i], &b.path[i + 1]);
            let (dx, dy) = (p.x - n.x, p.y - n.y);
            let course = ((dx.atan2(dy).to_degrees() + 180.0).rem_euclid(360.0)).round() % 360.0;
            // Offsets up the screen are positive, as in the original's GL coordinates.
            let (mut ox, mut oy) = match course {
                c if c < 90.0 && (270.0..=360.0).contains(&last) => (-35.0, 40.0),
                c if c < 90.0 => (15.0, -40.0),
                c if c < 180.0 && (180.0..270.0).contains(&last) => (-35.0, -15.0),
                c if c < 180.0 => (15.0, 40.0),
                c if c < 270.0 && (90.0..180.0).contains(&last) => (15.0, 40.0),
                c if c < 270.0 => (-35.0, 40.0),
                _ if (0.0..90.0).contains(&last) => (15.0, -40.0),
                _ => (-35.0, -40.0),
            };
            ox *= k;
            oy *= k;
            if cur_scale >= 3.0 {
                if ox < 0.0 {
                    ox /= 2.0;
                }
                if oy > 0.0 {
                    oy /= 2.0;
                }
            }
            last = course;
            let q = pts[i];
            if !in_box(q) {
                continue;
            }
            let (tx, ty) = (q[0] + ox as f32, q[1] - oy as f32);
            let put = |row: f32, t: &str, hud: &mut crate::hud::Hud| {
                let y = ty + row * 12.0 * h / 768.0 - lh;
                if tx >= r[0] && y >= r[1] && tx <= r[2] && y + lh <= r[3] {
                    hud.text_sized(tx, y, t, self.fs, black);
                }
            };
            put(0.0, &format!("{}.", i + 1), &mut self.hud);
            let km = (dx * dx + dy * dy).sqrt() / 1000.0;
            if cur_scale < 2.0 && km >= 0.5 {
                put(1.0, &format!("{}m", p.z as i64), &mut self.hud);
                put(2.0, &format!("{}°", course as i64), &mut self.hud);
                put(
                    3.0,
                    &format!("{:.1} km", (km * 10.0).trunc() / 10.0),
                    &mut self.hud,
                );
            }
        }
        // Radio beacons with Realistic Navigation Instruments, in the player's side's colour,
        // their identifiers once zoomed in past 0.02 (`drawBeacons`).
        if self
            .difficulty
            .has(crate::difficulty::Flag::RealisticNavInstruments)
        {
            let side = match b.army {
                1 => [1.0, 0.0, 0.0, 1.0],
                2 => [0.0, 0.0, 1.0, 1.0],
                _ => [1.0; 4],
            };
            for bc in &b.beacons {
                let q = to_screen(bc.x, bc.y);
                if !in_box(q) {
                    continue;
                }
                self.hud
                    .icon(&format!("i_{}", bc.icon), q[0], q[1], isz, side);
                if ws > 0.02 {
                    self.hud
                        .text_sized(q[0] + 20.0, q[1] + 15.0 - lh, &bc.id, self.fs, side);
                }
            }
        }
        // A dogfight's born places (`drawBornPlaces`): `born` in the side's colour, the one
        // picked marked with `player`; a click on one of a side picks it (`findBornPlace`:
        // within √2 × half the icon).
        if let Some(df) = self.net_df.as_ref().filter(|_| b.net) {
            let (born, sel) = (df.born.clone(), df.sel);
            let mut pick = None;
            for (i, p) in born.iter().enumerate() {
                let q = to_screen(p.x, p.y);
                if !in_box(q) {
                    continue;
                }
                let col = crate::briefing::army_color(p.army);
                self.hud.icon("i_born", q[0], q[1], isz, col);
                if sel == Some(i) {
                    self.hud.icon("i_player", q[0], q[1], isz, col);
                }
                let d2 = (cx - q[0]).powi(2) + (cy - q[1]).powi(2);
                if self.clicked && p.army != 0 && d2 < 2.0 * (isz / 2.0).powi(2) {
                    pick = Some(i);
                }
            }
            if let Some(i) = pick {
                let army = born[i].army;
                if let Some(df) = self.net_df.as_mut() {
                    df.sel = Some(i);
                    b.text = crate::briefing::army_text(&df.raw, army);
                }
                b.army = army;
            }
        }
        // The objective under the mouse: a tooltip with primary or secondary, its kind and what
        // it names (`drawTargets`), above the icon, kept in the map.
        // The square labels (`SquareLabels`), over everything but the tooltip.
        {
            let sfs = (h / 768.0 * 0.5) as f32;
            let th = self.hud.line_height() * sfs;
            let hud = &self.hud;
            let width = |t: &str| hud.text_width(t) * sfs;
            let (cols, rows) = crate::pad::square_labels(
                (vx - bw / 2.0 * mpp, vy - bh / 2.0 * mpp),
                1.0 / mpp,
                (bw, bh),
                b.squares.0,
                b.squares.1,
                &width,
                th,
            );
            let grey = [0.75, 0.75, 0.75, 1.0];
            let black = [0.0, 0.0, 0.0, 1.0];
            for (t, x) in cols {
                let tw = self.hud.text_width(&t) * sfs;
                let x = r[0] + x;
                if x + tw < r[0] || x - tw > r[2] {
                    continue;
                }
                let (bx0, bx1) = ((x - tw).max(r[0]), (x + tw).min(r[2]));
                self.hud.rect(bx0, r[1], bx1, r[1] + th, grey);
                self.hud.text_sized(x - tw / 2.0, r[1], &t, sfs, black);
            }
            for (t, y) in rows {
                let tw = self.hud.text_width(&t) * sfs;
                let y = r[3] - y;
                if y + th < r[1] || y - th > r[3] {
                    continue;
                }
                let x = r[2] - 2.0 - tw;
                let (by0, by1) = ((y - th / 2.0).max(r[1]), (y + th / 2.0).min(r[3]));
                self.hud
                    .rect(x - tw / 2.0, by0, (x + 1.5 * tw).min(r[2]), by1, grey);
                self.hud.text_sized(x, y - th / 2.0, &t, sfs, black);
            }
        }
        let hover = b.targets.iter().enumerate().rev().find_map(|(i, t)| {
            let q = to_screen(t.x, t.y);
            (in_box(q) && (cx - q[0]).abs() <= isz / 2.0 && (cy - q[1]).abs() <= isz / 2.0)
                .then_some((i, q))
        });
        if let Some((i, q)) = hover {
            let t = &b.targets[i];
            let kinds = [
                ("brief.Destroy", "Destroy"),
                ("brief.DestroyGround", "Destroy Ground"),
                ("brief.DestroyBridge", "Destroy Bridge"),
                ("brief.Inspect", "Inspect"),
                ("brief.Escort", "Escort"),
                ("brief.Defence", "Defend"),
                ("brief.DefenceGround", "Defend Ground"),
                ("brief.DefenceBridge", "Defend Bridge"),
            ];
            let mut lines = vec![if t.primary {
                self.s("brief.Primary", "Primary")
            } else {
                self.s("brief.Secondary", "Secondary")
            }];
            if let Some((k, d)) = kinds.get(t.kind as usize) {
                lines.push(self.s(k, d));
            }
            if let Some(n) = &t.name {
                lines.push(n.clone());
            }
            let pad = 3.0;
            let tw = lines
                .iter()
                .map(|l| self.hud.text_width(l) * self.fs)
                .fold(0.0f32, f32::max)
                + 2.0 * pad;
            let th = lh * lines.len() as f32 + 2.0 * pad;
            let x = (q[0] - tw / 2.0).min(r[2] - tw).max(r[0]);
            let y = (q[1] - isz / 2.0 - th).max(r[1]).min(r[3] - th);
            self.hud.rect(x, y, x + tw, y + th, [1.0, 1.0, 0.5, 0.81]);
            for (k, l) in lines.iter().enumerate() {
                self.hud
                    .text_sized(x + pad, y + pad + k as f32 * lh, l, self.fs, black);
            }
        }
        // The description: black text in a sunken box; the wheel scrolls it.
        let (dx, dy, dw, dh) = (
            px + x1024(592.0),
            py + y1024(32.0),
            x1024(400.0),
            y1024(560.0),
        );
        self.bevel("combo_down", dx, dy, dw, dh);
        let lh = self.hud.line_height() * self.fs;
        let lines = self.wrap(&b.text, (dw - 14.0) / self.fs);
        let rows = ((dh - 10.0) / lh) as usize;
        let over_text = cx >= dx && cx <= dx + dw && cy >= dy && cy <= dy + dh;
        if over_text && self.wheel != 0.0 {
            let s2 = self.scroll[2] as i64 - self.wheel.signum() as i64 * 3;
            self.scroll[2] = s2.clamp(0, lines.len().saturating_sub(rows) as i64) as usize;
        }
        let mut y = dy + 5.0;
        for l in lines.iter().skip(self.scroll[2]).take(rows) {
            self.hud
                .text_sized(dx + 6.0, y, l, self.fs, [0.0, 0.0, 0.0, 1.0]);
            y += lh;
        }
        let (career, mission) = (
            b.career,
            b.armed
                .as_ref()
                .map_or(b.mission.clone(), |p| p.display().to_string()),
        );
        self.brief = Some(b);
        if dogfight {
            // `GUINetClientDBrief`: Disconnect; Arming (state 2) for the born place picked; Fly
            // once one is picked and its aircraft chosen (else Arming).
            let (sel, chosen) = self.net_df.as_ref().map_or((None, false), |d| {
                (d.sel, d.air.as_ref().is_some_and(|a| Some(a.0) == d.sel))
            });
            if back || self.keys.contains(&KeyCode::Escape) {
                self.net_df = None;
                self.brief = None;
                self.screen = Screen::NetJoin;
            } else if (arming || fly) && sel.is_none() {
                self.status = self.s("brief.BornPlaceSelect", "Select a home base");
            } else if arming || (fly && !chosen) {
                self.open_arming_df();
            } else if fly {
                self.net_join_go(None);
            }
            return;
        }
        if net {
            // `GUINetClientCBrief`: Disconnect, Aircraft (the lobby), Fly with the place picked
            // (else the lobby). The host's (`GUINetServerCBrief`): Main Menu back to Create,
            // and its own Difficulty.
            let picked = self.net_lobby.as_ref().and_then(|l| {
                let p = &l.places.as_ref()?.get(l.sel?)?.place;
                Some((p.wing.clone(), p.slot))
            });
            if host {
                if back || self.keys.contains(&KeyCode::Escape) {
                    self.net_host = None;
                    self.net_lobby = None;
                    self.brief = None;
                    self.screen = Screen::NetServer;
                } else if second {
                    self.open_difficulty(Screen::Briefing);
                } else if arming || (fly && picked.is_none()) {
                    self.screen = Screen::NetLobby;
                } else if let (true, Some(p)) = (fly, picked) {
                    self.net_host_go(p);
                }
                return;
            }
            if back || self.keys.contains(&KeyCode::Escape) {
                self.net_lobby = None;
                self.brief = None;
                self.screen = Screen::NetJoin;
            } else if arming || (fly && picked.is_none()) {
                self.screen = Screen::NetLobby;
            } else if fly {
                self.net_join_go(picked);
            }
            return;
        }
        if arming {
            self.open_arming(Screen::Briefing);
        }
        if back {
            self.screen = if dgen {
                Screen::Dynamic
            } else if career {
                Screen::Career
            } else {
                Screen::Single
            };
        }
        if second && dgen {
            self.screen = Screen::Roster;
        } else if second {
            self.open_difficulty(Screen::Briefing);
        }
        if fly {
            let mut args = vec!["--mission".into(), mission.clone()];
            if let Some(key) = self.damage_key(dgen, career) {
                let saved = damage_path(&key);
                let map = |text: &str| {
                    text.lines()
                        .skip_while(|l| !l.trim().eq_ignore_ascii_case("[MAIN]"))
                        .find_map(|l| l.trim().strip_prefix("MAP "))
                        .map(|m| m.trim().to_owned())
                };
                let saved_map = std::fs::read_to_string(&saved).ok().and_then(|t| map(&t));
                if saved_map.is_some() && saved_map == Some(self.mission_map(&mission)) {
                    args.push("--statics".into());
                    args.push(saved.to_string_lossy().into_owned());
                }
            }
            self.launch_with(&args, career);
        }
    }

    /// The key a campaign's saved damage is kept under: `dgen` for the dynamic campaign, the
    /// career's for a campaign; `None` for single missions.
    fn damage_key(&self, dgen: bool, career: bool) -> Option<String> {
        if dgen {
            Some("dgen".into())
        } else if career && !self.career.campaign.is_empty() {
            Some(career_key(&self.career.campaign))
        } else {
            None
        }
    }

    /// The map of `mission` (as `--mission` takes it).
    fn mission_map(&self, mission: &str) -> String {
        let file = if Path::new(mission).is_absolute() {
            PathBuf::from(mission)
        } else {
            self.root.join(mission)
        };
        il2_formats::mission::Mission::parse(&std::fs::read(file).unwrap_or_default()).map
    }

    fn sep1024(&mut self, px: f32, py: f32, w: f32, h: f32, r: [f32; 4]) {
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let (x0, y0) = (px + r[0] * w / 1024.0, py + r[1] * h / 768.0);
        let x1 = x0 + if r[2] > 3.0 { r[2] * w / 1024.0 } else { r[2] };
        let y1 = y0 + if r[3] > 3.0 { r[3] * h / 768.0 } else { r[3] };
        self.hud
            .image("basic", [0.0, 0.0, 1.0, 1.0], x0, y0, x1, y1, gray);
    }

    /// `GUICampaigns`: the saved careers.
    fn draw_careers(&mut self, w: f32, h: f32) {
        if self.careers.is_empty() {
            self.screen = Screen::CareerNew;
            self.draw_career_new(w, h);
            return;
        }
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        self.sel[0] = self.sel[0].min(self.careers.len() - 1);
        let dgen = false;
        let stat = if dgen {
            self.s("camps.Roster", "Roster")
        } else {
            self.s("camps.Statistics", "Statistics")
        };
        for (x, y, wd, al, t) in [
            (80.0, 544.0, 336.0, 2u8, stat),
            (
                728.0,
                544.0,
                200.0,
                2,
                self.s("camps.View_Difficulty", "View Difficulty"),
            ),
            (96.0, 658.0, 128.0, 0, self.s("camps.Back", "Back")),
            (256.0, 658.0, 160.0, 2, self.s("camps.Delete", "Delete")),
            (496.0, 658.0, 160.0, 2, self.s("camps.New", "New")),
            (766.0, 658.0, 160.0, 2, self.s("camps.Load", "Load")),
        ] {
            self.label(
                px + x1024(x),
                py + y1024(y),
                x1024(wd),
                y1024(48.0),
                al,
                &t,
                gray,
            );
        }
        self.sep1024(px, py, w, h, [32.0, 624.0, 960.0, 2.0]);
        let size = 48.0 * h / 768.0;
        let stats = self.lamp(px + x1024(456.0), py + y1024(568.0), size, 48.0, true);
        self.lamp(px + x1024(968.0), py + y1024(568.0), size, 48.0, false);
        let back = self.lamp(px + x1024(56.0), py + y1024(682.0), size, 96.0, true);
        let del = self.lamp(px + x1024(456.0), py + y1024(682.0), size, 48.0, true);
        let new = self.lamp(px + x1024(696.0), py + y1024(682.0), size, 48.0, true);
        let load = self.lamp(px + x1024(968.0), py + y1024(682.0), size, 192.0, true);
        // The table: Career (icon and name), Rank, Awards, Completed, Difficulty.
        let (tx, ty, tw, th) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(960.0),
            y1024(480.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let lh = self.hud.line_height() * self.fs;
        let rh = lh + 8.0;
        let cols = [11.0, 6.0, 5.0, 5.0, 6.0];
        let total: f32 = cols.iter().sum();
        let inner = tw - 8.0;
        let mut cx = vec![tx + 4.0];
        for c in &cols {
            let last = *cx.last().unwrap();
            cx.push(last + inner * c / total);
        }
        let heads = [
            self.s("camps.Career", "Career"),
            self.s("camps.Rank", "Rank"),
            self.s("camps.Awards", "Awards"),
            self.s("camps.Completed", "Completed"),
            self.s("camps.Difficulty", "Difficulty"),
        ];
        let hy = ty + 3.0;
        for (k, t) in heads.iter().enumerate() {
            self.bevel("button_up", cx[k], hy, cx[k + 1] - cx[k], rh);
            self.label(
                cx[k] + 4.0,
                hy,
                cx[k + 1] - cx[k] - 8.0,
                rh,
                0,
                t,
                [0.0, 0.0, 0.0, 1.0],
            );
        }
        let (mx, my) = self.cursor;
        let careers = self.careers.clone();
        for (r, c) in careers.iter().enumerate() {
            let ry = hy + rh * (r + 1) as f32;
            if ry + rh > ty + th {
                break;
            }
            let chosen = r == self.sel[0];
            if chosen {
                self.hud
                    .rect(tx + 4.0, ry, tx + tw - 4.0, ry + rh, [0.0, 0.0, 0.0, 1.0]);
            }
            let color = if chosen {
                [1.0; 4]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            let country = Self::career_country(&c.campaign);
            let icon = format!("icon_{}", country.to_ascii_lowercase());
            self.hud.image(
                &icon,
                [0.0, 0.0, 64.0, 64.0],
                cx[0],
                ry,
                cx[0] + rh,
                ry + rh,
                [1.0; 4],
            );
            let name = self
                .campaign_of(&c.campaign)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| c.campaign.clone());
            let rank = self
                .rank_names(&country)
                .get(c.rank as usize)
                .cloned()
                .unwrap_or_default();
            let awards = self.award_count(c).to_string();
            let stages = self.campaign_of(&c.campaign).map_or(0, |g| g.stages.len());
            let done = if c.stage >= stages {
                "100%".to_owned()
            } else {
                c.won.to_string()
            };
            let cells = [
                (name, 0u8, cx[0] + 1.5 * rh),
                (rank, 0, cx[1] + 4.0),
                (awards, 1, cx[2]),
                (done, 1, cx[3]),
                (String::new(), 0, cx[4] + 4.0),
            ];
            for (k, (t, al, x)) in cells.iter().enumerate() {
                self.label(*x, ry, cx[k + 1] - x - 4.0, rh, *al, t, color);
            }
            if self.clicked && mx >= tx && mx <= tx + tw && my >= ry && my < ry + rh {
                self.sel[0] = r;
                self.confirm = None;
            }
        }
        let chosen = careers.get(self.sel[0]).cloned();
        if back {
            self.screen = Screen::Main;
            self.confirm = None;
        }
        if new {
            self.screen = Screen::CareerNew;
            self.confirm = None;
        }
        if stats {
            self.screen = Screen::CareerStats;
        }
        if let (true, Some(c)) = (del, &chosen) {
            let key = career_key(&c.campaign);
            if self.confirm.as_deref() == Some(key.as_str()) {
                let _ = std::fs::remove_file(careers_dir().join(format!("{key}.ini")));
                self.careers = load_careers();
                self.confirm = None;
                self.status.clear();
            } else {
                self.status = format!("{}: press Delete again to delete this career", key);
                self.confirm = Some(key);
            }
        }
        if let (true, Some(c)) = (load, chosen) {
            self.career = c;
            self.career_fly();
        }
    }

    /// `DGen/<file>` (any letter case): one regiment per line, those `regiments.ini` has, with
    /// their short names (`i18n/regShort`).
    fn dgen_squadrons(&self, file: &str) -> Vec<(String, String)> {
        let Some(dir) = std::fs::read_dir(&self.root).ok().and_then(|r| {
            r.flatten()
                .find(|e| e.file_name().eq_ignore_ascii_case("dgen") && e.path().is_dir())
                .map(|e| e.path())
        }) else {
            return Vec::new();
        };
        let Some(path) = std::fs::read_dir(&dir).ok().and_then(|r| {
            r.flatten()
                .find(|e| e.file_name().eq_ignore_ascii_case(file))
                .map(|e| e.path())
        }) else {
            return Vec::new();
        };
        let text: String = std::fs::read(path)
            .unwrap_or_default()
            .iter()
            .map(|&b| b as char)
            .collect();
        let short = properties_vfs(&self.vfs, "i18n/regShort", &language());
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .filter(|l| il2_data::markings::Regiment::load(&self.vfs, l).is_some())
            .map(|l| (l.to_owned(), short.get(l).cloned().unwrap_or(l.to_owned())))
            .collect()
    }

    /// A DGen campaign of a country: `DGen/campaigns<Cc><prefix>[_<lang>].dat`, its name and
    /// description (first two lines) and its theaters (first word of the lines after).
    fn dgen_campaigns(&self, country: &str) -> Vec<(String, String, Vec<String>, String)> {
        let lang = language().unwrap_or_else(|| "us".into());
        let dir = std::fs::read_dir(&self.root)
            .ok()
            .and_then(|r| {
                r.flatten()
                    .find(|e| e.file_name().eq_ignore_ascii_case("dgen") && e.path().is_dir())
            })
            .map(|e| e.path());
        let Some(dir) = dir else { return Vec::new() };
        let files: Vec<String> = std::fs::read_dir(&dir)
            .map(|r| {
                r.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        let base = format!("campaigns{country}").to_ascii_lowercase();
        let prefix_of = |f: &str, suffix: &str| -> Option<String> {
            let l = f.to_ascii_lowercase();
            let rest = l.strip_prefix(&base)?.strip_suffix(suffix)?;
            (!rest.contains('_')).then(|| rest.to_owned())
        };
        let mut chosen: HashMap<String, String> = HashMap::new();
        if lang != "us" {
            let suffix = format!("_{lang}.dat");
            for f in &files {
                if let Some(p) = prefix_of(f, &suffix) {
                    chosen.insert(p, f.clone());
                }
            }
        }
        for f in &files {
            if let Some(p) = prefix_of(f, ".dat") {
                chosen.entry(p).or_insert(f.clone());
            }
        }
        let mut out: Vec<(String, String, Vec<String>, String)> = chosen
            .iter()
            .filter_map(|(prefix, f)| {
                let text: String = std::fs::read(dir.join(f))
                    .ok()?
                    .iter()
                    .map(|&b| b as char)
                    .collect();
                let mut lines = text.lines();
                let name = lines.next()?.trim().to_owned();
                let about = lines.next()?.trim().to_owned();
                let theaters = lines
                    .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
                    .collect();
                (!name.is_empty() && !about.is_empty()).then_some((
                    name,
                    about,
                    theaters,
                    prefix.clone(),
                ))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Countries for a new career: `ru` and `de`, and every `Missions/Campaign` folder named in
    /// `i18n/country`, by shown name.
    fn career_countries(&self) -> Vec<(String, String)> {
        let names = properties_vfs(&self.vfs, "i18n/country", &language());
        let mut v: Vec<(String, String)> = Vec::new();
        let mut add = |cc: String| {
            if let Some(n) = names.get(&cc) {
                if !v.iter().any(|x| x.0 == *n) {
                    v.push((n.clone(), cc));
                }
            }
        };
        add("ru".into());
        add("de".into());
        for d in sorted_dirs(&self.root.join("Missions/Campaign")) {
            add(name_of(&d).to_ascii_lowercase());
        }
        v.sort();
        v
    }

    /// `GUICampaignNew`.
    fn draw_career_new(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        for (x, y, wd, hg, al, k, d) in [
            (112.0, 32.0, 272.0, 32.0, 0u8, "campnew.Country", "Country"),
            (112.0, 144.0, 272.0, 32.0, 0, "campnew.Rank", "Rank"),
            (464.0, 32.0, 432.0, 32.0, 0, "campnew.Career", "Career"),
            (
                464.0,
                208.0,
                432.0,
                32.0,
                0,
                "campnew.Description",
                "Description",
            ),
            (
                32.0,
                292.0,
                304.0,
                48.0,
                2,
                "campnew.Difficulty",
                "Difficulty",
            ),
            (96.0, 658.0, 224.0, 48.0, 0, "campnew.MainMenu", "Main Menu"),
            (718.0, 658.0, 208.0, 48.0, 2, "campnew.Start", "Start"),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(x),
                py + y1024(y),
                x1024(wd),
                y1024(hg),
                al,
                &t,
                gray,
            );
        }
        for r in [
            [32.0, 256.0, 368.0, 2.0],
            [32.0, 624.0, 960.0, 2.0],
            [448.0, 192.0, 544.0, 2.0],
            [432.0, 32.0, 2.0, 576.0],
        ] {
            self.sep1024(px, py, w, h, r);
        }
        let countries = self.career_countries();
        self.cnew[0] = self.cnew[0].min(countries.len().saturating_sub(1));
        let cc = countries
            .get(self.cnew[0])
            .map(|c| c.1.clone())
            .unwrap_or_default();
        let ig = 64.0 * h / 768.0;
        self.hud.image(
            &format!("icon_{cc}"),
            [0.0, 0.0, 64.0, 64.0],
            px + x1024(32.0),
            py + y1024(64.0),
            px + x1024(32.0) + ig,
            py + y1024(64.0) + ig,
            [1.0; 4],
        );
        let country_dir = sorted_dirs(&self.root.join("Missions/Campaign"))
            .into_iter()
            .find(|d| name_of(d).eq_ignore_ascii_case(&cc))
            .map(|d| name_of(&d))
            .unwrap_or_default();
        let ranks = self.rank_names(&country_dir);
        // DGen campaigns first, then the country's campaigns.
        let dgen = self.dgen_campaigns(&cc);
        let statics: Vec<(String, String, String)> = self
            .campaigns
            .iter()
            .filter(|g| g.name.eq_ignore_ascii_case(&cc))
            .flat_map(|g| g.items.iter())
            .map(|c| {
                let m = &c.missions[0];
                (c.name.clone(), m.briefing.clone(), m.path.clone())
            })
            .collect();
        let mut names: Vec<String> = dgen.iter().map(|d| d.0.clone()).collect();
        names.extend(statics.iter().map(|c| c.0.clone()));
        self.cnew[2] = self.cnew[2].min(names.len().saturating_sub(1));
        let about = if self.cnew[2] < dgen.len() {
            dgen[self.cnew[2]].1.clone()
        } else {
            statics
                .get(self.cnew[2] - dgen.len())
                .map(|c| c.1.clone())
                .unwrap_or_default()
        };
        let (dx, dy, dw, dh) = (
            px + x1024(464.0),
            py + y1024(256.0),
            x1024(528.0),
            y1024(336.0),
        );
        self.bevel("combo_down", dx, dy, dw, dh);
        let lh = self.hud.line_height() * self.fs;
        let mut y = dy + 5.0;
        for l in self.wrap(&about, (dw - 12.0) / self.fs) {
            if y + lh > dy + dh - 4.0 {
                break;
            }
            self.hud
                .text_sized(dx + 5.0, y, &l, self.fs, [0.0, 0.0, 0.0, 1.0]);
            y += lh;
        }
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(682.0), size, 96.0, true);
        self.lamp(px + x1024(375.0), py + y1024(313.0), size, 48.0, false);
        let start = self.lamp(
            px + x1024(968.0),
            py + y1024(682.0),
            size,
            192.0,
            !names.is_empty(),
        );
        let fh = 1.7 * lh;
        let country_names: Vec<String> = countries.iter().map(|c| c.0.clone()).collect();
        let specs = [
            (0usize, 112.0, 80.0, 288.0, country_names, self.cnew[0]),
            (1, 112.0, 192.0, 288.0, ranks.clone(), self.cnew[1]),
            (2, 464.0, 80.0, 528.0, names.clone(), self.cnew[2]),
        ];
        for (slot, x, y, wd, items, sel) in &specs {
            let v = items.get(*sel).cloned().unwrap_or_default();
            self.combo(*slot, px + x1024(*x), py + y1024(*y), x1024(*wd), fh, &v);
        }
        if let Some(slot) = open {
            let (_, x, y, wd, items, sel) = &specs[slot.min(2)];
            if !items.is_empty() {
                let r = self.combo_list(
                    px + x1024(*x),
                    py + y1024(*y),
                    fh,
                    x1024(*wd),
                    items,
                    &[],
                    *sel,
                    click,
                    14,
                    h,
                );
                if let Some(i) = r {
                    self.cnew[slot.min(2)] = i;
                    if slot == 0 {
                        self.cnew[1] = 0;
                        self.cnew[2] = 0;
                    }
                    self.combo_open = None;
                    self.confirm = None;
                } else if click {
                    self.combo_open = None;
                }
            }
        }
        if back {
            self.screen = Screen::Main;
            self.confirm = None;
        }
        if !start {
            return;
        }
        if self.cnew[2] < dgen.len() {
            // A dynamic campaign: its first theater, on the country's side.
            let first = dgen[self.cnew[2]].2.first().cloned().unwrap_or_default();
            self.dynamic.ops = dgen[self.cnew[2]].2.clone();
            self.dynamic.row = 0;
            if let Some(i) = self
                .dynamic
                .theaters
                .iter()
                .position(|t| t.eq_ignore_ascii_case(&first))
            {
                self.dynamic.sel = i;
                self.dynamic.loaded = None;
            }
            const RED: [&str; 11] = [
                "ru", "gb", "ra", "rz", "rn", "us", "um", "un", "fr", "du", "pl",
            ];
            self.dynamic.red = RED.contains(&cc.as_str());
            // The squadrons to choose from (`fillSquadrons`): regiments the game knows.
            let file = format!("squadrons{cc}{}.dat", dgen[self.cnew[2]].3);
            self.dynamic.squadrons = self.dgen_squadrons(&file);
            if !self
                .dynamic
                .squadrons
                .iter()
                .any(|s| Some(&s.0) == self.dynamic.squadron.as_ref())
            {
                self.dynamic.squadron = self.dynamic.squadrons.first().map(|s| s.0.clone());
            }
            self.screen = Screen::Dynamic;
            return;
        }
        let Some((_, _, path)) = statics.get(self.cnew[2] - dgen.len()).cloned() else {
            return;
        };
        let key = career_key(&path);
        let exists = self.careers.iter().any(|c| career_key(&c.campaign) == key);
        if exists && self.confirm.as_deref() != Some(key.as_str()) {
            self.status = self.s(
                "campnew.Exist",
                "This career exists; press Start again to begin it anew",
            );
            self.confirm = Some(key);
            return;
        }
        self.confirm = None;
        self.status.clear();
        let _ = std::fs::remove_file(damage_path(&key));
        self.career = Career {
            campaign: path,
            rank: self.cnew[1] as i32,
            ..Default::default()
        };
        save_career(&self.career);
        self.careers = load_careers();
        self.sel[0] = self
            .careers
            .iter()
            .position(|c| career_key(&c.campaign) == key)
            .unwrap_or(0);
        self.screen = Screen::Career;
        self.career_fly();
    }

    /// A career's record: rank, score, kills and awards, and the campaign's description.
    fn draw_career_stats(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (x1024(80.0), y1024(64.0));
        self.panel(px, py, x1024(864.0), y1024(640.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let Some(c) = self.careers.get(self.sel[0]).cloned() else {
            self.screen = Screen::Career;
            return;
        };
        self.career = c.clone();
        let (name, about, stages) = self
            .campaign_of(&c.campaign)
            .map(|g| {
                (
                    g.name.clone(),
                    g.missions[0].briefing.clone(),
                    g.stages.len(),
                )
            })
            .unwrap_or_default();
        let lh = self.hud.line_height() * self.fs;
        let mut y = py + y1024(40.0);
        let x = px + x1024(48.0);
        self.hud.text_sized(x, y, &name, self.fs * 1.2, gray);
        y += lh * 2.0;
        let progress = if c.stage >= stages {
            "Campaign complete".to_owned()
        } else {
            format!(
                "Mission {} of {}   (flown {}, successful {})",
                c.stage + 1,
                stages,
                c.flown,
                c.won
            )
        };
        let mut lines = vec![progress];
        lines.extend(self.career_lines(&c.campaign));
        lines.push(String::new());
        lines.extend(self.wrap(&about, x1024(760.0) / self.fs));
        for l in lines {
            if y > py + y1024(560.0) {
                break;
            }
            self.hud.text_sized(x, y, &l, self.fs, gray);
            y += lh;
        }
        let size = 48.0 * h / 768.0;
        let t = self.s("camps.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(576.0),
            x1024(200.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        if self.lamp(px + x1024(56.0), py + y1024(600.0), size, 96.0, true) {
            self.screen = Screen::Career;
        }
        // Awards (`camps.Awards`): the awards the career holds, as pictures.
        let awards = self.career_awards(&c.campaign);
        let t = self.s("camps.Awards", "Awards");
        self.label(
            px + x1024(568.0),
            py + y1024(576.0),
            x1024(200.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let ok = !awards.is_empty();
        if self.lamp(px + x1024(808.0), py + y1024(600.0), size, 48.0, ok) && ok {
            let branch = Self::career_country(&c.campaign);
            self.open_awards(&branch, &awards, Screen::CareerStats);
        }
    }

    fn load_roster(&mut self, theater: &str) {
        let key = format!("{theater}_{}", self.dynamic.red);
        if self.dynamic.roster_key == key {
            return;
        }
        let dir = roster_dir(theater, self.dynamic.red);
        let mut pilots = std::fs::read(dir.join("squadron.dat"))
            .map(|d| crate::roster::parse(&d.iter().map(|&b| b as char).collect::<String>()))
            .unwrap_or_default();
        if pilots.is_empty() {
            let country = roster_country(&self.root, theater, self.dynamic.red);
            let rec = crate::roster::Recruiter::new(&self.root.join("DGen"), &country);
            let mut rng = crate::roster::Rng(
                theater
                    .bytes()
                    .fold(0x9E37_79B9u64, |h, b| h.rotate_left(5) ^ b as u64)
                    | 1,
            );
            while pilots.len() < crate::roster::SIZE {
                let p = rec.recruit(&mut rng, &pilots);
                pilots.push(p);
            }
            save_roster(&dir, &pilots, &[]);
        }
        self.dynamic.roster = pilots;
        self.dynamic.roster_key = key;
        self.dynamic.news.clear();
    }

    /// The rank names of a theater's side (`rank.properties` of the country folder).
    fn roster_ranks(&self, theater: &str) -> HashMap<String, String> {
        let cc = roster_country(&self.root, theater, self.dynamic.red);
        let branch: String = cc.chars().take(2).collect();
        let base = self.root.join("Missions/Campaign");
        let folder = std::fs::read_dir(&base).ok().and_then(|r| {
            r.flatten()
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&branch)
                })
                .map(|e| e.path())
        });
        folder
            .map(|f| properties_file(&f.join("rank"), &language()))
            .unwrap_or_default()
    }

    /// The awards the current career holds (`Campaign.getAwards(best score)`), cached.
    fn career_awards(&mut self, dir: &str) -> Vec<i32> {
        let key = (dir.to_owned(), self.career.score_award);
        if let Some(a) = self.awards_cache.as_ref().filter(|a| a.0 == key) {
            return a.1.clone();
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let got = match (&self.fms, awards_class(&self.root.join(dir))) {
            (Some(f), Some(class)) => il2_data::Classes::new(&self.vfs, &f.keys)
                .awards(&class, key.1)
                .map(|(_, idx)| idx)
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        self.awards_cache = Some((key, got.clone()));
        got
    }

    /// The career's rank, score, kills and awards (names from the country folder's
    /// `rank.properties` and `award.properties`, awards from the campaign's `awardsClass`).
    fn career_lines(&mut self, dir: &str) -> Vec<String> {
        let c = &self.career;
        let path = self.root.join(dir);
        let country = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let lang = language();
        let ranks = properties_file(&country.join("rank"), &lang);
        let award_names = properties_file(&country.join("award"), &lang);
        let rank = ranks
            .get(&c.rank.to_string())
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|| format!("rank {}", c.rank));
        let mut out = vec![
            format!("{rank}   score {}", c.score),
            format!(
                "Destroyed: {} aircraft, {} ground units   friendly losses {}",
                c.air, c.ground, c.friendly
            ),
        ];
        let awards = self.career_awards(dir);
        if !awards.is_empty() {
            let names: Vec<String> = awards
                .iter()
                .map(|i| {
                    award_names
                        .get(&i.to_string())
                        .map(|s| s.trim().to_owned())
                        .unwrap_or_else(|| format!("award {i}"))
                })
                .collect();
            out.push(format!("Awards: {}", names.join(", ")));
        }
        out
    }

    /// Side, fighter, bomb loadout of an aircraft class (cached; needs the flight models' keys).
    fn info(&mut self, class: &str) -> (u8, bool, Option<String>) {
        if let Some(i) = self.plane_info.borrow().get(class) {
            return i.clone();
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let army = self
            .planes
            .iter()
            .find(|p| p.class.eq_ignore_ascii_case(class))
            .map_or(0, |p| p.army);
        let (fighter, bombs) = match &self.fms {
            Some(f) => {
                let c = il2_data::Classes::new(&self.vfs, &f.keys);
                let ifs = c.interfaces(class);
                let bombs = c.aircraft_weapons(class).and_then(|w| {
                    w.loadouts
                        .iter()
                        .find(|(_, slots)| {
                            slots
                                .iter()
                                .flatten()
                                .any(|(g, _)| g.starts_with("BombGun"))
                        })
                        .map(|(n, _)| n.clone())
                });
                (ifs.iter().any(|i| i == "TypeFighter"), bombs)
            }
            None => (true, None),
        };
        let i = (army, fighter, bombs);
        self.plane_info
            .borrow_mut()
            .insert(class.to_owned(), i.clone());
        i
    }

    /// A `GWindowTable` in the original look: a sunken box, raised column heads with the
    /// widths in proportion to `cols`, black rows, the chosen one inverted. The wheel scrolls
    /// it (`scroll[slot]`); returns the row clicked.
    #[allow(clippy::too_many_arguments)]
    fn table(
        &mut self,
        slot: usize,
        (tx, ty, tw, th): (f32, f32, f32, f32),
        cols: &[f32],
        heads: &[String],
        rows: &[Vec<String>],
        sel: Option<usize>,
    ) -> Option<usize> {
        let tint = std::mem::take(&mut self.first_col_tint);
        self.bevel("combo_down", tx, ty, tw, th);
        let lh = self.hud.line_height() * self.fs;
        let rh = lh + 8.0;
        let total: f32 = cols.iter().sum();
        let inner = tw - 8.0;
        let mut cx = vec![tx + 4.0];
        for c in cols {
            let last = *cx.last().unwrap_or(&tx);
            cx.push(last + inner * c / total);
        }
        let hy = ty + 3.0;
        for (k, t) in heads.iter().enumerate() {
            self.bevel("button_up", cx[k], hy, cx[k + 1] - cx[k], rh);
            self.label(
                cx[k] + 4.0,
                hy,
                cx[k + 1] - cx[k] - 8.0,
                rh,
                0,
                t,
                [0.0, 0.0, 0.0, 1.0],
            );
        }
        let fit = (((ty + th - 3.0) - (hy + rh)) / rh).max(0.0) as usize;
        let (mx, my) = self.cursor;
        let over = mx >= tx && mx <= tx + tw && my >= ty && my <= ty + th;
        if over && self.wheel != 0.0 {
            let s = self.scroll[slot] as i64 - self.wheel.signum() as i64;
            self.scroll[slot] = s.clamp(0, rows.len().saturating_sub(fit) as i64) as usize;
        }
        self.scroll[slot] = self.scroll[slot].min(rows.len().saturating_sub(fit));
        let mut clicked = None;
        for (i, r) in rows.iter().enumerate().skip(self.scroll[slot]).take(fit) {
            let ry = hy + rh * (i - self.scroll[slot] + 1) as f32;
            let chosen = sel == Some(i);
            if chosen {
                self.hud
                    .rect(tx + 4.0, ry, tx + tw - 4.0, ry + rh, [0.0, 0.0, 0.0, 1.0]);
            }
            let color = if chosen {
                [1.0; 4]
            } else {
                [0.0, 0.0, 0.0, 1.0]
            };
            for (k, t) in r.iter().enumerate().take(cols.len()) {
                let color = match tint.get(i) {
                    Some(c) if k == 0 && !chosen => *c,
                    _ => color,
                };
                self.label(cx[k] + 4.0, ry, cx[k + 1] - cx[k] - 8.0, rh, 0, t, color);
            }
            if self.clicked && mx >= tx && mx <= tx + tw && my >= ry && my < ry + rh {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// The operations offered: (theater, aircraft class, aircraft name) for every theater of
    /// the chosen dynamic campaign (all theaters without one) and every aircraft of the side
    /// in it that the install has.
    fn dgen_rows(&mut self) -> Vec<(String, String, String)> {
        let key = format!("{}|{}", self.dynamic.ops.join(","), self.dynamic.red);
        if self.dynamic.rows_key == key {
            return self.dynamic.rows.clone();
        }
        let army = if self.dynamic.red { 1 } else { 2 };
        let names: Vec<String> = if self.dynamic.ops.is_empty() {
            self.dynamic.theaters.clone()
        } else {
            self.dynamic
                .ops
                .iter()
                .filter_map(|o| {
                    self.dynamic
                        .theaters
                        .iter()
                        .find(|t| t.eq_ignore_ascii_case(o))
                        .cloned()
                })
                .collect()
        };
        let mut out = Vec::new();
        for name in names {
            let Ok(t) = crate::dgen::load(&self.root, &name) else {
                continue;
            };
            for (_, c) in &t.planes {
                let class = format!("air.{c}");
                if out
                    .iter()
                    .any(|(n, k, _): &(String, String, String)| *n == name && *k == class)
                {
                    continue;
                }
                if let Some(p) = self
                    .planes
                    .iter()
                    .find(|p| p.class.eq_ignore_ascii_case(&class) && p.army == army)
                {
                    out.push((name.clone(), class, p.name.clone()));
                }
            }
        }
        self.dynamic.rows = out.clone();
        self.dynamic.rows_key = key;
        out
    }

    /// `GUIDGenNew`: the operation and aircraft, and the pilot; Generate writes the sortie and
    /// opens its briefing.
    fn draw_dynamic(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (x1024(144.0), y1024(32.0));
        self.panel(px, py, x1024(736.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        for r in [
            [32.0, 624.0, 674.0, 2.0],
            [32.0, 48.0, 48.0, 2.0],
            [336.0, 48.0, 368.0, 2.0],
            [32.0, 208.0, 674.0, 2.0],
            [32.0, 48.0, 2.0, 162.0],
            [704.0, 48.0, 2.0, 162.0],
        ] {
            self.sep1024(px, py, w, h, r);
        }
        let rows = self.dgen_rows();
        let pick = self.dynamic.row.min(rows.len().saturating_sub(1));
        let chosen = rows.get(pick).cloned();
        if let Some((theater, _, _)) = &chosen {
            if let Some(i) = self.dynamic.theaters.iter().position(|t| t == theater) {
                if self.dynamic.sel != i {
                    self.dynamic.sel = i;
                    self.dynamic.loaded = None;
                }
            }
            self.load_roster(&theater.clone());
        }
        let me = self.dynamic.roster.first().cloned().unwrap_or_default();
        let year = me.born.rsplit('.').next().unwrap_or("").to_owned();
        let you = self.s("dgennew.You", "You");
        self.label(
            px + x1024(96.0),
            py + y1024(32.0),
            x1024(224.0),
            y1024(32.0),
            1,
            &you,
            gray,
        );
        let name = format!("{} {}", me.first, me.last);
        self.label(
            px + x1024(64.0),
            py + y1024(56.0),
            x1024(608.0),
            y1024(32.0),
            1,
            &name,
            gray,
        );
        for (k, d, v, y) in [
            ("dgennew.Place", "Place of Birth:", me.place.clone(), 96.0),
            ("dgennew.Year", "Year of Birth:", year, 144.0),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(64.0),
                py + y1024(y),
                x1024(306.0),
                y1024(32.0),
                2,
                &t,
                gray,
            );
            let (bx, by, bw, bh) = (px + x1024(384.0), py + y1024(y), x1024(288.0), y1024(32.0));
            self.bevel("combo_down", bx, by, bw, bh);
            self.label(bx + 6.0, by, bw - 12.0, bh, 0, &v, [0.0, 0.0, 0.0, 1.0]);
        }
        // Squadron (`wSquadron`, 384,240 288×32).
        let t = self.s("dgennew.Squadron", "Squadron:");
        self.label(
            px + x1024(64.0),
            py + y1024(240.0),
            x1024(306.0),
            y1024(32.0),
            2,
            &t,
            gray,
        );
        let squads: Vec<String> = self.dynamic.squadrons.iter().map(|s| s.1.clone()).collect();
        let sq_sel = self
            .dynamic
            .squadrons
            .iter()
            .position(|s| Some(&s.0) == self.dynamic.squadron.as_ref());
        let (sx, sy, sw, sh) = (
            px + x1024(384.0),
            py + y1024(240.0),
            x1024(288.0),
            y1024(32.0),
        );
        let open = self.combo_open == Some(0);
        let click = self.clicked;
        if open {
            self.clicked = false;
        }
        if squads.is_empty() {
            self.bevel("combo_down", sx, sy, sw, sh);
        } else {
            let v = sq_sel.map(|i| squads[i].clone()).unwrap_or_default();
            self.combo(0, sx, sy, sw, sh, &v);
        }
        let heads = [
            self.s("dgennew.Operation", "Operation"),
            self.s("dgennew.Plane", "Plane"),
        ];
        let cells: Vec<Vec<String>> = rows
            .iter()
            .map(|r| vec![r.0.clone(), r.2.clone()])
            .collect();
        let area = (
            px + x1024(32.0),
            py + y1024(304.0),
            x1024(674.0),
            y1024(240.0),
        );
        if let Some(i) = self.table(1, area, &[20.0, 10.0], &heads, &cells, Some(pick)) {
            self.dynamic.row = i;
        }
        if let Some((theater, _, _)) = &chosen {
            let date = self
                .dynamic
                .loaded
                .as_ref()
                .and_then(|t| t.dates.first().copied())
                .map(|d| format!("  194{}-{:02}-{:02}", d / 10000, d / 100 % 100, d % 100))
                .unwrap_or_default();
            let first = format!(
                "{} {theater}{date}   ({} {}, {} {})",
                self.s("dgennew.First", "First Operation:"),
                self.dynamic.sorties,
                self.s("dgenroster.Sorties", "Sorties").to_lowercase(),
                self.dynamic.won,
                "won"
            );
            self.label(
                px + x1024(32.0),
                py + y1024(576.0),
                x1024(674.0),
                y1024(32.0),
                0,
                &first,
                gray,
            );
        }
        let mm = self.s("dgennew.MainMenu", "Main Menu");
        let gen_t = self.s("dgennew.Generate", "Generate");
        self.label(
            px + x1024(96.0),
            py + y1024(658.0),
            x1024(240.0),
            y1024(48.0),
            0,
            &mm,
            gray,
        );
        self.label(
            px + x1024(400.0),
            py + y1024(658.0),
            x1024(240.0),
            y1024(48.0),
            2,
            &gen_t,
            gray,
        );
        let size = 48.0 * h / 768.0;
        let back = self.lamp(px + x1024(56.0), py + y1024(682.0), size, 96.0, true);
        let go = self.lamp(
            px + x1024(682.0),
            py + y1024(682.0),
            size,
            192.0,
            chosen.is_some(),
        );
        if !self.status.is_empty() {
            let s = self.status.clone();
            self.hud
                .text_sized(24.0, h - 22.0, &s, self.fs, [1.0, 0.75, 0.5, 1.0]);
        }
        if open {
            match self.combo_list(
                sx,
                sy,
                sh,
                sw,
                &squads,
                &[],
                sq_sel.unwrap_or(0),
                click,
                14,
                h,
            ) {
                Some(i) => {
                    self.dynamic.squadron = self.dynamic.squadrons.get(i).map(|s| s.0.clone());
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
            return;
        }
        if back {
            self.screen = Screen::Main;
        }
        let Some((_, class, _)) = chosen else { return };
        if go {
            self.dgen_generate(&class);
        }
    }

    /// Generates the next sortie of the chosen operation for `class` and opens its briefing.
    fn dgen_generate(&mut self, class: &str) {
        // A new campaign starts with no damage (`GUIDGenNew`: `clearSavedStatics`).
        if self.dynamic.sorties == 0 {
            let _ = std::fs::remove_file(damage_path("dgen"));
        }
        if self.dynamic.loaded.is_none() {
            let Some(name) = self.dynamic.theaters.get(self.dynamic.sel).cloned() else {
                return;
            };
            match crate::dgen::load(&self.root, &name) {
                Ok(t) => self.dynamic.loaded = Some(t),
                Err(e) => {
                    self.status = e;
                    return;
                }
            }
        }
        let army = if self.dynamic.red { 1 } else { 2 };
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.as_nanos() as u64);
        // Look the aircraft data up before generating (the generator asks for it).
        if let Some(t) = &self.dynamic.loaded {
            let all: Vec<String> = t.planes.iter().map(|p| format!("air.{}", p.1)).collect();
            for c in all {
                self.info(&c);
            }
        }
        self.info(class);
        let infos = self.plane_info.borrow().clone();
        let lookup = move |c: &str| infos.get(c).cloned().unwrap_or((0, true, None));
        let world = crate::dgen::World {
            vfs: &self.vfs,
            root: &self.root,
            plane_info: &lookup,
            regiment: self.dynamic.squadron.as_deref(),
            front: self.dynamic.front,
        };
        let t = self.dynamic.loaded.as_ref().expect("loaded");
        let previous = self.dynamic.last_op.clone();
        match crate::dgen::generate(
            &world,
            t,
            army,
            class,
            self.dynamic.sorties,
            seed,
            &previous,
            self.dynamic.last_won,
        ) {
            Ok((text, summary, op)) => {
                self.dynamic.last_op = op;
                let field = |k: &str| {
                    text.lines()
                        .find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_owned()))
                        .unwrap_or_default()
                };
                self.dynamic.date = format!(
                    "{}-{:0>2}-{:0>2}",
                    field("Year "),
                    field("Month "),
                    field("Day ")
                );
                let path = std::env::temp_dir().join("openil2_dynamic.mis");
                let bytes: Vec<u8> = text.chars().map(|c| c as u32 as u8).collect();
                match std::fs::write(&path, bytes) {
                    Ok(()) => {
                        self.dynamic.last = summary.clone();
                        let p = path.to_string_lossy().into_owned();
                        self.open_briefing(&p, summary, false);
                        if let Some(b) = self.brief.as_mut() {
                            b.dgen = true;
                        }
                    }
                    Err(e) => self.status = e.to_string(),
                }
            }
            Err(e) => self.status = e,
        }
    }

    /// `GUIDGenRoster`: the squadron, the pilots gone, and the overall flights and kills.
    fn draw_roster(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let theater = self
            .dynamic
            .theaters
            .get(self.dynamic.sel)
            .cloned()
            .unwrap_or_default();
        self.load_roster(&theater);
        let cc = roster_country(&self.root, &theater, self.dynamic.red);
        let branch: String = cc.chars().take(2).collect::<String>().to_ascii_lowercase();
        let icon = format!("icon_{branch}");
        let s64 = 64.0 * h / 768.0;
        let (ix, iy) = (px + x1024(80.0), py + y1024(32.0));
        self.hud.image(
            &icon,
            [0.0, 0.0, 64.0, 64.0],
            ix,
            iy,
            ix + s64,
            iy + s64,
            [1.0; 4],
        );
        let country = properties_vfs(&self.vfs, "i18n/country", &language())
            .get(&branch)
            .cloned()
            .unwrap_or(branch.clone());
        let title = format!("{theater}, {country}");
        self.label(
            px + x1024(160.0),
            py + y1024(48.0),
            x1024(786.0),
            y1024(32.0),
            0,
            &title,
            [1.0; 4],
        );
        let ranks = self.roster_ranks(&theater);
        let rank = |r: i32| {
            ranks
                .get(&r.to_string())
                .map(|s| s.trim().to_owned())
                .unwrap_or_default()
        };
        let pilots = self.dynamic.roster.clone();
        let cells: Vec<Vec<String>> = pilots
            .iter()
            .map(|p| {
                vec![
                    rank(p.rank),
                    format!("{} {}", p.first, p.last),
                    p.sorties.to_string(),
                    kill_string(p.kills),
                ]
            })
            .collect();
        let heads = [
            self.s("dgenroster.Rank", "Rank"),
            self.s("dgenroster.Name", "Name"),
            self.s("dgenroster.Sorties", "Sorties"),
            self.s("dgenroster.Kills", "Kills"),
        ];
        let area = (
            px + x1024(96.0),
            py + y1024(112.0),
            x1024(832.0),
            y1024(240.0),
        );
        let sel = self.dynamic.roster_sel.min(pilots.len().saturating_sub(1));
        let in_squadron = self.dynamic.roster_gone_sel.is_none();
        if let Some(i) = self.table(
            1,
            area,
            &[17.0, 17.0, 23.0, 23.0],
            &heads,
            &cells,
            in_squadron.then_some(sel),
        ) {
            self.dynamic.roster_sel = i;
            self.dynamic.roster_gone_sel = None;
        }
        let gone_t = self.s("dgenroster.Gone", "Gone");
        self.label(
            px + x1024(112.0),
            py + y1024(354.0),
            x1024(512.0),
            y1024(32.0),
            0,
            &gone_t,
            gray,
        );
        let dir = roster_dir(&theater, self.dynamic.red);
        let gone = std::fs::read(dir.join("archive.dat"))
            .map(|d| crate::roster::parse(&d.iter().map(|&b| b as char).collect::<String>()))
            .unwrap_or_default();
        let gcells: Vec<Vec<String>> = gone
            .iter()
            .rev()
            .map(|p| {
                let to = p
                    .events
                    .last()
                    .map(|e| e.split_once(' ').map_or(e.clone(), |(_, r)| r.to_owned()))
                    .unwrap_or_default();
                vec![rank(p.rank), format!("{} {}", p.first, p.last), to]
            })
            .collect();
        let gheads = [
            self.s("dgenroster.Rank", "Rank"),
            self.s("dgenroster.Name", "Name"),
            self.s("dgenroster.To", "To"),
        ];
        let garea = (
            px + x1024(96.0),
            py + y1024(384.0),
            x1024(832.0),
            y1024(160.0),
        );
        // One pilot is chosen in either table (`GUIDGenRoster`: the squadron's first).
        let gone_sel = self.dynamic.roster_gone_sel.filter(|&i| i < gone.len());
        if let Some(i) = self.table(2, garea, &[17.0, 17.0, 46.0], &gheads, &gcells, gone_sel) {
            self.dynamic.roster_gone_sel = Some(i);
        }
        let all = pilots.iter().chain(&gone);
        let (flights, kills) = all.fold((0u32, 0.0f64), |a, p| (a.0 + p.sorties, a.1 + p.kills));
        let ft = self.s("dgenroster.Flight", "Overall Flights:");
        let kt = self.s("dgenroster.Kills", "Overall Kills:");
        self.label(
            px + x1024(176.0),
            py + y1024(560.0),
            x1024(384.0),
            y1024(32.0),
            2,
            &ft,
            gray,
        );
        self.label(
            px + x1024(176.0),
            py + y1024(592.0),
            x1024(384.0),
            y1024(32.0),
            2,
            &kt,
            gray,
        );
        self.label(
            px + x1024(576.0),
            py + y1024(560.0),
            x1024(208.0),
            y1024(32.0),
            0,
            &flights.to_string(),
            gray,
        );
        self.label(
            px + x1024(576.0),
            py + y1024(592.0),
            x1024(208.0),
            y1024(32.0),
            0,
            &kill_string(kills),
            gray,
        );
        let back_t = self.s("camps.Back", "Back");
        self.label(
            px + x1024(96.0),
            py + y1024(656.0),
            x1024(320.0),
            y1024(48.0),
            0,
            &back_t,
            gray,
        );
        self.sep1024(px, py, w, h, [32.0, 640.0, 962.0, 2.0]);
        let size = 48.0 * h / 768.0;
        // Documents (`camps.Docs`, when the roster has them).
        if Self::has_documents(&dir) {
            let t = self.s("camps.Docs", "Documents");
            self.label(
                px + x1024(560.0),
                py + y1024(656.0),
                x1024(320.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            if self.lamp(px + x1024(512.0), py + y1024(680.0), size, 48.0, true) {
                self.open_documents();
                return;
            }
        }
        // Pilot Profile (`GUIDGenPilot`): the chosen pilot, squadron or gone.
        let chosen = match self.dynamic.roster_gone_sel {
            Some(i) => gone.iter().rev().nth(i).cloned().map(|p| (p, false)),
            None => pilots.get(sel).cloned().map(|p| (p, sel == 0)),
        };
        let t = self.s("dgenroster.PilotProfile", "Pilot Profile");
        self.label(
            px + x1024(432.0),
            py + y1024(656.0),
            x1024(498.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        let ok = chosen.is_some();
        if self.lamp(px + x1024(968.0), py + y1024(680.0), size, 192.0, ok) {
            if let Some((p, player)) = chosen {
                let branch: String = cc.chars().take(2).collect();
                let r = rank(p.rank);
                self.open_pilot(p, player, r, &branch);
                return;
            }
        }
        if self.lamp(px + x1024(56.0), py + y1024(680.0), size, 96.0, true) {
            self.screen = if self.brief.as_ref().is_some_and(|b| b.dgen) {
                Screen::Briefing
            } else {
                Screen::Dynamic
            };
        }
    }

    /// `GUIRecordSelect`: the install's `records/` files, then OpenIL2's own recordings.
    fn draw_tracks_classic(&mut self, w: f32, h: f32) {
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (x1024(128.0), y1024(112.0));
        self.panel(px, py, x1024(784.0), y1024(576.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        for (x, y, wd, hg) in [
            (32.0, 464.0, 720.0, 0.0),
            (448.0, 372.0, 305.0, 0.0),
            (432.0, 32.0, 0.0, 400.0),
        ] {
            let (x0, y0) = (px + x1024(x), py + y1024(y));
            let x1 = x0 + if wd > 0.0 { x1024(wd) } else { 2.0 };
            let y1 = y0 + if hg > 0.0 { y1024(hg) } else { 2.0 };
            self.hud
                .image("basic", [0.0, 0.0, 1.0, 1.0], x0, y0, x1, y1, gray);
        }
        for (y, k, d) in [
            (34.0, "record.Cycle", "Cycle"),
            (105.0, "record.ManualTime", "Manual time compression"),
            (176.0, "record.ManualView", "Manual view controls"),
            (247.0, "record.InflightMessages", "Inflight messages"),
            (318.0, "record.RemoveIcons", "Remove icons"),
            (394.0, "record.Delete", "Delete"),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(528.0),
                py + y1024(y),
                x1024(224.0),
                y1024(48.0),
                2,
                &t,
                gray,
            );
        }
        let t = self.s("record.MainMenu", "Main Menu");
        self.label(
            px + x1024(96.0),
            py + y1024(496.0),
            x1024(208.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let t = self.s("record.Play", "Play");
        self.label(
            px + x1024(448.0),
            py + y1024(496.0),
            x1024(240.0),
            y1024(48.0),
            2,
            &t,
            gray,
        );
        // Switches (`GUISwitchBox2`), shown disabled: OpenIL2's player has none of these
        // options. Cycle is on by default, the others off.
        let (sw, sh) = (64.0 * h / 768.0, 80.0 * h / 768.0);
        for (y, on) in [
            (57.0, true),
            (128.0, false),
            (199.0, false),
            (270.0, false),
            (341.0, false),
        ] {
            let (cx, cy) = (px + x1024(496.0), py + y1024(y));
            let src = if on {
                [168.0, 160.0, 64.0, 80.0]
            } else {
                [168.0, 0.0, 64.0, 80.0]
            };
            self.hud.image(
                "buttons2",
                src,
                cx - sw / 2.0,
                cy - sh / 2.0,
                cx + sw / 2.0,
                cy + sh / 2.0,
                [1.0; 4],
            );
        }
        let size = 48.0 * h / 768.0;
        self.lamp(px + x1024(488.0), py + y1024(418.0), size, 48.0, false);
        let back = self.lamp(px + x1024(56.0), py + y1024(520.0), size, 96.0, true);
        let play = self.lamp(px + x1024(728.0), py + y1024(520.0), size, 192.0, true);
        let list = record_files(&self.root);
        let mut names: Vec<String> = list
            .iter()
            .map(|p| {
                p.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .collect();
        let own = tracks();
        names.extend(own.iter().map(|p| {
            format!(
                "OpenIL2 {}",
                p.file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        }));
        let (tx, ty, tw, th) = (
            px + x1024(32.0),
            py + y1024(32.0),
            x1024(384.0),
            y1024(400.0),
        );
        self.bevel("combo_down", tx, ty, tw, th);
        let lh = self.hud.line_height() * self.fs + 4.0;
        let rows = ((th - 6.0) / lh) as usize;
        if let Some(i) = self.list(tx + 3.0, ty + 3.0, tw - 6.0, rows, &names, self.sel[0], 0) {
            self.sel[0] = i;
        }
        if back {
            self.screen = Screen::Main;
        }
        if play {
            let all: Vec<PathBuf> = list.into_iter().chain(own).collect();
            if let Some(p) = all.get(self.sel[0]) {
                let p = p.to_string_lossy().into_owned();
                self.launch(&["--play".into(), p]);
            }
        }
    }

    fn draw_tracks(&mut self, w: f32, h: f32) {
        let rows = ((h - 200.0) / (self.hud.line_height() + 4.0)) as usize;
        let list = tracks();
        let names: Vec<String> = list
            .iter()
            .map(|p| {
                let secs: u64 = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
                let opts = std::fs::read(p).ok().and_then(|d| {
                    // The options right after the header: show the mission or aircraft.
                    let text = String::from_utf8_lossy(&d[8..d.len().min(600)]).into_owned();
                    text.split(|c: char| c.is_control())
                        .filter(|s| s.ends_with(".mis") || s.starts_with("air."))
                        .last()
                        .map(str::to_owned)
                });
                let ago = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs())
                    .saturating_sub(secs);
                format!("{} min ago   {}", ago / 60, opts.unwrap_or_default())
            })
            .collect();
        if let Some(i) = self.list(24.0, 80.0, w - 48.0, rows, &names, self.sel[0], 0) {
            self.sel[0] = i;
        }
        let by = h - 80.0;
        if self.button(24.0, by, 200.0, &self.s("quick.BAC", "Back")) {
            self.screen = Screen::Main;
        }
        if let Some(p) = list.get(self.sel[0]) {
            if self.button(
                w - 224.0,
                by,
                200.0,
                &self.s("main.PlayTrack", "Play Track"),
            ) {
                let p = p.to_string_lossy().into_owned();
                self.launch(&["--play".into(), p]);
            }
        }
    }

    /// Sets up the QMB on first use: the aircraft list, names, maps and the default setup. The
    /// player's list (classes with a cockpit) is found in the background.
    fn ensure_qmb(&mut self) {
        if self.qmb.setup.is_some() {
            return;
        }
        let lang = language();
        let air_ini = self
            .vfs
            .read("com/maddox/il2/objects/air.ini")
            .map(|d| SectFile::parse(&d))
            .unwrap_or_default();
        let q = &mut self.qmb;
        q.air = crate::quick::air_list(&air_ini);
        let names = properties_vfs(&self.vfs, "i18n/plane", &lang);
        q.names = q
            .air
            .iter()
            .map(|a| {
                (
                    a.key.clone(),
                    names.get(&a.key).cloned().unwrap_or(a.key.clone()),
                )
            })
            .collect();
        for (k, c) in q.custom.iter_mut().enumerate() {
            *c = std::fs::read(
                self.root
                    .join(format!("Missions/Quick/QMBair_{}.ini", k + 2)),
            )
            .ok()
            .and_then(|d| crate::quick::custom_list(&SectFile::parse(&d), &q.air));
        }
        // The list chosen last (`[QMB] PlaneList`), if it is still there.
        q.list = std::fs::read_to_string(data_dir().join("qmb.ini"))
            .ok()
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.trim().strip_prefix("PlaneList"))
                    .and_then(|v| v.trim().parse().ok())
            })
            .filter(|&l: &usize| l < 2 || (l < 4 && q.custom[l - 2].is_some()))
            .unwrap_or(0);
        q.alpha = q.list == 1;
        q.map_names = properties_vfs(&self.vfs, "i18n/maps", &lang);
        q.weapon_names = properties_vfs(&self.vfs, "i18n/weapons", &lang);
        let first = q.air.first().map(|a| a.key.clone()).unwrap_or_default();
        let mut setup = crate::quick::Setup::new(&first, &first);
        q.maps = crate::quick::maps(&self.root, setup.red);
        setup.map = q.maps.first().cloned().unwrap_or_default();
        q.setup = Some(setup);
        let (tx, rx) = std::sync::mpsc::channel();
        let vfs = self.vfs.clone();
        let classes: Vec<String> = q.air.iter().map(|a| a.class.clone()).collect();
        std::thread::spawn(move || {
            let Ok(fms) = il2_data::FlightModels::open(&vfs) else {
                return;
            };
            let c = il2_data::Classes::new(&vfs, &fms.keys);
            let _ = tx.send(classes.iter().map(|k| c.has_cockpit(k)).collect());
        });
        q.player_rx = Some(rx);
        self.qmb_fix_targets();
        let w0 = self.qmb.setup.as_ref().map(|s| s.wings[0].plane.clone());
        if let Some(k) = w0 {
            self.qmb_set_plane(0, &k);
        }
        // The last mission flown comes back (`quicks/.last.quick`).
        if let Some(text) = std::fs::read(data_dir().join("quicks/.last.quick"))
            .ok()
            .map(|b| b.iter().map(|&c| c as char).collect::<String>())
        {
            self.qmb_load_text(&text);
        }
    }

    /// The aircraft offered to flight 0 (`player`) or the others, as indices into the list.
    fn qmb_planes(&self, player: bool) -> Vec<usize> {
        let q = &self.qmb;
        let ok = |i: usize| !player || q.player.as_ref().is_none_or(|p| p[i]);
        if let Some(keys) = q.list.checked_sub(2).and_then(|k| q.custom[k].as_ref()) {
            return keys
                .iter()
                .filter_map(|k| q.air.iter().position(|a| a.key == *k))
                .filter(|&i| ok(i))
                .collect();
        }
        let mut v: Vec<usize> = (0..q.air.len()).filter(|&i| ok(i)).collect();
        if q.alpha {
            v.sort_by(|&a, &b| q.names[&q.air[a].key].cmp(&q.names[&q.air[b].key]));
        }
        v
    }

    fn qmb_class(&self, key: &str) -> String {
        self.qmb
            .air
            .iter()
            .find(|a| a.key == key)
            .map(|a| a.class.clone())
            .unwrap_or_default()
    }

    /// The class's weapon sets (`Aircraft.getWeaponsRegistered`).
    fn qmb_weapons(&mut self, class: &str) -> Vec<String> {
        if let Some(v) = self.qmb.weapons.get(class) {
            return v.clone();
        }
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let mut v: Vec<String> = self
            .fms
            .as_ref()
            .and_then(|f| il2_data::Classes::new(&self.vfs, &f.keys).aircraft_weapons(class))
            .map(|w| w.loadouts.into_iter().map(|l| l.0).collect())
            .unwrap_or_default();
        if v.is_empty() {
            v.push("default".into());
        }
        self.qmb.weapons.insert(class.to_owned(), v.clone());
        v
    }

    /// A new aircraft for flight `i`, with its first weapon set.
    fn qmb_set_plane(&mut self, i: usize, key: &str) {
        let class = self.qmb_class(key);
        let first = self
            .qmb_weapons(&class)
            .first()
            .cloned()
            .unwrap_or_default();
        if let Some(s) = self.qmb.setup.as_mut() {
            s.wings[i].plane = key.to_owned();
            s.wings[i].weapon = first;
        }
    }

    /// `onTargetChange` / `checkNoneTarget`: keeps the target and level to ones with templates.
    fn qmb_fix_targets(&mut self) {
        let Some(s) = self.qmb.setup.as_mut() else {
            return;
        };
        let (t, l) = crate::quick::available(&self.root, &s.map, s.red);
        if !t[s.target] {
            s.target = t.iter().position(|&a| a).unwrap_or(0);
        }
        if s.target == 0 && !l[s.level] {
            s.level = l.iter().position(|&a| a).unwrap_or(0);
        }
        self.qmb.avail = (t, l);
    }

    /// OpenIL2's one-on-one dogfight: the Quick Mission Builder's player aircraft against one
    /// fighter of the other side from the nearest year, both at 2000 m, no target (the builder's
    /// "None" templates), and started straight away.
    fn dogfight(&mut self) {
        self.ensure_qmb();
        let Some(mut s) = self.qmb.setup.clone() else {
            return;
        };
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        // The two aircraft (`air.ini` keys and classes), looked up first.
        let picked = {
            let Some(fms) = self.fms.as_ref() else {
                self.status = "no flight models".into();
                return;
            };
            let c = il2_data::Classes::new(&self.vfs, &fms.keys);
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
            let fighter_class =
                |class: &str| c.interfaces(class).iter().any(|n| n == "TypeFighter");
            let air = &self.qmb.air;
            let entry = |key: &str| air.iter().find(|a| a.key == key);
            // Not a fighter (the builder starts on the first aircraft of the list, a bomber):
            // the first fighter of the player's side with a cockpit instead.
            let mut player = s.wings[0].plane.clone();
            let fighter = entry(&player).is_some_and(|a| fighter_class(&a.class));
            if !fighter {
                let side = if s.red { 1 } else { 2 };
                if let Some(a) = air.iter().find(|a| {
                    a.army == side && info(&a.class).is_some_and(|i| i.0) && c.has_cockpit(&a.class)
                }) {
                    player = a.key.clone();
                }
            }
            crate::quick::dogfight_enemy(air, &player, &info).map(|e| (player, e))
        };
        let Some((player, enemy)) = picked else {
            self.status = "no opponent for this aircraft".into();
            return;
        };
        if s.wings[0].plane != player {
            let class = self.qmb_class(&player);
            s.wings[0].plane = player.clone();
            s.wings[0].weapon = self
                .qmb_weapons(&class)
                .first()
                .cloned()
                .unwrap_or_default();
        }
        let class = self.qmb_class(&enemy);
        s.wings[8].plane = enemy.clone();
        s.wings[8].weapon = self
            .qmb_weapons(&class)
            .first()
            .cloned()
            .unwrap_or_default();
        s.wings[8].skill = 1;
        s.target = 0;
        s.situation = 0;
        s.defence = 0;
        s.diff = 0;
        s.altitude = crate::quick::ALTITUDES
            .iter()
            .position(|&a| a == 2000)
            .unwrap_or(s.altitude);
        s.pos_in_flight = 0;
        for (i, w) in s.wings.iter_mut().enumerate() {
            w.planes = u32::from(i == 0 || i == 8);
        }
        // A map with templates for this: the chosen one, else the first that has them.
        let fits = |root: &Path, map: &str, red: bool| {
            let (t, l) = crate::quick::available(root, map, red);
            t[0].then(|| l.iter().position(|&a| a)).flatten()
        };
        let mut level = fits(&self.root, &s.map, s.red);
        if level.is_none() {
            if let Some((map, l)) = self
                .qmb
                .maps
                .iter()
                .find_map(|m| fits(&self.root, m, s.red).map(|l| (m.clone(), l)))
            {
                s.map = map;
                level = Some(l);
            }
        }
        let Some(level) = level else {
            self.status = "no map has dogfight templates".into();
            return;
        };
        s.level = level;
        let name = |k: &str| self.qmb.names.get(k).cloned().unwrap_or(k.to_owned());
        eprintln!(
            "dogfight: {} against {} on {}",
            name(&player),
            name(&enemy),
            s.map
        );
        // An arranged duel: the enemy starts 3 km ahead and comes straight at the player.
        self.fly_setup_edit(s, &["--mark-enemies"], |doc| {
            let player = doc.player().map(str::to_owned);
            let enemy = doc
                .wings
                .iter()
                .find(|w| Some(w.name.as_str()) != player.as_deref())
                .map(|w| w.name.clone());
            if let (Some(p), Some(e)) = (player, enemy) {
                crate::quick::duel_start(doc, &p, &e, 3000.0);
            }
        });
    }

    /// Writes the mission for the setup and starts it.
    fn qmb_fly(&mut self) {
        let Some(s) = self.qmb.setup.clone() else {
            return;
        };
        self.fly_setup(s);
    }

    /// Writes the mission for `s` from one of its templates (picked at random) and starts it.
    fn fly_setup(&mut self, s: crate::quick::Setup) {
        self.fly_setup_with(s, &[]);
    }

    /// `fly_setup` with further command-line options for the flight.
    fn fly_setup_with(&mut self, s: crate::quick::Setup, extra: &[&str]) {
        self.fly_setup_edit(s, extra, |_| {});
    }

    /// Like `fly_setup_with`, with a last change to the written mission.
    fn fly_setup_edit(
        &mut self,
        s: crate::quick::Setup,
        extra: &[&str],
        edit: impl FnOnce(&mut il2_formats::mission_doc::MissionDoc),
    ) {
        let list = crate::quick::templates(&self.root, &s.map, &crate::quick::prefix(&s));
        if list.is_empty() {
            self.status = "no template for these choices".into();
            return;
        }
        let pick = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos() as usize)
            % list.len();
        let path = self
            .root
            .join("Missions/Quick")
            .join(&s.map)
            .join(&list[pick]);
        let written = self.qmb_write(&s, &path).and_then(|out| {
            let mut doc = il2_formats::mission_doc::MissionDoc::parse(
                &std::fs::read(&out).map_err(|e| e.to_string())?,
            );
            edit(&mut doc);
            std::fs::write(&out, doc.to_bytes()).map_err(|e| e.to_string())?;
            Ok(out)
        });
        match written {
            Ok(out) => {
                let mut args = vec!["--mission".into(), out.to_string_lossy().into_owned()];
                args.extend(extra.iter().map(|a| a.to_string()));
                self.launch(&args)
            }
            Err(e) => self.status = e,
        }
    }

    fn qmb_write(&mut self, s: &crate::quick::Setup, template: &Path) -> Result<PathBuf, String> {
        let text: String = std::fs::read(template)
            .map_err(|e| e.to_string())?
            .iter()
            .map(|&b| b as char)
            .collect();
        if self.fms.is_none() {
            self.fms = il2_data::FlightModels::open(&self.vfs).ok();
        }
        let fms = self.fms.as_ref().ok_or("no flight models")?;
        let c = il2_data::Classes::new(&self.vfs, &fms.keys);
        let air: Vec<Option<crate::quick::WingAir>> = s
            .wings
            .iter()
            .map(|w| {
                if w.planes == 0 {
                    return None;
                }
                let class = self
                    .qmb
                    .air
                    .iter()
                    .find(|a| a.key == w.plane)?
                    .class
                    .clone();
                let fmd = c
                    .aircraft(&class)
                    .and_then(|a| fms.sect_file(&a.flight_model).ok());
                let param = |k: &str, d: f64| {
                    fmd.as_ref()
                        .and_then(|f| f.get("Params", k))
                        .and_then(il2_formats::sectfile::atof)
                        .map_or(d, f64::from)
                };
                Some(crate::quick::WingAir {
                    vmin: param("Vmin", 200.0),
                    vmax: param("VmaxH", 500.0),
                    transport: c.interfaces(&class).iter().any(|i| i == "TypeTransport"),
                    class,
                })
            })
            .collect();
        let aaa = |class: &str| {
            let l = c.lineage(class);
            (!l.is_empty()).then(|| l.iter().any(|n| n == "AAA"))
        };
        let out = crate::quick::build(&text, s, &air, &aaa)?;
        let path = std::env::temp_dir().join("openil2_quick.mis");
        let bytes: Vec<u8> = out.chars().map(|c| c as u32 as u8).collect();
        std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// A label on the 1024 grid: `align` 0 left, 1 centred, 2 right, centred vertically in `hg`.
    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, x: f32, y: f32, wd: f32, hg: f32, align: u8, t: &str, c: [f32; 4]) {
        let tw = self.hud.text_width(t) * self.fs;
        let lh = self.hud.line_height() * self.fs;
        let tx = match align {
            0 => x,
            1 => x + (wd - tw) * 0.5,
            _ => x + wd - tw,
        };
        self.hud.text_sized(tx, y + (hg - lh) * 0.5, t, self.fs, c);
    }

    /// A round button of `buttons2` (row `ty`) centred at `x, y`; true when clicked.
    fn lamp(&mut self, x: f32, y: f32, size: f32, ty: f32, active: bool) -> bool {
        let (bx, by) = (x - size / 2.0, y - size / 2.0);
        let (cx, cy) = self.cursor;
        let hover = active && cx >= bx && cx <= bx + size && cy >= by && cy <= by + size;
        let tint = if active {
            [1.0; 4]
        } else {
            [0.55, 0.55, 0.55, 1.0]
        };
        self.hud.image(
            "buttons2",
            [if hover { 48.0 } else { 0.0 }, ty, 48.0, 48.0],
            bx,
            by,
            bx + size,
            by + size,
            tint,
        );
        hover && self.clicked
    }

    /// `GUIQuick`: two pages of flights and settings on the 1024×768 grid.
    fn draw_quick(&mut self, w: f32, h: f32) {
        self.ensure_qmb();
        if let Some(rx) = &self.qmb.player_rx {
            if let Ok(p) = rx.try_recv() {
                self.qmb.player = Some(p);
                self.qmb.player_rx = None;
                let list = self.qmb_planes(true);
                let ok = self.qmb.setup.as_ref().is_some_and(|s| {
                    list.iter()
                        .any(|&i| self.qmb.air[i].key == s.wings[0].plane)
                });
                if !ok {
                    if let Some(&i) = list.first() {
                        let k = self.qmb.air[i].key.clone();
                        self.qmb_set_plane(0, &k);
                    }
                }
            }
        }
        self.background(w, h);
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        let (px, py) = (0.0, y1024(32.0));
        self.panel(px, py, x1024(1024.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let lh = self.hud.line_height() * self.fs;
        let m = |v: f32| v * lh;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        let page2 = self.qmb.page2;
        let s = self
            .qmb
            .setup
            .clone()
            .unwrap_or_else(|| crate::quick::Setup::new("", ""));
        let sep = |me: &mut Self, x: f32, y: f32, wd: f32, hg: f32| {
            let (x0, y0) = (px + x1024(x), py + y1024(y));
            let x1 = x0 + if wd > 3.0 { x1024(wd) } else { wd };
            let y1 = y0 + if hg > 3.0 { y1024(hg) } else { hg };
            me.hud
                .image("basic", [0.0, 0.0, 1.0, 1.0], x0, y0, x1, y1, gray);
        };
        // Bottom bar.
        sep(self, 48.0, 630.0, 924.0, 2.5);
        for x in [150.0, 720.0, 875.0] {
            sep(self, x, 640.0, 1.0, 80.0);
        }
        for x in [457.0, 567.0] {
            sep(self, x, 640.0, 1.0, 47.0);
        }
        sep(self, 457.0, 686.0, 30.0, 2.0);
        sep(self, 537.0, 686.0, 30.0, 2.0);
        let mut bottom: Vec<(f32, &str, &str)> = vec![
            (0.0, "quick.BAC", "Back"),
            (143.0, "quick.LOD", "Load"),
            (285.0, "quick.SAV", "Save"),
            (427.0, "quick.FLY", "Fly"),
            (569.0, "quick.DIF", "Difficulty"),
        ];
        if page2 {
            bottom.push((853.0, "quick.STAT", "Stats"));
        } else {
            bottom.push((710.0, "quick.RES", "Reset"));
            bottom.push((853.0, "quick.GFC", "Next"));
        }
        for (x, k, d) in bottom {
            let t = self.s(k, d);
            self.label(
                px + x1024(x),
                py + y1024(633.0),
                x1024(170.0),
                m(2.0),
                1,
                &t,
                gray,
            );
        }
        let size = 48.0 * h / 768.0;
        let at = |x: f32, y: f32| (px + x1024(x), py + y1024(y));
        let (bx, by) = at(85.0, 689.0);
        let back = self.lamp(bx, by, size, 96.0, true);
        let (bx, by) = at(228.0, 689.0);
        if self.lamp(bx, by, size, 48.0, true) {
            self.combo_open = None;
            self.open_quick_files(false);
            return;
        }
        let (bx, by) = at(370.0, 689.0);
        if self.lamp(bx, by, size, 48.0, true) {
            self.combo_open = None;
            self.open_quick_files(true);
            return;
        }
        let (bx, by) = at(512.0, 689.0);
        let fly = self.lamp(bx, by, size, 192.0, true);
        let (bx, by) = at(654.0, 689.0);
        if self.lamp(bx, by, size, 48.0, true) {
            self.open_difficulty(Screen::Quick);
        }
        let mut reset = false;
        let mut next = false;
        if page2 {
            let (bx, by) = at(939.0, 689.0);
            if self.lamp(bx, by, size, 48.0, true) {
                self.combo_open = None;
                self.qmb_stats.career = crate::qmb_stats::Counts::load(&crate::pilots::pilot_dir());
                self.screen = Screen::QuickStats;
                return;
            }
        } else {
            let (bx, by) = at(796.0, 689.0);
            reset = self.lamp(bx, by, size, 96.0, true);
            let (bx, by) = at(939.0, 689.0);
            next = self.lamp(bx, by, size, 48.0, true);
        }
        // Flight rows.
        let skills: Vec<String> = [
            ("quick.ROO", "Rookie"),
            ("quick.EXP", "Average"),
            ("quick.VET", "Veteran"),
            ("quick.ACE", "Ace"),
        ]
        .iter()
        .map(|(k, d)| self.s(k, d))
        .collect();
        let (heads, rows): (Vec<f32>, Vec<(usize, f32)>) = if page2 {
            sep(self, 48.0, 500.0, 924.0, 2.0);
            sep(self, 48.0, 215.0, 924.0, 2.0);
            sep(self, 864.0, 288.0, 94.0, 2.0);
            sep(self, 958.0, 232.0, 2.0, 112.0);
            let t = self.s("quick.ADDFRI", "Additional Friendly");
            self.label(
                px + x1024(38.0),
                py + y1024(13.0),
                x1024(602.0),
                m(2.0),
                0,
                &t,
                gray,
            );
            let t = self.s("quick.ADDENM", "Additional Enemy");
            self.label(
                px + x1024(38.0),
                py + y1024(291.0),
                x1024(602.0),
                m(2.0),
                0,
                &t,
                gray,
            );
            let t = self.s("quick.ASET", "Advanced Setup");
            self.label(
                px + x1024(320.0),
                py + y1024(274.0),
                x1024(528.0),
                y1024(32.0),
                2,
                &t,
                gray,
            );
            let mut r: Vec<(usize, f32)> =
                (0..4).map(|k| (4 + k, 104.0 + 34.0 * k as f32)).collect();
            r.extend((0..4).map(|k| (12 + k, 352.0 + 34.0 * k as f32)));
            (vec![37.0, 320.0], r)
        } else {
            sep(self, 48.0, 500.0, 924.0, 2.0);
            sep(self, 48.0, 285.0, 924.0, 2.0);
            sep(self, 864.0, 130.0, 94.0, 2.0);
            sep(self, 864.0, 317.0, 94.0, 2.0);
            sep(self, 958.0, 110.0, 2.0, 56.0);
            sep(self, 958.0, 317.0, 2.0, 28.0);
            for (y, k, d) in [
                (13.0, "quick.YOU", "Your Flight:"),
                (108.0, "quick.FRI", "Friendly:"),
                (291.0, "quick.ENM", "Hostile:"),
            ] {
                let t = self.s(k, d);
                self.label(
                    px + x1024(38.0),
                    py + y1024(y),
                    x1024(602.0),
                    m(2.0),
                    0,
                    &t,
                    gray,
                );
            }
            let t = self.s("quick.ASET", "Advanced Setup");
            for y in [118.0, 298.0] {
                self.label(
                    px + x1024(320.0),
                    py + y1024(y),
                    x1024(528.0),
                    y1024(32.0),
                    2,
                    &t,
                    gray,
                );
            }
            let side = if s.red {
                self.s("quick.SEL_Allies", "Chose Side: Allies")
            } else {
                self.s("quick.SEL_Axis", "Chose Side: Axis")
            };
            self.label(
                px + x1024(566.0),
                py + y1024(21.0),
                x1024(362.0),
                m(2.0),
                2,
                &side,
                gray,
            );
            let mut r: Vec<(usize, f32)> = vec![(0, 70.0)];
            r.extend((0..3).map(|k| (1 + k, 175.0 + 34.0 * k as f32)));
            r.extend((0..4).map(|k| (8 + k, 352.0 + 34.0 * k as f32)));
            (vec![38.0, 143.0, 320.0], r)
        };
        for y in heads {
            for (x, wd, k, d) in [
                (43.0, 82.0, "quick.NUM", "Num."),
                (109.0, 160.0, "quick.SKI", "Skill"),
                (258.0, 274.0, "quick.PLA", "Aircraft"),
                (553.0, 196.0, "quick.TNT", "Loadout"),
            ] {
                let t = self.s(k, d);
                self.label(px + x1024(x), py + y1024(y), x1024(wd), m(2.0), 0, &t, gray);
            }
        }
        let side_lamp = if page2 {
            false
        } else {
            let (bx, by) = at(966.0, 39.0);
            self.lamp(bx, by, size, 0.0, true)
        };
        // Combos: (slot, x, y, width, items, enabled, selected).
        type Spec = (usize, f32, f32, f32, Vec<String>, Vec<bool>, usize);
        let mut specs: Vec<Spec> = Vec::new();
        let player_list = self.qmb_planes(true);
        let ai_list = self.qmb_planes(false);
        let plane_names = |list: &[usize]| -> Vec<String> {
            list.iter()
                .map(|&i| self.qmb.names[&self.qmb.air[i].key].clone())
                .collect()
        };
        let player_names = plane_names(&player_list);
        let ai_names = plane_names(&ai_list);
        let mut arm_flight = None;
        for &(i, y) in &rows {
            let wing = &s.wings[i];
            let nums: Vec<String> = if i == 0 {
                (1..=4).map(|n| n.to_string()).collect()
            } else {
                (0..=4).map(|n| n.to_string()).collect()
            };
            let nsel = if i == 0 {
                wing.planes.saturating_sub(1)
            } else {
                wing.planes
            } as usize;
            specs.push((100 + i * 4, 43.0, y, 55.0, nums, vec![], nsel));
            specs.push((
                101 + i * 4,
                109.0,
                y,
                140.0,
                skills.clone(),
                vec![],
                wing.skill as usize,
            ));
            let (list, names) = if i == 0 {
                (&player_list, &player_names)
            } else {
                (&ai_list, &ai_names)
            };
            let psel = list
                .iter()
                .position(|&k| self.qmb.air[k].key == wing.plane)
                .unwrap_or(0);
            specs.push((102 + i * 4, 258.0, y, 286.0, names.clone(), vec![], psel));
            let class = self.qmb_class(&wing.plane);
            let sets = self.qmb_weapons(&class);
            let shown: Vec<String> = sets
                .iter()
                .map(|w| {
                    self.qmb
                        .weapon_names
                        .get(&format!("{}.{w}", wing.plane))
                        .cloned()
                        .unwrap_or(w.clone())
                })
                .collect();
            let wsel = sets.iter().position(|x| *x == wing.weapon).unwrap_or(0);
            specs.push((103 + i * 4, 553.0, y, 388.0, shown, vec![], wsel));
            // `WButtonArming`: the flight's arming screen (`GUIAirArming` state 4), not for an
            // empty flight.
            let (bx, by) = at(975.0, y + 14.0);
            let a = 32.0 * h / 768.0;
            let on = wing.planes > 0;
            let (cx, cy) = self.cursor;
            let hover = on
                && (cx - bx).abs() <= a / 2.0
                && (cy - by).abs() <= a / 2.0
                && self.combo_open.is_none();
            self.hud.image(
                "buttons",
                [0.0, 48.0, 32.0, 32.0],
                bx - a / 2.0,
                by - a / 2.0,
                bx + a / 2.0,
                by + a / 2.0,
                if hover {
                    [1.2, 1.2, 1.2, 1.0]
                } else if on {
                    [1.0; 4]
                } else {
                    [0.55, 0.55, 0.55, 1.0]
                },
            );
            if hover && self.clicked {
                arm_flight = Some(i);
            }
        }
        let alts: Vec<String> = crate::quick::ALTITUDES
            .iter()
            .map(|a| a.to_string())
            .collect();
        if page2 {
            for (x, y, k, d) in [
                (318.0, 508.0, "quick.WEA", "Weather"),
                (609.0, 508.0, "quick.CLD", "Clouds [m]"),
                (48.0, 508.0, "quick.POSINWING", "Position in flight"),
                (609.0, 576.0, "quick.PLALST", "Plane List"),
            ] {
                let t = self.s(k, d);
                self.label(
                    px + x1024(x),
                    py + y1024(y),
                    x1024(120.0),
                    m(2.0),
                    0,
                    &t,
                    gray,
                );
            }
            let weather: Vec<String> = [
                ("quick.CLE", "Clear"),
                ("quick.GOO", "Good"),
                ("quick.HAZ", "Hazy"),
                ("quick.POO", "Poor"),
                ("quick.BLI", "Blind"),
                ("quick.RAI", "Rain/Snow"),
                ("quick.THU", "Thunder"),
            ]
            .iter()
            .map(|(k, d)| self.s(k, d))
            .collect();
            specs.push((1, 432.0, 508.0, 160.0, weather, vec![], s.weather));
            let clouds = crate::quick::CLOUDS.iter().map(|c| c.to_string()).collect();
            specs.push((2, 782.0, 508.0, 160.0, clouds, vec![], s.cloud));
            let pos = (1..=4).map(|n| n.to_string()).collect();
            let pos_on = (0..4).map(|k| k < s.wings[0].planes as usize).collect();
            specs.push((3, 222.0, 508.0, 80.0, pos, pos_on, s.pos_in_flight));
            // Standard, Alphabetical and the custom lists there are.
            let mut lists = vec![
                self.s("quick.STD", "Standard"),
                self.s("quick.ABC", "Alphabetical"),
            ];
            let mut ids = vec![0, 1];
            for (k, (key, d)) in [("quick.CUS1", "Custom 1"), ("quick.CUS2", "Custom 2")]
                .into_iter()
                .enumerate()
            {
                if self.qmb.custom[k].is_some() {
                    lists.push(self.s(key, d));
                    ids.push(k + 2);
                }
            }
            self.qmb.list_ids = ids.clone();
            specs.push((
                4,
                698.0,
                576.0,
                283.0,
                lists,
                vec![],
                ids.iter().position(|&l| l == self.qmb.list).unwrap_or(0),
            ));
        } else {
            for (x, y, wd, k, d) in [
                (598.0, 542.0, 192.0, "quick.MAP", "Map"),
                (318.0, 508.0, 100.0, "quick.ALT", "Altitude"),
                (318.0, 542.0, 100.0, "quick.SIT", "Situation"),
                (318.0, 576.0, 100.0, "quick.POS", "Diff. [m]"),
                (48.0, 508.0, 100.0, "quick.TAR", "Target"),
                (48.0, 576.0, 100.0, "quick.DEF", "Defence"),
                (598.0, 508.0, 100.0, "quick.TIM", "Time"),
            ] {
                let t = self.s(k, d);
                self.label(px + x1024(x), py + y1024(y), x1024(wd), m(2.0), 0, &t, gray);
            }
            self.label(
                px + x1024(783.0),
                py + y1024(508.0),
                x1024(8.0),
                m(2.0),
                1,
                ":",
                gray,
            );
            let targets: Vec<String> = crate::quick::TARGETS
                .iter()
                .map(|t| self.s(&format!("quick.{t}"), t))
                .collect();
            specs.push((
                10,
                139.0,
                508.0,
                160.0,
                targets,
                self.qmb.avail.0.to_vec(),
                s.target,
            ));
            if s.target == 0 {
                let t = self.s("quick.+/-", "Pos.");
                self.label(
                    px + x1024(48.0),
                    py + y1024(542.0),
                    x1024(100.0),
                    m(2.0),
                    0,
                    &t,
                    gray,
                );
                let levels = ["=", "+", "-"].iter().map(|x| x.to_string()).collect();
                specs.push((
                    11,
                    139.0,
                    542.0,
                    160.0,
                    levels,
                    self.qmb.avail.1.to_vec(),
                    s.level,
                ));
            }
            let def = vec![self.s("quick.NOND", "None"), self.s("quick.AAA", "AAA")];
            specs.push((12, 139.0, 576.0, 160.0, def, vec![], s.defence));
            specs.push((13, 422.0, 508.0, 160.0, alts, vec![], s.altitude));
            let sits = vec![
                self.s("quick.NON", "None"),
                self.s("quick.ADV", "Advantage"),
                self.s("quick.DIS", "Disadvantage"),
            ];
            specs.push((14, 422.0, 542.0, 160.0, sits, vec![], s.situation));
            let diffs = crate::quick::DIFFS.iter().map(|d| d.to_string()).collect();
            specs.push((15, 422.0, 576.0, 160.0, diffs, vec![], s.diff));
            let hours = (0..24).map(|h| format!("{h:02}")).collect();
            specs.push((16, 702.0, 508.0, 80.0, hours, vec![], s.hour as usize));
            let mins = ["00", "15", "30", "45"]
                .iter()
                .map(|x| x.to_string())
                .collect();
            specs.push((17, 792.0, 508.0, 80.0, mins, vec![], s.mins as usize));
            let maps: Vec<String> = self
                .qmb
                .maps
                .iter()
                .map(|k| self.qmb.map_names.get(k).cloned().unwrap_or(k.clone()))
                .collect();
            let msel = self.qmb.maps.iter().position(|k| *k == s.map).unwrap_or(0);
            specs.push((18, 598.0, 576.0, 370.0, maps, vec![], msel));
        }
        let fh = m(1.7);
        for (slot, x, y, wd, items, _, sel) in &specs {
            let v = items.get(*sel).cloned().unwrap_or_default();
            self.combo(*slot, px + x1024(*x), py + y1024(*y), x1024(*wd), fh, &v);
        }
        let mut chosen = None;
        if let Some(slot) = open {
            if let Some((_, x, y, wd, items, on, sel)) = specs.iter().find(|sp| sp.0 == slot) {
                if !items.is_empty() {
                    let rows = if slot >= 100 { 16 } else { 14 };
                    let r = self.combo_list(
                        px + x1024(*x),
                        py + y1024(*y),
                        fh,
                        x1024(*wd).max(x1024(200.0)),
                        items,
                        on,
                        *sel,
                        click,
                        rows,
                        h,
                    );
                    if let Some(i) = r {
                        chosen = Some((slot, i));
                        self.combo_open = None;
                    } else if click {
                        self.combo_open = None;
                    }
                }
            } else {
                self.combo_open = None;
            }
        }
        if let Some((slot, i)) = chosen {
            self.qmb_choose(slot, i, &player_list, &ai_list);
        }
        if side_lamp {
            if let Some(st) = self.qmb.setup.as_mut() {
                st.red = !st.red;
                let maps = crate::quick::maps(&self.root, st.red);
                if !maps.contains(&st.map) {
                    st.map = maps.first().cloned().unwrap_or_default();
                }
                self.qmb.maps = maps;
            }
            self.qmb_fix_targets();
        }
        if reset {
            let p = self
                .qmb_planes(true)
                .first()
                .map(|&i| self.qmb.air[i].key.clone());
            let a = self
                .qmb_planes(false)
                .first()
                .map(|&i| self.qmb.air[i].key.clone());
            if let (Some(p), Some(a), Some(old)) = (p, a, self.qmb.setup.as_ref()) {
                let mut n = crate::quick::Setup::new(&p, &a);
                n.red = old.red;
                n.map = old.map.clone();
                n.target = old.target;
                n.level = old.level;
                self.qmb.setup = Some(n);
                for i in 0..16 {
                    let k = if i == 0 { p.clone() } else { a.clone() };
                    self.qmb_set_plane(i, &k);
                }
            }
        }
        if next {
            self.qmb.page2 = true;
            self.combo_open = None;
        }
        if back {
            if page2 {
                self.qmb.page2 = false;
            } else {
                self.screen = Screen::Main;
            }
            self.combo_open = None;
        }
        if let Some(f) = arm_flight {
            self.combo_open = None;
            self.open_arming_qmb(f);
            return;
        }
        if fly {
            // The builder keeps its last mission (`save(true)`: `quicks/.last.quick`).
            if let Some(s) = &self.qmb.setup {
                let _ = loadsave_screen::write(".last", &s.to_quick());
            }
            self.qmb_fly();
        }
    }

    /// A saved state taken into the builder (`GUIQuick.load`): unknown aircraft, loadouts and
    /// maps fall back to the first offered.
    fn qmb_load_text(&mut self, text: &str) -> bool {
        let Some(mut s) = self.qmb.setup.clone() else {
            return false;
        };
        if s.load_quick(text).is_none() {
            return false;
        }
        let maps = crate::quick::maps(&self.root, s.red);
        if !maps.iter().any(|m| m.eq_ignore_ascii_case(&s.map)) {
            s.map = maps.first().cloned().unwrap_or_default();
        } else if let Some(m) = maps.iter().find(|m| m.eq_ignore_ascii_case(&s.map)) {
            s.map = m.clone();
        }
        self.qmb.maps = maps;
        let player = self.qmb_planes(true);
        let ai = self.qmb_planes(false);
        for i in 0..16 {
            let offered = if i == 0 { &player } else { &ai };
            let key = s.wings[i].plane.clone();
            if !offered.iter().any(|&k| self.qmb.air[k].key == key) {
                let first = offered
                    .first()
                    .map(|&k| self.qmb.air[k].key.clone())
                    .unwrap_or_default();
                s.wings[i].plane = first;
                s.wings[i].weapon.clear();
            }
            let class = self.qmb_class(&s.wings[i].plane);
            let sets = self.qmb_weapons(&class);
            if !sets.contains(&s.wings[i].weapon) {
                s.wings[i].weapon = sets.first().cloned().unwrap_or_else(|| "default".into());
            }
        }
        s.pos_in_flight = s
            .pos_in_flight
            .min(s.wings[0].planes.saturating_sub(1) as usize);
        self.qmb.setup = Some(s);
        self.qmb_fix_targets();
        true
    }

    /// Applies item `i` chosen in the QMB drop-down `slot`.
    fn qmb_choose(&mut self, slot: usize, i: usize, player: &[usize], ai: &[usize]) {
        if slot >= 100 {
            let (f, kind) = ((slot - 100) / 4, (slot - 100) % 4);
            match kind {
                0 => {
                    let Some(s) = self.qmb.setup.as_mut() else {
                        return;
                    };
                    s.wings[f].planes = if f == 0 { i as u32 + 1 } else { i as u32 };
                    if f == 0 {
                        s.pos_in_flight = s.pos_in_flight.min(i);
                    }
                }
                1 => {
                    if let Some(s) = self.qmb.setup.as_mut() {
                        s.wings[f].skill = i as u8;
                    }
                }
                2 => {
                    let list = if f == 0 { player } else { ai };
                    if let Some(&k) = list.get(i) {
                        let key = self.qmb.air[k].key.clone();
                        self.qmb_set_plane(f, &key);
                    }
                }
                _ => {
                    let plane = self.qmb.setup.as_ref().map(|s| s.wings[f].plane.clone());
                    let class = self.qmb_class(&plane.unwrap_or_default());
                    let sets = self.qmb_weapons(&class);
                    if let (Some(s), Some(w)) = (self.qmb.setup.as_mut(), sets.get(i)) {
                        s.wings[f].weapon = w.clone();
                    }
                }
            }
            return;
        }
        if slot == 4 {
            let list = self.qmb.list_ids.get(i).copied().unwrap_or(0);
            self.qmb.list = list;
            self.qmb.alpha = list == 1;
            let _ = std::fs::create_dir_all(data_dir());
            let _ = std::fs::write(
                data_dir().join("qmb.ini"),
                format!("[QMB]\nPlaneList {list}\n"),
            );
            // Flights whose aircraft the new list lacks take its first.
            for f in 0..16 {
                let list = self.qmb_planes(f == 0);
                let Some(plane) = self.qmb.setup.as_ref().map(|s| s.wings[f].plane.clone()) else {
                    return;
                };
                if !list.iter().any(|&k| self.qmb.air[k].key == plane) {
                    if let Some(&k) = list.first() {
                        let key = self.qmb.air[k].key.clone();
                        self.qmb_set_plane(f, &key);
                    }
                }
            }
            return;
        }
        let maps = self.qmb.maps.clone();
        let Some(s) = self.qmb.setup.as_mut() else {
            return;
        };
        match slot {
            1 => s.weather = i,
            2 => s.cloud = i,
            3 => s.pos_in_flight = i,
            10 => s.target = i,
            11 => s.level = i,
            12 => s.defence = i,
            13 => s.altitude = i,
            14 => s.situation = i,
            15 => s.diff = i,
            16 => s.hour = i as u32,
            17 => s.mins = i as u32,
            18 => s.map = maps.get(i).cloned().unwrap_or_default(),
            _ => {}
        }
        if matches!(slot, 10 | 18) {
            self.qmb_fix_targets();
        }
    }
}

impl ApplicationHandler for Menu {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.renderer.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(crate::window_attributes(self.windowed, el))
                .expect("window"),
        );
        let mut r = Renderer::new(window.clone());
        if let Some(a) = &self.hud.atlas {
            r.set_overlay_atlas(a);
        }
        self.renderer = Some(r);
        self.window = Some(window);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.music_last).as_secs_f64().min(0.5);
        self.music_last = now;
        let mut music_busy = false;
        if let Some((a, p)) = self.music.as_mut() {
            p.tick(a, &self.vfs, dt);
            music_busy = p.busy(a);
        }
        if let Some(c) = self.child.as_mut() {
            if let Ok(Some(status)) = c.try_wait() {
                if !status.success() {
                    self.status = format!("the flight ended with {status}");
                }
                self.child = None;
                // …and its end brings it back (`music POP`, `music PLAY`).
                if let Some((a, p)) = self.music.as_mut() {
                    a.volume = 1.0;
                    p.settings = crate::setup::Setup::load(&data_dir()).music_settings();
                    p.pop(a, &self.vfs);
                    p.play(a);
                }
                self.finish_flight();
                if let Some(w) = &self.window {
                    w.set_visible(true);
                    w.request_redraw();
                }
            }
            el.set_control_flow(ControlFlow::WaitUntil(
                std::time::Instant::now() + std::time::Duration::from_millis(200),
            ));
        } else if music_busy {
            // The music's fade and play list move on without input.
            el.set_control_flow(ControlFlow::WaitUntil(
                std::time::Instant::now() + std::time::Duration::from_millis(100),
            ));
        } else {
            el.set_control_flow(ControlFlow::Wait);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                self.request();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                self.clicked = true;
                self.held = true;
                self.request();
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                self.held = false;
                self.request();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                self.held_right = state == ElementState::Pressed;
                self.request();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.wheel = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                };
                self.request();
            }
            WindowEvent::ModifiersChanged(m) => {
                let st = m.state();
                self.mods = if st.control_key() {
                    2
                } else if st.alt_key() {
                    3
                } else if st.shift_key() {
                    1
                } else {
                    0
                };
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && matches!(
                        self.screen,
                        Screen::Builder
                            | Screen::Difficulty
                            | Screen::Arming
                            | Screen::Controls
                            | Screen::Setup
                            | Screen::SetupVideo
                            | Screen::SetupSound
                            | Screen::SetupInput
                            | Screen::SetupVideo3d
                            | Screen::SetupMisc
                            | Screen::SetupNet
                            | Screen::Net
                            | Screen::NetJoin
                            | Screen::NetServer
                            | Screen::NetLobby
                            | Screen::Training
                            | Screen::Credits
                            | Screen::Pilots
                            | Screen::ViewTypes
                            | Screen::ObjInfo
                            | Screen::ObjView
                    )
                {
                    if let PhysicalKey::Code(k) = event.physical_key {
                        self.keys.push(k);
                    }
                    if let Some(t) = &event.text {
                        self.typed.push_str(t);
                    }
                    self.request();
                } else if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                {
                    if self.screen == Screen::Main {
                        el.exit();
                    } else {
                        self.screen = Screen::Main;
                    }
                    self.request();
                }
            }
            WindowEvent::RedrawRequested => {
                let Some((w, h)) = self
                    .renderer
                    .as_ref()
                    .map(|r| (r.size().0 as f32, r.size().1 as f32))
                else {
                    return;
                };
                self.draw(w, h);
                self.keys.clear();
                self.typed.clear();
                self.clicked = false;
                self.wheel = 0.0;
                self.last_cursor = self.cursor;
                let r = self.renderer.as_mut().expect("renderer");
                if std::mem::take(&mut self.atlas_dirty) {
                    if let Some(a) = &self.hud.atlas {
                        r.set_overlay_atlas(a);
                    }
                }
                r.set_overlay(self.hud.finish());
                let mut r = self.renderer.take().expect("renderer");
                self.frame3d(&mut r, false);
                self.renderer = Some(r);
            }
            _ => {}
        }
    }
}

impl Menu {
    /// Reads the finished flight's result: shows it, and moves a career on after a success.
    fn finish_flight(&mut self) {
        let Some((path, career)) = self.pending.take() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let success = text.lines().any(|l| l == "result success");
        let dgen = self.screen == Screen::Dynamic
            || (self.screen == Screen::Briefing && self.brief.as_ref().is_some_and(|b| b.dgen));
        if self.screen == Screen::Briefing {
            if let Some(m) = self.brief.as_ref().map(|b| b.mission.clone()) {
                self.debrief = Some(self.read_debrief(&text, &m, career));
                self.screen = Screen::Stats;
            }
        }
        // A Quick Mission Builder flight: its debriefing, and its figures go into the builder's
        // statistics (`GUISingleStat.doNext` → `qmbMissionComplete`).
        if self.screen == Screen::Quick {
            self.qmb_stats.complete(&crate::pilots::pilot_dir(), &text);
            let m = self.flown.clone();
            let mut d = self.read_debrief(&text, &m, false);
            d.quick = true;
            self.debrief = Some(d);
            self.screen = Screen::Stats;
        }
        self.status = if success {
            self.s("single.Complete", "Mission Complete")
        } else {
            self.s("single.Failed", "Mission Failed")
        };
        // A completed sortie keeps its damage for the next one (`GUIDGenDeBriefing.saveCampaign`).
        if success {
            if let Some(key) = self.damage_key(dgen, career) {
                let map = self.mission_map(&self.flown.clone());
                save_damage(&key, &map, &text);
            }
        }
        if dgen {
            self.update_roster(&text);
            self.dynamic.sorties += 1;
            self.dynamic.won += success as u32;
            self.dynamic.last_won = success;
            self.dynamic.front += front_step(&text);
            let _ = std::fs::create_dir_all(crate::pilots::pilot_dir());
            let _ = std::fs::write(
                dgen_path(),
                format!(
                    "sorties {}\nwon {}\nop {}\nlast {}\nsquadron {}\nfront {}\n",
                    self.dynamic.sorties,
                    self.dynamic.won,
                    self.dynamic.last_op,
                    if success { "won" } else { "lost" },
                    self.dynamic.squadron.as_deref().unwrap_or(""),
                    self.dynamic.front
                ),
            );
        }
        if career {
            self.career.flown += 1;
            if success {
                let num = |k: &str| -> Vec<f64> {
                    text.lines()
                        .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix(' ')))
                        .map(|r| {
                            r.split_whitespace()
                                .filter_map(|x| x.parse().ok())
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let score = num("score").first().copied().unwrap_or(0.0) as i32;
                let kills = num("kills");
                let friendly = num("friendly").first().copied().unwrap_or(0.0) as u32;
                let rank = self.career.rank;
                self.career.mission_complete(
                    self.career.score + score,
                    kills.first().copied().unwrap_or(0.0),
                    kills.get(1).copied().unwrap_or(0.0) as u32,
                    friendly,
                );
                self.status += &format!("   Score {score:+}");
                if self.career.rank > rank {
                    self.status += "   Promoted!";
                }
                self.career.won += 1;
                self.career.stage += 1;
            }
            save_career(&self.career);
            self.careers = load_careers();
        }
    }

    /// Applies the flight to the roster shown and saves it (`roster`).
    fn update_roster(&mut self, report: &str) {
        let flight = crate::roster::sorties(report);
        if flight.is_empty() || self.dynamic.roster.is_empty() {
            return;
        }
        let Some((theater, _)) = self.dynamic.roster_key.rsplit_once('_') else {
            return;
        };
        let theater = theater.to_owned();
        let country = roster_country(&self.root, &theater, self.dynamic.red);
        let rec = crate::roster::Recruiter::new(&self.root.join("DGen"), &country);
        let mut rng = crate::roster::Rng(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(11, |d| d.as_nanos() as u64)
                | 1,
        );
        let date = self.dynamic.date.clone();
        let fighter = match self.dynamic.rows.get(self.dynamic.row).map(|r| r.1.clone()) {
            Some(class) => self.info(&class).1,
            None => true,
        };
        let cc = country.to_ascii_lowercase();
        // DGen's promotion and replacement limits: one ladder for Pacific campaigns, one for
        // the rest.
        let pacific = match &self.dynamic.loaded {
            Some(t) => crate::dgen::pacific_campaign(t, &cc),
            None => crate::dgen::load(&self.root, &theater)
                .is_ok_and(|t| crate::dgen::pacific_campaign(&t, &cc)),
        };

        // The player's history before the flight (what it adds goes to the logbook).
        let had = self.dynamic.roster.first().map_or(0, |p| p.events.len());
        let player = self
            .dynamic
            .roster
            .first()
            .map(|p| (p.first.clone(), p.last.clone()));
        let dir = roster_dir(&theater, self.dynamic.red);
        let mut archive = std::fs::read(dir.join("archive.dat"))
            .map(|d| crate::roster::parse(&d.iter().map(|&b| b as char).collect::<String>()))
            .unwrap_or_default();
        let (gone, mut news, skipped) = crate::roster::apply(
            &mut self.dynamic.roster,
            &mut archive,
            &flight,
            &date,
            &rec,
            &mut rng,
            fighter,
            pacific,
            &cc[..cc.len().min(2)],
            crate::dgen::Options::read(&self.root).historical_ranks,
        );
        archive.extend(gone.iter().cloned());
        save_roster(&dir, &self.dynamic.roster, &archive);
        // The logbook (`logbook.dat`, `GUIDGenPilotDetail`): the date, the aircraft, the
        // operation, what befell the player, and the time flown.
        let me = self.dynamic.roster.iter().chain(&gone).find(|p| {
            player
                .as_ref()
                .is_some_and(|(f, l)| p.first == *f && p.last == *l)
        });
        let events: Vec<String> = me
            .map(|p| {
                p.events
                    .iter()
                    .skip(had)
                    .map(|e| e.split_once(' ').map_or(e.clone(), |(_, r)| r.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let minutes = report
            .lines()
            .find_map(|l| l.strip_prefix("minutes ")?.trim().parse::<f64>().ok())
            .unwrap_or(0.0);
        let class = self
            .dynamic
            .rows
            .get(self.dynamic.row)
            .map(|r| r.1.trim_start_matches("air.").to_owned())
            .unwrap_or_default();
        let mission = if self.dynamic.last_op.is_empty() {
            theater.clone()
        } else {
            format!("{theater}: {}", self.dynamic.last_op)
        };
        let entry = dgen_screen::LogEntry {
            date: date.clone(),
            plane: class,
            mission,
            events,
            flight_time: dgen_screen::flight_time(minutes),
        };
        let path = roster_dir(&theater, self.dynamic.red).join("logbook.dat");
        let mut old = std::fs::read(&path).unwrap_or_default();
        old.extend(
            dgen_screen::write_log_entry(&entry)
                .chars()
                .map(|c| c as u32 as u8),
        );
        let _ = std::fs::write(&path, old);
        if skipped > 0 {
            // The campaign moves on a day per mission flown without the player (a day is two
            // sorties).
            self.dynamic.sorties += 2 * skipped;
            news.push(format!("The squadron flew {skipped} missions without you"));
        }
        self.dynamic.news = news;
    }

    fn request(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

/// The menu's own entry point.
pub fn run(root: PathBuf, windowed: bool) {
    let vfs = Vfs::open_install(&root).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1)
    });
    let mut menu = Menu::new(root, vfs);
    menu.windowed = windowed || !menu.setup.full;
    menu.music_allowed = true;
    let el = winit::event_loop::EventLoop::new().expect("event loop");
    el.run_app(&mut menu).expect("run");
    let _ = &menu.vfs;
}

/// Renders one menu screen (`main`, `single`, `quick`) offscreen to a PNG (tests, docs).
pub fn screenshot(root: PathBuf, screen: &str, out: &Path) {
    let vfs = Vfs::open_install(&root).unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1)
    });
    let mut menu = Menu::new(root, vfs);
    if screen == "write-dogfight" {
        // The 1-on-1 dogfight's mission: prints the flight's arguments.
        menu.dry_run = true;
        menu.dogfight();
        if !menu.status.is_empty() {
            eprintln!("{}", menu.status);
        }
        return;
    }
    if let Some(spec) = screen.strip_prefix("write-dynamic:") {
        // `write-dynamic:Theater/red|blue/air.CLASS[/seed]`: generates a sortie and prints its path
        // (`/`, as `--menu-shot` splits its argument at commas).
        let mut it = spec.split('/');
        let (th, side, class) = (
            it.next().unwrap_or("Bagration"),
            it.next().unwrap_or("red"),
            it.next().unwrap_or("air.YAK_9D"),
        );
        let seed: u64 = it.next().and_then(|v| v.parse().ok()).unwrap_or(12345);
        let t = crate::dgen::load(&menu.root, th).expect("theater");
        let classes: Vec<String> = t
            .planes
            .iter()
            .map(|p| format!("air.{}", p.1))
            .chain([class.to_owned()])
            .collect();
        for c in classes {
            menu.info(&c);
        }
        let infos = menu.plane_info.borrow().clone();
        let lookup = move |c: &str| infos.get(c).cloned().unwrap_or((0, true, None));
        let world = crate::dgen::World {
            vfs: &menu.vfs,
            root: &menu.root,
            plane_info: &lookup,
            regiment: None,
            front: 0,
        };
        match crate::dgen::generate(
            &world,
            &t,
            if side == "red" { 1 } else { 2 },
            class,
            0,
            seed,
            "",
            false,
        ) {
            Ok((text, summary, _)) => {
                let path = std::env::temp_dir().join("openil2_dynamic.mis");
                std::fs::write(
                    &path,
                    text.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>(),
                )
                .expect("write");
                println!("{}\n{summary}", path.display());
            }
            Err(e) => eprintln!("{e}"),
        }
        return;
    }
    if screen == "write-quick" {
        // Writes the default quick mission (first template) and prints its path.
        menu.ensure_qmb();
        let s = menu.qmb.setup.clone().expect("setup");
        let list = crate::quick::templates(&menu.root, &s.map, &crate::quick::prefix(&s));
        let Some(t) = list.first() else {
            eprintln!("no quick mission template");
            return;
        };
        let path = menu.root.join("Missions/Quick").join(&s.map).join(t);
        match menu.qmb_write(&s, &path) {
            Ok(p) => println!("{}", p.display()),
            Err(e) => eprintln!("{e}"),
        }
        return;
    }
    if let Some(addr) = screen.strip_prefix("net-fetch:") {
        // Fetches a server's mission as the menu's Join does and shows what follows.
        menu.net_fetch = Some(net_screen::Fetch::start(
            menu.vfs.clone(),
            addr.to_owned(),
            "Tester".into(),
            String::new(),
        ));
        let t0 = std::time::Instant::now();
        while menu.net_fetch.is_some() && t0.elapsed().as_secs() < 40 {
            menu.poll_fetch();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!(
            "net-fetch: briefing {}, status {:?}",
            menu.screen == Screen::Briefing,
            menu.status
        );
        if let Some(d) = &menu.net_df {
            eprintln!("net-fetch: {} born places", d.born.len());
        }
    }
    menu.screen = match screen {
        _ if screen.starts_with("net-fetch:") => menu.screen,
        "single" => Screen::Single,
        "single-open" => {
            // The country drop-down open, for checking the list's look.
            menu.combo_open = Some(0);
            Screen::Single
        }
        "quick" => Screen::Quick,
        "quick-arming" => {
            menu.ensure_qmb();
            menu.open_arming_qmb(8);
            menu.screen
        }
        "quick-load" | "quick-save" => {
            menu.ensure_qmb();
            menu.open_quick_files(screen == "quick-save");
            menu.screen
        }
        "career" => Screen::Career,
        "career-new" => Screen::CareerNew,
        "career-stats" => Screen::CareerStats,
        "tracks" => Screen::Tracks,
        "difficulty" => Screen::Difficulty,
        "setup" => Screen::Setup,
        "view-objects" => Screen::ViewTypes,
        "objects" | "object-view" => {
            menu.open_objects_shot(screen == "object-view");
            menu.screen
        }
        "pilots" => {
            menu.open_pilots();
            Screen::Pilots
        }
        "credits" => {
            menu.open_credits();
            Screen::Credits
        }
        "training" => {
            menu.open_training();
            Screen::Training
        }
        "setup-video" => {
            menu.setup_edit = menu.setup;
            Screen::SetupVideo
        }
        "setup-sound" => Screen::SetupSound,
        "net" => Screen::Net,
        "net-join" => Screen::NetJoin,
        "net-search" => {
            menu.net_search = net_screen::LanSearch::start();
            Screen::NetJoin
        }
        "net-host-brief" | "net-host-lobby" => {
            // Create for the first co-op mission: the host's briefing, or its lobby.
            let missions = net_screen::coop_missions_for_shot(&menu.root);
            if let Some(m) = missions.first() {
                menu.open_host_briefing_for_shot(m.clone());
            }
            if screen == "net-host-lobby" {
                Screen::NetLobby
            } else {
                Screen::Briefing
            }
        }
        "net-lobby" | "net-brief" => {
            // A co-op host's places, made up: a red flight of four (the host and one pilot in
            // it), a blue pair. `net-brief`: the server's briefing of a co-op mission for the
            // red place picked.
            let mut l = net_screen::Lobby::ask("127.0.0.1:9").expect("socket");
            let place = |wing: &str, slot, class: &str, army| crate::net::Place {
                wing: wing.into(),
                slot,
                class: class.into(),
                army,
            };
            let mut v = Vec::new();
            for k in 0..4 {
                v.push(crate::net::LobbyPlace {
                    place: place("r0100", k, "air.YAK_3", 1),
                    pilot: ["Host", "", "Ivan", ""][k].into(),
                });
            }
            for k in 0..2 {
                v.push(crate::net::LobbyPlace {
                    place: place("g0111", k, "air.BF_109G6", 2),
                    pilot: String::new(),
                });
            }
            l.places = Some(v);
            l.sel = Some(1);
            l.mission = "Missions/Net/coop/1/IBCo-op1-GulfEscort.mis".into();
            menu.net_lobby = Some(l);
            if screen == "net-brief" && menu.open_net_briefing() {
                Screen::Briefing
            } else {
                Screen::NetLobby
            }
        }
        "net-df" | "net-df-arm" => {
            // A dogfight joined over the original protocol: the first shipped dogfight
            // mission's briefing with its second born place picked; `net-df-arm` its arming.
            let dir = menu.root.join("Missions/Net/dogfight/1");
            let mis = std::fs::read_dir(&dir)
                .ok()
                .and_then(|r| {
                    let mut v: Vec<_> = r
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|x| x == "mis"))
                        .collect();
                    v.sort();
                    v.into_iter().next()
                })
                .expect("a dogfight mission");
            let text = std::fs::read_to_string(&mis).unwrap_or_default();
            let file = il2_net::mission::SectFile::parse(&text);
            let born = crate::net_server::born_places(&file);
            let lists = (0..born.len())
                .map(|n| crate::net_server::born_aircraft(&file, n))
                .collect();
            let props = properties_file(&mis.with_extension(""), &language());
            let raw = props.get("Description").cloned().unwrap_or_default();
            let army = born.get(1).map_or(0, |b| b.army);
            menu.net_df = Some(net_screen::NetDogfight {
                raw: raw.clone(),
                born,
                lists,
                sel: Some(1),
                air: None,
            });
            let path = mis.display().to_string();
            menu.open_briefing(&path, crate::briefing::army_text(&raw, army), false);
            if let Some(b) = menu.brief.as_mut() {
                b.net = true;
                b.army = army;
            }
            if screen == "net-df-arm" {
                menu.open_arming_df();
                Screen::Arming
            } else {
                Screen::Briefing
            }
        }
        "arming-looks" => {
            // A P-51D of a US squadron: Pilot and Noseart lists.
            menu.open_arming_net(&crate::net::Place {
                wing: "usa0100".into(),
                slot: 0,
                class: "air.P_51D20NA".into(),
                army: 1,
            });
            Screen::Arming
        }
        "net-arming" => {
            // A co-op place's arming (state 3): a P-47 of the 1st US squadron.
            menu.open_arming_net(&crate::net::Place {
                wing: "usa0100".into(),
                slot: 1,
                class: "air.P_47D27".into(),
                army: 1,
            });
            Screen::Arming
        }
        "awards" => {
            // A Russian career's first five awards.
            menu.open_awards("ru", &[1, 2, 3, 4, 5], Screen::Main);
            Screen::Awards
        }
        "net-server" => {
            menu.net_missions = net_screen::missions_for_shot(&menu.root);
            Screen::NetServer
        }
        "net-coop" => {
            menu.net_coop = true;
            menu.net_missions = net_screen::coop_missions_for_shot(&menu.root);
            menu.net_mission_changed();
            Screen::NetServer
        }
        "setup-net" => {
            menu.open_net_setup();
            Screen::SetupNet
        }
        "setup-misc" => {
            menu.open_misc();
            Screen::SetupMisc
        }
        "setup-video3d" => {
            menu.open_video3d();
            Screen::SetupVideo3d
        }
        "setup-input" => {
            menu.open_input();
            Screen::SetupInput
        }
        "controls" => {
            menu.open_controls();
            menu.ctrl_sel = Some(1);
            Screen::Controls
        }
        "controls-axes" => {
            // Scrolled to the stick's commands, Power waiting for an axis.
            menu.open_controls();
            menu.scroll[0] = usize::MAX;
            menu.ctrl_axis = Some((0, Vec::new()));
            Screen::Controls
        }
        "arming" => {
            // The first single mission's briefing, then its Arming screen.
            let first = menu
                .single
                .first()
                .and_then(|c| c.items.first())
                .and_then(|p| p.missions.first())
                .map(|m| (m.path.clone(), m.briefing.clone()));
            // Tests: another mission (`IL2_SHOT_MISSION`).
            let first = match std::env::var("IL2_SHOT_MISSION") {
                Ok(p) => Some((p, String::new())),
                Err(_) => first,
            };
            if let Some((path, text)) = first {
                menu.open_briefing(&path, text, false);
                menu.open_arming(Screen::Briefing);
            }
            menu.screen
        }
        "dynamic" => Screen::Dynamic,
        "dgen-squadron" | "dgen-squadron-brief" => {
            // A German campaign's squadrons (`squadronsDeC.dat`), the first chosen.
            menu.dynamic.red = false;
            menu.dynamic.squadrons = menu.dgen_squadrons("squadronsDeC.dat");
            menu.dynamic.squadron = menu.dynamic.squadrons.first().map(|s| s.0.clone());
            if screen == "dgen-squadron" {
                Screen::Dynamic
            } else {
                let rows = menu.dgen_rows();
                if let Some((t, class, _)) = rows.first().cloned() {
                    menu.dynamic.sel = menu
                        .dynamic
                        .theaters
                        .iter()
                        .position(|x| *x == t)
                        .unwrap_or(0);
                    menu.dgen_generate(&class);
                }
                eprintln!(
                    "{} {:?}",
                    menu.status,
                    menu.brief.as_ref().map(|b| b.mission.clone())
                );
                Screen::Briefing
            }
        }
        "roster" => Screen::Roster,
        "dgen-pilot" | "dgen-detail" | "dgen-docs" => {
            // The shown roster's first pilot (the player).
            let theater = menu
                .dynamic
                .theaters
                .get(menu.dynamic.sel)
                .cloned()
                .unwrap_or_default();
            menu.load_roster(&theater);
            let cc = roster_country(&menu.root, &theater, menu.dynamic.red);
            let ranks = menu.roster_ranks(&theater);
            if let Some(p) = menu.dynamic.roster.first().cloned() {
                let r = ranks
                    .get(&p.rank.to_string())
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                let branch: String = cc.chars().take(2).collect();
                menu.open_pilot(p, true, r, &branch);
            }
            match screen {
                "dgen-detail" => menu.open_logbook(),
                "dgen-docs" => menu.open_documents(),
                _ => {}
            }
            menu.screen
        }
        "dgen-brief" => {
            // The first operation's next sortie, generated.
            let rows = menu.dgen_rows();
            if let Some((t, class, _)) = rows.first().cloned() {
                menu.dynamic.sel = menu
                    .dynamic
                    .theaters
                    .iter()
                    .position(|x| *x == t)
                    .unwrap_or(0);
                menu.dgen_generate(&class);
            }
            eprintln!("{}", menu.status);
            Screen::Briefing
        }
        "stats" => {
            menu.debrief = Some(Debrief {
                air: vec![
                    ("ru".into(), 1.0),
                    ("ru".into(), 1.0),
                    ("ru".into(), 0.5),
                    ("un".into(), 1.0),
                ],
                ground: vec![1, 2, 2, 4, 7],
                score: 412,
                friendly: 0,
                country: "de".into(),
                career: false,
                quick: false,
            });
            Screen::Stats
        }
        "quick-stats" => {
            let r = "score 250\nairkill de 1\nairkill - 0.5\ngroundkill 1\ngroundkill 7\n\
                     shots 400 60 40 4 1 0 0\nfate 0 0\n";
            menu.qmb_stats.mission = crate::qmb_stats::Counts::from_report(r);
            menu.qmb_stats.session = menu.qmb_stats.mission;
            menu.qmb_stats.career = crate::qmb_stats::Counts::load(&crate::pilots::pilot_dir());
            Screen::QuickStats
        }
        "editor-way" => {
            menu.open_builder();
            if let Ok(path) = std::env::var("IL2_SHOT_MISSION") {
                let path = std::path::PathBuf::from(path);
                if let Some(doc) = std::fs::read(&path)
                    .ok()
                    .map(|d| il2_formats::mission_doc::MissionDoc::parse(&d))
                {
                    let mut e = menu.editor.take().unwrap();
                    menu.builder_load(&mut e, doc, Some(path));
                    e.shot_select_waypoint();
                    menu.editor = Some(e);
                }
            }
            Screen::Builder
        }
        "editor-route" => {
            // The editor on a mission (`IL2_SHOT_MISSION`), its first column routed.
            menu.open_builder();
            if let Ok(path) = std::env::var("IL2_SHOT_MISSION") {
                let path = std::path::PathBuf::from(path);
                if let Some(doc) = std::fs::read(&path)
                    .ok()
                    .map(|d| il2_formats::mission_doc::MissionDoc::parse(&d))
                {
                    let mut e = menu.editor.take().unwrap();
                    menu.builder_load(&mut e, doc, Some(path));
                    e.shot_route_column();
                    menu.editor = Some(e);
                }
            }
            Screen::Builder
        }
        "editor-bases" => {
            // The editor on a mission (`IL2_SHOT_MISSION`), its first born place selected.
            menu.open_builder();
            if let Ok(path) = std::env::var("IL2_SHOT_MISSION") {
                let path = std::path::PathBuf::from(path);
                if let Some(doc) = std::fs::read(&path)
                    .ok()
                    .map(|d| il2_formats::mission_doc::MissionDoc::parse(&d))
                {
                    let mut e = menu.editor.take().unwrap();
                    menu.builder_load(&mut e, doc, Some(path));
                    e.shot_select_base();
                    menu.editor = Some(e);
                }
            }
            Screen::Builder
        }
        "briefing" => {
            // The first single mission's briefing.
            let first = menu
                .single
                .first()
                .and_then(|c| c.items.first())
                .and_then(|p| p.missions.first())
                .map(|m| (m.path.clone(), m.briefing.clone()));
            // Tests: another mission (`IL2_SHOT_MISSION`), a closer view (`IL2_SHOT_SPAN`, metres
            // across), the mouse on its first objective.
            let first = std::env::var("IL2_SHOT_MISSION")
                .ok()
                .map(|m| (m, String::new()))
                .or(first);
            if let Some((path, text)) = first {
                menu.open_briefing(&path, text, false);
            }
            if let (Some(b), Some(span)) = (
                menu.brief.as_mut(),
                std::env::var("IL2_SHOT_SPAN")
                    .ok()
                    .and_then(|v| v.parse().ok()),
            ) {
                b.view.2 = span;
                if let Some(t) = b.targets.first() {
                    b.view.0 = t.x;
                    b.view.1 = t.y;
                    // The map box's centre on a 1280×720 shot.
                    menu.cursor = (
                        (32.0 + 3.0 + (528.0 - 6.0) / 2.0) * 1280.0 / 1024.0,
                        32.0 * 720.0 / 768.0 + (32.0 + 3.0 + (560.0 - 6.0) / 2.0) * 720.0 / 768.0,
                    );
                    menu.shot_cursor = true;
                }
            }
            Screen::Briefing
        }
        _ => Screen::Main,
    };
    let (w, h) = (1280, 720);
    let mut r = Renderer::headless(w, h);
    if let Some(a) = &menu.hud.atlas {
        r.set_overlay_atlas(a);
    }
    if !menu.shot_cursor {
        menu.cursor = (300.0, 320.0);
    }
    menu.draw(w as f32, h as f32);
    if menu.screen == Screen::ObjView {
        // The model loads on the first frame; draw again with it.
        menu.frame3d(&mut r, true);
        menu.hud.begin();
        menu.draw(w as f32, h as f32);
    }
    r.set_overlay(menu.hud.finish());
    let px = menu.frame3d(&mut r, true).unwrap_or_default();
    image::save_buffer(out, &px, w, h, image::ExtendedColorType::Rgba8).expect("png");
}

#[cfg(test)]
mod career_tests {
    use super::Career;

    #[test]
    fn promotion_and_cap() {
        let mut c = Career::default();
        c.mission_complete(1100, 1.0, 2, 0);
        assert_eq!((c.rank, c.score_rank), (0, 0));
        c.mission_complete(2500, 0.5, 0, 0);
        assert_eq!((c.rank, c.score_rank), (2, 2400));
        c.mission_complete(3500, 0.0, 0, 0);
        assert_eq!(c.rank, 2);
        c.mission_complete(20000, 0.0, 0, 0);
        assert_eq!((c.rank, c.score_rank), (6, 20000));
        c.mission_complete(15000, 0.0, 0, 0);
        assert_eq!((c.rank, c.score_award), (6, 20000));
        assert_eq!((c.air, c.ground), (1.5, 2));
    }
}

#[cfg(test)]
mod roster_tests {
    /// The install's DGen data names the side's country and recruits from its lists.
    #[test]
    fn install_country_and_names() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let root = std::path::PathBuf::from(root);
        assert!(super::roster_country(&root, "Barbarossa", true).starts_with("ru"));
        assert!(super::roster_country(&root, "Barbarossa", false).starts_with("de"));
        let rec = crate::roster::Recruiter::new(&root.join("DGen"), "de");
        let mut rng = crate::roster::Rng(3);
        let p = rec.recruit(&mut rng, &[]);
        assert!(!p.first.is_empty() && !p.last.is_empty() && !p.place.is_empty());
        eprintln!("{p:?}");
    }
}

/// What the debriefing shows (`GUISingleStat`).
#[derive(Default)]
struct Debrief {
    /// Enemy aircraft destroyed: the victim's regiment branch (`-` unknown) and 1 or ½.
    air: Vec<(String, f64)>,
    /// Ground units destroyed, by score type (`ScoreItem`).
    ground: Vec<i32>,
    score: i32,
    friendly: u32,
    /// The player's regiment country.
    country: String,
    career: bool,
    /// Flown from the Quick Mission Builder: Done goes back there.
    quick: bool,
}

/// `GameState.getAirKillString`: whole kills, with `½` for a shared one.
fn kill_string(n: f64) -> String {
    if n == 0.5 {
        "½".into()
    } else if n.fract() == 0.5 {
        format!("{}½", n.trunc())
    } else {
        format!("{}", n.trunc())
    }
}

/// `ScoreItem.getArmyInt`: the kill-mark country index of a regiment branch.
fn branch_index(b: &str) -> i32 {
    const B: [&str; 19] = [
        "de", "fi", "fr", "gb", "hu", "it", "ja", "pl", "ro", "sk", "ru", "us", "un", "um", "ra",
        "rz", "rn", "in", "du",
    ];
    B.iter().position(|&x| x == b).map_or(-1, |i| i as i32)
}

/// `GUIStat.getKillMarkTex`: the mark set for a player of `country` killing aircraft of
/// country index `victim` (-1 unknown).
fn mark_set(country: &str, victim: i32) -> usize {
    match (country, victim) {
        (_, -1) | ("", _) => 9,
        ("ru", _) => 0,
        ("ja", _) => 6,
        ("de", 10) => 1,
        ("de", 11..=13) => 3,
        ("de", 18) => 11,
        ("de", 2) => 12,
        ("de", 7) => 13,
        ("de", 1) => 9,
        ("de", _) => 2,
        ("us" | "gb" | "rz", 6) => 8,
        ("us" | "gb" | "rz", 17) => 7,
        ("us" | "gb" | "rz", 0) => 4,
        ("us" | "gb" | "rz", 5) => 5,
        ("us" | "gb" | "rz", 8) => 15,
        ("us" | "gb" | "rz", 4) => 10,
        ("us" | "gb" | "rz", 9) => 14,
        _ => 9,
    }
}

/// The picture region of mark `kind` (0 one, 1 ten, 2 a hundred, 3 a half) of set `set`.
fn mark_region(set: usize, kind: usize) -> (&'static str, f32, f32) {
    let k = kind as f32 * 48.0;
    match set {
        0..=3 => ("score", k, set as f32 * 48.0),
        4..=8 => ("score2", k, (set - 4) as f32 * 48.0),
        9 => ("score2", 192.0, k),
        10..=14 => ("score3", k, (set - 10) as f32 * 48.0),
        _ => ("score3", 192.0, k),
    }
}

/// The air kill marks: per victim country, hundreds, tens, ones and a half. When some
/// victims' countries are unknown, all kills are drawn with the generic set.
fn air_marks(country: &str, air: &[(String, f64)]) -> Vec<(&'static str, f32, f32)> {
    let mut per = [0.0f64; 19];
    let mut unknown = false;
    for (b, n) in air {
        match branch_index(b) {
            -1 => unknown = true,
            i => per[i as usize] += n,
        }
    }
    let groups: Vec<(i32, f64)> = if unknown {
        vec![(-1, air.iter().map(|a| a.1).sum())]
    } else {
        per.iter()
            .enumerate()
            .filter(|(_, &n)| n > 0.0)
            .map(|(i, &n)| (i as i32, n))
            .collect()
    };
    let mut out = Vec::new();
    for (idx, mut n) in groups {
        let set = mark_set(country, idx);
        for (step, kind) in [(100.0, 2), (10.0, 1)] {
            while n >= step {
                n -= step;
                out.push(mark_region(set, kind));
            }
        }
        while n > 0.5 {
            n -= 1.0;
            out.push(mark_region(set, 0));
        }
        if n == 0.5 {
            out.push(mark_region(set, 3));
        }
    }
    out
}

/// The ground kill marks (48×32, `score.tga`) by score type.
fn ground_marks(kinds: &[i32]) -> Vec<(&'static str, f32, f32)> {
    kinds
        .iter()
        .filter_map(|k| {
            let (x, y) = match k {
                1 => (208.0, 96.0),
                2 => (208.0, 64.0),
                3 => (208.0, 192.0),
                4 => (208.0, 32.0),
                5 => (208.0, 224.0),
                6 => (208.0, 0.0),
                7 => (208.0, 160.0),
                8 => (160.0, 224.0),
                9 => (160.0, 192.0),
                _ => return None,
            };
            Some(("score", x, y))
        })
        .collect()
}

#[cfg(test)]
mod stats_tests {
    #[test]
    fn front_counter_step() {
        // Red lost two planes and a pilot, blue one plane: blue's way.
        assert_eq!(super::front_step("sides 2 1 1 0 0 0\n"), 1);
        // Blue lost three ground units: red's way.
        assert_eq!(super::front_step("sides 0 0 0 0 0 3\n"), -1);
        assert_eq!(super::front_step("sides 1 1 0 0 2 2\n"), 0);
        assert_eq!(super::front_step("result success\n"), 0);
    }

    use super::*;

    #[test]
    fn kill_marks() {
        assert_eq!(kill_string(0.5), "½");
        assert_eq!(kill_string(3.5), "3½");
        assert_eq!(kill_string(12.0), "12");
        // 11½ Soviet kills by a German pilot: a ten, a one, a half from set 1.
        let air: Vec<(String, f64)> = std::iter::repeat_n(("ru".to_owned(), 1.0), 11)
            .chain([("ru".to_owned(), 0.5)])
            .collect();
        let m = air_marks("de", &air);
        assert_eq!(
            m,
            vec![
                ("score", 48.0, 48.0),
                ("score", 0.0, 48.0),
                ("score", 144.0, 48.0)
            ]
        );
        // An unknown victim country: all kills generic.
        let m = air_marks("de", &[("ru".into(), 1.0), ("-".into(), 1.0)]);
        assert_eq!(m, vec![("score2", 192.0, 0.0), ("score2", 192.0, 0.0)]);
        assert_eq!(
            ground_marks(&[1, 0, 9]),
            vec![("score", 208.0, 96.0), ("score", 160.0, 192.0)]
        );
    }
}

/// Whether the QMB map's first template has no Soviet-German flights (`r0100`), the
/// Pacific maps' American-Japanese ones instead.
fn quick_template_pacific(root: &Path, map: &str) -> bool {
    let dir = root.join("Missions/Quick").join(map);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mis")))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.first().is_some_and(|f| {
        let t = std::fs::read(f).unwrap_or_default();
        let t = String::from_utf8_lossy(&t).to_ascii_lowercase();
        !t.contains("[r0100]")
    })
}
