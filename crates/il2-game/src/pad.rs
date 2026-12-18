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
    /// The front markers (x, y, side) and the airfields (x, y).
    pub front: Vec<(f64, f64, u8)>,
    pub airfields: Vec<(f64, f64)>,
    /// The player's side.
    pub army: u8,
    /// The waypoints' labels (Misc Settings' Small Map WP Labels).
    pub wp_labels: bool,
    /// The mission's targets (`ZutiSupportMethods.drawTargets`): icon name, x, y.
    pub targets: Vec<(String, f64, f64)>,
    /// The radio beacons the player's side can use.
    pub beacons: Vec<crate::beacons::Beacon>,
}

impl Pad {
    /// The route, and the waypoint flown to.
    pub fn route(&self) -> (&[Waypoint], usize) {
        (&self.route, self.cur)
    }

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
            front: Vec::new(),
            airfields: Vec::new(),
            army: 1,
            wp_labels: true,
            targets: Vec::new(),
            beacons: Vec::new(),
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
        // Tests: start at another zoom step (`IL2_PAD_ZOOM`).
        if let Some(z) = std::env::var("IL2_PAD_ZOOM")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
        {
            self.zoom = z.min(self.steps.len() - 1);
        }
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
        aaa: &[(f64, f64, u8)],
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
        // The grid (`drawGrid2D`).
        grid(hud, self.centre, s, r, rr, (h / 768.0 * 0.5) as f32);
        let fs = (h / 768.0 * 0.5) as f32;
        self.draw_front(hud, w, h, rr);
        let isz = (32.0 * w / 1024.0 * (4.0 / 3.0) / (w / h)) as f32 * 0.75;
        // Airfields (`drawAirports`): the own side's in its colour, the others white.
        for &(x, y) in &self.airfields {
            let q = to(x, y);
            if q[0] >= rr[0] && q[0] <= rr[2] && q[1] >= rr[1] && q[1] <= rr[3] {
                let side = self.side_at(x, y);
                let c = if side == self.army {
                    army_color(side)
                } else {
                    [1.0; 4]
                };
                hud.icon("i_runaway", q[0], q[1], isz, c);
            }
        }
        let clip = |a: [f32; 2], b: [f32; 2]| crate::briefing::clip(a, b, rr);
        let inside = |p: [f32; 2]| p[0] >= rr[0] && p[0] <= rr[2] && p[1] >= rr[1] && p[1] <= rr[3];
        let black = [0.0, 0.0, 0.0, 1.0];
        // The mission's targets.
        for (icon, x, y) in &self.targets {
            let q = to(*x, *y);
            if inside(q) {
                hud.icon(&format!("i_{icon}"), q[0], q[1], isz, [1.0, 1.0, 0.0, 1.0]);
            }
        }
        // AAA (`drawAAAandFillAir`), in its side's colour.
        if shows.icons {
            for &(x, y, a) in aaa {
                let q = to(x, y);
                if inside(q) {
                    hud.icon("i_antiaircraft", q[0], q[1], isz, army_color(a));
                }
            }
        }
        // Other aircraft, in their side's colour.
        if shows.icons {
            for &(p, heading, color) in others {
                let q = to(p.x, p.y);
                if inside(q) {
                    hud.rotated_image("i_plane", q, isz, heading, color);
                }
            }
        }
        // Radio beacons (`drawRadioBeacons`), in the player's side's colour: icon and identifier;
        // a Lorenz beacon white, turned to its course, with course and height zoomed in.
        let side = army_color(self.army);
        let off = isz * 0.6;
        for b in &self.beacons {
            let q = to(b.x, b.y);
            if !inside(q) {
                continue;
            }
            let name = format!("i_{}", b.icon);
            match b.kind {
                crate::beacons::Kind::Station => hud.icon(&name, q[0], q[1], isz, side),
                crate::beacons::Kind::Beacon => {
                    hud.icon(&name, q[0], q[1], isz, side);
                    hud.text_sized(q[0] + off, q[1] + off * 0.75, &b.id, fs, side);
                }
                crate::beacons::Kind::Lorenz => {
                    let course = (b.heading + 180.0).rem_euclid(360.0);
                    hud.rotated_image(&name, q, isz, course, [1.0; 4]);
                    hud.text_sized(q[0] + off, q[1] + off, &b.id, fs, side);
                    if self.zoom < 2 {
                        let z = ground(b.x, b.y).round();
                        let line = 12.0 * (fs / 0.5).max(0.5);
                        hud.text_sized(
                            q[0] + off,
                            q[1] + off + line,
                            &format!("{:.0}°", course.floor()),
                            fs,
                            side,
                        );
                        hud.text_sized(
                            q[0] + off,
                            q[1] + off + 2.0 * line,
                            &format!("{z:.0}m"),
                            fs,
                            side,
                        );
                    }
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
                if self.zoom >= 3 || !self.wp_labels {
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

/// A side's colour (`Army.color`): red 1, blue 2.
fn army_color(a: u8) -> [f32; 4] {
    match a {
        1 => [1.0, 0.0, 0.0, 1.0],
        2 => [0.0, 0.0, 1.0, 1.0],
        _ => [1.0; 4],
    }
}

impl Pad {
    /// The side of the nearest front marker (`Front.army`), 0 without markers.
    fn side_at(&self, x: f64, y: f64) -> u8 {
        self.front
            .iter()
            .min_by(|a, b| {
                let da = (a.0 - x).powi(2) + (a.1 - y).powi(2);
                let db = (b.0 - x).powi(2) + (b.1 - y).powi(2);
                da.total_cmp(&db)
            })
            .map_or(0, |m| m.2)
    }

    /// The front line (`Front.tilesUpdate`/`_render`): on a 16-pixel grid each cell takes the
    /// side of its nearest marker; cells bordering another side draw a 32-pixel stroke tile
    /// (`icons/front1…4`) in their side's colour, chosen by which neighbours share the side.
    fn draw_front(&self, hud: &mut Hud, w: f64, h: f64, rr: [f32; 4]) {
        front_tiles(
            hud,
            &self.front,
            self.centre,
            self.scale(w),
            self.rect(w, h),
            rr,
        );
    }
}

/// The side of the marker nearest (x, y), 0 without markers.
fn nearest_side(front: &[(f64, f64, u8)], x: f64, y: f64) -> u8 {
    front
        .iter()
        .min_by(|a, b| {
            let da = (a.0 - x).powi(2) + (a.1 - y).powi(2);
            let db = (b.0 - x).powi(2) + (b.1 - y).powi(2);
            da.total_cmp(&db)
        })
        .map_or(0, |m| m.2)
}

/// Draws the front line of `front` markers in a view: `centre` (metres) at the middle of `r`
/// (x, y, width, height in pixels), `s` pixels per metre; whole tiles inside `rr` only.
pub fn front_tiles(
    hud: &mut Hud,
    front: &[(f64, f64, u8)],
    centre: (f64, f64),
    s: f64,
    r: [f64; 4],
    rr: [f32; 4],
) {
    {
        let sides: std::collections::HashSet<u8> = front.iter().map(|m| m.2).collect();
        if front.len() < 2 || sides.len() < 2 {
            return;
        }
        let step = 16.0 / s;
        let (nx, ny) = ((r[2] / 16.0) as usize + 5, (r[3] / 16.0) as usize + 5);
        // The grid's origin: the bottom-left of the view, snapped to whole cells.
        let left = centre.0 - r[2] / 2.0 / s;
        let bottom = centre.1 - r[3] / 2.0 / s;
        let ox = ((left / step).floor() - 1.0) * step;
        let oy = ((bottom / step).floor() - 1.0) * step;
        let mut mask = vec![0u8; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                let (x, y) = (
                    ox - 0.5 * step + i as f64 * step,
                    oy - 0.5 * step + j as f64 * step,
                );
                mask[j * nx + i] = nearest_side(front, x, y);
            }
        }
        let mut edge = vec![0u8; nx * ny];
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let k = j * nx + i;
                let v = mask[k];
                edge[k] = if v == mask[k - 1]
                    && v == mask[k + 1]
                    && v == mask[k - nx]
                    && v == mask[k + nx]
                {
                    0
                } else {
                    v
                };
            }
        }
        let cx = r[0] + r[2] / 2.0;
        let cy = r[1] + r[3] / 2.0;
        let sx = |x: f64| (cx + (x - centre.0) * s) as f32;
        let sy = |y: f64| (cy - (y - centre.1) * s) as f32;
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let k = j * nx + i;
                let v = edge[k];
                if v == 0 {
                    continue;
                }
                let mut bits = 0u8;
                if edge[k + 1] == v {
                    if edge[k + nx] != edge[k - nx + 1] && edge[k - nx] != edge[k + nx + 1] {
                        bits |= 1;
                    }
                } else if edge[k + nx + 1] == v && edge[k + nx] != v && edge[k + nx] != edge[k + 1]
                {
                    bits |= 2;
                }
                if edge[k + nx] == v {
                    if edge[k - 1] != edge[k + nx + 1] && edge[k + nx - 1] != edge[k + 1] {
                        bits |= 4;
                    }
                } else if edge[k + nx - 1] == v && edge[k - 1] != v && edge[k - 1] != edge[k + nx] {
                    bits |= 8;
                }
                if bits == 0 {
                    continue;
                }
                let c = army_color(v);
                // The tile's lower-left corner, a cell below and left of the sample point.
                let wx = ox + (i as f64 - 1.0) * step;
                let wy = oy + (j as f64 - 1.0) * step;
                let mut tile = |name: &str, dx: f64| {
                    let (x0, y1) = (sx(wx + dx), sy(wy));
                    let (x1, y0) = (sx(wx + dx + 2.0 * step), sy(wy + 2.0 * step));
                    // Only whole tiles inside the pad (its viewport clips the original's).
                    if x0 < rr[0] || x1 > rr[2] || y0 < rr[1] || y1 > rr[3] {
                        return;
                    }
                    hud.image(name, [0.0, 0.0, 1e4, 1e4], x0, y0, x1, y1, c);
                };
                if bits & 1 != 0 {
                    tile("i_front1", 0.0);
                } else if bits & 2 != 0 {
                    tile("i_front2", 0.0);
                }
                if bits & 4 != 0 {
                    tile("i_front3", 0.0);
                } else if bits & 8 != 0 {
                    tile("i_front4", -step);
                }
            }
        }
    }
}

