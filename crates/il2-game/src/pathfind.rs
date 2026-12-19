//! Column routes for the mission editor (docs/behavior/editor.md, "Column routes"): the
//! original builder lays a column's road along the map's roads (`PathFind`, a native library
//! not studied); this search is OpenIL2's own design on the land-type map's road bits
//! (docs/formats/map.md, "Roads") and the map's bridges.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use glam::DVec2;
use il2_formats::mission_doc::RoadDoc;
use il2_formats::SectFile;
use il2_vfs::Vfs;

/// Land-type pixel size, metres.
const CELL: f64 = 200.0;
/// The width written for a road point, and for a column's own points (as the original
/// builder writes them).
pub const ROAD_WIDTH: f64 = 20.0;
pub const NODE_WIDTH: f64 = 120.0;
/// Cost per metre across open country, against 1 along a road.
const OFF_ROAD: f64 = 6.0;
/// How far a train's point may lie from a railway, metres.
const RAIL_SNAP: f64 = 1500.0;

/// What a column moves as (`PathFind` mover types).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mover {
    /// Vehicles and armour: roads, and open country where there is none.
    Vehicle,
    /// Ships: open water.
    Ship,
    /// Trains: railways only.
    Train,
}

impl Mover {
    /// From a column's type, `Armor.1-BT5`, `Trains.…`, `Ships.…`.
    pub fn of(kind: &str) -> Mover {
        if kind.starts_with("Ships") {
            Mover::Ship
        } else if kind.starts_with("Trains") {
            Mover::Train
        } else {
            Mover::Vehicle
        }
    }
}

/// A point of a route: where, and its width (`ROAD_WIDTH`, `NODE_WIDTH`, or `-(bridge + 1)` at
/// a bridge's ends).
pub type RoutePoint = (DVec2, f64);

struct Bridge {
    a: (i64, i64),
    b: (i64, i64),
    bit: u8,
}

/// The map's land types and bridges.
pub struct RoadNet {
    cols: i64,
    rows: i64,
    types: Vec<u8>,
    bridges: Vec<Bridge>,
}

impl RoadNet {
    /// From a map's `load.ini`: its `TypeMap` and the bridges of its `.static` file.
    pub fn load(vfs: &Vfs, map_ini: &str) -> Option<RoadNet> {
        let ini = SectFile::parse(&vfs.read(map_ini).ok()?);
        let dir = &map_ini[..map_ini.rfind('/').map_or(0, |i| i + 1)];
        let t = ini
            .section_ci("MAP")?
            .get_ci("TypeMap")?
            .trim_start_matches(['=', ' ', '\t'])
            .trim()
            .to_owned();
        let data = vfs.read(&format!("{dir}{t}")).ok()?;
        let img = image::load_from_memory_with_format(&data, image::ImageFormat::Tga)
            .ok()?
            .to_luma8();
        let bridges = crate::net_actors::first_static(vfs, map_ini)
            .map(|s| s.bridges)
            .unwrap_or_default();
        Some(RoadNet::new(
            img.width() as usize,
            img.height() as usize,
            img.into_raw(),
            bridges
                .iter()
                .map(|b| (b.begin, b.end, b.kind as u8))
                .collect(),
        ))
    }

    /// From land types (rows north first) and bridges (pixel ends, road bit).
    pub fn new(
        cols: usize,
        rows: usize,
        types: Vec<u8>,
        bridges: Vec<((i32, i32), (i32, i32), u8)>,
    ) -> RoadNet {
        RoadNet {
            cols: cols as i64,
            rows: rows as i64,
            types,
            bridges: bridges
                .into_iter()
                .map(|(a, b, bit)| Bridge {
                    a: (a.0 as i64, a.1 as i64),
                    b: (b.0 as i64, b.1 as i64),
                    bit,
                })
                .collect(),
        }
    }

    fn inside(&self, c: i64, r: i64) -> bool {
        c >= 0 && r >= 0 && c < self.cols && r < self.rows
    }

    fn ty(&self, c: i64, r: i64) -> u8 {
        self.types[(r * self.cols + c) as usize]
    }

    fn water(&self, c: i64, r: i64) -> bool {
        self.ty(c, r) & 31 >= 28
    }

    /// The pixel under a world point.
    fn cell(&self, p: DVec2) -> (i64, i64) {
        let c = (p.x / CELL).floor() as i64;
        let r = self.rows - 1 - (p.y / CELL).floor() as i64;
        (c.clamp(0, self.cols - 1), r.clamp(0, self.rows - 1))
    }

