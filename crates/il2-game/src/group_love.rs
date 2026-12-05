//! A fighter flight's opening move against enemy fighters (the runtime's native
//! `AirGroup.groupLove`; `docs/behavior/ai.md`, "Opening attack").
//!
//! The decision is a small neural network. Its weights are read from the installed `DT.dll` at
//! run time; without them the flight simply attacks.

use crate::maneuver::Rnd;

const HIDDEN: usize = 17;
const INPUTS: usize = 13;
const OUTPUTS: usize = 21;

/// The network: 13 inputs, 17 sigmoid units, 21 sigmoid outputs.
pub struct LoveNet {
    w1: [[f32; HIDDEN]; INPUTS],
    b1: [f32; HIDDEN],
    w2: [[f32; OUTPUTS]; HIDDEN],
    b2: [f32; OUTPUTS],
}

/// Where the network sits in the 4.13 `DT.dll`, as virtual addresses (image base 0x65440000).
const IMAGE_BASE: u32 = 0x6544_0000;
const W2_VA: u32 = 0x6545_c120;
const B2_VA: u32 = 0x6545_c6b4;
const W1_VA: u32 = 0x6545_c720;
const B1_VA: u32 = 0x6545_ca94;
/// The default cloud height just before the weights, 1000 m: a check that the layout matches.
const CLOUD_VA: u32 = 0x6545_c100;

impl LoveNet {
    /// Reads the network from the bytes of `DT.dll`, if their layout is the expected one.
    pub fn from_dll(d: &[u8]) -> Option<LoveNet> {
        let u16_at = |o: usize| Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?));
        let u32_at = |o: usize| Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?));
        let pe = u32_at(0x3c)? as usize;
        if d.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let sections = u16_at(pe + 6)? as usize;
        let opt = u16_at(pe + 20)? as usize;
        if u32_at(pe + 24 + 28)? != IMAGE_BASE {
            return None;
        }
        let mut table = Vec::new();
        for i in 0..sections {
            let o = pe + 24 + opt + 40 * i;
            let vsize = u32_at(o + 8)?;
            let va = u32_at(o + 12)?;
            let rsize = u32_at(o + 16)?;
            let raw = u32_at(o + 20)?;
            table.push((va, vsize.max(rsize), raw));
        }
        let f32_at = |addr: u32| -> Option<f32> {
            let rva = addr.checked_sub(IMAGE_BASE)?;
            let (va, _, raw) = table
                .iter()
                .find(|(va, size, raw)| *raw != 0 && *va <= rva && rva < va + size)?;
            let o = (raw + rva - va) as usize;
            Some(f32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
        };
        if f32_at(CLOUD_VA)? != 1000.0 {
            return None;
        }
        let mut net = LoveNet {
            w1: [[0.0; HIDDEN]; INPUTS],
            b1: [0.0; HIDDEN],
            w2: [[0.0; OUTPUTS]; HIDDEN],
            b2: [0.0; OUTPUTS],
        };
        for (i, row) in net.w1.iter_mut().enumerate() {
            for (j, w) in row.iter_mut().enumerate() {
                *w = f32_at(W1_VA + 4 * (HIDDEN * i + j) as u32)?;
            }
        }
        for (j, b) in net.b1.iter_mut().enumerate() {
            *b = f32_at(B1_VA + 4 * j as u32)?;
        }
        for (j, row) in net.w2.iter_mut().enumerate() {
            for (k, w) in row.iter_mut().enumerate() {
                *w = f32_at(W2_VA + 4 * (OUTPUTS * j + k) as u32)?;
            }
        }
        for (k, b) in net.b2.iter_mut().enumerate() {
            *b = f32_at(B2_VA + 4 * k as u32)?;
        }
        let all = net
            .w1
            .iter()
            .flatten()
            .chain(&net.b1)
            .chain(net.w2.iter().flatten())
            .chain(&net.b2);
        all.clone()
            .all(|w| w.is_finite() && w.abs() < 1000.0)
            .then_some(net)
    }

    /// The output that wins (the first of equal ones).
    fn choose(&self, x: &[f32; INPUTS]) -> usize {
        let sig = |s: f32| 1.0 / ((-(s as f64)).exp() as f32 + 1.0);
        let mut h = [0f32; HIDDEN];
        for (j, hj) in h.iter_mut().enumerate() {
            let s = (0..INPUTS)
                .rev()
                .fold(0.0f32, |a, i| a + x[i] * self.w1[i][j]);
            *hj = sig(s + self.b1[j]);
        }
        let mut best = (0, f32::MIN);
        for k in 0..OUTPUTS {
            let s = (0..HIDDEN)
                .rev()
                .fold(0.0f32, |a, j| a + h[j] * self.w2[j][k]);
            let o = sig(s + self.b2[k]);
            if k == 0 || o > best.1 {
                best = (k, o);
            }
        }
        best.0
    }
}