/// The map grid (`drawGrid2D`) in a view: `centre` (metres) at the middle of `r` (x, y, width,
/// height in pixels), `s` pixels per metre, drawn inside `rr`, labels at font scale `fs`. A step
/// of 100 km, 10 km… down to 1 km, the most whose three cells still fit the shorter side; every
/// tenth line lighter, labelled in km.
/// The square labels (`SquareLabels`): the 10 km squares' letters along the top edge and
/// numbers up the right edge, black on light grey boxes twice the text's width. `left`,
/// `bottom` are the world position of the view's lower left corner, `s` pixels per metre,
/// `(w, h)` the view's size in pixels, `ofs` added to world positions (`ofsX`, the y as well),
/// `size` the map's width (two letters once it has more than 26 squares). Returns the letters'
/// (text, centre x from the left) and the numbers' (text, centre y from the bottom); `width`
/// measures a text, `th` its height; a label overlapping the one before is left out.
#[allow(clippy::too_many_arguments)]
pub fn square_labels(
    (left, bottom): (f64, f64),
    s: f64,
    (w, h): (f64, f64),
    ofs: f64,
    size: f64,
    width: &dyn Fn(&str) -> f32,
    th: f32,
) -> (Vec<(String, f32)>, Vec<(String, f32)>) {
    const SQ: f64 = 10_000.0;
    let fx = ((left + ofs) / SQ + 0.5).floor() as i64;
    let fy = ((bottom + ofs) / SQ + 0.5).floor() as i64;
    let nx = (w / s / SQ) as i64 + 2;
    let ny = (h / s / SQ) as i64 + 2;
    let x0 = ((fx as f64 * SQ + 0.5 * SQ - left - ofs) * s + 0.5) as f32;
    let y0 = ((fy as f64 * SQ + 0.5 * SQ - bottom - ofs) * s + 0.5) as f32;
    let step = (SQ * s) as f32;
    let two = size / SQ + 1.0 > 26.0;
    let letter = |c: i64| char::from_u32(65 + c.max(0) as u32).unwrap_or('?');
    let mut cols = Vec::new();
    let mut end = 0.0f32;
    for i in 0..=nx {
        let x = x0 + i as f32 * step;
        let k = fx + i;
        let t = if two {
            format!("{}{}", letter(k / 26), letter(k % 26))
        } else {
            letter(k).to_string()
        };
        let tw = width(&t);
        if i == 0 || x - tw / 2.0 >= end {
            end = x + tw / 2.0 + 2.0;
            cols.push((t, x));
        }
    }
    let mut rows = Vec::new();
    for j in 0..=ny {
        let y = y0 + j as f32 * step;
        let base = y - th / 2.0;
        if j == 0 || base >= end {
            end = base + th;
            rows.push(((fy + j + 1).to_string(), y));
        }
    }
    (cols, rows)
}

