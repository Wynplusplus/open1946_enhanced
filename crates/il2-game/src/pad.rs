//! The map pad in flight (`GUIPad`, docs/behavior/map-pad.md): the map with its grid, the
//! player's route and position and other aircraft, over the view while the game runs on.

use crate::hud::Hud;
use glam::DVec3;
use il2_formats::mission::Waypoint;

/// Pixels per metre at each zoom step, for a 1024-pixel-wide screen (`GUIPad.scale`).
const SCALES: [f64; 9] = [
    0.064, 0.032, 0.016, 0.008, 0.004, 0.002, 0.001, 5.0e-4, 2.5e-4,
];

/// The route's icons, as `briefing::ICONS` names them (`getIconAir`).
fn icon_of(kind: &str) -> &'static str {
    if kind.starts_with("TAKEOFF") {
        "takeoff"
    } else if kind.starts_with("LANDING") {
        "landing"
    } else if kind.starts_with("GATTACK") {
        "gattack"
    } else {
        "normfly"
    }
}

/// What the pad shows, by the difficulty.
#[derive(Clone, Copy)]
pub struct Shows {
    /// Other aircraft (not `No_Map_Icons`).
    pub icons: bool,
    /// The route (not `NoMinimapPath`).
    pub path: bool,
    /// The player's aircraft (not `No_Player_Icon`).
    pub player: bool,
    /// The line to the next waypoint (also not `RealisticNavigationInstruments`).
    pub to_next: bool,
}

pub struct Pad {
    pub open: bool,
    /// The world's size (m) and the map picture's (px), 0 without one.
    world: (f64, f64),
    map_px: (u32, u32),
    /// The view: world point at the pad's centre and the zoom step.
    centre: (f64, f64),
    zoom: usize,
    /// The usable zoom steps for this map and pad.
    steps: Vec<f64>,
    /// Right-click zoom direction (`curScaleDirect`).
    zoom_dir: i32,
    started: bool,
    /// The route and the waypoint flown to (`Way.Cur`), with the distances `isReached` tracks.
    route: Vec<Waypoint>,
    cur: usize,
    prev_next: f64,
    prev_cur: f64,
    /// The pad's place on the screen (fractions of a 4:3 screen, `frameRegion`), the drag
    /// in progress (cursor, buttons).
    frame: [f64; 4],
    last_cursor: Option<(f64, f64)>,
}

impl Pad {
    pub fn new(world: (f64, f64), map_px: (u32, u32), route: Vec<Waypoint>) -> Self {
        Pad {
            open: false,
            world,
            map_px,
            centre: (world.0 / 2.0, world.1 / 2.0),
            zoom: 0,
            steps: SCALES.to_vec(),
            zoom_dir: 1,
            started: false,
            route: route
                .into_iter()
                .filter(|w| !w.kind.starts_with("TRIGGERS"))
                .collect(),
            cur: 0,
            prev_next: f64::MAX,
            prev_cur: 1.0e8,
            frame: [0.05, 0.1, 0.35, 0.6],
            last_cursor: None,
        }
    }

    /// The pad's rectangle in pixels (x, y, width, height): `frameRegion` on a 4:3 area as
    /// high as the screen (half size on portrait screens).
    pub fn rect(&self, w: f64, h: f64) -> [f64; 4] {
        let aspect = w / h;
        let mut sx = w * (4.0 / 3.0) / aspect;
        let mut sy = h;
        if aspect < 1.0 {
            sx *= 0.5;
            sy *= 0.5;
        }
        let f = self.frame;
        [f[0] * sx, f[1] * sy, f[2] * sx, f[3] * sy]
    }

    /// Follows the player along the route (`Way.isReached`): a waypoint is passed once the
    /// aircraft, within 10 km of the next one, starts to draw away from it (the last: within
    /// 1 km of it); take-off points once it is 20 m up.
    pub fn track(&mut self, pos: DVec3, agl: f64) {
        if self.cur == 0 && self.route.len() > 1 {
            // `Way.auto`: the start point is passed at once.
            self.cur = 1;
        }
        let Some(c) = self.route.get(self.cur) else {
            return;
        };
        let reached = if (c.kind.starts_with("TAKEOFF_004") || c.kind.starts_with("TAKEOFF_005"))
            && agl > 20.0
        {
            true
        } else if let Some(n) = self.route.get(self.cur + 1) {
            let d = (pos.x - n.x).powi(2) + (pos.y - n.y).powi(2);
            let r = d < 1.0e8 && d > self.prev_next;
            self.prev_next = if r { f64::MAX } else { d };
            r
        } else {
            let d = (pos.x - c.x).powi(2) + (pos.y - c.y).powi(2);
            let r = d < 1.0e6 && d > self.prev_cur;
            self.prev_cur = if r { 1.0e8 } else { d };
            r
        };
        if reached && self.cur + 1 < self.route.len() {
            self.cur += 1;
        }
    }

