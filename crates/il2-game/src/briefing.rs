//! The mission briefing (`docs/behavior/menus.md`, "Briefing"): the runtime's `GUIBriefing`
//! map, with the player's route and the objectives, beside the mission's description.

use il2_formats::mission::Mission;
use il2_formats::SectFile;
use il2_vfs::Vfs;
use std::path::Path;

/// Map icons (`icons/<name>.mat`): the route's waypoint kinds, then the objective kinds.
pub const ICONS: [&str; 13] = [
    "normfly",
    "takeoff",
    "landing",
    "gattack",
    "tdestroyair",
    "tdestroychief",
    "tdestroyground",
    "tdestroybridge",
    "tinspect",
    "tescort",
    "tdefence",
    "tdefenceground",
    "tdefencebridge",
];

/// A waypoint of the player's route: icon (0 `NORMFLY` and others, 1 `TAKEOFF`, 2 `LANDING`,
/// 3 `GATTACK`) and position.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub icon: usize,
    pub x: f64,
    pub y: f64,
    /// The waypoint's height, metres.
    pub z: f64,
}

/// An objective: icon (index into `ICONS`), position, primary.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub icon: usize,
    pub x: f64,
    pub y: f64,
    pub primary: bool,
    /// The objective's kind (`[Target]` type 0…7) and the object it names, when not a bridge.
    pub kind: u8,
    pub object: Option<String>,
    /// The tooltip's third line (`nameTarget`), filled by the menu.
    pub name: Option<String>,
}

/// A place name of the map (`Land2DText`, the `[text]` file of its `load.ini`): position, text,
/// the zoom levels it shows at (bits 0 far, 1 middle, 2 near), alignment (0 left, 1 centre,
/// 2 right), font (0…2) and colour (`TEXT_COLORS`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceName {
    pub x: f64,
    pub y: f64,
    pub text: String,
    pub levels: u8,
    pub align: u8,
    pub font: u8,
    pub color: u8,
}

/// `Land2DText.color`: the place names' 20 colours.
pub const TEXT_COLORS: [[u8; 3]; 20] = [
    [0, 0, 0],
    [128, 0, 0],
    [0, 128, 0],
    [128, 128, 0],
    [0, 0, 128],
    [128, 0, 128],
    [0, 128, 128],
    [192, 192, 192],
    [192, 220, 192],
    [166, 202, 240],
    [255, 251, 240],
    [160, 160, 164],
    [128, 128, 128],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [0, 0, 255],
    [255, 0, 255],
    [0, 255, 255],
    [255, 255, 255],
];

/// The map's place-name file (`maps/<dir>/<[text] file>`) and the folder name, which names its
/// translation bundle (`i18n/<folder>`).
pub fn text_file(vfs: &Vfs, map: &str) -> Option<(String, String)> {
    let ini_path = format!("maps/{map}");
    let dir = &ini_path[..ini_path.rfind('/')?];
    let ini = SectFile::parse(&vfs.read(&ini_path).ok()?);
    let file = ini.section_ci("text")?.entries.first()?.0.trim().to_owned();
    let folder = dir.rsplit('/').next()?.to_owned();
    Some((format!("{dir}/{file}"), folder))
}

/// Parses a place-name file: `x y levels align font color text` per line, each text through
/// `names` when it has it. Like the original it stops at an empty text.
pub fn place_names(
    data: &[u8],
    names: &std::collections::HashMap<String, String>,
) -> Vec<PlaceName> {
    let text: String = data.iter().map(|&b| b as char).collect();
    let mut out = Vec::new();
    for l in text.lines() {
        let mut rest = l.trim_start();
        let mut num = |lo: f64, hi: f64, def: f64| -> f64 {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let v = rest[..end].parse::<f64>().ok();
            if v.is_some() {
                rest = rest[end..].trim_start();
            }
            v.map_or(def, |v| v.clamp(lo, hi))
        };
        let x = num(f64::MIN, f64::MAX, 0.0);
        let y = num(f64::MIN, f64::MAX, 0.0);
        let levels = num(1.0, 7.0, 7.0) as u8;
        let align = num(0.0, 2.0, 1.0) as u8;
        let font = num(0.0, 2.0, 1.0) as u8;
        let color = num(0.0, 19.0, 0.0) as u8;
        let t = rest.trim();
        if t.is_empty() {
            break;
        }
        out.push(PlaceName {
            x,
            y,
            text: names.get(t).cloned().unwrap_or_else(|| t.to_owned()),
            levels,
            align,
            font,
            color,
        });
    }
    out
}

