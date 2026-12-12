//! Stability assist (OpenIL2; optional, on by default, F7): the stick commands rates instead of
//! control surface positions, and the assist works the surfaces. With the stick centred the
//! aircraft holds its attitude: roll and pitch rates are damped out, the bank held, the pitch
//! trimmed out. The ball is kept centred, and pulling stops short of the stall and of the
//! airframe's load limit (`docs/behavior/controls.md`, "Stability assist").
//!
//! Frames and signs as in `mouse_aim`: body x forward, y left, z up; roll right = +w.x, nose up =
//! −w.y, yaw right = −w.z; aileron + rolls right, elevator + pulls, rudder + yaws right.

use crate::mouse_aim::Agility;
use glam::DVec3;
use il2_fm::Sim;

const G: f64 = 9.80665;

/// Stick travel below which the pilot counts as hands-off for the bank hold.
const HANDS_OFF: f64 = 0.05;

pub struct Assist {
    pub on: bool,
    /// The aircraft's measured control response, for scaling the gains.
    pub agility: Option<Agility>,
    /// Elevator found to hold the commanded pitch rate (automatic trim).
    trim: f64,
    /// Bank to hold while the stick is centred (radians), once captured.
    bank_hold: Option<f64>,
    /// The stall or load limit is holding the elevator back (for the status line).
    pub limiting: bool,
}

impl Assist {
    pub fn new(on: bool) -> Self {
        Assist {
            on,
            agility: None,
            trim: 0.0,
            bank_hold: None,
            limiting: false,
        }
    }

    /// Forgets what it has learnt of the flight (when switched off, or landed).
    pub fn reset(&mut self) {
        let (on, agility) = (self.on, self.agility.take());
        *self = Assist::new(on);
        self.agility = agility;
    }

    /// The surface positions for the pilot's stick and pedals `(aileron, elevator, rudder)`.
    pub fn update(&mut self, s: &Sim, pilot: (f64, f64, f64), dt: f64) -> (f64, f64, f64) {
        let (ai, ei, ri) = pilot;
        // Fades in with flying speed; on the ground the controls are the pilot's own.
        let blend = if s.on_ground {
            0.0
        } else {
            smoothstep((s.ias - 25.0) / 20.0)
        };
        if blend <= 0.0 {
            self.reset();
            return pilot;
        }
        let resp = self.agility.as_ref().and_then(|a| a.at(s.ias));
        let (p_max, q_gain, r_gain) = resp
            .map(|r| (r.p_max.max(0.3), r.q_gain.max(0.05), r.r_gain.max(0.02)))
            .unwrap_or((2.0, 0.7, 0.35));
        let (wp, wq, wr) = (s.w.x, -s.w.y, -s.w.z);
        let inv = s.ori.inverse();
        let up = inv * DVec3::Z;
        let v = s.vel.length().max(20.0);

        // Roll: full stick gives the aircraft's full roll rate; centred, the bank is held (when
        // the nose is not near the vertical, where bank means little).
        let bank = up.y.atan2(up.z);
        let level_enough = up.x.abs() < 0.85;
        let hold = if ai.abs() < HANDS_OFF && level_enough {
            let h = *self.bank_hold.get_or_insert(bank);
            1.5 * wrap(h - bank)
        } else {
            self.bank_hold = None;
            0.0
        };
        let p_cmd = ai * p_max + hold.clamp(-0.5 * p_max, 0.5 * p_max);
        let aileron = (p_cmd / p_max + 1.2 * (p_cmd - wp) / p_max).clamp(-1.0, 1.0);

        // Pitch: full stick gives the load limit (or a little pushing), centred holds the nose.
        let g_lim = s.structure.limit_load * 0.9;
        let q_max = ((g_lim - up.z) * G / v).max(0.05);
        let q_min = ((-0.4 * g_lim - up.z) * G / v).min(-0.05);
        let q_stick = if ei >= 0.0 { ei * q_max } else { -ei * q_min };

        // Stall and load protection, on the commanded rate: the angle of attack changes at the
        // pitch rate less the flight path's turn rate, (n − cos) g / v. Near a limit the command
        // is capped at the rate that brings the angle of attack to it smoothly (and then holds
        // it): 2° short of the stall, or the angle that gives the limit load.
        let (crit_hi, crit_lo) = s.aoa_crit();
        let mut hi = crit_hi - 2.0;
        let mut lo = crit_lo + 2.0;
        if s.overload > 1.2 && s.aoa > 1.0 {
            hi = hi.min(s.aoa * s.structure.limit_load * 0.9 / s.overload);
        }
        if s.overload < -0.5 && s.aoa < -1.0 {
            lo = lo.max(s.aoa * 0.4 * s.structure.limit_load / -s.overload);
        }
        let path_rate = (s.overload - up.z) * G / v;
        let q_hi = path_rate + 2.5 * (hi - s.aoa).to_radians();
        let q_lo = (path_rate + 2.5 * (lo - s.aoa).to_radians()).min(q_hi);
        let q_cmd = q_stick.clamp(q_lo, q_hi);
        self.limiting = q_stick > q_hi + 0.01 || q_stick < q_lo - 0.01;

        let err = (q_cmd - wq) / q_gain;
        let cmd = q_cmd / q_gain + 1.5 * err + self.trim;
        let elevator = cmd.clamp(-1.0, 1.0);
        // The trim learns only while the elevator follows (no wind-up at full travel).
        if (elevator - cmd).abs() < 1e-6 {
            self.trim = (self.trim + 1.0 * err * dt).clamp(-0.6, 0.6);
        }

        // Yaw: keep the ball centred and damp the yawing; the pedals add to it, and take over
        // the damping as they are pressed.
        let vb = inv * s.vel;
        let beta = (-vb.y).atan2(vb.x.max(1.0));
        let kr = (0.35 / r_gain).clamp(0.2, 8.0);
        let auto = (kr * (8.0 * beta - 1.5 * wr)).clamp(-0.6, 0.6);
        let rudder = (ri + (1.0 - ri.abs()) * auto).clamp(-1.0, 1.0);

        let mix = |p: f64, a: f64| p + (a - p) * blend;
        (mix(ai, aileron), mix(ei, elevator), mix(ri, rudder))
    }
}

fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DQuat;
    use il2_fm::{Aircraft, Inputs, TICK};

    /// Some aircraft from the install (none without it).
    fn aircraft() -> Vec<(String, Aircraft)> {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return Vec::new();
        };
        let Ok(vfs) = il2_vfs::Vfs::open_install(std::path::Path::new(&root)) else {
            return Vec::new();
        };
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        [
            "air.BF_109G6",
            "air.SPITFIRE9C",
            "air.F4UCORSAIR2",
            "air.B_25J1",
        ]
        .into_iter()
        .map(|c| {
            let a = crate::world::load_aircraft_with(&vfs, &fms, c, false).unwrap();
            (c.to_owned(), a.fm)
        })
        .collect()
    }

    /// Flies `secs` with the stick held at `stick`, through the assist; the highest angle of
    /// attack and load factor seen.
    fn fly(sim: &mut Sim, a: &mut Assist, stick: (f64, f64, f64), secs: f64) -> (f64, f64) {
        let flat = |_: f64, _: f64| 0.0;
        let (mut aoa, mut g): (f64, f64) = (0.0, 0.0);
        for _ in 0..(secs / TICK) as usize {
            let (ail, el, ru) = a.update(sim, stick, TICK);
            let i = Inputs {
                aileron: ail,
                elevator: el,
                rudder: ru,
                throttle: 1.0,
                ..Default::default()
            };
            sim.tick(&i, &flat);
            aoa = aoa.max(sim.aoa);
            g = g.max(sim.overload);
        }
        (aoa, g)
    }

    fn start(ac: &Aircraft) -> (Sim, Assist) {
        let mut sim = Sim::new(
            ac.clone(),
            DVec3::new(0.0, 0.0, 2000.0),
            DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
            110.0,
        );
        sim.ct.gear = 0.0;
        let mut a = Assist::new(true);
        a.agility = Some(Agility::measure(ac));
        // Settle into level flight hands-off.
        fly(&mut sim, &mut a, (0.0, 0.0, 0.0), 2.0);
        (sim, a)
    }

    #[test]
    fn hands_off_holds_bank_and_nose() {
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            fly(&mut sim, &mut a, (0.6, 0.0, 0.0), 0.5);
            fly(&mut sim, &mut a, (0.0, 0.0, 0.0), 1.5);
            let b0 = sim.bank_deg();
            let n0 = (sim.ori * DVec3::X).z.asin().to_degrees();
            fly(&mut sim, &mut a, (0.0, 0.0, 0.0), 3.0);
            let n1 = (sim.ori * DVec3::X).z.asin().to_degrees();
            assert!(b0.abs() > 10.0, "{class}: rolled only to {b0:.1}");
            assert!(
                (sim.bank_deg() - b0).abs() < 5.0,
                "{class}: bank {b0:.1} → {:.1}",
                sim.bank_deg()
            );
            assert!((n1 - n0).abs() < 5.0, "{class}: nose {n0:.1} → {n1:.1}");
            assert!(sim.w.x.abs() < 0.05, "{class}: still rolling {}", sim.w.x);
        }
    }

    #[test]
    fn full_pull_stays_short_of_stall_and_load_limit() {
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            let (aoa, g) = fly(&mut sim, &mut a, (0.0, 1.0, 0.0), 4.0);
            let crit = sim.aoa_crit().0;
            let lim = sim.structure.limit_load;
            eprintln!("{class}: aoa {aoa:.1} of {crit:.1}, {g:.1} g of {lim:.1}");
            assert!(
                aoa < crit,
                "{class}: aoa {aoa:.1} past the stall at {crit:.1}"
            );
            assert!(g < lim, "{class}: {g:.1} g, limit {lim:.1}");
            assert!(g > 0.5 * lim.min(6.0), "{class}: pulls only {g:.1} g");
            assert!(!sim.structure.destroyed, "{class}");
        }
    }

    /// Holding a full pull settles: once established the angle of attack does not swing back
    /// (the old elevator clamp made it bounce by several degrees).
    #[test]
    fn full_pull_does_not_oscillate() {
        let flat = |_: f64, _: f64| 0.0;
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            let mut series = Vec::new();
            for _ in 0..(4.0 / TICK) as usize {
                let (ail, el, ru) = a.update(&sim, (0.0, 1.0, 0.0), TICK);
                let i = Inputs {
                    aileron: ail,
                    elevator: el,
                    rudder: ru,
                    throttle: 1.0,
                    ..Default::default()
                };
                sim.tick(&i, &flat);
                series.push(sim.aoa);
            }
            let settled = &series[(1.0 / TICK) as usize..];
            let mut peak = f64::MIN;
            let mut drop: f64 = 0.0;
            for &x in settled {
                peak = peak.max(x);
                drop = drop.max(peak - x);
            }
            assert!(drop < 1.0, "{class}: angle of attack fell back {drop:.1}°");
        }
    }

    #[test]
    #[ignore]
    fn trace_pull() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let class = std::env::var("AC").unwrap_or("air.F2A2".into());
        let speed: f64 = std::env::var("V")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(110.0);
        let ac = crate::world::load_aircraft_with(&vfs, &fms, &class, false)
            .unwrap()
            .fm;
        let mut sim = Sim::new(
            ac.clone(),
            DVec3::new(0.0, 0.0, 2000.0),
            DQuat::from_rotation_z(1.5708),
            speed,
        );
        sim.ct.gear = 0.0;
        let mut a = Assist::new(true);
        a.agility = Some(Agility::measure(&ac));
        fly(&mut sim, &mut a, (0.0, 0.0, 0.0), 2.0);
        let flat = |_: f64, _: f64| 0.0;
        for n in 0..(5.0 / TICK) as usize {
            let (ail, el, ru) = a.update(&sim, (0.0, 1.0, 0.0), TICK);
            let i = Inputs {
                aileron: ail,
                elevator: el,
                rudder: ru,
                throttle: 1.0,
                ..Default::default()
            };
            sim.tick(&i, &flat);
            if n % 3 == 0 {
                eprintln!(
                    "t={:4.2} aoa={:5.1} el={:5.2} q={:5.2} g={:4.1} trim={:5.2} lim={} ias={:4.0}",
                    n as f64 * TICK,
                    sim.aoa,
                    el,
                    -sim.w.y,
                    sim.overload,
                    a.trim,
                    a.limiting as u8,
                    sim.ias * 3.6
                );
            }
        }
        eprintln!(
            "crit {:?} limit {}",
            sim.aoa_crit(),
            sim.structure.limit_load
        );
    }
}