    /// Opens or closes the pad; on opening it centres on the player when the player may be shown
    /// (at the start of the mission, on the map's middle otherwise).
    pub fn toggle(&mut self, player: Option<(f64, f64)>, w: f64, h: f64) {
        self.open = !self.open;
        if !self.open {
            self.last_cursor = None;
            return;
        }
        self.compute_steps(w, h);
        if player.is_some() || !self.started {
            self.centre = player.unwrap_or((self.world.0 / 2.0, self.world.1 / 2.0));
            self.started = true;
        }
    }

    /// `computeScales`: halving from 0.064 until the whole map fits, then the fitting scale.
    fn compute_steps(&mut self, w: f64, h: f64) {
        let r = self.rect(w, h);
        let (vw, vh) = (r[2] * 1024.0 / w, r[3] * 768.0 / h);
        let mut steps = Vec::new();
        let mut s = SCALES[0];
        for _ in 0..SCALES.len() {
            if self.world.0 * s < vw || self.world.1 * s < vh {
                break;
            }
            steps.push(s);
            s /= 2.0;
        }
        if steps.len() < SCALES.len() {
            steps.push((vw / self.world.0).max(vh / self.world.1));
        }
        self.steps = steps;
        self.zoom = self.zoom.min(self.steps.len() - 1);
    }

    /// Pixels per metre now.
    fn scale(&self, w: f64) -> f64 {
        self.steps[self.zoom] * w / 1024.0
    }

    /// Keeps the view on the map (`clipCamera`).
    fn clip(&mut self, w: f64, h: f64) {
        let r = self.rect(w, h);
        let s = self.scale(w);
        let (hw, hh) = (r[2] / s / 2.0, r[3] / s / 2.0);
        self.centre.0 = self.centre.0.clamp(
            hw.min(self.world.0 / 2.0),
            (self.world.0 - hw).max(self.world.0 / 2.0),
        );
        self.centre.1 = self.centre.1.clamp(
            hh.min(self.world.1 / 2.0),
            (self.world.1 - hh).max(self.world.1 / 2.0),
        );
    }

    fn world_at(&self, w: f64, h: f64, px: f64, py: f64) -> (f64, f64) {
        let r = self.rect(w, h);
        let s = self.scale(w);
        (
            self.centre.0 + (px - (r[0] + r[2] / 2.0)) / s,
            self.centre.1 - (py - (r[1] + r[3] / 2.0)) / s,
        )
    }

    fn inside(&self, w: f64, h: f64, c: (f64, f64)) -> bool {
        let r = self.rect(w, h);
        c.0 >= r[0] && c.0 <= r[0] + r[2] && c.1 >= r[1] && c.1 <= r[1] + r[3]
    }

    /// Zooms one step (`dir` +1 out, −1 in) keeping the world point under the cursor in place.
    fn zoom_at(&mut self, w: f64, h: f64, c: (f64, f64), dir: i32) {
        let at = self.world_at(w, h, c.0, c.1);
        let z = self.zoom as i32 + dir;
        self.zoom = z.clamp(0, self.steps.len() as i32 - 1) as usize;
        let r = self.rect(w, h);
        let s = self.scale(w);
        self.centre = (
            at.0 - (c.0 - (r[0] + r[2] / 2.0)) / s,
            at.1 + (c.1 - (r[1] + r[3] / 2.0)) / s,
        );
        self.clip(w, h);
    }

    /// The wheel over the pad zooms (`mouseRelMove`); true when the pad took it.
    pub fn wheel(&mut self, w: f64, h: f64, c: (f64, f64), steps: f64) -> bool {
        if !self.open || !self.inside(w, h, c) || steps == 0.0 {
            return false;
        }
        self.zoom_at(w, h, c, if steps < 0.0 { 1 } else { -1 });
        true
    }