    /// A pixel's centre (docs/formats/map.md, "Land types").
    fn centre(&self, (c, r): (i64, i64)) -> DVec2 {
        DVec2::new(
            (c as f64 + 0.5) * CELL,
            (self.rows as f64 - 1.5 - r as f64) * CELL,
        )
    }

    /// The road bits a mover follows.
    fn bits(m: Mover) -> u8 {
        match m {
            Mover::Train => 0x40,
            _ => 0x20 | 0x80,
        }
    }

    /// Whether the mover may stand on a pixel.
    fn passable(&self, m: Mover, (c, r): (i64, i64)) -> bool {
        match m {
            Mover::Ship => self.water(c, r),
            Mover::Train => self.ty(c, r) & 0x40 != 0,
            Mover::Vehicle => !self.water(c, r),
        }
    }

    /// The nearest pixel the mover may stand on, within `reach` metres.
    fn snap(&self, m: Mover, p: DVec2, reach: f64) -> Option<(i64, i64)> {
        let (c0, r0) = self.cell(p);
        if self.passable(m, (c0, r0)) {
            return Some((c0, r0));
        }
        let n = (reach / CELL).ceil() as i64;
        let mut best: Option<((i64, i64), f64)> = None;
        for r in (r0 - n)..=(r0 + n) {
            for c in (c0 - n)..=(c0 + n) {
                if !self.inside(c, r) || !self.passable(m, (c, r)) {
                    continue;
                }
                let d = self.centre((c, r)).distance(p);
                if d <= reach && best.is_none_or(|b| d < b.1) {
                    best = Some(((c, r), d));
                }
            }
        }
        best.map(|b| b.0)
    }

    /// The route from `a` to `b`, both included (`NODE_WIDTH`), with the pixel centres between
    /// along the roads; `None` when the mover can't get there.
    pub fn route(&self, m: Mover, a: DVec2, b: DVec2) -> Option<Vec<RoutePoint>> {
        let reach = match m {
            Mover::Train => RAIL_SNAP,
            _ => 1000.0,
        };
        let s = self.snap(m, a, reach)?;
        let g = self.snap(m, b, reach)?;
        let cells = self.search(m, s, g)?;
        let bits = Self::bits(m);
        let road = |p: (i64, i64), q: (i64, i64)| self.ty(p.0, p.1) & self.ty(q.0, q.1) & bits != 0;
        let mut out = vec![(a, NODE_WIDTH)];
        for k in 0..cells.len() {
            let (p, bridge) = cells[k];
            // Bridge ends carry the bridge; open-country cells between others are left out
            // (the column drives straight across).
            let width = match bridge {
                Some(i) => -(i as f64 + 1.0),
                None => ROAD_WIDTH,
            };
            let on_road = m == Mover::Ship
                || bridge.is_some()
                || (k > 0 && road(cells[k - 1].0, p))
                || cells.get(k + 1).is_some_and(|n| road(p, n.0));
            if on_road {
                out.push((self.centre(p), width));
            }
        }
        out.push((b, NODE_WIDTH));
        // A ship's route keeps only its turns.
        if m == Mover::Ship {
            out = straighten(out);
        }
        Some(out)
    }

