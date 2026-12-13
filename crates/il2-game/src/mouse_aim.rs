//! Mouse aim, in the manner of War Thunder's "instructor" controls: the mouse turns a target
//! direction (`Aim`), the camera looks along it, and `AimPilot` flies the aircraft's nose onto it
//! with ailerons, elevator and rudder.
//!
//! Frames: world x east, y north, z up; aircraft body x forward, y left, z up. Body rates of
//! `Sim::w` are about those axes, so roll right = +w.x, nose up = −w.y, yaw right = −w.z.
//! Control signs: aileron + rolls right, elevator + pulls the nose up, rudder + yaws right.

use glam::{DQuat, DVec3};
use il2_fm::{Aircraft, Inputs, Sim, TICK};

const G: f64 = 9.80665;

/// The target direction, with the camera's "up" (both unit, orthogonal).
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub dir: DVec3,
    pub up: DVec3,
}

impl Aim {
    /// Pointing where the aircraft points, the camera upright.
    pub fn new(ori: DQuat) -> Self {
        let dir = (ori * DVec3::X).normalize();
        let mut a = Aim { dir, up: DVec3::Z };
        a.up = a.upright().unwrap_or_else(|| (ori * DVec3::Z).normalize());
        a.orthonormalize();
        a
    }

    /// From a heading (radians, counter-clockwise from east) and an elevation, camera upright.
    pub fn from_angles(heading: f64, elevation: f64) -> Self {
        let dir = DVec3::new(
            heading.cos() * elevation.cos(),
            heading.sin() * elevation.cos(),
            elevation.sin(),
        );
        let up = DVec3::new(
            -heading.cos() * elevation.sin(),
            -heading.sin() * elevation.sin(),
            elevation.cos(),
        );
        Aim { dir, up }
    }

    /// The camera's right.
    pub fn right(&self) -> DVec3 {
        self.dir.cross(self.up).normalize()
    }

    /// World up made orthogonal to `dir`, unless `dir` is near vertical.
    fn upright(&self) -> Option<DVec3> {
        let u = DVec3::Z - self.dir * self.dir.z;
        (u.length() > 0.2).then(|| u.normalize())
    }

    fn orthonormalize(&mut self) {
        self.dir = self.dir.normalize();
        self.up = (self.up - self.dir * self.up.dot(self.dir)).normalize();
    }

    /// Turns the target in screen space: `dx` right, `dy` down, radians. Turning up carries the
    /// camera's up with it, so pulling through the vertical turns the view over as in a loop.
    pub fn turn(&mut self, dx: f64, dy: f64) {
        let yaw = DQuat::from_axis_angle(self.up, -dx);
        self.dir = yaw * self.dir;
        let pitch = DQuat::from_axis_angle(self.right(), -dy);
        self.dir = pitch * self.dir;
        self.up = pitch * self.up;
        self.orthonormalize();
    }

    /// Brings the camera's horizon level again at `rate` rad/s. An inverted camera (after going
    /// over the top) is only turned upright once the nose has caught up (`settled`).
    pub fn relax(&mut self, dt: f64, rate: f64, settled: bool) {
        let Some(target) = self.upright() else { return };
        if self.up.z < 0.0 && !settled {
            return;
        }
        let ang = self.up.angle_between(target);
        if ang < 1e-6 {
            return;
        }
        let sign = self.up.cross(target).dot(self.dir).signum();
        let step = ang.min(rate * dt);
        self.up = DQuat::from_axis_angle(self.dir, sign * step) * self.up;
        self.orthonormalize();
    }
}

/// How an aircraft answers its controls at one indicated airspeed, measured by flying a copy
/// of its flight model (`Agility::measure`).
#[derive(Clone, Copy, Debug)]
pub struct Response {
    /// Indicated airspeed, m/s.
    pub ias: f64,
    /// Steady roll rate at full aileron (rad/s) and the time to reach 63 % of it (s).
    pub p_max: f64,
    pub roll_tau: f64,
    /// Pitch rate per unit elevator and yaw rate per unit rudder after a second (rad/s).
    pub q_gain: f64,
    pub r_gain: f64,
}

/// Responses over the speed range, for scaling the controller to the aircraft.
#[derive(Clone, Debug, Default)]
pub struct Agility {
    pub rows: Vec<Response>,
}