pub fn grid(hud: &mut Hud, centre: (f64, f64), s: f64, r: [f64; 4], rr: [f32; 4], fs: f32) {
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
    let (wx0, wy1) = (centre.0 - r[2] / 2.0 / s, centre.1 + r[3] / 2.0 / s);
    let (wx1, wy0) = (centre.0 + r[2] / 2.0 / s, centre.1 - r[3] / 2.0 / s);
    let to = |x: f64, y: f64| -> [f32; 2] {
        [
            (r[0] + r[2] / 2.0 + (x - centre.0) * s) as f32,
            (r[1] + r[3] / 2.0 - (y - centre.1) * s) as f32,
        ]
    };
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
}

/// A grid line's label: kilometres with one decimal (`x.y`).
fn km(m: f64) -> String {
    let m = m as i64;
    format!("{}.{}", m / 1000, m % 1000 / 100)
}

#[cfg(test)]
mod square_label_tests {
    use super::square_labels;

    #[test]
    fn letters_and_numbers_follow_the_view() {
        // A 50 km view from (25 km, 5 km) at 0.01 px/m (100 px a square), 8 px per character.
        let w = |t: &str| t.len() as f32 * 8.0;
        let (cols, rows) = square_labels(
            (25_000.0, 5_000.0),
            0.01,
            (500.0, 500.0),
            0.0,
            100_000.0,
            &w,
            10.0,
        );
        // The first square is the nearest boundary's (3: D), its centre at 35 km.
        assert_eq!(cols[0], ("D".into(), 100.5));
        assert_eq!(cols[1].0, "E");
        assert_eq!(rows[0], ("2".into(), 100.5));
        assert_eq!(cols.len(), 8);
        // Wide maps: two letters.
        let (cols, _) = square_labels((0.0, 0.0), 0.01, (500.0, 500.0), 0.0, 400_000.0, &w, 10.0);
        assert_eq!(cols[0].0, "AA");
        assert_eq!(cols[1].0, "AB");
        // An offset shifts the squares.
        let (cols, rows) = square_labels(
            (0.0, 0.0),
            0.01,
            (500.0, 500.0),
            20_000.0,
            100_000.0,
            &w,
            10.0,
        );
        assert_eq!(cols[0].0, "C");
        assert_eq!(rows[0].0, "3");
    }

    #[test]
    fn crowded_labels_are_left_out() {
        // 10 px a square, two-letter labels 16 px wide: every other one fits.
        let w = |t: &str| t.len() as f32 * 8.0;
        let (cols, rows) =
            square_labels((0.0, 0.0), 0.001, (100.0, 100.0), 0.0, 400_000.0, &w, 12.0);
        assert_eq!(cols[1].0, "AC");
        assert_eq!(rows[1].0, "3");
    }
}