    /// A* over the pixels: each cell of the path, and the bridge it is an end of.
    fn search(
        &self,
        m: Mover,
        s: (i64, i64),
        g: (i64, i64),
    ) -> Option<Vec<((i64, i64), Option<usize>)>> {
        let n = (self.cols * self.rows) as usize;
        let idx = |(c, r): (i64, i64)| (r * self.cols + c) as usize;
        let at = |i: usize| (i as i64 % self.cols, i as i64 / self.cols);
        let bits = Self::bits(m);
        // Bridges by their end cells.
        let mut ends: std::collections::HashMap<usize, Vec<(usize, usize)>> = Default::default();
        for (k, b) in self.bridges.iter().enumerate() {
            if m == Mover::Ship
                || b.bit & bits == 0
                || !self.inside(b.a.0, b.a.1)
                || !self.inside(b.b.0, b.b.1)
            {
                continue;
            }
            ends.entry(idx(b.a)).or_default().push((idx(b.b), k));
            ends.entry(idx(b.b)).or_default().push((idx(b.a), k));
        }
        let h = |i: usize| {
            let (c, r) = at(i);
            let (dx, dy) = ((c - g.0).abs() as f64, (r - g.1).abs() as f64);
            CELL * (dx.max(dy) + (std::f64::consts::SQRT_2 - 1.0) * dx.min(dy))
        };
        let mut cost = vec![f64::INFINITY; n];
        let mut from = vec![u32::MAX; n];
        let mut via = vec![u32::MAX; n];
        let mut open = BinaryHeap::new();
        let (si, gi) = (idx(s), idx(g));
        cost[si] = 0.0;
        open.push(Reverse((Ord64(h(si)), si)));
        while let Some(Reverse((_, i))) = open.pop() {
            if i == gi {
                break;
            }
            let (c, r) = at(i);
            let here = cost[i];
            let mut relax =
                |j: usize, step: f64, bridge: Option<usize>, open: &mut BinaryHeap<_>| {
                    let nc = here + step;
                    if nc < cost[j] {
                        cost[j] = nc;
                        from[j] = i as u32;
                        via[j] = bridge.map_or(u32::MAX, |b| b as u32);
                        open.push(Reverse((Ord64(nc + h(j)), j)));
                    }
                };
            for (dc, dr) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                let q = (c + dc, r + dr);
                if !self.inside(q.0, q.1) || !self.passable(m, q) {
                    continue;
                }
                let len = if dc != 0 && dr != 0 {
                    CELL * std::f64::consts::SQRT_2
                } else {
                    CELL
                };
                let road = self.ty(c, r) & self.ty(q.0, q.1) & bits != 0;
                let step = match m {
                    Mover::Ship => len,
                    Mover::Train if !road => continue,
                    _ if road => len,
                    _ => len * OFF_ROAD,
                };
                relax(idx(q), step, None, &mut open);
            }
            if let Some(list) = ends.get(&i) {
                for &(j, k) in list {
                    let len = self.centre(at(i)).distance(self.centre(at(j)));
                    relax(j, len, Some(k), &mut open);
                }
            }
        }
        if !cost[gi].is_finite() {
            return None;
        }
        let mut cells = Vec::new();
        let mut i = gi;
        let mut bridge_next: Option<usize> = None;
        loop {
            let b = (via[i] != u32::MAX).then_some(via[i] as usize);
            // A bridge marks both its ends.
            cells.push((at(i), b.or(bridge_next)));
            bridge_next = b;
            if i == si {
                break;
            }
            i = from[i] as usize;
        }
        cells.reverse();
        Some(cells)
    }
}

/// A change to a column's road: its own points ("nodes") are the first, the last and those
/// with a tail (`wait nodes speed`); the points between are the routed legs.
pub enum RoadEdit {
    /// A new node after node `after` (flat index; `None`: at the start), at `p`.
    Insert(Option<usize>, DVec2),
    /// Node `k` to `p` (its legs routed again).
    Move(usize, DVec2),
    Remove(usize),
}

/// Whether point `k` of a road is one of the column's own.
pub fn is_node(road: &[RoadDoc], k: usize) -> bool {
    k == 0 || k + 1 == road.len() || !road[k].tail.trim().is_empty()
}

