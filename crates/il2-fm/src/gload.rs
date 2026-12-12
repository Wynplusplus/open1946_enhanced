//! The pilot's tolerance of g (`FlightModel.calcOverLoad`, docs/behavior/difficulty.md,
//! "Blackouts"): sustained positive load beyond 3.2 g greys the view out and then blacks it
//! out, negative load below −0.5 g reds it out; deep enough, the pilot loses the controls for a
//! while. The difficulty's "Blackouts & Redouts" switches it on for the player.

/// The state carried from step to step.
#[derive(Clone, Debug)]
pub struct GLoad {
    indiff_dn: f64,
    indiff_up: f64,
    knock_dn: f64,
    knock_up: f64,
    curr: f64,
    /// What the view shows: above 0 the grey-out/black-out depth, below 0 the red-out (−0.88 at
    /// worst, 3.5 at worst for a black-out).
    pub save_deep: f64,
    /// The share of control authority the pilot keeps (0–1), health included.
    pub sensitivity: f64,
}

impl Default for GLoad {
    fn default() -> Self {
        GLoad {
            indiff_dn: 4.0,
            indiff_up: 4.0,
            knock_dn: 0.0,
            knock_up: 0.0,
            curr: 0.0,
            save_deep: 0.0,
            sensitivity: 1.0,
        }
    }
}

impl GLoad {
    /// One step: `excess` is the load beyond 1 g along the pilot's spine (the runtime's
    /// measure: body z acceleration in g plus half the up vector's body z, minus a half; 0 in
    /// level flight, 0 while on the ground), `health` the pilot's (0–1).
    pub fn update(&mut self, dt: f64, excess: f64, health: f64) {
        let dt = dt.min(1.0);
        let mut deep = if excess < -1.5 {
            excess
        } else if excess > 2.2 {
            excess - 2.2
        } else {
            0.0
        };
        if self.knock_dn > 0.0 {
            self.knock_dn -= dt;
        }
        if self.knock_up > 0.0 {
            self.knock_up -= dt;
        }
        if self.indiff_dn < 4.0 {
            self.indiff_dn += dt;
        }
        if self.indiff_up < 4.0 {
            self.indiff_up += 0.3 * dt;
        }
        if deep > 0.0 {
            if self.indiff_dn > 0.0 {
                self.indiff_dn -= 0.8 * deep * dt;
            }
            if deep > 2.3 && self.knock_dn < 18.4 {
                self.knock_dn += 0.75 * deep * dt;
            }
            self.curr = if self.indiff_dn > 0.1 {
                0.0
            } else {
                (deep * 0.08 * 3.5).min(0.8)
            };
        } else if deep < 0.0 {
            deep = (-deep).max(0.84);
            if self.indiff_up > 0.0 {
                self.indiff_up -= 1.2 * deep * dt;
            }
            if deep > 2.3 && self.knock_up < 16.1 {
                self.knock_up += deep * dt;
            }
            self.curr = if self.indiff_up > 0.1 {
                0.0
            } else {
                -(deep * 0.42 * 0.88)
            };
        } else {
            self.curr = 0.0;
        }
        if self.knock_up > 10.81 {
            self.curr = -0.88;
        }
        if self.knock_dn > 14.03 {
            self.curr = 3.5;
        }
        self.curr = self.curr.clamp(-0.88, 3.5);
        self.sensitivity = if self.save_deep > 0.8 {
            (1.0 - (self.save_deep - 0.8)).max(0.0)
        } else if self.save_deep < -0.4 {
            (1.0 + (self.save_deep + 0.4)).max(0.0)
        } else {
            1.0
        } * health;
        // The view follows: in at 0.3 per second, out at 0.2.
        if self.save_deep < self.curr {
            self.save_deep = (self.save_deep + 0.3 * dt).min(self.curr);
        } else {
            self.save_deep = (self.save_deep - 0.2 * dt).max(self.curr);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_pull_blacks_out_and_recovers() {
        let mut g = GLoad::default();
        let dt = 1.0 / 100.0;
        // 4 g briefly: the tolerance absorbs it.
        for _ in 0..100 {
            g.update(dt, 3.0, 1.0);
        }
        assert_eq!(g.save_deep, 0.0);
        // 7 g sustained: grey-out, then the controls go.
        for _ in 0..1500 {
            g.update(dt, 6.0, 1.0);
        }
        assert!(g.save_deep > 0.8, "{}", g.save_deep);
        assert!(g.sensitivity < 1.0);
        // Level flight again: it clears.
        for _ in 0..3000 {
            g.update(dt, 0.0, 1.0);
        }
        assert!(g.save_deep < 0.05 && g.sensitivity == 1.0);
        // Pushing −3 g: red-out.
        for _ in 0..800 {
            g.update(dt, -3.5, 1.0);
        }
        assert!(g.save_deep < -0.2, "{}", g.save_deep);
    }
}
