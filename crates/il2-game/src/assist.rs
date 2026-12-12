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
    last_aoa: Option<f64>,
    e_max: f64,
    e_min: f64,
    last_e: f64,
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
            last_aoa: None,
            e_max: 1.0,
            e_min: -1.0,
            last_e: 0.0,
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
        let q_cmd = if ei >= 0.0 { ei * q_max } else { -ei * q_min };
        let err = (q_cmd - wq) / q_gain;
        let cmd = q_cmd / q_gain + 1.5 * err + self.trim;

        // Stall and load protection: the elevator's travel closes in when the angle of attack a
        // moment ahead nears the stall (with a margin), or the angle that gives the load limit.
        let (crit_hi, crit_lo) = s.aoa_crit();
        let aoa_rate = self.last_aoa.map_or(0.0, |a| (s.aoa - a) / dt.max(1e-3));
        self.last_aoa = Some(s.aoa);
        let ahead = s.aoa + 0.25 * aoa_rate;
        let mut hi = crit_hi - 2.0;
        let mut lo = crit_lo + 2.0;
        if s.overload > 1.2 && s.aoa > 1.0 {
            hi = hi.min(s.aoa * s.structure.limit_load * 0.95 / s.overload);
        }
        if s.overload < -0.5 && s.aoa < -1.0 {
            lo = lo.max(s.aoa * 0.4 * s.structure.limit_load / -s.overload);
        }
        if ahead > hi - 1.0 {
            self.e_max = self.e_max.min(self.last_e + 0.02) + 1.5 * (hi - ahead) * dt;
        } else {
            self.e_max += 3.0 * dt;
        }
        if ahead < lo + 1.0 {
            self.e_min = self.e_min.max(self.last_e - 0.02) - 1.5 * (ahead - lo) * dt;
        } else {
            self.e_min -= 3.0 * dt;
        }
        self.e_max = self.e_max.clamp(-1.0, 1.0);
        self.e_min = self.e_min.clamp(-1.0, self.e_max);
        let elevator = cmd.clamp(self.e_min, self.e_max).clamp(-1.0, 1.0);
        self.limiting = cmd > self.e_max + 0.02 || cmd < self.e_min - 0.02;
        // The trim learns only while the elevator follows (no wind-up against the limits).
        if (elevator - cmd).abs() < 1e-6 {
            self.trim = (self.trim + 1.0 * err * dt).clamp(-0.6, 0.6);
        }
        self.last_e = elevator;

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
}