pub struct Brief {
    /// What `--mission` gets.
    pub mission: String,
    /// A career mission (its result moves the career on).
    pub career: bool,
    /// A dynamic campaign sortie (`GUIDGenBriefing`: Main Menu and Roster buttons).
    pub dgen: bool,
    /// A co-op server's briefing before the lobby (`GUINetClientCBrief`: Disconnect, Fly,
    /// Aircraft).
    pub net: bool,
    /// The briefing's music (`[MAIN] briefSound`): samples played in turn (`music LIST`).
    pub sound: Vec<String>,
    pub text: String,
    /// The world's size, metres.
    pub world: (f64, f64),
    /// The map picture, scaled to fit the atlas place, and its size there.
    pub image: Option<il2_render::Image>,
    pub map_px: (u32, u32),
    pub path: Vec<Point>,
    pub targets: Vec<Target>,
    /// The view: centre (metres) and metres per screen pixel.
    pub view: (f64, f64, f64),
    /// The mission as the Arming screen changed it (loadout, fuel), flown instead.
    pub armed: Option<std::path::PathBuf>,
    /// The map's place names, the front markers (x, y, side), the player's side and the radio
    /// beacons it can use.
    pub names: Vec<PlaceName>,
    pub front: Vec<(f64, f64, u8)>,
    pub army: u8,
    pub beacons: Vec<crate::beacons::Beacon>,
    /// The square labels' frame: the offset added to world positions and the map's width
    /// (`[MAP2D_BIG]` `ofsX`, `sizeX`).
    pub squares: (f64, f64),
}

/// The map's square-label frame (`[MAP2D_BIG]` `ofsX` and `sizeX`; the world's width without).
pub fn square_frame(vfs: &Vfs, map: &str, world_x: f64) -> (f64, f64) {
    let ini = vfs
        .read(&format!("maps/{map}"))
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let get = |k: &str| {
        ini.section_ci("MAP2D_BIG")
            .and_then(|s| s.get_ci(k))
            .and_then(|v| v.trim().parse::<f64>().ok())
    };
    (get("ofsX").unwrap_or(0.0), get("sizeX").unwrap_or(world_x))
}

/// The player's route: the `_Way` points of the player's wing. `TAKEOFF_004` and `TAKEOFF_005`
/// are left out, like `TRIGGERS`.
pub fn route(m: &Mission, mis: &SectFile) -> Vec<Point> {
    let Some(w) = m.player_wing.as_ref() else {
        return Vec::new();
    };
    let Some(sec) = mis.section_ci(&format!("{w}_Way")) else {
        return Vec::new();
    };
    sec.entries
        .iter()
        .filter_map(|(k, v)| {
            if k.starts_with("TRIGGERS")
                || k.starts_with("TAKEOFF_004")
                || k.starts_with("TAKEOFF_005")
            {
                return None;
            }
            let mut t = v.split_whitespace().filter_map(|x| x.parse::<f64>().ok());
            let (x, y) = (t.next()?, t.next()?);
            let z = t.next().unwrap_or(0.0);
            let icon = if k.starts_with("TAKEOFF") {
                1
            } else if k.starts_with("LANDING") {
                2
            } else if k.starts_with("GATTACK") {
                3
            } else {
                0
            };
            Some(Point { icon, x, y, z })
        })
        .collect()
}

/// The objectives: kind 0 is an air target, or a column when it names a `[Chiefs]` entry.
pub fn targets(m: &Mission) -> Vec<Target> {
    m.objectives
        .iter()
        .filter(|o| o.kind <= 7)
        .map(|o| {
            let chief = o
                .object
                .as_ref()
                .is_some_and(|n| m.chiefs.iter().any(|c| c.name == *n));
            let icon = match o.kind {
                0 if chief => 5,
                0 => 4,
                k => 5 + k as usize,
            };
            Target {
                icon,
                x: o.x,
                y: o.y,
                primary: o.importance == 0,
                kind: o.kind,
                object: o
                    .object
                    .clone()
                    .filter(|n| !n.starts_with("Bridge") && o.kind != 2 && o.kind != 7),
                name: None,
            }
        })
        .collect()
}