/// The gains are written for an aircraft with these responses (a typical fighter at 400 km/h).
const P_REF: f64 = 1.5;
const Q_REF: f64 = 0.7;
const R_REF: f64 = 0.35;

impl Agility {
    /// Flies short control steps with copies of the flight model at 2000 m, every 50 km/h from
    /// 150 km/h to the aircraft's limit. Takes a few milliseconds.
    pub fn measure(ac: &Aircraft) -> Self {
        let flat = |_: f64, _: f64| 0.0;
        let top = (ac.vmax_allowed * 1.05).max(ac.vmax * 1.1 / 3.6).max(80.0);
        let mut rows = Vec::new();
        let run = |v: f64, inputs: Inputs, secs: f64| -> (f64, Vec<DVec3>) {
            let mut sim = Sim::new(
                ac.clone(),
                DVec3::new(0.0, 0.0, 2000.0),
                DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2),
                v,
            );
            sim.ct.gear = 0.0;
            let mut ias = 0.0;
            let mut w = Vec::new();
            for i in 0..(secs / TICK) as usize {
                sim.tick(&inputs, &flat);
                if i == 0 {
                    ias = sim.ias;
                }
                w.push(DVec3::new(sim.w.x, -sim.w.y, -sim.w.z));
            }
            (ias, w)
        };
        let base = Inputs {
            throttle: 1.0,
            ..Default::default()
        };
        let mut kmh = 150.0;
        while kmh / 3.6 <= top {
            let v = kmh / 3.6;
            kmh += 50.0;
            let (ias, roll) = run(
                v,
                Inputs {
                    aileron: 1.0,
                    ..base
                },
                2.0,
            );
            let p_max = roll.iter().map(|w| w.x).fold(0.0, f64::max);
            if p_max.is_nan() || p_max <= 0.05 {
                continue;
            }
            let roll_tau = roll
                .iter()
                .position(|w| w.x >= 0.63 * p_max)
                .map_or(0.5, |i| (i + 1) as f64 * TICK);
            let (_, free) = run(v, base, 1.0);
            let (_, pitch) = run(
                v,
                Inputs {
                    elevator: 0.2,
                    ..base
                },
                1.0,
            );
            let (_, yaw) = run(
                v,
                Inputs {
                    rudder: 0.3,
                    ..base
                },
                1.0,
            );
            // The early response (0.3–0.8 s), before the slower motions take over.
            let mean = |w: &[DVec3]| {
                let part = &w[(0.3 / TICK) as usize..(0.8 / TICK) as usize];
                part.iter().copied().sum::<DVec3>() / part.len() as f64
            };
            let q_gain = ((mean(&pitch).y - mean(&free).y) / 0.2).max(0.05);
            let r_gain = ((mean(&yaw).z - mean(&free).z) / 0.3).max(0.02);
            rows.push(Response {
                ias,
                p_max,
                roll_tau,
                q_gain,
                r_gain,
            });
        }
        rows.sort_by(|a, b| a.ias.total_cmp(&b.ias));
        Agility { rows }
    }

    /// The response at indicated airspeed `ias`, interpolated.
    pub fn at(&self, ias: f64) -> Option<Response> {
        let r = &self.rows;
        let first = *r.first()?;
        if ias <= first.ias {
            return Some(first);
        }
        for w in r.windows(2) {
            if ias <= w[1].ias {
                let t = (ias - w[0].ias) / (w[1].ias - w[0].ias).max(1e-6);
                let l = |a: f64, b: f64| a + (b - a) * t;
                return Some(Response {
                    ias,
                    p_max: l(w[0].p_max, w[1].p_max),
                    roll_tau: l(w[0].roll_tau, w[1].roll_tau),
                    q_gain: l(w[0].q_gain, w[1].q_gain),
                    r_gain: l(w[0].r_gain, w[1].r_gain),
                });
            }
        }
        r.last().copied()
    }
}