/// What the flight's other aircraft do (`AirGroup.coverClose` …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Each covers the aircraft ahead of it (`COVER`, 65).
    Close,
    /// Pairs: odd places cover the one ahead, even places bracket the leader.
    Std,
    /// Each fights on its own (`wingmanAttacks(0)`).
    Free,
    /// Each picks a target and makes a line (92) or box (93) attack.
    Line,
    Box,
    /// Odd places cover the one ahead; even ones fly `maneuver` then attack.
    Fluid(i32),
}

/// The situation as `groupLove` takes it.
#[derive(Clone, Copy, Debug)]
pub struct Situation {
    /// Forward part of the horizontal direction to the target, in our frame.
    pub bearing: f32,
    /// Side part of the horizontal direction from us to the target, in the target's frame.
    pub aspect: f32,
    pub speed: f32,
    pub target_speed: f32,
    pub alt: f32,
    pub target_alt: f32,
    pub dist: f32,
    /// Their fighters outnumber ours by this many (`outNum`).
    pub out_num: i32,
    /// The flight's summed sub-skills, at most 60.
    pub sub_skill: i32,
    pub cloud_type: i32,
    pub cloud_height: f32,
    pub planes: i32,
}

/// `rand() / RAND_MAX` and `rand() % n` as the native draws them.
fn unit(r: &mut Rnd) -> f32 {
    r.uniform() as f32
}

fn draw(r: &mut Rnd, n: i32) -> i32 {
    r.int(0, n - 1)
}

/// Triangles over `[a, b, c]` (a shoulder below `a` for `low`, above `c` for `high`).
fn ramp_down(x: f32, a: f32, b: f32) -> f32 {
    if x <= a {
        1.0
    } else if x >= b {
        0.0
    } else {
        (b - x) / (b - a)
    }
}

