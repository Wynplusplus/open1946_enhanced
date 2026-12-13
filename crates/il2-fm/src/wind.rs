//! The world's wind (`Wind`, docs/behavior/weather.md "Wind"): a steady wind whose speed grows
//! with height above the ground in three bands, with gusts, thermals over warm ground, the sea's
//! daily breeze, mountain waves and turbulence near the ground and under the cloud tops.

use glam::DVec3;

/// What the wind needs from the world at a point.
pub struct Here {
    /// Ground (or sea) height under the point.
    pub ground: f64,
    pub water: bool,
    /// Simulation time in milliseconds (`Time.current`).
    pub time_ms: f64,
    /// Time of day in hours.
    pub hour: f64,
}

#[derive(Clone, Debug)]
pub struct Wind {
    /// Unit vector the air moves along.
    pub steady: DVec3,
    /// Height of the top band (cloud height + 300 m).
    pub top: f64,
    pub turbulence: f64,
    pub gust: f64,
    velocity_top: f64,
    velocity_trans: f64,
    transition: f64,
    velocity_10m: f64,
    velocity_h: f64,
    velocity_m: f64,
    velocity_l: f64,
    /// Where it blows from, degrees (0 north, clockwise).
    pub dir_deg: f64,
    /// No wind at all (speed 0).
    pub none: bool,
}

impl Wind {
    /// `Wind.set(cloudHeight, direction, speed, gust, turbulence)`: speed is the wind at 10 m;
    /// below half the top it gains speed/3000 per metre, from there speed/9000, above the top
    /// speed/18000.
    pub fn new(cloud_height: f64, dir_deg: f64, speed: f64, gust: f64, turbulence: f64) -> Wind {
        let top = cloud_height + 300.0;
        let transition = 0.5 * top;
        let velocity_trans = speed * transition / 3000.0 + speed;
        let velocity_top = (top - transition) * speed / 9000.0 + velocity_trans;
        // `SetWind` keeps the direction as 3.14/180 per degree.
        let dir = dir_deg * 3.14 / 180.0;
        Wind {
            steady: DVec3::new(-dir.sin(), -dir.cos(), 0.0),
            top,
            turbulence,
            gust,
            velocity_top,
            velocity_trans,
            transition,
            velocity_10m: speed,
            velocity_h: speed / 18000.0,
            velocity_m: speed / 9000.0,
            velocity_l: speed / 3000.0,
            dir_deg,
            none: speed == 0.0,
        }
    }

    /// The mission's wind (`Mission.load`): `[WEATHER]` WindDirection, WindSpeed, Gust and
    /// Turbulence, by default from the cloud type and the map's first letter.
    pub fn for_mission(
        map: &str,
        cloud_type: i32,
        cloud_height: f64,
        direction: Option<f64>,
        speed: Option<f64>,
        gust: Option<f64>,
        turbulence: Option<f64>,
    ) -> Wind {
        let ct = cloud_type.clamp(0, 6) as f64;
        let first = map.bytes().next().unwrap_or(b'@') as f64 - b'@' as f64;
        let dir = direction.map_or(first * std::f64::consts::PI, |d| d.clamp(0.0, 359.99));
        let speed = speed.map_or(0.25 + ct * ct * 0.12, |s| s.clamp(0.0, 15.0));
        let gust = gust.map_or(if ct <= 3.0 { 0.0 } else { ct * 2.0 }, |g| {
            g.clamp(0.0, 12.0)
        });
        let turb = turbulence.map_or(if ct <= 2.0 { 0.0 } else { ct }, |t| t.clamp(0.0, 6.0));
        Wind::new(cloud_height.clamp(300.0, 5000.0), dir, speed, gust, turb)
    }

    /// Steady wind speed at `h` metres above the ground (`windVelocity`).
    pub fn velocity(&self, h: f64) -> f64 {
        if h <= 10.0 {
            self.velocity_10m * (h + 5.0) / 15.0
        } else if h > self.top {
            self.velocity_top + (h - self.top) * self.velocity_h
        } else if h > self.transition {
            self.velocity_trans + (h - self.transition) * self.velocity_m
        } else {
            self.velocity_10m + self.velocity_l * h
        }
    }