    /// A right click steps the zoom one way until the end, then back (`curScaleDirect`).
    pub fn right_click(&mut self, w: f64, h: f64, c: (f64, f64)) -> bool {
        if !self.open || !self.inside(w, h, c) || self.steps.len() < 2 {
            return false;
        }
        let next = self.zoom as i32 + self.zoom_dir;
        if next < 0 || next >= self.steps.len() as i32 {
            self.zoom_dir = -self.zoom_dir;
        }
        let d = self.zoom_dir;
        self.zoom_at(w, h, c, d);
        true
    }

    /// The cursor moved: a left drag over the pad pans the map, with the right button held too
    /// it moves the pad. True when the pad took the motion.
    pub fn drag(&mut self, w: f64, h: f64, c: (f64, f64), left: bool, right: bool) -> bool {
        let last = self.last_cursor.replace(c);
        if !self.open || !left {
            return false;
        }
        let Some(l) = last else { return false };
        if !self.inside(w, h, l) {
            return false;
        }
        let (dx, dy) = (c.0 - l.0, c.1 - l.1);
        if right {
            let r = self.rect(w, h);
            let (sx, sy) = (r[2] / self.frame[2], r[3] / self.frame[3]);
            self.frame[0] = (self.frame[0] + dx / sx).clamp(0.0, 1.0);
            self.frame[1] = (self.frame[1] + dy / sy).clamp(0.0, 1.0);
        } else {
            let s = self.scale(w);
            self.centre.0 -= dx / s;
            self.centre.1 += dy / s;
            self.clip(w, h);
        }
        true
    }

