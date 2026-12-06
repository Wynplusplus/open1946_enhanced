//! Blasts on aircraft: the runtime's `MsgExplosion` and `Aircraft.msgExplosion` /
//! `splintersHit` (`docs/behavior/damage.md`, "Blasts on aircraft").

use crate::hitbox::{PartHit, Target};
use crate::weapons::Rng;
use glam::DVec3;

/// One explosion (`MsgExplosion.send`): kg TNT, kind (0 splash, 1 splinters, 2 napalm), the
/// radius it reaches and the mass that becomes splinters.
#[derive(Clone, Debug)]
pub struct Blast {
    pub at: DVec3,
    pub power: f64,
    pub power_type: i32,
    pub radius: f64,
    pub mass: f64,
    /// The aircraft and node a round struck directly (`chunkName` set): it alone gets the
    /// chunk path; the sphere around the burst then reaches everyone else.
    pub direct: Option<(usize, usize)>,
    /// Who caused it: 0 the player, 1 + n AI aircraft n (`usize::MAX` unknown).
    pub owner: usize,
}

/// The parts a splash hit picks from at random (`partNamesForAll`).
pub const PARTS_FOR_ALL: [&str; 19] = [
    "AroneL", "AroneR", "CF", "GearL2", "GearR2", "Keel1", "Oil", "Rudder1", "StabL", "StabR",
    "Tail1", "VatorL", "VatorR", "WingLIn", "WingLMid", "WingLOut", "WingRIn", "WingRMid",
    "WingROut",
];

/// What blasts do to an aircraft, by target id (0 the player, 1 + n AI aircraft n).
pub trait Victims {
    /// Whether any damage state of the part is still shown (`isChunkAnyDamageVisible`).
    fn visible(&self, id: usize, part: &str) -> bool;
    /// `nextDMGLevels(n, chunk)`.
    fn levels(&mut self, id: usize, n: usize, chunk: &str);
    /// Aircraft `id` is caught by a blast `owner` caused (who damaged it).
    fn hit_by(&mut self, _id: usize, _owner: usize) {}
    /// TNT into the chunk of node `node` (the runtime's chunk-named explosion).
    fn chunk(&mut self, id: usize, node: usize, tnt: f64);
    /// A splinter through `parts` at `vel` (m/s), as a round of `mass` kg and shot kind.
    fn splinter(&mut self, id: usize, parts: &[PartHit], vel: DVec3, mass: f64, kind: i32);
}

fn range(rng: &mut Rng, a: f64, b: f64) -> f64 {
    a + (b - a) * rng.uniform()
}

/// TNT at one metre (`receivedTNT_1meter`): the full power within a metre, then by the inverse
/// square of the distance, nothing at the radius.
pub fn tnt_1m(power: f64, radius: f64, d: f64) -> f64 {
    if d >= radius {
        0.0
    } else if d < 1.0 {
        power
    } else {
        power / (d * d)
    }
}

/// Splinter speed (m/s) at distance `d`: 650 at the burst, 150 at the radius.
fn splinter_speed(radius: f64, d: f64) -> f64 {
    if d <= 0.01 {
        650.0
    } else if d >= radius {
        150.0
    } else {
        let k = d / radius;
        650.0 * (1.0 - k) + 150.0 * k
    }
}

/// Applies `blasts` to the aircraft among `targets`. Splash blasts post a splinter blast of
/// half their power (mass 48 × that, radius at least 30 m) per aircraft they reach, as the
/// runtime does; those are applied in the same call.
pub fn apply(
    blasts: &[Blast],
    targets: &[Target],
    v: &mut dyn Victims,
    rng: &mut Rng,
    aircraft: impl Fn(usize) -> bool,
) {
    let mut queue: Vec<Blast> = blasts.to_vec();
    let mut i = 0;
    // Follow-ups never post further ones, so this ends; the cap guards against crowds.
    while i < queue.len() && i < 256 {
        let b = queue[i].clone();
        i += 1;
        if b.power <= 0.0 {
            continue;
        }
        for t in targets.iter().filter(|t| aircraft(t.id)) {
            let direct = b.direct.filter(|&(id, _)| id == t.id).map(|(_, node)| node);
            let dist = (t.pos - b.at).length();
            if direct.is_none() && (b.radius <= 0.0 || dist - t.radius > b.radius) {
                continue;
            }
            v.hit_by(t.id, b.owner);
            if let Some(follow) = explosion(&b, t, direct, dist, v, rng) {
                queue.push(follow);
            }
        }
    }
}

