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
}

/// An objective: icon (index into `ICONS`), position, primary.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub icon: usize,
    pub x: f64,
    pub y: f64,
    pub primary: bool,
}

pub struct Brief {
    /// What `--mission` gets.
    pub mission: String,
    /// A career mission (its result moves the career on).
    pub career: bool,
    /// A dynamic campaign sortie (`GUIDGenBriefing`: Main Menu and Roster buttons).
    pub dgen: bool,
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
            let icon = if k.starts_with("TAKEOFF") {
                1
            } else if k.starts_with("LANDING") {
                2
            } else if k.starts_with("GATTACK") {
                3
            } else {
                0
            };
            Some(Point { icon, x, y })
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
            }
        })
        .collect()
}

/// Reads the mission at `path` (as `--mission` takes it, relative to the install or absolute)
/// for the briefing; `fit` is the atlas place's size.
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
        text,
        world,
        image,
        map_px,
        path: path_pts,
        targets: tg,
        view,
        armed: None,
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
    fn clipping() {
        let r = [0.0, 0.0, 10.0, 10.0];
        assert_eq!(
            clip([-5.0, 5.0], [15.0, 5.0], r),
            Some(([0.0, 5.0], [10.0, 5.0]))
        );
        assert_eq!(clip([-5.0, -5.0], [-1.0, 20.0], r), None);
    }
}
