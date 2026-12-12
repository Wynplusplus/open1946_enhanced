//! Stability assist (OpenIL2; optional, on by default, F7): the stick commands rates instead of
//! control surface positions, and the assist works the surfaces. With the stick centred the
//! aircraft holds its attitude: roll and pitch rates are damped out, the bank held, the pitch
//! trimmed out. The ball is kept centred, and pulling stops short of the stall and of the
//! airframe's load limit. It also runs the flaps and the engines: combat, take-off and landing
//! flaps as the flight asks for them, never above the speed that would jam them; radiator,
//! propeller pitch and mixture set for the pilot, and the boost and throttle held back before the
//! engines overheat (`docs/behavior/controls.md`, "Stability assist").
//!
//! Frames and signs as in `mouse_aim`: body x forward, y left, z up; roll right = +w.x, nose up =
//! −w.y, yaw right = −w.z; aileron + rolls right, elevator + pulls, rudder + yaws right.

use crate::mouse_aim::Agility;
use glam::DVec3;
use il2_fm::sim::FLAP_STEPS;
use il2_fm::{Inputs, Sim};

const G: f64 = 9.80665;

/// Stick travel below which the pilot counts as hands-off for the bank hold.
const HANDS_OFF: f64 = 0.05;

/// How fast the rudder trim follows the sideslip (per second, per unit of the yaw gain).
const RUDDER_TRIM_RATE: f64 = 1.5;

/// The flight model's step, for the timers run once a step.
const TICK_HINT: f64 = il2_fm::TICK;

pub struct Assist {
    pub on: bool,
    /// The assist works the rudder too (sideslip and yaw damping). Off by default: the pedals
    /// move the rudder directly, and only an automatic rudder trim keeps the ball centred.
    pub rudder: bool,
    /// Rudder trim found to centre the ball (with the rudder left to the pilot).
    rudder_trim: f64,
    /// The aircraft's measured control response, for scaling the gains.
    pub agility: Option<Agility>,
    /// Elevator found to hold the commanded pitch rate (automatic trim).
    trim: f64,
    /// Bank to hold while the stick is centred (radians), once captured.
    bank_hold: Option<f64>,
    /// The stall or load limit is holding the elevator back (for the status line).
    pub limiting: bool,
    /// Seconds of combat flaps still to hold after the last hard pull.
    combat_flaps: f64,
    /// Throttle ceiling that keeps the engines below their critical temperatures.
    throttle_cap: f64,
    /// Radiator opening the assist has set (0..1).
    radiator: f64,
    /// The engines are being held back for heat (for the status line).
    pub engine_hot: bool,
    /// The pilot's own mixture setting choice (full realism), restored when the assist is off.
    pub complex_pref: bool,
}

impl Assist {
    pub fn new(on: bool) -> Self {
        Assist {
            on,
            rudder: false,
            rudder_trim: 0.0,
            agility: None,
            trim: 0.0,
            bank_hold: None,
            limiting: false,
            combat_flaps: 0.0,
            throttle_cap: 1.1,
            radiator: 0.0,
            engine_hot: false,
            complex_pref: true,
        }
    }

    /// Forgets what it has learnt of the flight (when switched off, or landed).
    pub fn reset(&mut self) {
        let (on, agility, pref) = (self.on, self.agility.take(), self.complex_pref);
        let rudder = self.rudder;
        *self = Assist::new(on);
        self.rudder = rudder;
        self.agility = agility;
        self.complex_pref = pref;
    }

    /// Hands the engines back to the pilot: radiator and propeller automatic, the mixture by
    /// hand again under full realism.
    pub fn release(&mut self, s: &mut Sim) {
        s.complex_engine = self.complex_pref;
        s.set_radiator(None);
        self.reset();
    }

    /// Runs flaps and engines: sets the engine controls on `s`, and the flaps, throttle and boost
    /// in `fed` (which starts as the pilot's inputs; the pilot's flaps count as a minimum).
    pub fn manage(&mut self, s: &mut Sim, fed: &mut Inputs, dt: f64) {
        fed.flaps = self.flaps(s, fed);
        self.engines(s, fed, dt);
    }