/// Controller gains. Angles in radians unless noted, rates in rad/s, speeds in m/s.
#[derive(Clone, Debug)]
pub struct Params {
    /// Reference speed for the gain schedule: the gains go as (v_ref / v) ^ speed_exp.
    pub v_ref: f64,
    pub speed_exp: f64,
    /// Roll: commanded roll rate = min(√(2·a·err), roll_lin·err, p_max) of the roll-angle error
    /// predicted roll_lead roll time constants ahead, a = roll_acc × the measured roll
    /// acceleration; aileron = roll_p · rate error (scaled by the measured roll rate).
    pub roll_acc: f64,
    pub roll_lin: f64,
    pub roll_p: f64,
    pub roll_lead: f64,
    /// Off-axis angles over which the roll goal blends from "level + small bank" to "lift vector
    /// on the target".
    pub blend_lo: f64,
    pub blend_hi: f64,
    /// Fine aiming banks for a coordinated turn at fine_turn × lateral error (rad/s per rad),
    /// at most fine_bank_max.
    pub fine_turn: f64,
    pub fine_bank_max: f64,
    /// Integral gains (per second) that take out the steady errors left by trim and torque, and
    /// the off-axis angle below which they integrate.
    pub int_pitch: f64,
    pub int_yaw: f64,
    pub int_roll: f64,
    pub int_band: f64,
    /// Feed-forward share of the target's own turn rate.
    pub aim_ff: f64,
    /// For targets behind, the lift vector aims this far below them (radians at 180° off), so
    /// the aircraft turns level or down rather than looping up and losing its speed.
    pub behind_bias: f64,
    /// Pitch: commanded pitch rate = pitch_k · pitch-plane error; elevator = pitch_ff · command
    /// + pitch_p · rate error (both speed scheduled).
    pub pitch_k: f64,
    pub pitch_ff: f64,
    pub pitch_p: f64,
    /// Load factor to stay under, as a share of the structure's limit load.
    pub g_share: f64,
    /// Angle of attack margin below the stall (degrees), the zero-lift angle (degrees), how far
    /// ahead the angle of attack is predicted (s) and how fast the elevator limit then moves
    /// (per second per degree).
    pub aoa_margin: f64,
    pub alpha0: f64,
    pub lim_lead: f64,
    pub lim_rate: f64,
    /// Push (negative g) instead of rolling over, for targets below within this off-axis angle.
    pub push_max: f64,
    /// Rudder: yaw-error gain while fine aiming, sideslip gain, yaw-rate damping, and the most
    /// rudder used while manoeuvring hard.
    pub yaw_k: f64,
    pub beta_k: f64,
    pub yaw_d: f64,
    pub rud_coarse: f64,
    /// The most push on the ground (and until clearly flying).
    pub ground_push: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            v_ref: 110.0,
            speed_exp: 0.1289,
            roll_acc: 0.3809,
            roll_lin: 2.2759,
            roll_p: 1.2639,
            roll_lead: 0.7826,
            blend_lo: 17.3f64.to_radians(),
            blend_hi: 28.6538f64.to_radians(),
            fine_turn: 0.6828,
            fine_bank_max: 94.328f64.to_radians(),
            int_pitch: 36.9638,
            int_yaw: 5.4297,
            int_roll: 0.6077,
            int_band: 5f64.to_radians(),
            aim_ff: 1.69,
            behind_bias: 85.68f64.to_radians(),
            pitch_k: 4.3,
            pitch_ff: 0.3811,
            pitch_p: 5.5695,
            g_share: 0.95,
            aoa_margin: 1.3,
            alpha0: -1.5,
            lim_lead: 0.124,
            lim_rate: 1.8566,
            push_max: 22f64.to_radians(),
            yaw_k: 8.148,
            beta_k: 19.5,
            yaw_d: 3.5309,
            rud_coarse: 0.5806,
            ground_push: 0.0,
        }
    }
}

