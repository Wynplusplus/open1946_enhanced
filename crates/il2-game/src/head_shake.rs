//! The pilot's head in the cockpit (`HookPilot.headRoll`, docs/behavior/cockpit.md "Head
//! shake"): with Head Shake (or Wind & Turbulence) the eye moves with the aircraft's rotational
//! accelerations and the load, and jitters with the airframe's shake.

use glam::{DQuat, DVec3};

#[derive(Default)]
pub struct Head {
    shift: DVec3,
    counter: DVec3,
    /// The eye's offset in the aircraft frame (m), and the head's extra turn: azimuth,
    /// tangage and roll in degrees.
    pub offset: DVec3,
    pub turn: DVec3,
    since: f64,
    old_w: Option<(f64, f64)>,
    old_vel: Option<DVec3>,
    rng: u64,
}

impl Head {
    fn rnd(&mut self) -> f64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, a: f64) -> f64 {
        (2.0 * self.rnd() - 1.0) * a
    }

    /// Advances by `dt` seconds; every 50 ms recomputes the head from the aircraft's body
    /// rates `w`, world velocity, orientation, the shake level, whether it rolls on the ground,
    /// and the head's azimuth (degrees). `shake` is the Head Shake flag: without it only the
    /// airframe's jitter turns the head.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        dt: f64,
        w: DVec3,
        vel: DVec3,
        ori: DQuat,
        level: f64,
        on_ground: bool,
        azimuth: f64,
        shake: bool,
    ) {
        self.since += dt;
        if self.since < 0.05 {
            return;
        }
        let ms = (self.since * 1000.0).min(200.0);
        let span = self.since;
        self.since = 0.0;
        let k = 0.003 * ms;
        let accel = self.old_vel.map_or(DVec3::ZERO, |v| (vel - v) / span);
        self.old_vel = Some(vel);
        let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
        if shake {
            let (ox, oy) = self.old_w.unwrap_or((w.x, w.y));
            self.old_w = Some((w.x, w.y));
            let (dwx, dwy) = if k < 0.001 {
                (0.0, 0.0)
            } else {
                ((w.x - ox) / k, (w.y - oy) / k)
            };
            if on_ground {
                self.shift *= 1.0 - k;
                y = self.shift.y;
                x = self.shift.x + 0.03 * level * (0.5 - self.rnd());
                z = self.shift.z + 1.2 * level * (0.5 - self.rnd());
            } else {
                let mut a = ori.inverse() * accel * -0.6;
                if a.z > 0.0 {
                    a.z *= 0.8;
                }
                let mut b = a;
                self.counter = self.counter * (1.0 - 0.2 * k) + a * 0.2 * k;
                b -= self.counter;
                self.counter *= 1.0 - 0.05 * k;
                if self.counter.z > 0.0 {
                    self.counter.z *= 1.0 - 0.08 * k;
                }
                b *= 0.08;
                let a = DVec3::new(-0.7 * dwy, dwx, 0.0) + b;
                self.shift = self.shift * (1.0 - k) + a * k;
                y = self.shift.y;
                x = self.shift.x + 0.3 * level * (0.5 - self.rnd());
                z = self.shift.z + 0.4 * level * (0.5 - self.rnd());
            }
        }
        let clamp = |v: f64| {
            if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            }
        };
        let v = DVec3::new(clamp(x), clamp(y), clamp(z));
        self.offset += (v * 0.02 - self.offset) * 0.4;
        let p = self.offset;
        let roll_k = p.y * -425.0 * 0.5;
        let az = azimuth.to_radians();
        self.turn = DVec3::new(
            6.0 * p.y + 0.31 * self.range(level),
            6.0 * p.z + roll_k * (-az).sin() + 0.31 * self.range(level),
            60.0 * p.y + roll_k * az.cos() + 0.54 * self.range(level),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn still_without_shake_and_moves_with_it() {
        let mut h = Head::default();
        for _ in 0..40 {
            h.update(
                0.05,
                DVec3::ZERO,
                DVec3::X * 100.0,
                DQuat::IDENTITY,
                0.0,
                false,
                0.0,
                true,
            );
        }
        assert!(h.offset.length() < 1e-9 && h.turn.length() < 1e-9);
        let mut h = Head::default();
        for i in 0..40 {
            let w = DVec3::new(0.0, (i as f64 * 0.3).sin(), 0.0);
            h.update(
                0.05,
                w,
                DVec3::X * 100.0,
                DQuat::IDENTITY,
                0.5,
                false,
                0.0,
                true,
            );
        }
        assert!(h.offset.length() > 1e-4 && h.offset.length() < 0.03);
        assert!(h.turn.length() > 0.0);
    }
}