    /// The steady wind alone (`getVectorAI`, `getVectorWeapon`).
    pub fn steady_at(&self, pos: DVec3, ground: f64) -> DVec3 {
        self.steady * self.velocity(pos.z - ground)
    }

    /// The wind the player's aircraft flies in (`getVector`). `rnd(a, b)` draws uniformly.
    pub fn at(&self, pos: DVec3, here: &Here, mut rnd: impl FnMut(f64, f64) -> f64) -> DVec3 {
        let h = pos.z - here.ground;
        let below = 1.0 - h / self.top;
        let mut v = self.steady * self.velocity(h);
        if h > self.top {
            return v;
        }
        let t = 0.005 * here.time_ms;
        if self.gust > 0.0 {
            if self.gust > 7.0 {
                let s = (t / 6.0).sin();
                if s > 0.75 {
                    v *= 0.25 + s;
                }
            }
            if self.gust > 11.0 {
                let s = (t / 14.2).sin();
                if s > 0.16 {
                    v *= 0.872 + s * 0.8;
                }
            }
            if self.gust > 9.0 {
                let s = (t / 39.84).sin();
                if s > 0.86 {
                    v *= 0.14 + s;
                }
                let s = (t / 12.3341).sin();
                if s > 0.5 {
                    v *= 1.0 + s * 0.5;
                }
            }
        }
        // The sea breeze, rising by day and sinking by night over the first 250 m.
        if here.water {
            v.z += 2.12
                * (pos.z / 250.0).min(1.0)
                * (here.hour * 2.0 * std::f64::consts::PI / 24.0).cos();
        }
        // Thermals in a warm climate.
        if crate::atmosphere::temperature(0.0) > 297.0 {
            v.z += below;
        }
        v.z *= below;
        // Mountain waves over high ground.
        if h < 1000.0 && here.ground > 999.0 {
            let k = (h - 500.0).abs()
                * 0.002
                * ((t / 13.899745).sin() + (t / 9.6).sin() + (t / 2.112).sin());
            if k > 0.0 {
                v *= 1.0 + k;
            }
        }
        if self.turbulence > 2.0 && h < 300.0 {
            let k = self.turbulence * h / 300.0;
            v += DVec3::new(rnd(-k, k), rnd(-k, k), rnd(-k, k));
        }
        if self.turbulence > 4.0 && pos.z > self.top - 400.0 && pos.z < self.top {
            let k = (self.top - 200.0 - pos.z).abs() * 0.0051 * self.turbulence;
            v += DVec3::new(rnd(-k, k), rnd(-k, k), rnd(-k, k));
        }
        v
    }

    /// The direction it blows from in 30° steps, 0…11 (`getHDG`).
    pub fn heading_step(&self) -> i32 {
        (self.dir_deg as i32).rem_euclid(360) / 30
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_and_defaults() {
        let w = Wind::new(1000.0, 90.0, 3.0, 0.0, 0.0);
        assert_eq!(w.top, 1300.0);
        // Blowing from the east: the air moves west.
        assert!((w.steady.x + 1.0).abs() < 1e-3 && w.steady.y.abs() < 2e-3);
        assert!((w.velocity(5.0) - 2.0).abs() < 1e-9);
        assert!((w.velocity(100.0) - 3.1).abs() < 1e-9);
        // Continuous at the transition (650 m) and the top.
        let trans = 3.0 * 650.0 / 3000.0 + 3.0;
        assert!((w.velocity(650.0) - trans).abs() < 1e-9);
        assert!((w.velocity(1300.0) - (650.0 * 3.0 / 9000.0 + trans)).abs() < 1e-9);
        let here = Here {
            ground: 0.0,
            water: false,
            time_ms: 0.0,
            hour: 12.0,
        };
        let v = w.at(DVec3::new(0.0, 0.0, 100.0), &here, |_, _| 0.0);
        assert!((v.length() - 3.1).abs() < 1e-6);
        let m = Wind::for_mission("Moscow/load.ini", 4, 1500.0, None, None, None, None);
        assert!((m.dir_deg - 13.0 * std::f64::consts::PI).abs() < 1e-9);
        assert!((m.velocity(10.1) - (0.25 + 16.0 * 0.12)).abs() < 0.01);
        assert_eq!((m.gust, m.turbulence), (8.0, 4.0));
    }
}