/// Applies an edit, routing the legs it changes (straight without a road net); returns the
/// flat index of the node to select, or why it can't be done (the road is left as it was).
pub fn edit_road(
    road: &mut Vec<RoadDoc>,
    edit: RoadEdit,
    net: Option<&RoadNet>,
    m: Mover,
    speed: f64,
) -> Result<Option<usize>, &'static str> {
    // Nodes, and the leg after each.
    let mut nodes: Vec<RoadDoc> = Vec::new();
    let mut legs: Vec<Vec<RoadDoc>> = Vec::new();
    let mut flat_node = Vec::new();
    for (k, p) in road.iter().enumerate() {
        if is_node(road, k) {
            nodes.push(p.clone());
            legs.push(Vec::new());
            flat_node.push(k);
        } else if let Some(l) = legs.last_mut() {
            l.push(p.clone());
        }
    }
    let node_of = |k: usize| flat_node.iter().position(|&f| f == k);
    let new_node = |p: DVec2| RoadDoc {
        x: p.x,
        y: p.y,
        z: NODE_WIDTH,
        tail: String::new(),
    };
    // The legs to route again, by the node they start at.
    let mut redo: Vec<usize> = Vec::new();
    let sel = match edit {
        RoadEdit::Insert(after, p) => {
            if m == Mover::Train && nodes.len() >= 2 {
                return Err("a train has two points");
            }
            let at = match after.and_then(node_of) {
                Some(i) => i + 1,
                None if nodes.is_empty() => 0,
                None => 0,
            };
            nodes.insert(at, new_node(p));
            legs.insert(at, Vec::new());
            if at > 0 {
                redo.push(at - 1);
            }
            if at + 1 < nodes.len() {
                redo.push(at);
            }
            Some(at)
        }
        RoadEdit::Move(k, p) => {
            let i = node_of(k).ok_or("not a column point")?;
            (nodes[i].x, nodes[i].y) = (p.x, p.y);
            if i > 0 {
                redo.push(i - 1);
            }
            if i + 1 < nodes.len() {
                redo.push(i);
            }
            Some(i)
        }
        RoadEdit::Remove(k) => {
            let i = node_of(k).ok_or("not a column point")?;
            nodes.remove(i);
            legs.remove(i);
            if i > 0 && i < nodes.len() {
                redo.push(i - 1);
            } else if i > 0 {
                legs[i - 1].clear();
            }
            (!nodes.is_empty()).then(|| i.saturating_sub(1))
        }
    };
    for &i in &redo {
        let (a, b) = (&nodes[i], &nodes[i + 1]);
        let (pa, pb) = (DVec2::new(a.x, a.y), DVec2::new(b.x, b.y));
        legs[i] = match net {
            None => Vec::new(),
            Some(n) => {
                let r = n.route(m, pa, pb).ok_or(match m {
                    Mover::Train => "no railway reaches there",
                    Mover::Ship => "no water route reaches there",
                    Mover::Vehicle => "no way reaches there",
                })?;
                r[1..r.len() - 1]
                    .iter()
                    .map(|(p, w)| RoadDoc {
                        x: p.x,
                        y: p.y,
                        z: *w,
                        tail: String::new(),
                    })
                    .collect()
            }
        };
    }
    // Put back together; each node but the last says how many points its leg has, both ends
    // counted (as the original builder writes it).
    let last = nodes.len().saturating_sub(1);
    let mut out = Vec::new();
    let mut sel_flat = None;
    for (i, (mut n, leg)) in nodes.into_iter().zip(legs).enumerate() {
        if Some(i) == sel {
            sel_flat = Some(out.len());
        }
        n.tail = if i < last {
            let mut f = n.tail.split_whitespace();
            let wait = f.next().unwrap_or("0").to_owned();
            let spd = f.nth(1).map_or(format!("{speed}"), str::to_owned);
            format!("{wait} {} {spd}", leg.len() + 2)
        } else {
            String::new()
        };
        out.push(n);
        out.extend(leg);
    }
    *road = out;
    Ok(sel_flat)
}

/// Drops points that lie on the line between their neighbours.
fn straighten(pts: Vec<RoutePoint>) -> Vec<RoutePoint> {
    let mut out: Vec<RoutePoint> = Vec::with_capacity(pts.len());
    for (k, p) in pts.iter().enumerate() {
        if k > 0 && k + 1 < pts.len() {
            let (a, b) = (out.last().unwrap().0, pts[k + 1].0);
            let (u, v) = ((p.0 - a).normalize_or_zero(), (b - p.0).normalize_or_zero());
            if u.dot(v) > 0.999 {
                continue;
            }
        }
        out.push(*p);
    }
    out
}

