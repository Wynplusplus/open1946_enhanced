//! The far actors' dots and icons (docs/behavior/hud.md "Aircraft dots and icons"):
//! `Main3D.FarActorFilter` with the distances of `DotRange`.

/// How far each part of an icon shows, by side (`DotRange`), in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DotRange {
    pub dot: f64,
    pub color: f64,
    pub kind: f64,
    pub name: f64,
    pub id: f64,
    pub range: f64,
    /// The farthest of the parts (`icon`).
    pub icon: f64,
}

impl DotRange {
    /// `setDefault`: dots to 14 km, the rest to 6 km.
    pub fn friendly() -> Self {
        Self::new(14_000.0, 6_000.0, 6_000.0, 6_000.0, 6_000.0, 6_000.0)
    }

    /// A single mission's foes: as friends, but net names only from 5 m.
    pub fn foe() -> Self {
        Self::new(14_000.0, 6_000.0, 6_000.0, 5.0, 6_000.0, 6_000.0)
    }

    /// `set` with `validate`: dots within 5 m…25 km, the parts within 5 m…the dot range, the
    /// icon range the farthest part (and at least the alternative icon's 100 m).
    pub fn new(dot: f64, color: f64, kind: f64, name: f64, id: f64, range: f64) -> Self {
        let dot = dot.clamp(5.0, 25_000.0);
        let c = |v: f64| v.clamp(5.0, dot);
        let (color, kind, name, id, range) = (c(color), c(kind), c(name), c(id), c(range));
        let icon = color.max(kind).max(name).max(id).max(range).max(100.0);
        DotRange {
            dot,
            color,
            kind,
            name,
            id,
            range,
            icon,
        }
    }

    /// The dot's opacity at `d` for an actor of size factor `k` (`alphaDot(d, k)`).
    pub fn alpha_dot(&self, d: f64, k: f64) -> f64 {
        let far = self.dot * k;
        if d >= far {
            0.0
        } else {
            1.0 - d / far
        }
    }

    /// The icon's opacity (`alphaIcon`): full to half the icon range, then fading out.
    pub fn alpha_icon(&self, d: f64) -> f64 {
        let half = self.icon / 2.0;
        if d <= half {
            1.0
        } else if d >= self.icon {
            0.0
        } else {
            1.0 - (d - half) / half
        }
    }
}

/// An actor's size factor (`isUse`): its visibility sphere times `0.078 + 1.2/FOVX` (0.16
/// below 24°), for aircraft within 0.65…2.2.
pub fn size_factor(vis_r: f64, fov_x: f64) -> f64 {
    let k = if fov_x < 24.0 {
        0.16
    } else {
        0.078 + 1.2 / fov_x
    };
    (vis_r * k).clamp(0.65, 2.2)
}

/// A distance as the icons write it (`lenToString`): kilometres with two decimals cut, no
/// leading zero ("2.34", ".85").
pub fn len_to_string(m: i32) -> String {
    let m = m.max(0);
    let head = if m >= 1000 {
        format!("{}.", m / 1000)
    } else {
        ".".to_owned()
    };
    let r = m % 1000;
    if r < 10 {
        head + "00"
    } else if r < 100 {
        format!("{head}0{}", r / 10)
    } else {
        format!("{head}{}", r / 10)
    }
}

/// An aircraft's icon text at `d` for icon type `types` (1 range, 2 + number, 3 + type), or
/// `None` when nothing shows.
pub fn label(types: u8, r: &DotRange, d: f64, short_class: &str, typed: &str) -> Option<String> {
    if types == 0 || d >= r.icon {
        return None;
    }
    let kind = (types >= 3 && d <= r.kind).then_some(short_class);
    let id = (types >= 2 && d <= r.id && !typed.is_empty()).then_some(typed);
    let range = (d <= r.range).then(|| len_to_string(d as i32));
    let mut out: Option<String> = range;
    if let Some(k) = kind {
        out = Some(match out {
            Some(o) => format!("{o} {k}"),
            None => k.to_owned(),
        });
    }
    if let Some(i) = id {
        out = Some(match out {
            Some(o) => format!("{o}:{i}"),
            None => i.to_owned(),
        });
    }
    out
}

/// A label placed on screen: left edge, top, width, depth (smaller is nearer).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub depth: f32,
    pub text: String,
    pub color: [f32; 4],
}