impl Params {
    /// Overrides from "name=value,..." (degrees for the angle settings), for tuning runs.
    pub fn with_overrides(mut self, spec: &str) -> Self {
        for kv in spec.split(',').filter(|s| !s.is_empty()) {
            let Some((k, v)) = kv.split_once('=') else {
                continue;
            };
            let Ok(v) = v.trim().parse::<f64>() else {
                continue;
            };
            let r = v.to_radians();
            match k.trim() {
                "v_ref" => self.v_ref = v,
                "speed_exp" => self.speed_exp = v,
                "roll_acc" => self.roll_acc = v,
                "roll_lin" => self.roll_lin = v,
                "roll_p" => self.roll_p = v,
                "roll_lead" => self.roll_lead = v,
                "blend_lo" => self.blend_lo = r,
                "blend_hi" => self.blend_hi = r,
                "fine_turn" => self.fine_turn = v,
                "int_pitch" => self.int_pitch = v,
                "int_yaw" => self.int_yaw = v,
                "int_roll" => self.int_roll = v,
                "int_band" => self.int_band = r,
                "aim_ff" => self.aim_ff = v,
                "behind_bias" => self.behind_bias = r,
                "fine_bank_max" => self.fine_bank_max = r,
                "pitch_k" => self.pitch_k = v,
                "pitch_ff" => self.pitch_ff = v,
                "pitch_p" => self.pitch_p = v,
                "g_share" => self.g_share = v,
                "aoa_margin" => self.aoa_margin = v,
                "alpha0" => self.alpha0 = v,
                "lim_lead" => self.lim_lead = v,
                "lim_rate" => self.lim_rate = v,
                "push_max" => self.push_max = r,
                "yaw_k" => self.yaw_k = v,
                "beta_k" => self.beta_k = v,
                "yaw_d" => self.yaw_d = v,
                "rud_coarse" => self.rud_coarse = v,
                "ground_push" => self.ground_push = v,
                other => eprintln!("mouse aim: unknown parameter {other}"),
            }
        }
        self
    }
}

/// What the controller saw and decided this step (for the HUD and tests).
#[derive(Clone, Copy, Debug, Default)]
pub struct Status {
    /// Angle between the nose and the target, radians.
    pub off: f64,
    pub push: bool,
    /// The protections are limiting the pull.
    pub limited: bool,
}

/// Flies the nose onto the target direction. Call `update` once per flight-model tick.
#[derive(Clone, Debug)]
pub struct AimPilot {
    pub p: Params,
    push: bool,
    /// Elevator limits from the stall and load protection, and the last elevator given.
    e_max: f64,
    e_min: f64,
    last_e: f64,
    last_aoa: Option<f64>,
    /// Seconds since last on the ground while still in ground mode; negative once flying.
    grounded: f64,
    /// Integrators (elevator, rudder, aileron) and the target's last direction.
    int: DVec3,
    last_dir: Option<DVec3>,
    /// The aircraft's measured responses (else the gains follow a plain speed schedule).
    pub agility: Option<Agility>,
    /// The target's turn rate, world frame, smoothed.
    aim_w: DVec3,
    pub status: Status,
}