/// `Aircraft.msgExplosion` on one aircraft; returns the splinter blast it posts.
fn explosion(
    b: &Blast,
    t: &Target,
    direct: Option<usize>,
    dist: f64,
    v: &mut dyn Victims,
    rng: &mut Rng,
) -> Option<Blast> {
    if b.power_type == 1 {
        splinters(b, t, dist, v, rng);
        return None;
    }
    let (mut charge, mut post) = (b.power, 0.0);
    if b.power_type == 0 {
        charge *= 0.5;
        post = charge;
    }
    if let Some(node) = direct {
        v.chunk(t.id, node, charge);
    } else {
        let x = tnt_1m(b.power, b.radius, dist - t.radius);
        if x > 5.0e-7 {
            let x = x / 0.01;
            for _ in 0..PARTS_FOR_ALL.len() {
                let p = PARTS_FOR_ALL
                    [(rng.uniform() * PARTS_FOR_ALL.len() as f64) as usize % PARTS_FOR_ALL.len()];
                if v.visible(t.id, p) {
                    v.levels(t.id, x as usize, &format!("{p}_D0"));
                    break;
                }
            }
            if x > 8.0 {
                if x / PARTS_FOR_ALL.len() as f64 > 1.5 {
                    for p in PARTS_FOR_ALL {
                        if v.visible(t.id, p) {
                            v.levels(t.id, 3, &format!("{p}_D0"));
                        }
                    }
                } else {
                    let n = ((x as usize / 3).saturating_sub(1)).min(PARTS_FOR_ALL.len() * 2);
                    for _ in 0..n {
                        let p = PARTS_FOR_ALL[(rng.uniform() * PARTS_FOR_ALL.len() as f64)
                            as usize
                            % PARTS_FOR_ALL.len()];
                        if v.visible(t.id, p) {
                            v.levels(t.id, 3, &format!("{p}_D0"));
                        }
                    }
                }
            }
        }
    }
    (post > 0.0).then(|| Blast {
        at: b.at,
        power: post,
        power_type: 1,
        radius: b.radius.max(30.0),
        mass: 48.0 * post,
        direct: direct.map(|n| (t.id, n)),
        owner: b.owner,
    })
}