/// `insertFarActorItem` and `clipFarActorItems`: nearest first; a label overlapping a nearer
/// one is dropped.
pub fn declutter(mut items: Vec<Item>, line: f32) -> Vec<Item> {
    items.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    let mut kept: Vec<Item> = Vec::new();
    for it in items {
        let hit = kept.iter().any(|k| {
            it.x + it.w >= k.x && it.x <= k.x + k.w && it.y + line >= k.y && it.y <= k.y + line
        });
        if !hit {
            kept.push(it);
        }
    }
    kept
}

/// `drawPointer`: where on the screen's edge the pointer to an off-screen point goes, and the
/// way it points (radians, counter-clockwise from the right with y up). `dx`, `dy` are the
/// point's offset from the centre with y up; `behind` turns it round.
pub fn pointer(hw: f64, hh: f64, dx: f64, dy: f64, behind: bool) -> ([f64; 2], f64) {
    let corner = hh.atan2(hw);
    let mut a = dy.atan2(dx);
    if behind {
        a += if a > 0.0 {
            -std::f64::consts::PI
        } else {
            std::f64::consts::PI
        };
    }
    use std::f64::consts::{FRAC_PI_2, PI};
    let (x, y) = if a >= 0.0 {
        if a <= corner {
            (hw, a.tan() * hw)
        } else if a <= PI - corner {
            ((FRAC_PI_2 - a).tan() * hh, hh)
        } else {
            (-hw, -a.tan() * hw)
        }
    } else if a >= -corner {
        (hw, a.tan() * hw)
    } else if a >= -PI + corner {
        (-(FRAC_PI_2 - a).tan() * hh, -hh)
    } else {
        (-hw, -a.tan() * hw)
    };
    ([x, y], a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_and_labels() {
        let f = DotRange::friendly();
        assert_eq!(f.icon, 6000.0);
        assert_eq!(f.alpha_icon(2000.0), 1.0);
        assert!((f.alpha_icon(4500.0) - 0.5).abs() < 1e-9);
        assert_eq!(f.alpha_icon(6000.0), 0.0);
        assert!((f.alpha_dot(7000.0, 1.0) - 0.5).abs() < 1e-9);
        assert_eq!(len_to_string(2345), "2.34");
        assert_eq!(len_to_string(850), ".85");
        assert_eq!(len_to_string(1005), "1.00");
        assert_eq!(len_to_string(1050), "1.05");
        assert_eq!(
            label(3, &f, 2345.0, "Bf-109F-4", "<1").as_deref(),
            Some("2.34 Bf-109F-4:<1")
        );
        assert_eq!(
            label(2, &f, 2345.0, "Bf-109F-4", "<1").as_deref(),
            Some("2.34:<1")
        );
        assert_eq!(
            label(1, &f, 2345.0, "Bf-109F-4", "<1").as_deref(),
            Some("2.34")
        );
        assert_eq!(label(0, &f, 2345.0, "Bf-109F-4", "<1"), None);
        assert_eq!(label(3, &f, 6500.0, "Bf-109F-4", "<1"), None);
        // Fighters at 90°: the floor; a big bomber zoomed in: the cap.
        assert_eq!(size_factor(6.1, 90.0), 0.65);
        assert_eq!(size_factor(20.0, 20.0), 2.2);
    }

    #[test]
    fn nearer_labels_win_and_pointers_sit_on_the_edge() {
        let it = |x: f32, depth: f32, t: &str| Item {
            x,
            y: 100.0,
            w: 40.0,
            depth,
            text: t.into(),
            color: [1.0; 4],
        };
        let kept = declutter(
            vec![
                it(10.0, 0.9, "far"),
                it(30.0, 0.5, "near"),
                it(200.0, 0.9, "apart"),
            ],
            12.0,
        );
        let names: Vec<&str> = kept.iter().map(|k| k.text.as_str()).collect();
        assert_eq!(names, vec!["near", "apart"]);
        // Straight right, up, and behind (turned round).
        let (p, _) = pointer(400.0, 300.0, 100.0, 0.0, false);
        assert_eq!(p, [400.0, 0.0]);
        let (p, a) = pointer(400.0, 300.0, 0.0, 50.0, false);
        assert!((p[0]).abs() < 1e-9 && p[1] == 300.0);
        assert!((a - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        let (p, _) = pointer(400.0, 300.0, 0.0, 50.0, true);
        assert!(p[1] == -300.0);
    }
}