    fn flaps(&mut self, s: &Sim, i: &Inputs) -> f64 {
        let c = &s.ac.controls;
        if !c.flaps {
            return 0.0;
        }
        let steps = c.flap_steps;
        let (combat, takeoff) = if steps {
            (FLAP_STEPS[1], FLAP_STEPS[1])
        } else {
            (0.0, 0.0)
        };
        let gear_down = i.gear > 0.5;
        let power = i.throttle >= 0.6;
        let ias = s.ias;
        let mut f = i.flaps;
        if gear_down && power {
            // Taking off (or going around).
            f = f.max(takeoff);
        } else if gear_down && !s.on_ground {
            // Approach: landing flaps once slow enough, part flaps on the way down to it.
            f = f.max(if ias < 78.0 {
                1.0
            } else if steps && ias < 95.0 {
                FLAP_STEPS[2]
            } else {
                0.0
            });
        }
        // Combat flaps in hard turns, held a moment after the pull.
        if (self.limiting || s.aoa > s.aoa_crit().0 - 4.0) && !s.on_ground {
            self.combat_flaps = 2.0;
        }
        if self.combat_flaps > 0.0 && !gear_down {
            f = f.max(combat);
        }
        self.combat_flaps = (self.combat_flaps - TICK_HINT).max(0.0);
        // Never a setting that would jam at this speed: flaps past the combat position fail
        // when (IAS − 81 m/s) × position exceeds 8; keep a margin, as the flaps move slowly.
        let safe = |f: f64| f <= 0.21 || (ias - 81.0) * f < 5.0;
        if !safe(f) {
            f = if steps {
                FLAP_STEPS
                    .iter()
                    .rev()
                    .copied()
                    .find(|&x| x <= f && safe(x))
                    .unwrap_or(0.0)
            } else {
                0.0
            };
        }
        f
    }

    fn engines(&mut self, s: &mut Sim, fed: &mut Inputs, dt: f64) {
        // Mixture looks after itself; propeller pitch on its governor.
        s.complex_engine = false;
        if let Some(m) = s.engines.first().map(|e| e.mix).filter(|&m| m < 0.999) {
            s.change_mix(1.0 - m);
        }
        if s.engines.iter().any(|e| e.prop_manual.is_some()) {
            s.set_prop(None);
        }
        // How close the hottest engine is to its critical oil or coolant temperature (1 = at it).
        let mut heat: f64 = 0.0;
        let mut radiator = false;
        for (p, e) in s.ac.engines.iter().zip(&s.engines) {
            for (t, crit) in [(e.t_water, p.t_water_crit), (e.t_oil_out, p.t_oil_crit)] {
                if crit > 0.0 {
                    heat = heat.max(t / crit);
                }
            }
            radiator |= p.radiator_mode != il2_fm::engine::RadiatorMode::Closed;
        }
        // Radiator: closed (least drag) while cool, opening over the last 15 % below critical.
        if radiator {
            let want = ((heat - 0.82) / 0.13).clamp(0.0, 1.0);
            self.radiator += (want - self.radiator).clamp(-0.3 * dt, 0.3 * dt);
            s.set_radiator(Some(self.radiator));
        }
        // Throttle: boost off and the ceiling lowered when nearly critical, given back when cool.
        if heat > 0.97 {
            self.throttle_cap = (self.throttle_cap.min(fed.throttle) - 0.1 * dt).max(0.6);
        } else if heat < 0.93 {
            self.throttle_cap = (self.throttle_cap + 0.05 * dt).min(1.1);
        }
        self.engine_hot = fed.throttle > self.throttle_cap + 0.01;
        fed.throttle = fed.throttle.min(self.throttle_cap);
        if heat > 0.95 || self.throttle_cap < 1.0 {
            fed.wep = false;
        }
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
        // The yaw rate of a coordinated turn at this bank, g sin φ / v, is not damped.
        let r_turn = up.y * G / v;
        let rudder = if self.rudder {
            let auto = (kr * (3.0 * beta - 4.0 * (wr - r_turn))).clamp(-0.6, 0.6);
            (ri + (1.0 - ri.abs()) * auto).clamp(-1.0, 1.0)
        } else {
            // The pedals set the rudder; a slow trim takes the sideslip out (engine torque,
            // speed changes). It learns only with the pedals centred, so it does not wind up
            // against the pilot's own rudder.
            if ri.abs() < HANDS_OFF {
                self.rudder_trim =
                    (self.rudder_trim + RUDDER_TRIM_RATE * kr * beta * dt).clamp(-0.5, 0.5);
            }
            (ri + self.rudder_trim).clamp(-1.0, 1.0)
        };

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

    #[test]
    fn flaps_follow_the_flight_and_never_jam() {
        for (class, ac) in aircraft() {
            if !ac.controls.flaps {
                continue;
            }
            let (mut sim, mut a) = start(&ac);
            // Fast with full flaps asked for: no more than combat flaps.
            sim.ias = 130.0;
            let mut i = Inputs {
                flaps: 1.0,
                throttle: 1.0,
                ..Default::default()
            };
            a.manage(&mut sim, &mut i, TICK);
            assert!(i.flaps <= 0.21, "{class}: flaps {} at 468 km/h", i.flaps);
            // Slow with the gear down and the power off: landing flaps.
            sim.ias = 65.0;
            let mut i = Inputs {
                gear: 1.0,
                throttle: 0.3,
                ..Default::default()
            };
            a.manage(&mut sim, &mut i, TICK);
            assert_eq!(i.flaps, 1.0, "{class}");
            // Clean and fast, flying straight: none.
            sim.ias = 110.0;
            sim.aoa = 2.0;
            a.combat_flaps = 0.0;
            a.limiting = false;
            let mut i = Inputs {
                throttle: 1.0,
                ..Default::default()
            };
            a.manage(&mut sim, &mut i, TICK);
            assert_eq!(i.flaps, 0.0, "{class}");
        }
    }

    #[test]
    fn hot_engines_get_held_back() {
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            let Some(crit) = ac.engines.iter().map(|p| p.t_oil_crit).find(|&c| c > 0.0) else {
                continue;
            };
            let mut last = Inputs::default();
            for _ in 0..(3.0 / TICK) as usize {
                for e in &mut sim.engines {
                    e.t_oil_out = crit * 0.99;
                }
                last = Inputs {
                    throttle: 1.1,
                    wep: true,
                    ..Default::default()
                };
                a.manage(&mut sim, &mut last, TICK);
            }
            assert!(!last.wep, "{class}: boost left on");
            assert!(last.throttle < 1.0, "{class}: throttle {}", last.throttle);
            assert!(a.engine_hot, "{class}");
            let r = sim.engines[0].radiator_manual;
            assert!(r.is_none() || r.unwrap() > 0.9, "{class}: radiator {r:?}");
        }
    }