/// The opening move: the maneuvers for the leader (first flown, the rest pushed) and what the
/// others do.
pub fn decide(net: &LoveNet, s: &Situation, rng: &mut Rnd) -> (Vec<i32>, Cover) {
    // Range, the target's height and speed are judged with an error that shrinks with skill.
    let q = (16 - s.sub_skill) as f32 / 50.0;
    let (lo, hi) = (1.0 - q, q + 1.0);
    let noisy = |r: &mut Rnd| lo + unit(r) * (hi - lo);
    let d = s.dist * noisy(rng);
    let k_alt = noisy(rng);
    let k_speed = noisy(rng);

    // Range: near (to 800 m … 6500 m), middle (800 … 6500 … 12500 m), far (6500 … 12500 m).
    let near = ramp_down(d, 800.0, 6500.0);
    let mid = if d <= 800.0 || d >= 12500.0 {
        0.0
    } else if d <= 6500.0 {
        (d - 800.0) / 5700.0
    } else {
        (12500.0 - d) / 6000.0
    };
    let far = 1.0 - ramp_down(d, 6500.0, 12500.0);

    // Where the target is (ahead, abeam, behind) and how it sees us.
    let x = s.bearing;
    let behind = if x <= -1.0 {
        1.0
    } else if x < 0.0 {
        x * x
    } else {
        0.0
    };
    let abeam = (1.0 - x.abs()).max(0.0);
    let ahead = x.clamp(0.0, 1.0);
    let u = -s.aspect;
    let u_low = if u <= -1.0 {
        1.0
    } else if u < 0.0 {
        u * u
    } else {
        0.0
    };
    let u_mid = (1.0 - u.abs()).max(0.0);
    let u_high = u.clamp(0.0, 1.0);
    let a0 = behind.max(u_low);
    let a1 = abeam.sqrt().max(u_mid.sqrt());
    let a2 = (ahead * ahead).max(u_high * u_high);
    let t = (0.5 * a1 + a0 * 0.0 + a2 + 1.0e-5) / (a0 + a1 + a2 + 1.0e-5);
    let t_low = if t <= 0.0 {
        1.0
    } else if t < 0.5 {
        1.0 - 2.0 * t
    } else {
        0.0
    };
    let t_mid = if t <= 0.0 || t >= 1.0 {
        0.0
    } else if t <= 0.5 {
        2.0 * t
    } else {
        2.0 - 2.0 * t
    };
    let t_high = if t <= 0.5 {
        0.0
    } else if t < 1.0 {
        2.0 * t - 1.0
    } else {
        1.0
    };

    // Energy height over the target's (m).
    let vt = s.target_speed * k_speed;
    let e = (s.alt - s.target_alt * k_alt) + (s.speed * s.speed / 19.62 - vt * vt / 19.62);
    let e_low = if e <= -7500.0 {
        1.0
    } else if e < 0.0 {
        -e / 7500.0
    } else {
        0.0
    };
    let e_mid = (1.0 - e.abs() / 5000.0).max(0.0);
    let e_high = if e <= 0.0 {
        0.0
    } else if e < 7500.0 {
        e / 7500.0
    } else {
        1.0
    };

    let out = s.out_num.clamp(-8, 8);
    let inputs = [
        t_low,
        t_mid,
        t_high,
        near.sqrt(),
        mid * mid,
        far.sqrt(),
        e_low.sqrt(),
        e_mid * e_mid,
        e_high.sqrt(),
        s.alt / 12000.0,
        out as f32 * 0.125,
        s.sub_skill as f32 / 60.0,
        s.planes as f32 * 0.25,
    ];
    let case = net.choose(&inputs);

    // Near the clouds: 2 km below their base to 4 km above it, in cloudy weather.
    let f = s.alt - s.cloud_height;
    let clouds = s.cloud_type >= 4 && f > -2000.0 && f < 4000.0;
    let hide_or = |r: i32, other: i32| if r != 0 && clouds { 78 } else { other };
    let pick5 = |rng: &mut Rnd| match draw(rng, 5) {
        0 | 1 => 12,
        2 => 19,
        _ if clouds => 78,
        _ => 12,
    };
    match case {
        0 => {
            let below = s.target_alt * k_alt < s.alt;
            if below && s.out_num < 1 && draw(rng, 8) > 4 && s.sub_skill / s.planes.max(1) > 6 {
                (vec![92], Cover::Line)
            } else {
                (vec![27], Cover::Free)
            }
        }
        1 => (vec![80, 27], Cover::Std),
        2 => {
            if s.sub_skill > 27 {
                (vec![93], Cover::Box)
            } else {
                (vec![27], Cover::Free)
            }
        }
        3 => (vec![92], Cover::Line),
        4 => (vec![62], Cover::Std),
        5 => (vec![98], Cover::Close),
        6 => (vec![58], Cover::Close),
        7 => (vec![79], Cover::Close),
        8 => (vec![pick5(rng)], Cover::Close),
        9 => {
            let r = draw(rng, 3);
            (vec![hide_or(r, 97)], Cover::Close)
        }
        10 => {
            let r = draw(rng, 3);
            (vec![hide_or(r, 97), 58], Cover::Close)
        }
        11 => {
            let r = draw(rng, 3);
            (vec![97, 58, hide_or(r, 97)], Cover::Close)
        }
        12 => {
            let r = draw(rng, 3);
            (vec![hide_or(r, 97), 79], Cover::Close)
        }
        13 => {
            let r = draw(rng, 3);
            (vec![97, 79, hide_or(r, 97)], Cover::Close)
        }
        14 => (vec![pick5(rng), 79], Cover::Close),
        15 => {
            let (a, c) = match draw(rng, 5) {
                0 | 1 => (12, 12),
                2 => (19, 12),
                _ if clouds => (78, 78),
                _ => (12, 12),
            };
            (vec![a, 79, c], Cover::Close)
        }
        16 => (vec![97, 62, 15], Cover::Std),
        17 => match draw(rng, 7) {
            0 => (vec![97, 27, 15], Cover::Std),
            1 => (vec![97, 27, 15], Cover::Fluid(12)),
            2 => (vec![15, 27, 15], Cover::Fluid(12)),
            3 | 4 => (vec![14, 27, 14], Cover::Fluid(12)),
            5 => (vec![97, 27, 14], Cover::Fluid(12)),
            _ => (vec![12, 27, 14], Cover::Fluid(12)),
        },
        18 => (vec![58, 58], Cover::Close),
        19 => (vec![58, 58, 58], Cover::Close),
        _ => (vec![97, 97], Cover::Close),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memberships_cover_the_range() {
        assert_eq!(ramp_down(500.0, 800.0, 6500.0), 1.0);
        assert_eq!(ramp_down(6500.0, 800.0, 6500.0), 0.0);
        assert!((ramp_down(3650.0, 800.0, 6500.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn rejects_other_files() {
        assert!(LoveNet::from_dll(b"MZ not a dll").is_none());
    }

    /// With the install's `DT.dll`, every situation yields a plan.
    #[test]
    fn decides_with_installed_dll() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let Ok(d) = std::fs::read(std::path::Path::new(&root).join("DT.dll")) else {
            return;
        };
        let net = LoveNet::from_dll(&d).expect("DT.dll layout");
        let mut rng = Rnd::new(5);
        let mut seen = std::collections::HashSet::new();
        for i in 0..4000 {
            let f = i as f32;
            let s = Situation {
                bearing: (f * 0.37).sin(),
                aspect: (f * 0.53).cos(),
                speed: 100.0 + (f * 7.0) % 80.0,
                target_speed: 90.0 + (f * 11.0) % 90.0,
                alt: 500.0 + (f * 131.0) % 6000.0,
                target_alt: 500.0 + (f * 173.0) % 6000.0,
                dist: 300.0 + (f * 977.0) % 14000.0,
                out_num: (i % 9) - 4,
                sub_skill: (i * 7) % 61,
                cloud_type: i % 7,
                cloud_height: 1000.0,
                planes: 1 + i % 4,
            };
            let (m, _) = decide(&net, &s, &mut rng);
            assert!(!m.is_empty() && m.len() <= 3);
            seen.insert(m[0]);
        }
        assert!(seen.len() > 3, "{seen:?}");
    }
}