/// Reads the mission at `path` (as `--mission` takes it, relative to the install or absolute)
/// for the briefing; `fit` is the atlas place's size.
/// The sides (`Army.name`): 0 none, 1 red, 2 blue, and in multiplayer up to 16.
pub const ARMY_NAMES: [&str; 17] = [
    "None",
    "Red",
    "Blue",
    "Green",
    "Gold",
    "Purple",
    "Aqua",
    "Maroon",
    "Navy",
    "Emerald",
    "Olive",
    "Magenta",
    "Teal",
    "Orange",
    "Turquoise",
    "Brown",
    "Salad",
];

/// A side's colour (`Army.color`).
pub fn army_color(army: u8) -> [f32; 4] {
    const C: [[u8; 3]; 17] = [
        [255, 255, 255],
        [192, 0, 0],
        [0, 0, 192],
        [0, 192, 0],
        [192, 192, 0],
        [192, 0, 192],
        [0, 192, 192],
        [128, 0, 0],
        [0, 0, 128],
        [0, 64, 0],
        [89, 128, 12],
        [128, 0, 128],
        [0, 128, 128],
        [231, 101, 26],
        [0, 164, 158],
        [140, 102, 54],
        [64, 128, 64],
    ];
    let c = C[(army as usize).min(16)];
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        1.0,
    ]
}

/// The description as side `army` (0 none, 1 red, 2 blue) reads it
/// (`prepareTextDescriptionArmy`): text outside `<ARMY …>…</ARMY>` blocks is kept; of the blocks,
/// only the one whose tag names the side (`<ARMY RED>`, after any spaces, in capitals) is kept,
/// without the line break straight after the tag; a line break straight after `</ARMY>` goes too.
/// A block without its end runs to the end of the text.
pub fn army_text(text: &str, army: u8) -> String {
    let name = format!(
        "{}>",
        ARMY_NAMES
            .get(army as usize)
            .unwrap_or(&ARMY_NAMES[0])
            .to_ascii_uppercase()
    );
    let name = name.as_str();
    let mut out = String::new();
    let mut rest = text;
    while let Some(k) = rest.find("<ARMY") {
        out.push_str(&rest[..k]);
        let block = &rest[k + "<ARMY".len()..];
        let end = block.find("</ARMY>");
        let inner = &block[..end.unwrap_or(block.len())];
        let tag = inner.trim_start_matches(' ');
        if let Some(body) = tag.strip_prefix(name) {
            out.push_str(body.strip_prefix('\n').unwrap_or(body));
        }
        rest = match end {
            Some(e) => {
                let after = &block[e + "</ARMY>".len()..];
                after.strip_prefix('\n').unwrap_or(after)
            }
            None => "",
        };
    }
    out.push_str(rest);
    out
}