fn smoothstep(x: f64, lo: f64, hi: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

impl AimPilot {
    /// Tail wheel lock for the take-off run: when the target is near the nose.
    pub fn wants_tail_lock(&self) -> bool {
        self.status.off < 15f64.to_radians()
    }

    pub fn new(p: Params) -> Self {
        AimPilot {
            p,
            push: false,
            e_max: 1.0,
            e_min: -1.0,
            last_e: 0.0,
            last_aoa: None,
            grounded: -1.0,
            int: DVec3::ZERO,
            last_dir: None,
            agility: None,
            aim_w: DVec3::ZERO,
            status: Status::default(),
        }
    }

    /// Stick and rudder (aileron, elevator, rudder) that turn the nose towards `dir`; `dt` is the
    /// time since the last call.
    pub fn update(&mut self, s: &Sim, dir: DVec3, dt: f64) -> (f64, f64, f64) {
        let p = &self.p;
        let dir = dir.normalize();
        let inv = s.ori.inverse();
        // The target's own turn rate, for feed-forward.
        if let Some(d0) = self.last_dir {
            let w = d0.cross(dir) / dt.max(1e-3);
            let a = (dt / 0.1).min(1.0);
            self.aim_w += (w - self.aim_w) * a;
        }
        self.last_dir = Some(dir);
        let aim_wb = inv * self.aim_w * p.aim_ff;
        let t = inv * dir;
        let (fwd, right, up) = (t.x, -t.y, t.z);
        let off = fwd.clamp(-1.0, 1.0).acos();
        let v = s.vel.length().max(25.0);
        let k = (p.v_ref / v).powf(p.speed_exp).min(4.0);
        // Gain scales per channel from the measured responses at this speed.
        let resp = self.agility.as_ref().and_then(|a| a.at(s.ias));
        let (ka, ke, kr, roll_acc, roll_lead, p_cap) = match resp {
            Some(r) => (
                (P_REF / r.p_max).clamp(0.3, 8.0),
                (Q_REF / r.q_gain).clamp(0.2, 8.0),
                (R_REF / r.r_gain).clamp(0.2, 8.0),
                p.roll_acc * r.p_max / r.roll_tau.max(0.05),
                p.roll_lead * r.roll_tau,
                r.p_max,
            ),
            None => (k, k, k, p.roll_acc * 6.0, p.roll_lead * 0.25, 4.0),
        };
        // Body rates: roll right, nose up, yaw right.
        let (wp, wq, wr) = (s.w.x, -s.w.y, -s.w.z);

        // Push over instead of rolling inverted for targets a little below the nose.
        if self.push {
            self.push = up < 0.02 && -up > right.abs() && off < p.push_max * 1.3;
        } else {
            self.push =
                up < -0.02 && -up > 2.0 * right.abs() && off < p.push_max && off > p.blend_hi;
        }

        // Roll goal: put the target in the plane of symmetry above the canopy (or below, when
        // pushing); near the target, level the wings with a little bank into the error.
        let lift = if self.push {
            (-right).atan2(-up)
        } else {
            // Behind: aim the lift below the target, by up to `behind_bias`.
            let behind = ((0.2 - fwd) / 1.2).clamp(0.0, 1.0);
            let down = inv * DVec3::NEG_Z;
            let tb = DVec3::new(fwd, right, up) * 1.0
                + DVec3::new(down.x, -down.y, down.z) * (p.behind_bias * behind).tan();
            tb.y.atan2(tb.z)
        };
        let zb = inv * DVec3::Z;
        let level = (-zb.y).atan2(zb.z);
        let lateral = right.atan2(fwd);
        // Fine aiming: the bank of a coordinated turn at the rate that closes the lateral error.
        let r_des = p.fine_turn * lateral - aim_wb.z * zb.z.signum();
        let bank = (v * r_des / G)
            .atan()
            .clamp(-p.fine_bank_max, p.fine_bank_max);
        let fine = wrap(level + bank);
        let b = smoothstep(off, p.blend_lo, p.blend_hi);
        let goal = wrap(fine + b * wrap(lift - fine));
        // The roll still to go once the surfaces have caught up, and a rate profile we can stop
        // from in time.
        let err = goal - wp * roll_lead;
        let rate = err.signum()
            * (2.0 * roll_acc * err.abs())
                .sqrt()
                .min(p.roll_lin * err.abs())
                .min(p_cap);
        let fine_w = 1.0 - b;
        // The integrators wait while on the ground.
        // Ground mode from touching the ground until clearly flying (bounces on the take-off
        // run must not turn into a push).
        if s.on_ground {
            self.grounded = 0.0;
        } else if self.grounded >= 0.0 {
            self.grounded += dt;
            if self.grounded > 2.0 && s.ias > 1.15 * s.ac.vmin {
                self.grounded = -1.0;
            }
        }
        let ground = self.grounded >= 0.0;
        let near = off < p.int_band && !ground;
        if near {
            self.int.z = (self.int.z + p.int_roll * goal * dt).clamp(-0.3, 0.3);
        }
        let aileron = (p.roll_p * ka * (rate - wp) + fine_w * self.int.z).clamp(-1.0, 1.0);

        // Pitch: rate towards the target in the plane of symmetry, within the load limits.
        // Behind, pulling always gets there (over the top if need be).
        let pitch_err = if fwd < 0.0 && !self.push {
            up.abs().atan2(fwd)
        } else {
            up.atan2(fwd)
        };
        let g_lim = s.structure.limit_load * p.g_share;
        // Body pitch rate from the load factor: (n − cos γ_z) g / v.
        let q_max = ((g_lim - zb.z) * G / v).max(0.05);
        let q_min = ((-0.5 * g_lim - zb.z) * G / v).min(-0.05);
        let q_cmd = (p.pitch_k * pitch_err - aim_wb.y).clamp(q_min, q_max);
        if near {
            self.int.x = (self.int.x + p.int_pitch * pitch_err * dt).clamp(-0.5, 0.5);
        }
        let cmd = ke * (p.pitch_ff * q_cmd + p.pitch_p * (q_cmd - wq)) + self.int.x;

        // Stall and overload protection: elevator limits that close in when the angle of attack
        // predicted a little ahead nears the stall, or the angle that gives the limit load.
        let (crit_hi, crit_lo) = s.aoa_crit();
        let aoa_rate = self.last_aoa.map_or(0.0, |a| (s.aoa - a) / dt.max(1e-3));
        self.last_aoa = Some(s.aoa);
        let pred = s.aoa + aoa_rate * p.lim_lead;
        let a0 = p.alpha0;
        let mut hi = crit_hi - p.aoa_margin;
        let mut lo = crit_lo + p.aoa_margin;
        if s.overload > 1.2 && s.aoa - a0 > 1.0 {
            hi = hi.min(a0 + (s.aoa - a0) * g_lim / s.overload);
        }
        if s.overload < -0.5 && a0 - s.aoa > 1.0 {
            lo = lo.max(a0 - (a0 - s.aoa) * 0.5 * g_lim / -s.overload);
        }
        if pred > hi - 1.0 {
            self.e_max = self.e_max.min(self.last_e.max(-1.0) + 0.02);
            self.e_max += p.lim_rate * (hi - pred) * dt;
        } else {
            self.e_max += 3.0 * dt;
        }
        if pred < lo + 1.0 {
            self.e_min = self.e_min.max(self.last_e.min(1.0) - 0.02);
            self.e_min -= p.lim_rate * (pred - lo) * dt;
        } else {
            self.e_min -= 3.0 * dt;
        }
        self.e_max = self.e_max.clamp(-1.0, 1.0);
        self.e_min = self.e_min.clamp(-1.0, self.e_max);
        // On the ground (and until clearly flying) no more push than `ground_push`: tail-draggers
        // nose over easily, and the tail comes up by itself with speed.
        let e_floor = if ground { -p.ground_push } else { -1.0 };
        let elevator = cmd.clamp(self.e_min, self.e_max).clamp(e_floor, 1.0);
        let limited = cmd > self.e_max || cmd < self.e_min;
        self.last_e = elevator;

        // Rudder: point the nose while fine aiming, otherwise keep the ball centred.
        let vb = inv * s.vel;
        let beta = (-vb.y).atan2(vb.x.max(1.0));
        if near {
            self.int.y = (self.int.y + p.int_yaw * lateral * dt).clamp(-0.4, 0.4);
        }
        let rudder = (kr
            * (fine_w * p.yaw_k * lateral + b * p.beta_k * beta - p.yaw_d * (wr + aim_wb.z))
            + fine_w * self.int.y)
            .clamp(-1.0, 1.0);
        let rud_max = 1.0 - b * (1.0 - p.rud_coarse);
        let rudder = rudder.clamp(-rud_max, rud_max);

        self.status = Status {
            off,
            push: self.push,
            limited,
        };
        (aileron, elevator, rudder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_right_and_up_moves_the_target_that_way() {
        let mut a = Aim::from_angles(0.0, 0.0); // east, level
        a.turn(0.1, 0.0);
        assert!(a.dir.y < -0.09, "right of east is south: {:?}", a.dir);
        let mut a = Aim::from_angles(0.0, 0.0);
        a.turn(0.0, -0.1); // mouse up
        assert!(a.dir.z > 0.09, "{:?}", a.dir);
    }

    #[test]
    fn pulling_over_the_top_turns_the_camera_over_then_relaxes_upright() {
        let mut a = Aim::from_angles(0.0, 0.0);
        for _ in 0..30 {
            a.turn(0.0, -0.1); // 3 rad up: past the vertical, heading back west
        }
        assert!(a.dir.x < -0.9, "{:?}", a.dir);
        assert!(a.up.z < -0.9, "inverted: {:?}", a.up);
        // Not yet settled: stays inverted.
        a.relax(1.0, 1.5, false);
        assert!(a.up.z < -0.9);
        for _ in 0..40 {
            a.relax(0.1, 1.5, true);
        }
        assert!(a.up.z > 0.98, "upright again: {:?}", a.up);
        assert!(a.dir.x < -0.9, "same target: {:?}", a.dir);
        assert!(a.dir.dot(a.up).abs() < 1e-9);
    }

    #[test]
    fn overrides_parse_degrees_for_angles() {
        let p = Params::default().with_overrides("pitch_k=2.5,blend_hi=40");
        assert_eq!(p.pitch_k, 2.5);
        assert!((p.blend_hi - 40f64.to_radians()).abs() < 1e-12);
    }
}