    /// Draws the pad: the map, the grid, the route, other aircraft (position, heading, side
    /// colour) and the player.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        hud: &mut Hud,
        w: f64,
        h: f64,
        shows: Shows,
        player: (DVec3, f64),
        others: &[(DVec3, f64, [f32; 4])],
        ground: impl Fn(f64, f64) -> f64,
    ) {
        if !self.open {
            return;
        }
        self.clip(w, h);
        let r = self.rect(w, h);
        let s = self.scale(w);
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let to = |x: f64, y: f64| -> [f32; 2] {
            [
                (cx + (x - self.centre.0) * s) as f32,
                (cy - (y - self.centre.1) * s) as f32,
            ]
        };
        let rr = [
            r[0] as f32,
            r[1] as f32,
            (r[0] + r[2]) as f32,
            (r[1] + r[3]) as f32,
        ];
        hud.rect(rr[0], rr[1], rr[2], rr[3], [0.0, 0.0, 0.0, 0.85]);
        // The map picture: its texels for the part in view (`land2D`, tinted 0.9).
        if self.map_px.0 > 0 {
            let (wx0, wy1) = self.world_at(w, h, r[0], r[1]);
            let (wx1, wy0) = self.world_at(w, h, r[0] + r[2], r[1] + r[3]);
            let (x0, x1) = (wx0.max(0.0), wx1.min(self.world.0));
            let (y0, y1) = (wy0.max(0.0), wy1.min(self.world.1));
            if x0 < x1 && y0 < y1 {
                let (tw, th) = (
                    self.map_px.0 as f64 / self.world.0,
                    self.map_px.1 as f64 / self.world.1,
                );
                let src = [
                    (x0 * tw) as f32,
                    ((self.world.1 - y1) * th) as f32,
                    ((x1 - x0) * tw) as f32,
                    ((y1 - y0) * th) as f32,
                ];
                let a = to(x0, y1);
                let c = to(x1, y0);
                hud.image("map2d", src, a[0], a[1], c[0], c[1], [0.9, 0.9, 0.9, 1.0]);
            }
        }
        // The grid (`drawGrid2D`): a step of 100 km, 10 km… down to 1 km, the most whose three
        // cells still fit the shorter side; every tenth line lighter, labelled in km.
        let short = r[2].min(r[3]) / s;
        let mut step = 100_000.0;
        for _ in 0..5 {
            if step * 3.0 <= short {
                break;
            }
            step /= 10.0;
        }
        let (wx0, wy1) = self.world_at(w, h, r[0], r[1]);
        let (wx1, wy0) = self.world_at(w, h, r[0] + r[2], r[1] + r[3]);
        let fs = (h / 768.0 * 0.5) as f32;
        let mut x = (wx0 / step).floor() * step;
        while x <= wx1 {
            let n = (x / step).round() as i64;
            let major = n % 10 == 0;
            let g = if major { 0.75 } else { 0.5 };
            let p = to(x, 0.0)[0];
            if p >= rr[0] && p <= rr[2] {
                hud.line([p, rr[1]], [p, rr[3]], 1.0, [g, g, g, 1.0]);
                if major && x > 0.0 {
                    hud.text_sized(p + 2.0, rr[3] - 14.0, &km(x), fs, [0.75, 0.75, 0.75, 1.0]);
                }
            }
            x += step;
        }
        let mut y = (wy0 / step).floor() * step;
        while y <= wy1 {
            let n = (y / step).round() as i64;
            let major = n % 10 == 0;
            let g = if major { 0.75 } else { 0.5 };
            let p = to(0.0, y)[1];
            if p >= rr[1] && p <= rr[3] {
                hud.line([rr[0], p], [rr[2], p], 1.0, [g, g, g, 1.0]);
                if major && y > 0.0 {
                    hud.text_sized(rr[0] + 2.0, p - 14.0, &km(y), fs, [0.75, 0.75, 0.75, 1.0]);
                }
            }
            y += step;
        }
        let isz = (32.0 * w / 1024.0 * (4.0 / 3.0) / (w / h)) as f32 * 0.75;
        let clip = |a: [f32; 2], b: [f32; 2]| crate::briefing::clip(a, b, rr);
        let inside = |p: [f32; 2]| p[0] >= rr[0] && p[0] <= rr[2] && p[1] >= rr[1] && p[1] <= rr[3];
        let black = [0.0, 0.0, 0.0, 1.0];
        // Other aircraft, in their side's colour.
        if shows.icons {
            for &(p, heading, color) in others {
                let q = to(p.x, p.y);
                if inside(q) {
                    hud.rotated_image("i_plane", q, isz, heading, color);
                }
            }
        }
        // The route: black lines and the waypoints' icons, with number, height above the
        // ground, course and distance to the next while zoomed in (`curScale` below 3).
        if shows.path && !self.route.is_empty() {
            let pts: Vec<[f32; 2]> = self.route.iter().map(|p| to(p.x, p.y)).collect();
            for seg in pts.windows(2) {
                if let Some((a, b)) = clip(seg[0], seg[1]) {
                    hud.line(a, b, 2.0, black);
                }
            }
            if shows.to_next {
                if let Some(n) = self.route.get(self.cur) {
                    if let Some((a, b)) = clip(to(player.0.x, player.0.y), to(n.x, n.y)) {
                        hud.line(a, b, 2.0, black);
                    }
                }
            }
            for (i, (p, q)) in self.route.iter().zip(&pts).enumerate() {
                if !inside(*q) {
                    continue;
                }
                let name = format!("i_{}", icon_of(&p.kind));
                hud.icon(&name, q[0], q[1], isz, [1.0, 1.0, 0.0, 1.0]);
                let Some(n) = self.route.get(i + 1) else {
                    continue;
                };
                if self.zoom >= 3 {
                    continue;
                }
                let (dx, dy) = (p.x - n.x, p.y - n.y);
                let course = ((dx.atan2(dy).to_degrees() + 180.0).rem_euclid(360.0)).round();
                let dist = (dx * dx + dy * dy).sqrt() / 1000.0;
                if dist < 1.0 {
                    continue;
                }
                let agl = (p.z - ground(p.x, p.y)).round();
                let lines = [
                    format!("{}.", i + 1),
                    format!("{agl:.0}m"),
                    format!("{course:.0}°"),
                    format!("{:.0}km", dist.round()),
                ];
                for (k, l) in lines.iter().enumerate() {
                    hud.text_sized(q[0] + 15.0, q[1] + 8.0 + 12.0 * k as f32, l, fs, black);
                }
            }
        }
        // The player, white, turned to its heading.
        if shows.player {
            let q = to(player.0.x, player.0.y);
            if inside(q) {
                hud.rotated_image("i_plane", q, isz, player.1, [1.0; 4]);
            }
        }
    }
}

/// A grid line's label: kilometres with one decimal (`x.y`).
fn km(m: f64) -> String {
    let m = m as i64;
    format!("{}.{}", m / 1000, m % 1000 / 100)
}