/// `splintersHit`: the splinters that reach the aircraft's collision sphere, traced as rays
/// from the burst through it; each one that crosses a part strikes like a round.
fn splinters(b: &Blast, t: &Target, dist: f64, v: &mut dyn Victims, rng: &mut Rng) {
    let total = b.mass * 0.9 / 0.015;
    let total = if total < 0.5 { 0.0 } else { total };
    let r = t.radius;
    let d = dist - r;
    let n = (total * std::f64::consts::PI * r * r / (4.0 * std::f64::consts::PI * d * d))
        .min(total * 0.5);
    let n = if d <= 0.001 { total * 0.5 } else { n };
    let speed = splinter_speed(b.radius, d);
    let mut count = (n * 2.0 + 0.5) as usize;
    let mut scale = 1.0;
    while count > 192 {
        count /= 2;
        scale *= 2.0;
    }
    for _ in 0..count {
        let mut p1 = b.at;
        let mut p2 = t.pos;
        let len = (p1 - p2).length();
        p2 += DVec3::new(range(rng, -r, r), range(rng, -r, r), range(rng, -r, r));
        if len > r {
            p1 = p1.lerp(p2, 1.0 - r / len);
        }
        p2 = p1.lerp(p2, 2.0);
        let parts = t.trace(p1, p2);
        if parts.is_empty() {
            continue;
        }
        let mut mass = 0.015 * range(rng, 0.25, 1.75) * scale;
        if rng.uniform() < 0.1 {
            mass = 0.015 * range(rng, 0.1, 10.0) * scale;
        }
        mass = mass.min(b.power * 10.0);
        let kind = if rng.uniform() < 0.333_333 {
            2
        } else if rng.uniform() < 0.5 {
            3
        } else {
            0
        };
        let k = if rng.uniform() < 0.02 {
            range(rng, 0.1, 10.0)
        } else {
            range(rng, 0.9, 1.1)
        };
        let vel = (p2 - p1).normalize_or_zero() * speed * k;
        v.splinter(t.id, &parts, vel, mass, kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 10 m box aircraft at the origin; counts what reaches it.
    #[derive(Default)]
    struct Mock {
        levels: Vec<(usize, String)>,
        chunks: Vec<f64>,
        splinters: usize,
    }
    impl Victims for Mock {
        fn visible(&self, _: usize, _: &str) -> bool {
            true
        }
        fn levels(&mut self, _: usize, n: usize, chunk: &str) {
            self.levels.push((n, chunk.to_owned()));
        }
        fn chunk(&mut self, _: usize, _: usize, tnt: f64) {
            self.chunks.push(tnt);
        }
        fn splinter(&mut self, _: usize, parts: &[PartHit], _: DVec3, _: f64, _: i32) {
            assert!(!parts.is_empty());
            self.splinters += 1;
        }
    }

    fn plane() -> Target {
        let lo = glam::Vec3::splat(-5.0);
        let hi = glam::Vec3::splat(5.0);
        Target::new(
            1,
            DVec3::ZERO,
            glam::DQuat::IDENTITY,
            &[glam::Mat4::IDENTITY],
            &[Some((lo, hi))],
        )
    }

    fn blast(d: f64, power: f64, kind: i32) -> Blast {
        Blast {
            at: DVec3::new(d, 0.0, 0.0),
            power,
            power_type: kind,
            radius: 50.0,
            mass: 250.0,
            direct: None,
            owner: usize::MAX,
        }
    }

    #[test]
    fn splash_damages_a_random_part_and_posts_splinters() {
        let mut m = Mock::default();
        let mut rng = Rng::new(7);
        // 100 kg at 20 m from a 8.66 m sphere: 100 / 11.34² = 0.78 kg at one metre → 77 levels.
        apply(
            &[blast(20.0, 100.0, 0)],
            &[plane()],
            &mut m,
            &mut rng,
            |_| true,
        );
        assert!(m.levels.iter().any(|(n, _)| *n == 77), "{:?}", m.levels);
        // Large: every part also takes three levels.
        assert!(m.levels.iter().filter(|(n, _)| *n == 3).count() >= PARTS_FOR_ALL.len());
        // The follow-up splinter blast (50 kg, mass 2400 kg) hits.
        assert!(m.splinters > 50, "{} splinters", m.splinters);
    }

    #[test]
    fn far_or_small_blasts_do_nothing() {
        let mut m = Mock::default();
        let mut rng = Rng::new(7);
        apply(
            &[blast(80.0, 100.0, 0)],
            &[plane()],
            &mut m,
            &mut rng,
            |_| true,
        );
        assert!(m.levels.is_empty() && m.splinters == 0);
    }

    #[test]
    fn direct_hit_explodes_in_the_chunk() {
        let mut m = Mock::default();
        let mut rng = Rng::new(7);
        let mut b = blast(0.0, 0.02, 0);
        b.radius = 0.0;
        b.direct = Some((1, 0));
        apply(&[b], &[plane()], &mut m, &mut rng, |_| true);
        assert_eq!(m.chunks, vec![0.01]);
    }

    #[test]
    fn tnt_falls_off_with_distance() {
        assert_eq!(tnt_1m(10.0, 50.0, 0.5), 10.0);
        assert!((tnt_1m(10.0, 50.0, 2.0) - 2.5).abs() < 1e-9);
        assert_eq!(tnt_1m(10.0, 50.0, 60.0), 0.0);
        assert_eq!(splinter_speed(100.0, 0.0), 650.0);
        assert_eq!(splinter_speed(100.0, 50.0), 400.0);
    }
}