    /// After a rudder kick, hands off, the sideslip dies out instead of swinging on (it used to
    /// rock by over a degree for several seconds).
    #[test]
    fn yaw_settles_after_a_rudder_kick() {
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            a.rudder = true;
            fly(&mut sim, &mut a, (0.0, 0.0, 0.6), 0.4);
            let flat = |_: f64, _: f64| 0.0;
            let mut worst: f64 = 0.0;
            for n in 0..(4.0 / TICK) as usize {
                let (ail, el, ru) = a.update(&sim, (0.0, 0.0, 0.0), TICK);
                let i = Inputs {
                    aileron: ail,
                    elevator: el,
                    rudder: ru,
                    throttle: 1.0,
                    ..Default::default()
                };
                sim.tick(&i, &flat);
                if n as f64 * TICK > 2.5 {
                    let vb = sim.ori.inverse() * sim.vel;
                    worst = worst.max((-vb.y).atan2(vb.x).to_degrees().abs());
                }
            }
            assert!(worst < 0.5, "{class}: still {worst:.2}° of sideslip");
        }
    }

    /// With the rudder left to the pilot (the default) the pedals move the rudder directly, and
    /// the automatic rudder trim still takes the sideslip out after a kick, without winding up.
    #[test]
    fn rudder_trim_centres_the_ball() {
        let flat = |_: f64, _: f64| 0.0;
        for (class, ac) in aircraft() {
            let (mut sim, mut a) = start(&ac);
            assert!(!a.rudder);
            let trim = a.rudder_trim;
            let (_, _, ru) = a.update(&sim, (0.0, 0.0, 0.6), TICK);
            assert!(
                (ru - (0.6 + trim)).abs() < 1e-9,
                "{class}: pedals not direct ({ru})"
            );
            fly(&mut sim, &mut a, (0.0, 0.0, 0.6), 0.4);
            let mut worst: f64 = 0.0;
            for n in 0..(10.0 / TICK) as usize {
                let (ail, el, ru) = a.update(&sim, (0.0, 0.0, 0.0), TICK);
                let i = Inputs {
                    aileron: ail,
                    elevator: el,
                    rudder: ru,
                    throttle: 1.0,
                    ..Default::default()
                };
                sim.tick(&i, &flat);
                if n as f64 * TICK > 8.0 {
                    let vb = sim.ori.inverse() * sim.vel;
                    worst = worst.max((-vb.y).atan2(vb.x).to_degrees().abs());
                }
            }
            assert!(worst < 0.3, "{class}: still {worst:.2}° of sideslip");
            assert!(a.rudder_trim.abs() < 0.2, "{class}: trim {}", a.rudder_trim);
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

    #[test]
    #[ignore]
    fn trace_climb() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let class = std::env::var("AC").unwrap_or("air.YAK_1B".into());
        let ac = crate::world::load_aircraft_with(&vfs, &fms, &class, false)
            .unwrap()
            .fm;
        let (mut sim, mut a) = start(&ac);
        sim.engine_overheat = true;
        let flat = |_: f64, _: f64| 0.0;
        let mut peak: f64 = 0.0;
        for n in 0..(240.0 / TICK) as usize {
            let mut i = Inputs {
                throttle: 1.1,
                wep: true,
                ..Default::default()
            };
            a.manage(&mut sim, &mut i, TICK);
            let up = 0.08;
            (i.aileron, i.elevator, i.rudder) = a.update(&sim, (0.0, up, 0.0), TICK);
            // Hold a steady climb: pull a little while fast, push while slow.
            let pitch = (sim.ori * DVec3::X).z.asin().to_degrees();
            if pitch > 12.0 || sim.ias < 70.0 {
                (i.aileron, i.elevator, i.rudder) = a.update(&sim, (0.0, -0.05, 0.0), TICK);
            }
            sim.tick(&i, &flat);
            let e = &sim.engines[0];
            let p = &ac.engines[0];
            let heat =
                (e.t_oil_out / p.t_oil_crit.max(1.0)).max(e.t_water / p.t_water_crit.max(1.0));
            peak = peak.max(heat);
            if n % (20.0 / TICK) as usize == 0 {
                eprintln!("t={:3.0} alt={:5.0} ias={:4.0} oil={:5.1}/{:.0} water={:5.1}/{:.0} rad={:4.2} thr={:4.2} wep={} running={}",
                    n as f64 * TICK, sim.pos.z, sim.ias*3.6, e.t_oil_out, p.t_oil_crit, e.t_water, p.t_water_crit, e.radiator, i.throttle, i.wep as u8, e.running() as u8);
            }
        }
        eprintln!("{class}: peak heat {peak:.3}");
    }

    #[test]
    #[ignore]
    fn trace_yaw() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let class = std::env::var("AC").unwrap_or("air.F4U1D".into());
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
        a.rudder = std::env::var_os("RUD").is_some();
        a.agility = Some(Agility::measure(&ac));
        fly(&mut sim, &mut a, (0.0, 0.0, 0.0), 2.0);
        let flat = |_: f64, _: f64| 0.0;
        let script = std::env::var("S").unwrap_or("kick".into());
        let secs: f64 = std::env::var("T")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6.0);
        for n in 0..(secs / TICK) as usize {
            let t = n as f64 * TICK;
            let stick = match script.as_str() {
                "kick" if t < 0.4 => (0.0, 0.0, 0.6),
                "roll" if t < 0.6 => (0.8, 0.0, 0.0),
                "pull" => (0.0, 0.5, 0.0),
                _ => (0.0, 0.0, 0.0),
            };
            let (ail, el, ru) = a.update(&sim, stick, TICK);
            let i = Inputs {
                aileron: ail,
                elevator: el,
                rudder: ru,
                throttle: 1.0,
                ..Default::default()
            };
            sim.tick(&i, &flat);
            let vb = sim.ori.inverse() * sim.vel;
            let beta = (-vb.y).atan2(vb.x).to_degrees();
            if n % 30 == 0 {
                eprintln!("t={t:4.2} beta={beta:6.2} r={:6.3} p={:6.3} rud={ru:6.3} ail={ail:6.3} bank={:6.1}", -sim.w.z, sim.w.x, sim.bank_deg());
            }
        }
    }
}