pub fn load(vfs: &Vfs, root: &Path, path: &str, text: String, career: bool, fit: u32) -> Brief {
    let file = if Path::new(path).is_absolute() {
        Path::new(path).to_path_buf()
    } else {
        root.join(path)
    };
    let data = std::fs::read(&file).unwrap_or_default();
    let m = Mission::parse(&data);
    let mis = SectFile::parse(&data);
    let (world, image) = map_picture(vfs, &m.map, fit);
    let map_px = image.as_ref().map_or((0, 0), |i| (i.width, i.height));
    let path_pts = route(&m, &mis);
    let tg = targets(&m);
    // Start on the route and the objectives, with a margin.
    let xs = path_pts.iter().map(|p| p.x).chain(tg.iter().map(|t| t.x));
    let ys = path_pts.iter().map(|p| p.y).chain(tg.iter().map(|t| t.y));
    let (x0, x1) = xs.fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
    let (y0, y1) = ys.fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)));
    let view = if x0 <= x1 {
        let span = (x1 - x0).max(y1 - y0).max(20_000.0) * 1.3;
        ((x0 + x1) / 2.0, (y0 + y1) / 2.0, span)
    } else {
        (world.0 / 2.0, world.1 / 2.0, world.0.max(world.1))
    };
    Brief {
        mission: path.to_owned(),
        career,
        dgen: false,
        net: false,
        sound: mis
            .section_ci("MAIN")
            .and_then(|s| s.get_ci("briefSound"))
            .map(|v| v.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default(),
        text,
        world,
        image,
        map_px,
        path: path_pts,
        targets: tg,
        view,
        armed: None,
        names: Vec::new(),
        front: mis
            .section_ci("FrontMarker")
            .map(|s| {
                s.entries
                    .iter()
                    .filter_map(|(_, v)| {
                        let t: Vec<f64> = v
                            .split_whitespace()
                            .filter_map(|x| x.parse().ok())
                            .collect();
                        (t.len() >= 3).then(|| (t[0], t[1], t[2] as u8))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        army: mis
            .section_ci("MAIN")
            .and_then(|s| s.get_ci("army"))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(1),
        beacons: Vec::new(),
        squares: square_frame(vfs, &m.map, world.0),
    }
}

/// A map's world size (metres, from its height map's pixels) and its `[MAP2D]` picture at the
/// scale nearest `fit`, scaled to fit a `fit`×`fit` square.
pub fn map_picture(vfs: &Vfs, map: &str, fit: u32) -> ((f64, f64), Option<il2_render::Image>) {
    let ini_path = format!("maps/{}", map);
    let dir = &ini_path[..ini_path.rfind('/').map_or(0, |i| i + 1)];
    let ini = vfs
        .read(&ini_path)
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    // The world: the height map's pixels at 200 m.
    let size_of = |name: &str| -> Option<(u32, u32)> {
        let d = vfs.read(&format!("{dir}{name}")).ok()?;
        (d.len() >= 18).then(|| {
            (
                u32::from(u16::from_le_bytes([d[12], d[13]])),
                u32::from(u16::from_le_bytes([d[14], d[15]])),
            )
        })
    };
    let hmap = ini
        .section_ci("MAP")
        .and_then(|s| s.get_ci("HeightMap"))
        .map(|v| v.trim_start_matches(['=', ' ']).trim().to_owned())
        .unwrap_or_default();
    let px = il2_formats::map::PIXEL_SIZE as f64;
    let world = size_of(&hmap)
        .map(|(w, h)| (w as f64 * px, h as f64 * px))
        .unwrap_or((100_000.0, 100_000.0));
    // `[MAP2D]`: pictures of the whole world at several scales; the one nearest the place.
    let names: Vec<String> = ini
        .section_ci("MAP2D")
        .map(|s| {
            s.entries
                .iter()
                .map(|(k, _)| k.trim().to_owned())
                .filter(|k| !k.is_empty() && !k.starts_with(';'))
                .collect()
        })
        .unwrap_or_default();
    let best = names
        .iter()
        .filter_map(|n| size_of(n).map(|s| (n, s)))
        .min_by_key(|(_, (w, _))| (*w as i64 - fit as i64).abs());
    let image = best.and_then(|(n, _)| {
        let p = format!("{dir}{n}");
        let img = il2_render::scene::decode_image(&vfs.read(&p).ok()?, &p).ok()?;
        Some(scale_to_fit(&img, fit))
    });
    (world, image)
}

/// The picture of map icon `name` (`icons/<name>.mat`'s texture).
pub fn icon_image(vfs: &Vfs, name: &str) -> Option<il2_render::Image> {
    let mat = SectFile::parse(&vfs.read(&format!("icons/{name}.mat")).ok()?);
    let tex = mat
        .sections
        .iter()
        .find_map(|s| s.get_ci("TextureName").map(|t| t.trim().to_owned()))?;
    let path = format!("icons/{tex}");
    il2_render::scene::decode_image(&vfs.read(&path).ok()?, &path).ok()
}

/// Scales a picture down to fit a `fit`×`fit` square (box filter), keeping its aspect.
pub fn scale_to_fit(img: &il2_render::Image, fit: u32) -> il2_render::Image {
    let k = (img.width.max(img.height) as f64 / fit as f64).max(1.0);
    let (w, h) = (
        ((img.width as f64 / k) as u32).max(1),
        ((img.height as f64 / k) as u32).max(1),
    );
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let (sy0, sy1) = (
            (y as f64 * k) as u32,
            (((y + 1) as f64 * k) as u32).min(img.height),
        );
        for x in 0..w {
            let (sx0, sx1) = (
                (x as f64 * k) as u32,
                (((x + 1) as f64 * k) as u32).min(img.width),
            );
            let mut acc = [0u32; 4];
            let mut n = 0;
            for sy in sy0..sy1.max(sy0 + 1) {
                for sx in sx0..sx1.max(sx0 + 1) {
                    let i = ((sy * img.width + sx) * 4) as usize;
                    for (a, &v) in acc.iter_mut().zip(&img.rgba[i..i + 4]) {
                        *a += v as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for (d, a) in rgba[o..o + 4].iter_mut().zip(acc) {
                *d = (a / n.max(1)) as u8;
            }
        }
    }
    il2_render::Image {
        width: w,
        height: h,
        rgba,
    }
}

/// Clips the segment `a`–`b` to the rectangle (Liang–Barsky).
pub fn clip(a: [f32; 2], b: [f32; 2], r: [f32; 4]) -> Option<([f32; 2], [f32; 2])> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a[0] - r[0]),
        (dx, r[2] - a[0]),
        (-dy, a[1] - r[1]),
        (dy, r[3] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then(|| {
        (
            [a[0] + t0 * dx, a[1] + t0 * dy],
            [a[0] + t1 * dx, a[1] + t1 * dy],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_by_side() {
        let t = "Intro\n<ARMY NONE>Pick a plane.</ARMY>\n<ARMY  RED>\nRed orders\n</ARMY>\n<ARMY BLUE>Blue orders</ARMY>\nEnd";
        assert_eq!(army_text(t, 0), "Intro\nPick a plane.End");
        assert_eq!(army_text(t, 1), "Intro\nRed orders\nEnd");
        assert_eq!(army_text(t, 2), "Intro\nBlue ordersEnd");
        assert_eq!(army_text("No tags", 1), "No tags");
        assert_eq!(army_text("A<ARMY RED>open", 1), "Aopen");
        assert_eq!(army_text("A<ARMY RED>open", 2), "A");
        assert_eq!(army_text("<ARMY GOLD>g</ARMY><ARMY RED>r</ARMY>", 4), "g");
    }

    #[test]
    fn route_and_targets() {
        let text = b"[MAIN]\n  MAP Test/load.ini\n  player r0100\n[Wing]\n  r0100\n[r0100]\n  Planes 1\n  Class air.X\n[r0100_Way]\n  TAKEOFF 100 200 0 0\n  NORMFLY 1000 2000 500 300\n  TRIGGERS 0 0 0 0\n  TAKEOFF_004 5 5 0 0\n  GATTACK 3000 4000 500 300 0_Chief 0\n  LANDING 100 200 0 0\n[Chiefs]\n  0_Chief Armor.1-BT7 2\n[Target]\n  0 0 0 0 500 3000 4000 0 0 0_Chief\n  1 1 0 0 500 5000 6000 500\n";
        let m = Mission::parse(text);
        let f = SectFile::parse(text);
        let r = route(&m, &f);
        assert_eq!(r.iter().map(|p| p.icon).collect::<Vec<_>>(), [1, 0, 3, 2]);
        let t = targets(&m);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].icon, t[0].primary), (5, true));
        assert_eq!((t[1].icon, t[1].primary), (6, false));
    }

    #[test]
    fn place_names_file() {
        let mut names = std::collections::HashMap::new();
        names.insert("Townb".to_owned(), "Town B".to_owned());
        let d = b"100 200 7 1 1 0 Towna\n300.5 400 2 0 2 19 Townb\n5 5 9 5 5 40  Big  Town \n1 1 7 1 1 0\n9 9 7 1 1 0 Never\n";
        let n = place_names(d, &names);
        assert_eq!(n.len(), 3);
        assert_eq!(
            (n[0].x, n[0].y, n[0].text.as_str()),
            (100.0, 200.0, "Towna")
        );
        assert_eq!(n[1].text, "Town B");
        assert_eq!(
            (n[1].levels, n[1].align, n[1].font, n[1].color),
            (2, 0, 2, 19)
        );
        assert_eq!(
            (n[2].levels, n[2].align, n[2].font, n[2].color),
            (7, 2, 2, 19)
        );
        assert_eq!(n[2].text, "Big  Town");
    }

    #[test]
    fn clipping() {
        let r = [0.0, 0.0, 10.0, 10.0];
        assert_eq!(
            clip([-5.0, 5.0], [15.0, 5.0], r),
            Some(([0.0, 5.0], [10.0, 5.0]))
        );
        assert_eq!(clip([-5.0, -5.0], [-1.0, 20.0], r), None);
    }
}
