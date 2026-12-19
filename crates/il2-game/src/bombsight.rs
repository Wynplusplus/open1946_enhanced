//! A level bomber's sight (docs/behavior/weapons.md, "Bomb sights"): forward angle, side slip,
//! altitude and speed settings, the angle the bombs need, and automation that tracks a target
//! and releases the bombs.

/// Gravity for the bomb throw (`v·√(0.2038736·h)` is `v·√(2h/g)`).
const G: f64 = 9.81;

#[derive(Clone, Debug)]
pub struct BombSight {
    /// Degrees forward of straight down.
    pub forward: f64,
    /// The angle the bombs need.
    pub needed: f64,
    /// Side slip, degrees.
    pub slip: f64,
    /// Altitude above the target, m.
    pub altitude: f64,
    /// Speed, km/h.
    pub speed: f64,
    /// Ground distance ahead to the sighted point, m.
    pub distance: f64,
    pub automation: bool,
    /// The bombs have been released on this run.
    released: bool,
}

/// What a step asks of the aircraft.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Step {
    /// Release the bombs now (hold the bomb trigger).
    pub release: bool,
    /// Automation switched itself off.
    pub automation_off: bool,
}

impl Default for BombSight {
    fn default() -> Self {
        let mut s = BombSight {
            forward: 0.0,
            needed: 0.0,
            slip: 0.0,
            altitude: 850.0,
            speed: 150.0,
            distance: 0.0,
            automation: false,
            released: false,
        };
        s.update_needed();
        s
    }
}

/// The drop distance for altitude `h` (m) and speed `v` (m/s).
pub fn drop_distance(h: f64, v: f64) -> f64 {
    v * (2.0 * h.max(0.0) / G).sqrt()
}

impl BombSight {
    fn update_needed(&mut self) {
        let h = self.altitude.max(1.0);
        self.needed = (drop_distance(h, self.speed / 3.6) / h).atan().to_degrees();
    }

    fn update_distance(&mut self) {
        self.distance = self.altitude * self.forward.to_radians().tan();
    }

    /// Simple sights: the aircraft's height above the target point and its speed.
    pub fn measure(&mut self, altitude: f64, speed_kmh: f64) {
        self.altitude = altitude.max(1.0);
        self.speed = speed_kmh.max(0.0);
        self.update_needed();
    }

    /// One tick of `dt` seconds.
    pub fn step(&mut self, dt: f64) -> Step {
        let mut out = Step::default();
        if !self.automation {
            return out;
        }
        self.distance -= self.speed / 3.6 * dt;
        if self.distance < 0.0 {
            self.distance = 0.0;
            self.automation = false;
            out.automation_off = true;
            return out;
        }
        self.forward = (self.distance / self.altitude.max(1.0)).atan().to_degrees();
        let drop = drop_distance(self.altitude, self.speed / 3.6);
        if self.distance < drop && !self.released {
            self.released = true;
            out.release = true;
        }
        out
    }

    /// Automation on or off; returns the new state.
    pub fn toggle_automation(&mut self) -> bool {
        self.automation = !self.automation;
        self.released = false;
        if self.automation {
            self.update_distance();
        }
        self.automation
    }

    /// The sight to the needed angle (simple sights' reset).
    pub fn to_needed(&mut self) {
        self.forward = self.needed;
        self.update_distance();
    }

    /// Distance plus (`up`) or minus: 0.5° of forward angle, −20…80°.
    pub fn adjust_distance(&mut self, up: bool) {
        self.forward += if up { 0.5 } else { -0.5 };
        self.forward = self.forward.clamp(-20.0, 80.0);
        if self.forward.abs() < 0.05 {
            self.forward = 0.0;
        }
        self.update_distance();
        self.automation = false;
    }

    /// Side slip right (`right`) or left by `step` degrees, within ±`max` (the sight family's:
    /// 1° and 45° for the OPB-1, 0.05° and 2° for the Lotfe 7C…).
    pub fn adjust_slip(&mut self, right: bool, (step, max): (f64, f64)) {
        self.slip = (self.slip + if right { step } else { -step }).clamp(-max, max);
        if self.slip.abs() < step / 10.0 {
            self.slip = 0.0;
        }
    }

    /// Realistic sights: altitude 10 m up or down, 100…10000 m.
    pub fn adjust_altitude(&mut self, up: bool) {
        self.altitude = (self.altitude + if up { 10.0 } else { -10.0 }).clamp(100.0, 10000.0);
        self.update_distance();
        self.update_needed();
    }

    /// Realistic sights: speed 2 km/h up or down, 100…700 km/h.
    pub fn adjust_speed(&mut self, up: bool) {
        self.speed = (self.speed + if up { 2.0 } else { -2.0 }).clamp(100.0, 700.0);
        self.update_needed();
    }

    /// The values the bombardier cockpits read.
    pub fn table(&self) -> Vec<(&'static str, f64)> {
        vec![
            ("fm.actor.fSightCurForwardAngle", self.forward),
            ("fm.actor.fSightSetForwardAngle", self.needed),
            ("fm.actor.fSightCurSideslip", self.slip),
            ("fm.actor.fSightCurAltitude", self.altitude),
            ("fm.actor.fSightCurSpeed", self.speed),
            ("fm.actor.fSightCurDistance", self.distance),
            ("fm.actor.bSightAutomation", self.automation as u8 as f64),
            ("fm.actor.bSightBombDump", self.released as u8 as f64),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1000 m at 360 km/h: 100 m/s for √(2000/9.81) ≈ 14.28 s, 1428 m ahead, 55°.
    #[test]
    fn needed_angle() {
        let mut s = BombSight::default();
        s.measure(1000.0, 360.0);
        assert!((drop_distance(1000.0, 100.0) - 1427.8).abs() < 1.0);
        assert!((s.needed - 55.0).abs() < 0.2, "{}", s.needed);
    }

    /// Automation tracks the point, releases once inside the drop distance, then stops at 0.
    #[test]
    fn automation_releases_once() {
        let mut s = BombSight::default();
        s.measure(1000.0, 360.0);
        s.forward = 70.0;
        assert!(s.toggle_automation());
        let start = s.distance;
        assert!((start - 1000.0 * 70f64.to_radians().tan()).abs() < 1e-6);
        let (mut releases, mut t, mut off) = (0, 0.0, false);
        while t < 60.0 && !off {
            let st = s.step(0.1);
            releases += st.release as u32;
            off = st.automation_off;
            if st.release {
                // Released when the point is the drop distance ahead.
                assert!((s.distance - 1427.8).abs() < 15.0, "{}", s.distance);
            }
            t += 0.1;
        }
        assert_eq!(releases, 1);
        assert!(off && !s.automation);
        assert!((t - start / 100.0).abs() < 0.3);
    }

    #[test]
    fn limits() {
        let mut s = BombSight::default();
        for _ in 0..400 {
            s.adjust_distance(true);
            s.adjust_slip(false, (1.0, 45.0));
        }
        assert_eq!((s.forward, s.slip), (80.0, -45.0));
        s.toggle_automation();
        s.adjust_distance(false);
        assert!(!s.automation);
        for _ in 0..2000 {
            s.adjust_altitude(false);
            s.adjust_speed(true);
        }
        assert_eq!((s.altitude, s.speed), (100.0, 700.0));
    }
}
