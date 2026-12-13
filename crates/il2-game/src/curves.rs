//! Stick response curves (`Joy` sensitivity, docs/behavior/controls.md "Stick response"): per
//! control a dead band, ten curve points, filtering and the symmetric or one-sided mode, set on
//! the Setup's Input page and kept in the pilot's `input.ini`.

use std::path::Path;

/// The controls with curves, as the file names them.
pub const AXES: [&str; 4] = ["aileron", "elevator", "rudder", "throttle"];

/// One control's setting (`koof`): dead band 0–50 (of 125), output at 10 %…100 % input in
/// per cent, filtering 0–100, mode 0 symmetric (both ways from the centre), 1 one-sided (the
/// whole travel, like a throttle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curve {
    pub dead: i32,
    pub points: [i32; 10],
    pub filter: i32,
    pub mode: i32,
}

impl Default for Curve {
    /// `doSetDefault`: no dead band, straight, unfiltered, symmetric.
    fn default() -> Self {
        Curve {
            dead: 0,
            points: [10, 20, 30, 40, 50, 60, 70, 80, 90, 100],
            filter: 0,
            mode: 0,
        }
    }
}

impl Curve {
    /// The curve's output at segment `i` (0 the origin), per cent.
    fn at(&self, i: usize) -> f64 {
        if i == 0 {
            0.0
        } else {
            self.points[i - 1] as f64
        }
    }

    /// Maps a stick position (−1…1, after filtering) through the curve (`updateMove`):
    /// symmetric, |input| below the dead band gives 0, else 12.5 raw units a segment from the
    /// centre with the sign kept; one-sided, the travel from −1 counts, 25 units a segment.
    pub fn map(&self, v: f64) -> f64 {
        let raw = (v * 125.0).round().clamp(-125.0, 125.0);
        if self.mode == 0 {
            if raw.abs() < self.dead as f64 {
                return 0.0;
            }
            let x = raw.abs() / 12.5;
            let i = (x as usize).min(9);
            let out = self.at(i) + (self.at(i + 1) - self.at(i)) * (x - i as f64);
            let o = (out / 100.0 * 125.0).round().min(125.0);
            o.copysign(raw) / 125.0
        } else {
            if (raw + 125.0).abs() < self.dead as f64 {
                return -1.0;
            }
            let x = (raw + 125.0) / 25.0;
            let i = (x as usize).min(9);
            let out = self.at(i) + (self.at(i + 1) - self.at(i)) * (x - i as f64);
            let o = ((out / 100.0 * 250.0).round() - 125.0).clamp(-125.0, 125.0);
            o / 125.0
        }
    }

    /// Filtering (`filterUpdate`): each update keeps 0.8·filter % of the last value.
    pub fn filtered(&self, v: f64, last: &mut f64) -> f64 {
        if self.filter == 0 {
            *last = v;
            return v;
        }
        let k = 0.8 * self.filter as f64 / 100.0;
        *last = v * (1.0 - k) + *last * k;
        *last
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Curves(pub [Curve; 4]);

impl Default for Curves {
    fn default() -> Self {
        let mut c = [Curve::default(); 4];
        // The throttle runs its whole travel one way.
        c[3].mode = 1;
        Curves(c)
    }
}

impl Curves {
    pub fn parse(text: &str) -> Curves {
        let mut out = Curves::default();
        for line in text.lines() {
            let mut t = line.split_whitespace();
            let Some(i) = t.next().and_then(|n| AXES.iter().position(|a| *a == n)) else {
                continue;
            };
            let v: Vec<i32> = t.filter_map(|x| x.parse().ok()).collect();
            if v.len() >= 13 {
                let c = &mut out.0[i];
                c.dead = v[0].clamp(0, 50);
                for (p, &x) in c.points.iter_mut().zip(&v[1..11]) {
                    *p = x.clamp(0, 100);
                }
                c.filter = v[11].clamp(0, 100);
                c.mode = v[12].clamp(0, 2);
            }
        }
        out
    }

    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for (name, c) in AXES.iter().zip(&self.0) {
            s += name;
            for v in std::iter::once(c.dead)
                .chain(c.points)
                .chain([c.filter, c.mode])
            {
                s += &format!(" {v}");
            }
            s += "\n";
        }
        s
    }

    pub fn load(dir: &Path) -> Curves {
        std::fs::read_to_string(dir.join("input.ini"))
            .map(|t| Curves::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("input.ini"), self.to_text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_shapes() {
        let c = Curve::default();
        assert!((c.map(0.5) - 0.5).abs() < 0.01);
        assert!((c.map(-1.0) + 1.0).abs() < 1e-9);
        let d = Curve { dead: 20, ..c };
        assert_eq!(d.map(0.1), 0.0);
        // A softer centre: half output at 50 % input.
        let mut soft = c;
        soft.points = [2, 5, 10, 17, 25, 36, 49, 64, 81, 100];
        assert!((soft.map(0.5) - 0.25).abs() < 0.01);
        assert!((soft.map(-0.5) + 0.25).abs() < 0.01);
        // One-sided: the whole travel, straight.
        let t = Curve { mode: 1, ..c };
        assert!((t.map(-1.0) + 1.0).abs() < 1e-9);
        assert!(t.map(0.0).abs() < 0.01);
        assert!((t.map(1.0) - 1.0).abs() < 1e-9);
        let all = Curves::default();
        assert_eq!(Curves::parse(&all.to_text()), all);
        let mut last = 0.0;
        let f = Curve { filter: 100, ..c };
        assert!((f.filtered(1.0, &mut last) - 0.2).abs() < 1e-9);
    }
}