/// An `f64` the heap can order (no NaN reaches it).
#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Ord64(f64);
impl Eq for Ord64 {}
impl Ord for Ord64 {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.partial_cmp(o).unwrap_or(std::cmp::Ordering::Equal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10×10 map: open land, a road along row 5 (west to east), water in column 7 with a
    /// bridge from (6,5) to (8,5), and a railway along row 2.
    fn net() -> RoadNet {
        let mut t = vec![0u8; 100];
        for c in 0..10 {
            t[5 * 10 + c] |= 0x20;
            t[2 * 10 + c] |= 0x40;
        }
        for r in 0..10 {
            if r != 2 {
                t[r * 10 + 7] = 28;
            }
        }
        RoadNet::new(10, 10, t, vec![((6, 5), (8, 5), 0x20)])
    }

    #[test]
    fn a_vehicle_keeps_to_the_road_and_crosses_by_the_bridge() {
        let n = net();
        // Row 5 from the north lies at y = (10 − 1.5 − 5)·200 = 700.
        let r = n
            .route(
                Mover::Vehicle,
                DVec2::new(150.0, 700.0),
                DVec2::new(1850.0, 700.0),
            )
            .unwrap();
        assert_eq!(r.first().unwrap().1, NODE_WIDTH);
        assert_eq!(r.last().unwrap().1, NODE_WIDTH);
        assert!(r[1..r.len() - 1]
            .iter()
            .all(|p| (p.0.y - 700.0).abs() < 1e-9));
        // Both ends of the bridge are marked with it, and nothing stands on the water.
        let marked: Vec<f64> = r.iter().filter(|p| p.1 < 0.0).map(|p| p.0.x).collect();
        assert_eq!(marked, vec![1300.0, 1700.0]);
        assert!(r.iter().all(|p| (p.0.x - 1500.0).abs() > 1.0));
    }

    #[test]
    fn trains_need_rails_and_ships_water() {
        let n = net();
        // The railway (row 2, y = 1300) crosses the water on its own pixel.
        let t = n
            .route(
                Mover::Train,
                DVec2::new(100.0, 1300.0),
                DVec2::new(1900.0, 1300.0),
            )
            .unwrap();
        assert!(t[1..t.len() - 1]
            .iter()
            .all(|p| (p.0.y - 1300.0).abs() < 1e-9));
        // Too far from a railway: no route.
        let mut far = vec![0u8; 400];
        far[0] = 0x40;
        let n2 = RoadNet::new(20, 20, far, vec![]);
        assert!(n2
            .route(
                Mover::Train,
                DVec2::new(100.0, 3700.0),
                DVec2::new(3900.0, 100.0)
            )
            .is_none());
        // A ship goes down the water column, straight.
        let s = n
            .route(
                Mover::Ship,
                DVec2::new(1500.0, 100.0),
                DVec2::new(1500.0, 1100.0),
            )
            .unwrap();
        assert!(s.iter().all(|p| (p.0.x - 1500.0).abs() < 1e-9), "{s:?}");
        assert!(s.len() <= 4, "{s:?}");
        assert_eq!(Mover::of("Ships.G5"), Mover::Ship);
        assert_eq!(Mover::of("Armor.1-BT5"), Mover::Vehicle);
    }

    #[test]
    fn column_edits_route_their_legs() {
        let n = net();
        let mut road = Vec::new();
        let p = |x, y| DVec2::new(x, y);
        let s = edit_road(
            &mut road,
            RoadEdit::Insert(None, p(150.0, 700.0)),
            Some(&n),
            Mover::Vehicle,
            8.0,
        );
        assert_eq!(s, Ok(Some(0)));
        let s = edit_road(
            &mut road,
            RoadEdit::Insert(Some(0), p(1850.0, 700.0)),
            Some(&n),
            Mover::Vehicle,
            8.0,
        );
        let last = s.unwrap().unwrap();
        assert_eq!(last, road.len() - 1);
        // The first point counts its leg, both ends included.
        assert_eq!(road[0].tail, format!("0 {} 8", road.len()));
        assert!(road[1..last].iter().all(|q| q.tail.is_empty()));
        // A node in the middle splits the leg; removing it joins them again.
        let before = road.clone();
        let mid = edit_road(
            &mut road,
            RoadEdit::Insert(Some(0), p(900.0, 700.0)),
            Some(&n),
            Mover::Vehicle,
            8.0,
        )
        .unwrap()
        .unwrap();
        assert!(is_node(&road, mid) && mid > 0 && mid < road.len() - 1);
        edit_road(
            &mut road,
            RoadEdit::Remove(mid),
            Some(&n),
            Mover::Vehicle,
            8.0,
        )
        .unwrap();
        assert_eq!(road, before);
        // A train has two points.
        let mut t = Vec::new();
        for x in [100.0, 1900.0] {
            let after = t.len().checked_sub(1);
            edit_road(
                &mut t,
                RoadEdit::Insert(after, p(x, 1300.0)),
                Some(&n),
                Mover::Train,
                8.0,
            )
            .unwrap();
        }
        assert!(edit_road(
            &mut t,
            RoadEdit::Insert(Some(0), p(900.0, 1300.0)),
            Some(&n),
            Mover::Train,
            8.0
        )
        .is_err());
    }
}
