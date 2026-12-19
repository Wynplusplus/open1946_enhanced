//! AI pilots (`docs/behavior/ai.md`): the waypoint autopilot of the runtime's `AutopilotAI`,
//! flying the simplified AI flight model (`il2_fm::ai_fm`).

use glam::{DQuat, DVec3};
use il2_fm::{Inputs, Sim};
use il2_formats::mission::Waypoint;

/// Heading in the runtime's `azimut` sense: 360° minus the angle counter-clockwise from east.
fn azimut(s: &Sim) -> f64 {
    let fwd = s.ori * DVec3::X;
    (360.0 - fwd.y.atan2(fwd.x).to_degrees()).rem_euclid(360.0)
}

fn pitch(s: &Sim) -> f64 {
    (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees()
}

/// Wraps degrees into −180..180.
fn wrap(a: f64) -> f64 {
    let a = (a + 3600.0).rem_euclid(360.0);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}

/// What the pilot is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// On a land runway before the takeoff run (the runtime's `TAKEOFF` maneuver, 26): engines
    /// off, then started one by one, then waiting for clearance.
    Start,
    /// Rolling: straight down the runway on `heading` (radians, counter-clockwise from east).
    Takeoff { heading: f64 },
    /// Following waypoints.
    Cruise,
    /// Approach and landing on a runway: touchdown point and landing direction (radians).
    Landing { at: DVec3, heading: f64 },
    /// Stopped on the ground at the end of the flight.
    Parked,
}

pub struct AiPilot {
    pub phase: Phase,
    pub way: Vec<Waypoint>,
    pub cur: usize,
    /// Position in its flight (0 leads).
    pub index: usize,
    pub skill: u8,
    /// The controls as the pilot holds them.
    pub ct: Inputs,
    stab_speed: f64,
    stab_alt: f64,
    stab_dir: f64,
    prev_dist2: f64,
    prev_w: DVec3,
    prev_vx: f64,
    /// Integral part of the formation throttle.
    thr_i: f64,
    /// Touchdown point and direction of the runway at the landing waypoint.
    pub landing_runway: Option<(DVec3, f64)>,
    on_final: bool,
    ev_i: f64,
    hdg_i: f64,
    /// Final approach: pitch trim (degrees) and throttle integrators.
    pitch_i: f64,
    land_thr_i: f64,
    /// Touched down: rolling out (a bounce doesn't restart the approach).
    rollout: bool,
    /// Landing on a carrier (column and unit of the `LANDING` waypoint): the hook goes down and
    /// the touchdown point moves with the ship.
    pub landing_ship: Option<(String, usize)>,
    /// The touchdown point at the last step and its velocity (a moving deck).
    prev_at: Option<DVec3>,
    at_vel: DVec3,
    /// The landing circuit on a land runway (`Airport.landWay`) and the point flown to.
    pub circuit: Vec<CircuitPoint>,
    pub lcur: usize,
    lprev: f64,
    near_t: f64,
    /// Straight-in landing (`LANDING_104`): no hold on the airfield after us.
    pub straight_in: bool,
    /// The final is flown kinematically this step (`rail_step` instead of the flight model).
    pub rail: bool,
    /// Asking the airfield to land (points 6 and 7, `landingFeedback`).
    pub feedback_due: bool,
    /// Landing on a carrier by the runtime's circuit: the ship's speed (m/s); the circuit is
    /// rebuilt on the moving ship every step by the caller (`carrier_way`).
    pub ship_speed: Option<f64>,
    /// Taking off from a carrier: its column and unit, and the deck's height over the sea (the
    /// takeoff hook's, `AirportCarrier.height`); `to_line` follows the ship (set by the caller).
    pub takeoff_ship: Option<(String, usize)>,
    pub deck_h: f64,
    /// Takeoff from a land runway: the runway line (a point on it and its heading, `rwLoc`).
    pub to_line: Option<(glam::DVec2, f64)>,
    /// The takeoff maneuver's clock (`mn_time`, a quarter of game time).
    to_t: f64,
    /// Starting engine `n` (`START_ENGINE`, 64).
    to_engine: Option<usize>,
    /// Engine `n` to be switched on now (done by the caller).
    pub start_engine: Option<usize>,
    /// Engines running, the 8 s wait is over: asking for the runway.
    pub to_request: bool,
    /// Cleared for the takeoff run (`canTakeoff`).
    pub to_cleared: bool,
    /// Bombs aboard: the climb-out ends later (factor 1.7).
    pub to_heavy: bool,
    /// A pair or line take-off (`TAKEOFF_002` … `_004`, and `_005` after its taxi): off its own heading, without the 8 s
    /// wait, the runway queue or the centre-line steering, climb-out as with bombs.
    pub formed: bool,
    /// The take-off waits until this much mission time has passed (the `TRIGGERS` delay).
    pub delay: f64,
    /// Mission time since the pilot began, s.
    pub clock: f64,
    /// Taxiing out (`TAKEOFF_004`, `_005`; the runtime's maneuver 102): the mission's taxi
    /// points, the path built from them, the point made for, and its state (0 not yet, 1
    /// waiting its turn, 2 rolling, 3 done).
    pub taxi_way: Vec<glam::DVec2>,
    /// Where to face at the end of the taxi (the first waypoint after the taxi points).
    pub taxi_face: Option<glam::DVec2>,
    taxi: Vec<glam::DVec2>,
    tcur: usize,
    pub taxi_state: u8,
    /// Set by the caller: someone is in the way, or the leader hasn't moved off yet.
    pub taxi_hold: bool,
    /// Collision radius (m) and height over the ground while taxiing.
    pub taxi_r: f64,
    taxi_h: f64,
    taxi_wo: f64,
    taxi_v: f64,
    /// Pitch rate of the last step (for its change).
    to_wy: f64,
    rng: u64,
}

/// A point of the landing circuit: position and speed (m/s).
#[derive(Clone, Copy, Debug)]
pub struct CircuitPoint {
    pub pos: DVec3,
    pub speed: f64,
}

/// `AirportStatic.landWay`: the nine circuit points in the frame of the runway end nearest the
/// `LANDING` waypoint (`end` = position and outward heading, radians; x out of the runway, y
/// to the left), by the waypoint's kind (`docs/behavior/ai.md`, "Landing").
pub fn land_way(
    end: (f64, f64, f64),
    kind: &str,
    ac: &il2_fm::Aircraft,
    terrain: &dyn Fn(f64, f64) -> f64,
) -> Vec<CircuitPoint> {
    // From the last point (the roll-out) back to the first.
    const X: [f64; 9] = [-500.0, 0.0, 220.0, 2000.0, 4000.0, 5000.0, 4000.0, 0.0, 0.0];
    const Y: [f64; 9] = [
        0.0, 0.0, 0.0, 0.0, -500.0, -2000.0, -4000.0, -4000.0, -4000.0,
    ];
    const Y_SHORT: [f64; 9] = [
        0.0, 0.0, 0.0, 0.0, -250.0, -1000.0, -2000.0, -2000.0, -2000.0,
    ];
    const X_STRAIGHT: [f64; 9] = [
        -500.0, 0.0, 220.0, 2000.0, 3000.0, 4000.0, 5000.0, 5500.0, 6000.0,
    ];
    const Z: [f64; 9] = [0.0, 6.0, 20.0, 160.0, 500.0, 600.0, 700.0, 700.0, 700.0];
    const V_KMH: [f64; 9] = [0.0, 180.0, 220.0, 240.0, 270.0, 280.0, 300.0, 300.0, 300.0];
    let variant = kind
        .rsplit('_')
        .next()
        .and_then(|t| t.parse::<i32>().ok())
        .map_or(0, |t| (t - 100).max(0));
    // Light aircraft fly a smaller circuit; jets the full one, rockets a larger one.
    let mut k = (ac.mass_empty / 3000.0).min(1.0);
    match ac.engines.first().map(|e| e.kind) {
        Some(il2_fm::engine::EngineKind::Rocket) => k = 1.5,
        Some(il2_fm::engine::EngineKind::Jet) => k = 1.0,
        _ => {}
    }
    let kz = k.min(1.0);
    let (x0, y0, h) = end;
    let f = glam::DVec2::new(h.cos(), h.sin());
    let l = f.perp();
    let rwy = terrain(x0, y0);
    (0..9)
        .rev()
        .map(|i| {
            let (x, y) = match variant {
                1 => (X[i], -Y[i]),
                2 => (X[i], Y_SHORT[i]),
                3 => (X[i], -Y_SHORT[i]),
                4 => (X_STRAIGHT[i], 0.0),
                _ => (X[i], Y[i]),
            };
            let p = glam::DVec2::new(x0, y0) + f * (x * k) + l * (y * k);
            // As the runtime has it: the height above the runway, less the rise of the ground
            // under the point over the runway.
            let z = rwy + Z[i] * kz - (terrain(p.x, p.y) - rwy);
            CircuitPoint {
                pos: DVec3::new(p.x, p.y, z),
                speed: (V_KMH[i] / 3.6).min(ac.vmax * 0.7),
            }
        })
        .collect()
}

/// `AirportCarrier.landWay`: the nine circuit points in the frame of the deck's landing hook
/// (`_RWY_LDG`, x pointing aft, y to its left), scaled by `min(max(empty mass/3000, 0.4), 1)`
/// in all three axes, speeds capped at 0.6·Vmax.
pub fn carrier_way(origin: DVec3, x: glam::DVec2, ac: &il2_fm::Aircraft) -> Vec<CircuitPoint> {
    const X: [f64; 9] = [
        -100.0, -20.0, -10.0, 1000.0, 3000.0, 4000.0, 3000.0, 0.0, 0.0,
    ];
    const Y: [f64; 9] = [
        0.0, 0.0, 0.0, 0.0, -500.0, -1500.0, -3000.0, -3000.0, -3000.0,
    ];
    const Z: [f64; 9] = [-4.0, 5.0, 5.0, 150.0, 450.0, 500.0, 500.0, 500.0, 500.0];
    const V_KMH: [f64; 9] = [0.0, 80.0, 100.0, 180.0, 250.0, 270.0, 280.0, 300.0, 300.0];
    let k = (ac.mass_empty * 3.333e-4).clamp(0.4, 1.0);
    let y = x.perp();
    (0..9)
        .rev()
        .map(|i| {
            let h = x * (X[i] * k) + y * (Y[i] * k);
            CircuitPoint {
                pos: origin + DVec3::new(h.x, h.y, Z[i] * k),
                speed: (V_KMH[i] * 0.278).min(ac.vmax * 0.6),
            }
        })
        .collect()
}

impl AiPilot {
    pub fn new(way: Vec<Waypoint>, cur: usize, index: usize, skill: u8) -> Self {
        AiPilot {
            phase: Phase::Cruise,
            way,
            cur,
            index,
            skill,
            ct: Inputs {
                throttle: 0.8,
                gear: 0.0,
                ..Default::default()
            },
            stab_speed: 80.0,
            stab_alt: 1000.0,
            stab_dir: 0.0,
            prev_dist2: 1e8,
            prev_w: DVec3::ZERO,
            prev_vx: 0.0,
            thr_i: 0.6,
            landing_runway: None,
            on_final: false,
            ev_i: 0.0,
            hdg_i: 0.0,
            pitch_i: 3.0,
            land_thr_i: 0.4,
            rollout: false,
            landing_ship: None,
            prev_at: None,
            at_vel: DVec3::ZERO,
            circuit: Vec::new(),
            lcur: 0,
            lprev: 1e8,
            near_t: 0.0,
            straight_in: false,
            rail: false,
            feedback_due: false,
            ship_speed: None,
            takeoff_ship: None,
            deck_h: 0.0,
            to_line: None,
            to_t: 0.0,
            to_engine: None,
            start_engine: None,
            to_request: false,
            to_cleared: false,
            formed: false,
            delay: 0.0,
            clock: 0.0,
            taxi_way: Vec::new(),
            taxi_face: None,
            taxi: Vec::new(),
            tcur: 0,
            taxi_state: 0,
            taxi_hold: false,
            taxi_r: 6.0,
            taxi_h: 0.0,
            taxi_wo: 0.0,
            taxi_v: 0.0,
            to_heavy: false,
            to_wy: 0.0,
            rng: 0x9e37_79b9_7f4a_7c15 ^ ((index as u64 + 1) * 0x2545_f491),
        }
    }

    /// The point the pilot steers for: the current waypoint, offset to its place in the flight.
    fn target(&self) -> Option<DVec3> {
        let w = self.way.get(self.cur)?;
        Some(DVec3::new(w.x, w.y, w.z))
    }

    /// Uniform in `a..b`.
    fn rnd(&mut self, a: f64, b: f64) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        a + (b - a) * ((self.rng >> 11) as f64 / (1u64 << 53) as f64)
    }

    /// True with probability `p` per game tick, over `dt` seconds.
    fn per_tick(&mut self, p: f64, dt: f64) -> bool {
        let q = 1.0 - (1.0 - p).powf(dt / il2_fm::sim::TICK);
        self.rnd(0.0, 1.0) < q
    }

    /// The runtime's `TAKEOFF` (26) before the run: brakes on, engines off until the pilot gets
    /// round to it (5 % a tick after 1 s, or past 7 + index/4 … 10 s, of the maneuver clock),
    /// then `START_ENGINE` (64) starts them one at a time (5 % a tick each), then 8 s more and
    /// the runway asked for. The clearance itself is given by the caller (`to_cleared`).
    fn start(&mut self, s: &Sim, dt: f64) -> Inputs {
        self.start_engine = None;
        self.ct = Inputs {
            throttle: 0.0,
            gear: 1.0,
            brakes: 1.0,
            flaps: 0.4,
            tail_lock: true,
            ..Default::default()
        };
        // The take-off's delay (`delayTimer`): nothing happens before it.
        if self.clock < self.delay {
            return self.ct;
        }
        self.to_t += 0.25 * dt;
        let stage = |n: usize| s.engines.get(n).map_or(6, |e| e.stage);
        if let Some(n) = self.to_engine {
            self.ct.elevator = 0.5;
            if stage(n) == 0 && self.per_tick(0.05, dt) {
                self.start_engine = Some(n);
            }
            if stage(n) == 6 {
                if n + 1 < s.engines.len() {
                    self.to_engine = Some(n + 1);
                } else {
                    self.to_engine = None;
                    self.to_t = 0.0;
                }
            }
            return self.ct;
        }
        if stage(0) == 0 {
            let wait = self.rnd(7.0 + 0.25 * self.index as f64, 10.0);
            if (self.to_t > 1.0 && self.per_tick(0.05, dt)) || self.to_t > wait {
                self.to_engine = Some(0);
            }
            return self.ct;
        }
        // Taxiing out first (`push(102)` after the engines): each aircraft waits 5 + 8·place s
        // of the maneuver clock, then rolls along the taxi points (`taxi_step`, on rails).
        if !self.taxi_way.is_empty() && self.taxi_state < 3 {
            if self.taxi_state == 0 {
                self.taxi_state = 1;
                self.to_t = 0.0;
            }
            if self.taxi_state == 1 && self.to_t >= 5.0 + 8.0 * self.index as f64 {
                // The path: a point 3 radii ahead, then the taxi points, the inner ones moved
                // up to 1 m at random.
                let fwd = (s.ori * DVec3::X).truncate().normalize_or(glam::DVec2::X);
                let mut path = vec![s.pos.truncate() + fwd * 3.0 * self.taxi_r];
                let n = self.taxi_way.len();
                for k in 0..n {
                    let j = if k + 1 < n {
                        glam::DVec2::new(self.rnd(-1.0, 1.0), self.rnd(-1.0, 1.0))
                    } else {
                        glam::DVec2::ZERO
                    };
                    path.push(self.taxi_way[k] + j);
                }
                self.taxi = path;
                self.tcur = 0;
                // Its height over the ground: taken at the first rolling step.
                self.taxi_h = f64::NAN;
                self.taxi_wo = 0.0;
                self.taxi_v = 0.0;
                self.taxi_state = 2;
                self.rail = true;
            }
            self.ct.brakes = if self.taxi_state == 2 { 0.0 } else { 1.0 };
            return self.ct;
        }
        // Engines turning: hold until 8 s (of the maneuver clock) have passed, then ask; a pair
        // or line take-off asks at once.
        self.to_request = self.formed || self.to_t >= 8.0;
        if self.to_cleared {
            self.to_request = false;
            self.to_t = 0.0;
            self.phase = Phase::Takeoff {
                heading: self.to_line.map_or(0.0, |l| l.1),
            };
        }
        self.ct
    }

    /// The runtime's takeoff run (`TAKEOFF`, 26, once cleared), on a land runway: 110 % power,
    /// brakes off at 40 %, rudder `8·heading error` plus `0.25·offset` from the runway line,
    /// the nose held at a pitch rising with speed, gear up at 5 m; done at 120 m, or fast enough
    /// for the height (`docs/behavior/ai.md`, "Takeoff").
    fn takeoff_run(&mut self, s: &Sim, ground: f64, heading: f64, dt: f64) -> Inputs {
        let (origin, _) = self.to_line.unwrap_or((s.pos.truncate(), heading));
        self.to_t += 0.25 * dt;
        let carrier = self.takeoff_ship.is_some();
        // Over a carrier the height counts from the deck.
        let alt = s.pos.z - ground - if carrier { self.deck_h } else { 0.0 };
        let v = s.vel.length();
        self.ct.throttle = 1.1;
        self.ct.tail_lock = false;
        if self.ct.flaps == 0.0 {
            self.ct.flaps = 0.4;
        }
        let wy = s.w.y;
        let awy = (wy - self.to_wy) / dt.max(1e-6);
        self.to_wy = wy;
        if s.ct.throttle > if carrier { 0.95 } else { 0.4 } {
            self.ct.brakes = 0.0;
            let ac = &s.ac;
            let crit = ac.wing.cfg[0].aoa_crit_h;
            let full = ac.mass_empty + ac.fuel_max;
            let v1 = 0.5 * (ac.vmin + ac.vmin_flaps) * (s.mass() / full).sqrt();
            let nose_wheel = ac
                .gear
                .iter()
                .any(|g| g.kind == il2_fm::ContactKind::Castor && g.pos.x > 0.0);
            let target = if nose_wheel {
                ac.gear_pitch + 4.0
            } else {
                (crit - 2.0) * (v / v1)
            }
            .max(1.0)
            .min(crit - 2.0);
            // Off a carrier: 14° with more rate damping, 18° below the deck.
            let (target, kw) = match (carrier, alt >= 0.0) {
                (true, true) => (14.0, 0.3),
                (true, false) => (18.0, 0.05),
                _ => (target, 1.5),
            };
            let p = pitch(s);
            let k = if p < target { -0.7 } else { -0.1 };
            let d = k * (p - target) + kw * wy + 0.5 * awy;
            self.ct.elevator += (d - self.ct.elevator) * (3.0 * dt).min(1.0);
            self.ct.elevator = self.ct.elevator.clamp(-1.0, 1.0);
        } else {
            self.ct.brakes = 1.0;
            self.ct.elevator = 1.0;
        }
        let fwd = s.ori * DVec3::X;
        let f = fwd.truncate().normalize_or_zero();
        let h0 = glam::DVec2::new(heading.cos(), heading.sin());
        let diff = h0.perp_dot(f).atan2(h0.dot(f));
        if s.engines.first().is_some_and(|e| e.stage == 6) {
            self.ct.rudder = 8.0 * diff;
            if diff.abs() >= 1.0 {
                self.ct.brakes = 1.0;
            } else if s.ct.throttle > 0.3 && !self.formed {
                // Left of the line (positive offset): right rudder.
                let off = h0.perp_dot(s.pos.truncate() - origin);
                let fade = (3.0 - 3.0 * diff.abs()).min(1.0);
                self.ct.rudder += (0.25 * off * fade).clamp(-1.5, 1.5);
            }
            self.ct.rudder = self.ct.rudder.clamp(-1.0, 1.0);
        }
        // As the runtime has it: the roll damping reads the pitch rate.
        self.ct.aileron = (-0.05 * s.bank_deg() + 0.3 * wy).clamp(-1.0, 1.0);
        // OpenIL2: off a carrier the gear comes up once airborne (the runtime raises it on the
        // deck, where our gear would fold under the aircraft).
        if alt > 5.0 || (carrier && !s.on_ground) {
            self.ct.gear = 0.0;
        }
        let f = if self.to_heavy || self.formed {
            1.7
        } else {
            1.0
        };
        let vmin = s.ac.vmin;
        if alt > 120.0 * f
            || v > vmin * 1.8 * f
            || (alt > 80.0 * f && v > vmin * 1.6 * f)
            || (alt > 40.0 * f && v > vmin * 1.3 * f && self.to_t > 60.0 + 3.0 * self.index as f64)
        {
            self.ct.flaps = 0.0;
            self.ct.gear = 0.0;
            self.phase = Phase::Cruise;
            while self.cur + 1 < self.way.len() && self.way[self.cur].kind.starts_with("TAKEOFF") {
                self.cur += 1;
            }
        }
        self.ct
    }

    /// Waypoint reached: within 1 km and no longer closing (the runtime's `Way.isReached`).
    fn reached(&mut self, pos: DVec3) -> bool {
        let Some(t) = self.target() else { return false };
        let d2 = (pos.x - t.x).powi(2) + (pos.y - t.y).powi(2);
        if d2 < 1e6 && d2 > self.prev_dist2 {
            self.prev_dist2 = 1e8;
            return true;
        }
        self.prev_dist2 = d2;
        false
    }

    /// One step: the takeoff run, then the waypoint autopilot. Returns the controls to fly with.
    pub fn update(
        &mut self,
        s: &Sim,
        ground: f64,
        terrain: &dyn Fn(f64, f64) -> f64,
        dt: f64,
    ) -> Inputs {
        self.clock += dt;
        match self.phase {
            Phase::Start => return self.start(s, dt),
            Phase::Takeoff { heading } => return self.takeoff_run(s, ground, heading, dt),
            Phase::Landing { at, heading } => {
                if !self.circuit.is_empty() {
                    return self.land_circuit(s, ground, terrain, at, heading, dt);
                }
                return self.land(s, ground, terrain, at, heading, dt);
            }
            Phase::Parked => {
                self.ct = Inputs {
                    throttle: 0.0,
                    gear: 1.0,
                    brakes: 1.0,
                    flaps: self.ct.flaps,
                    ..Default::default()
                };
                return self.ct;
            }
            Phase::Cruise => {}
        }
        // The landing waypoint: the caller turns it into a runway (`start_landing`).
        if self
            .way
            .get(self.cur)
            .is_some_and(|w| w.kind.starts_with("LANDING"))
            && self.landing_runway.is_some()
        {
            let (at, heading) = self.landing_runway.unwrap();
            self.phase = Phase::Landing { at, heading };
        }
        if self.reached(s.pos) && self.cur + 1 < self.way.len() {
            self.cur += 1;
        }
        let Some(wp) = self.target() else {
            return self.ct;
        };
        let w = &self.way[self.cur];
        if w.speed > 0.0 {
            // Wingmen fly a little slower so they can hold position.
            self.stab_speed = w.speed / 3.6 - 2.0 * self.index as f64;
        }
        self.stab_alt = wp.z;
        self.steer(s, wp, ground, terrain, dt)
    }

    /// Approach and landing (OpenIL2's own): fly to a gate 5 km out at 400 m above the runway,
    /// then down a 4° glide path with gear and flaps down at the faster of 1.5·VminFLAPS and the speed for a lift coefficient of 0.8; flare, cut the throttle
    /// and brake to a stop.
    fn land(
        &mut self,
        s: &Sim,
        ground: f64,
        terrain: &dyn Fn(f64, f64) -> f64,
        at: DVec3,
        heading: f64,
        dt: f64,
    ) -> Inputs {
        let dir = DVec3::new(heading.cos(), heading.sin(), 0.0);
        if let Some(p) = self.prev_at.replace(at) {
            if dt > 0.0 {
                self.at_vel = (at - p) / dt;
            }
        }
        let to = at - s.pos;
        let along = -to.truncate().dot(dir.truncate()); // < 0 before the threshold
        let dist = -along;
        let side = to.truncate().perp_dot(dir.truncate());
        // Near the touchdown point heights count from it (a carrier's deck stands above the sea).
        let ground = if (-3000.0..1500.0).contains(&along) {
            ground.max(at.z)
        } else {
            ground
        };
        let agl = s.pos.z - ground;
        // 1.25 × VminFLAPS (`vmin_flaps` holds 0.87 of it in m/s), and fast enough for a lift
        // coefficient of 1.1.
        let vlift = (2.0 * s.mass() * 9.81 / (1.225 * s.ac.wing_area.max(1.0) * 1.1)).sqrt();
        let vref = (1.25 / 0.87 * s.ac.vmin_flaps).max(vlift);
        if s.on_ground {
            // Roll-out: tail-draggers bring the stick back as they slow, nose-wheel types keep the
            // nose down.
            self.rollout = true;
            let nose_wheel =
                s.ac.gear
                    .iter()
                    .any(|g| g.kind == il2_fm::ContactKind::Castor && g.pos.x > 0.0);
            let v = (s.vel - s.gear.surface_vel).length();
            self.ct.throttle = 0.0;
            self.ct.brakes = if !s.on_ground {
                0.0
            } else if v < 0.75 * vref {
                1.0
            } else {
                0.3
            };
            let wv = s.wtrue + s.w;
            // The runtime's roll-out: nose-wheel types (gear pitch up to 5°) centre the stick;
            // tail-draggers keep pulling until they sit at their ground attitude.
            let pitch = (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
            self.ct.elevator = if s.ac.gear_pitch <= 5.0 {
                0.0
            } else {
                let mut e = self.ct.elevator;
                if pitch < s.ac.gear_pitch {
                    e += 1.5 * dt;
                }
                (e + 0.3 * wv.y).clamp(-1.0, 1.0)
            };
            let _ = nose_wheel;
            self.ct.aileron = (-0.03 * s.bank_deg() - 0.3 * wv.x).clamp(-1.0, 1.0);
            let f = (s.ori * DVec3::X).truncate().normalize_or_zero();
            self.ct.rudder = (2.0 * dir.truncate().perp_dot(f) + 0.8 * s.w.z).clamp(-1.0, 1.0);
            if v < 2.0 {
                self.phase = Phase::Parked;
            }
            return self.ct;
        }
        // Too far out, or floated far down the runway: start over.
        if (dist > 6000.0 || dist < -1200.0) && !(self.rollout && agl < 15.0) {
            self.on_final = false;
            self.rollout = false;
        }
        let f = (s.ori * DVec3::X).truncate().normalize_or_zero();
        let hdg = f.y.atan2(f.x);
        let wrap_rad = |a: f64| {
            (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
        };
        // Not lined up yet: go to the gate 5 km out; take the final once roughly lined up.
        if !self.on_final {
            let gate = at - dir * 5000.0 + DVec3::new(0.0, 0.0, 400.0);
            let near_gate = (gate - s.pos).truncate().length() < 1500.0;
            let lined_up = (2000.0..6000.0).contains(&dist)
                && side.abs() < 0.25 * dist
                && wrap_rad(heading - hdg).abs() < 60f64.to_radians();
            if !near_gate && !lined_up {
                self.stab_alt = gate.z;
                self.stab_speed = 1.6 * vref;
                return self.steer(s, gate, ground, terrain, dt);
            }
        }
        // Final: glide path, gear and flaps (and the hook for a carrier).
        self.on_final = true;
        self.ct.gear = 1.0;
        self.ct.flaps = 1.0;
        if self.landing_ship.is_some() {
            self.ct.arrestor = 1.0;
        }
        self.stab_speed = vref;
        // On a carrier the path ends with the wheels 1 m over the landing spot (no flare: the
        // aircraft flies onto the deck and the hook stops it).
        let ship = self.landing_ship.is_some();
        let wheel_h = -s
            .ac
            .gear
            .iter()
            .filter(|g| g.kind != il2_fm::ContactKind::Body)
            .map(|g| g.pos.z)
            .fold(0.0f64, f64::min);
        let glide = at.z
            + if ship { wheel_h + 1.0 } else { 0.0 }
            + (dist.max(0.0) * 4f64.to_radians().tan());
        self.stab_alt = glide;
        // Localizer: intercept the centre line at up to 30°, banking at most 20°.
        let mut ct = self.ct;
        let wv = s.wtrue + s.w;
        let bank = s.bank_deg();
        // Closer in the centre line is held tighter (a deck is narrow).
        let k_side = if ship {
            0.004 + 2.0 / dist.max(100.0)
        } else {
            0.004
        };
        let cmd = heading + (-side * k_side).clamp(-0.52, 0.52);
        let herr = wrap_rad(cmd - hdg).to_degrees();
        let bank_cmd = (-2.0 * herr).clamp(-20.0, 20.0);
        ct.aileron = (0.03 * (bank_cmd - bank) - 0.3 * wv.x).clamp(-1.0, 1.0);
        let aos = {
            let v = s.ori.inverse() * s.vel;
            v.y.atan2(v.x).to_degrees()
        };
        ct.rudder = (ct.rudder - aos * 0.04 * dt).clamp(-1.0, 1.0);
        let _ = terrain;
        // Vertical speed for the glide path, corrected towards it; in the flare, a sink rate easing
        // off with height.
        let v = s.vel.length();
        // Wheel height: the origin's height above the lowest wheel at level attitude.
        let wheels = -s
            .ac
            .gear
            .iter()
            .filter(|g| g.kind != il2_fm::ContactKind::Body)
            .map(|g| g.pos.z)
            .fold(0.0f64, f64::min);
        let agl_w = agl - wheels;
        let nose_wheel =
            s.ac.gear
                .iter()
                .any(|g| g.kind == il2_fm::ContactKind::Castor && g.pos.x > 0.0);
        // Touchdown attitude (the most the flare pitches up): three points for tail-draggers (main and tail wheel together), 6°
        // for nose-wheel types.
        let three_point = {
            let main =
                s.ac.gear
                    .iter()
                    .find(|g| g.kind == il2_fm::ContactKind::Wheel);
            let tail =
                s.ac.gear
                    .iter()
                    .find(|g| g.kind == il2_fm::ContactKind::Castor && g.pos.x < 0.0);
            match (main, tail) {
                (Some(m), Some(t)) if m.pos.x > t.pos.x => ((t.pos.z - m.pos.z)
                    / (m.pos.x - t.pos.x))
                    .atan()
                    .to_degrees(),
                _ => 10.0,
            }
        };
        let max_pitch = if nose_wheel {
            6.0
        } else {
            three_point.clamp(5.0, 16.0)
        };
        // Flare: level off about 1 m over the runway and hold off while the speed bleeds away,
        // the attitude rising to the touchdown attitude.
        let flare = !ship && (agl_w < 12.0 || self.rollout);
        let vz_t = if flare {
            -(0.3 + 0.3 * (agl_w - 0.5).max(0.0)).min(6.0)
        } else {
            {
                // Down the path at the closing speed over the (possibly moving) touchdown point.
                let closing = (s.vel - self.at_vel).dot(dir).max(0.0);
                (-closing * 4f64.to_radians().tan() + 0.15 * (glide - s.pos.z)).clamp(-6.0, 2.0)
            }
        };
        let e = vz_t - s.vel.z;
        // Cascade: the vertical speed error sets a pitch attitude (about 1° per m/s plus a learnt
        // trim attitude, learnt faster in the flare), which the elevator holds with rate damping.
        // Bouncing after touchdown, the pilot holds the touchdown attitude.
        let learn = if flare { 1.5 } else { 0.4 };
        self.pitch_i = (self.pitch_i + learn * e * dt).clamp(-8.0, max_pitch);
        let pitch_cmd = (self.pitch_i + 1.2 * e).clamp(-10.0, max_pitch);
        if agl < 10.0 && !ship {
            // The runtime's touchdown zone (with `constrain`): throttle closed, the stick eased
            // back while the nose is below max(gear pitch − 2°, 5°) under 7 m, with rate damping.
            let pitch = (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
            let mut el = self.ct.elevator;
            if agl < 7.0 && pitch < (s.ac.gear_pitch - 2.0).max(5.0) {
                el += 1.5 * dt;
            }
            el = (el + 0.05 * wv.y).clamp(-1.0, 1.0);
            ct.elevator = el;
            ct.throttle = 0.0;
            self.ct = ct;
            return ct;
        }
        let pitch = (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
        let pe = pitch_cmd - pitch;
        self.ev_i = (self.ev_i + 0.04 * pe * dt).clamp(-0.5, 0.85);
        ct.elevator = (self.ev_i + 0.05 * pe + 0.6 * wv.y).clamp(-0.6, 0.9);
        // Speed by throttle alone.
        let ve = vref - v;
        self.land_thr_i = (self.land_thr_i + 0.03 * ve * dt).clamp(0.0, 1.0);
        ct.throttle = (self.land_thr_i + 0.08 * ve).clamp(0.0, 1.0);
        if flare {
            ct.throttle = 0.0;
        }
        self.ct = ct;
        ct
    }

    /// The runtime's landing on a land runway: the circuit flown by the autopilot (points 0–5,
    /// `AutopilotAI`), then `LANDING` (25) from point 6: the final on rails above 4.5 m over the
    /// wheels (`rail_step`), the touchdown below.
    fn land_circuit(
        &mut self,
        s: &Sim,
        ground: f64,
        terrain: &dyn Fn(f64, f64) -> f64,
        at: DVec3,
        heading: f64,
        dt: f64,
    ) -> Inputs {
        self.rail = false;
        let last = self.circuit.len() - 1;
        // `Way.auto`: the first point is passed at once.
        if self.lcur == 0 {
            self.lcur = 1;
            self.lprev = 1e8;
        }
        let pt = self.circuit[self.lcur];
        let d2 = (s.pos - pt.pos).truncate().length_squared();
        // OpenIL2: 40 s within 2 km of a point counts as passing it (an autopilot turning wider
        // than 1 km would circle it for ever).
        if d2 < 4e6 && self.lcur <= 5 {
            self.near_t += dt;
        } else {
            self.near_t = 0.0;
        }
        if self.lcur < last && ((d2 < 1e6 && d2 > self.lprev) || self.near_t > 40.0) {
            self.lcur += 1;
            self.lprev = 1e8;
            self.near_t = 0.0;
            if self.lcur == 6 || self.lcur == 7 {
                self.feedback_due = true;
            }
        } else {
            self.lprev = d2;
        }
        let pt = self.circuit[self.lcur];
        // Far above a later point: round again.
        if self.lcur > 3 && s.pos.z > pt.pos.z + 500.0 {
            self.lcur = 1;
            self.lprev = 1e8;
        }
        let wheels = -s
            .ac
            .gear
            .iter()
            .filter(|g| g.kind != il2_fm::ContactKind::Body)
            .map(|g| g.pos.z)
            .fold(0.0f64, f64::min);
        // Over a carrier the runtime's height is over the sea.
        let ship = self.ship_speed.is_some();
        let alt = if ship {
            s.pos.z - ground
        } else {
            (s.pos.z - ground).min(s.pos.z - self.circuit[last].pos.z)
        };
        if self.lcur <= 5 && !s.on_ground && !self.rollout {
            // The circuit on the autopilot, gear up.
            self.on_final = false;
            self.stab_speed = pt.speed.max(1.2 * s.ac.vmin_flaps);
            // OpenIL2: the height slopes along each leg from the last point's to the next's (the
            // runtime's autopilot eases its climb and sink, at most 10 m/s, `landUpdate`).
            let prev = self.circuit[self.lcur - 1].pos;
            let leg = (pt.pos - prev).truncate().length().max(1.0);
            let togo = (pt.pos - s.pos).truncate().length();
            let t = (1.0 - togo / leg).clamp(0.0, 1.0);
            self.stab_alt = prev.z + (pt.pos.z - prev.z) * t;
            self.ct.gear = 0.0;
            self.ct.flaps = 0.0;
            return self.steer(s, pt.pos, ground, terrain, dt);
        }
        if self.lcur < last && alt > 4.5 + wheels && !s.on_ground && !self.rollout {
            // `LANDING` above the touchdown zone: on rails.
            self.rail = true;
            self.on_final = true;
            let mut ct = self.ct;
            let var = if ship {
                (0.9 * (45.0 - alt)).max(0.0)
            } else {
                (0.7 * (20.0 - alt)).max(0.0)
            };
            ct.elevator = (0.05 + 0.3 * var).min(1.0);
            if ship && ct.gear >= 1.0 {
                ct.arrestor = 1.0;
            }
            ct.flaps = if alt > 60.0 {
                if alt < 160.0 {
                    0.32
                } else {
                    0.0
                }
            } else {
                1.0
            };
            ct.throttle = 0.2;
            self.ct = ct;
            return ct;
        }
        // The touchdown zone and roll-out (the runtime's rules, as for any landing).
        self.on_final = true;
        self.ct.gear = 1.0;
        self.land(s, ground, terrain, at, heading, dt)
    }

    /// `LANDING` (25) on rails (the runtime skips the flight model): the velocity turns towards
    /// the circuit line through the current point, at most 2 m/s² faster or slower towards
    /// 2 × VminFLAPS before point 6 and 1.2 × VminFLAPS (at least 14 m/s) after, and the
    /// attitude eases towards the flight path, nose 4° up plus 0.7° per m under 20 m, banked
    /// towards the line.
    /// The taxi point being made for (0: not yet off the first).
    pub fn taxi_leg(&self) -> usize {
        self.tcur
    }

    /// The runtime's taxi (maneuver 102), moving the aircraft itself: towards the point made
    /// for at `3 + 0.1·(distance − 2 radii)` m/s (2–7 m/s, 2 in turns past 15°), changing speed
    /// by 2 m/s², turning at up to 0.01·error (degrees) rad/s; a point counts as reached within
    /// `5 + 0.75·radius` m. Stopped while held. At the end it faces the first waypoint after the
    /// taxi points and goes back to the take-off (docs/behavior/ai.md, "Taxiing out").
    fn taxi_step(&mut self, s: &mut Sim, ground: f64, dt: f64) {
        let Some(&target) = self.taxi.get(self.tcur) else {
            return;
        };
        if self.taxi_h.is_nan() {
            self.taxi_h = s.pos.z - ground;
        }
        let pos = s.pos.truncate();
        let r = self.taxi_r.max(1.0);
        let d = pos.distance(target);
        let mut want = (3.0 + 0.1 * (d - 2.0 * r)).clamp(2.0, 7.0);
        if d < 5.0 + 0.75 * r {
            want = 0.01;
            self.tcur += 1;
            if self.tcur >= self.taxi.len() {
                // Done: brakes on, facing on, back to the take-off off its own line.
                let fwd = (s.ori * DVec3::X).truncate();
                let face = self
                    .taxi_face
                    .map(|f| f - pos)
                    .filter(|f| f.length() > 1.0)
                    .unwrap_or(fwd);
                self.taxi_state = 3;
                self.rail = false;
                self.formed = true;
                self.to_t = 0.0;
                self.to_line = Some((pos, face.y.atan2(face.x)));
                s.vel = DVec3::ZERO;
                return;
            }
        } else if self.taxi_hold {
            want = 0.01;
        }
        // The leg's direction takes off half a unit: corners are cut a little.
        let prev = if self.tcur > 0 {
            self.taxi[self.tcur - 1]
        } else {
            pos
        };
        let leg = (target - prev).normalize_or_zero() * 0.5;
        let to = (target - pos).normalize_or_zero() - leg;
        let fwd = (s.ori * DVec3::X).truncate().normalize_or(glam::DVec2::X);
        let mut err = fwd.perp_dot(to).atan2(fwd.dot(to)).to_degrees();
        self.taxi_wo += 2.0 * err * dt / r;
        if want < 0.1 {
            self.taxi_wo *= 0.95;
        }
        err = err.clamp(-20.0, 20.0);
        if (err <= 0.0 && self.taxi_wo < err) || (err > 0.0 && self.taxi_wo > err) {
            self.taxi_wo = err;
        }
        if want > 2.0 && err.abs() > 15.0 {
            want = 2.0;
        }
        let yaw_rate = 0.01 * self.taxi_wo;
        self.taxi_v += 2.0 * dt * if want > self.taxi_v { 1.0 } else { -1.0 };
        self.taxi_v = self.taxi_v.max(0.0);
        s.ori = (DQuat::from_rotation_z(yaw_rate * dt) * s.ori).normalize();
        let f = (s.ori * DVec3::X).truncate().normalize_or(glam::DVec2::X);
        let v = f * self.taxi_v;
        s.vel = DVec3::new(v.x, v.y, 0.0);
        s.pos.x += v.x * dt;
        s.pos.y += v.y * dt;
        s.pos.z = ground + self.taxi_h;
        s.w = DVec3::new(0.0, 0.0, yaw_rate);
        self.ct.rudder = (-err * 0.05).clamp(-1.0, 1.0);
        self.ct.brakes = 0.0;
    }

    pub fn rail_step(&mut self, s: &mut Sim, ground: f64, dt: f64) {
        if self.phase == Phase::Start {
            return self.taxi_step(s, ground, dt);
        }
        let last = self.circuit.len() - 1;
        let po = self.circuit[self.lcur].pos - DVec3::new(0.0, 0.0, 3.0);
        let pc = self.circuit[self.lcur.saturating_sub(1)].pos;
        let ve = po - s.pos;
        let dist = ve.length();
        let d = (po - pc).normalize_or_zero();
        // Past the point and far from it: start the circuit again.
        if d.dot(ve) < 0.0 && dist > 1000.0 {
            self.lcur = 0;
            self.ct.gear = 0.0;
            self.rail = false;
            return;
        }
        let along = d.dot(ve);
        let mut side = po - d * along - s.pos;
        let k = (5e-4 * (3000.0 - dist)).clamp(0.1, 1.0);
        let mut off = side.length();
        if off > 40.0 * k {
            off = 40.0 * k;
            side = side.normalize_or_zero() * off;
        }
        let vmin = s.ac.vmin_flaps;
        let want = if self.lcur < 6 {
            2.0 * vmin
        } else if let Some(ship) = self.ship_speed {
            // A carrier: VminFLAPS, or 10 m/s over the ship's speed if that is more.
            vmin.max(ship + 10.0).max(14.0)
        } else {
            (1.2 * vmin).max(14.0)
        };
        let speed = s.vel.length();
        let dv = (want - speed).clamp(-2.0 * dt, 2.0 * dt);
        let mut turn = ve.normalize_or_zero() * speed + side - s.vel;
        let lim = (50.0 * k - off) * dt;
        if turn.length() > lim {
            turn = turn.normalize_or_zero() * lim;
        }
        let v = (s.vel + turn).normalize_or_zero() * (speed + dv);
        s.vel = v;
        s.pos += v * dt;
        // Attitude: along the path, pitched up and banked towards the line, eased in at half
        // the step's time.
        let up = if self.ship_speed.is_some() {
            (0.9 * (45.0 - (s.pos.z - ground))).max(0.0)
        } else {
            let alt = (s.pos.z - ground).min(s.pos.z - self.circuit[last].pos.z);
            (0.7 * (20.0 - alt)).max(0.0)
        };
        let side_body = (s.ori.inverse() * side).y;
        let yaw = v.y.atan2(v.x);
        let pitch = v.z.atan2(v.truncate().length()) + (4.0 + up).to_radians();
        let roll = -(side_body * 0.5).to_radians();
        let want_ori = DQuat::from_rotation_z(yaw)
            * DQuat::from_rotation_y(-pitch)
            * DQuat::from_rotation_x(roll);
        s.ori = s.ori.slerp(want_ori, (0.5 * dt).min(1.0)).normalize();
        s.w = DVec3::ZERO;
        self.ct.rudder = (-side_body * 0.02).clamp(-1.0, 1.0);
    }

    /// The runtime's hand on a landing aircraft below 60 m (`docs/behavior/ai.md`, "Landing"):
    /// the attitude is kept between −5° and the gear pitch + 10°, and below 10 m, while faster than
    /// 0.6·VminFLAPS, sinking is damped (×0.94 per tick beyond 0.6 m/s, at most 2.5 m/s) and
    /// climbing too (×0.91 per tick). Call after each tick.
    pub fn constrain(&self, s: &mut Sim, ground: f64) {
        // Off a carrier's bow, low over the sea: a sink is damped ×0.85 a tick.
        if matches!(self.phase, Phase::Takeoff { .. })
            && self.takeoff_ship.is_some()
            && s.pos.z - ground < 9.0
            && s.vel.z < 0.0
        {
            s.vel.z *= 0.85;
        }
        let Phase::Landing { at, heading } = self.phase else {
            return;
        };
        // `AutopilotAI.landUpdate` on the circuit: the climb or sink eased by 1 m/s² towards
        // the point's height, looking 5 s ahead (at most 10 m/s).
        if !self.circuit.is_empty() && !self.rail && !s.on_ground && self.lcur <= 5 {
            // OpenIL2: towards the leg's sloping height (the runtime: the point's).
            let sa = self.stab_alt;
            let dt = il2_fm::sim::TICK;
            if s.pos.z - 10.0 + s.vel.z * 5.0 - sa > 0.0 {
                if s.vel.z > -10.0 {
                    s.vel.z -= dt;
                }
            } else if s.vel.z < 10.0 {
                s.vel.z += dt;
            }
        }
        if !self.on_final {
            return;
        }
        let along = (s.pos - at)
            .truncate()
            .dot(glam::DVec2::new(heading.cos(), heading.sin()));
        let ground = if (-3000.0..1500.0).contains(&along) {
            ground.max(at.z)
        } else {
            ground
        };
        let agl = s.pos.z - ground;
        if agl > 60.0 {
            return;
        }
        let pitch = (s.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
        let max = s.ac.gear_pitch + 10.0;
        let fix = if pitch < -5.0 {
            -5.0 - pitch
        } else if pitch > max {
            max - pitch
        } else {
            0.0
        };
        if fix != 0.0 {
            s.ori = (s.ori * DQuat::from_rotation_y(-fix.to_radians())).normalize();
        }
        if s.vel.length() > 0.6 * s.ac.vmin_flaps && agl < 10.0 {
            let mut vz = s.vel.z;
            if self.landing_ship.is_some() {
                // On a carrier only hard sinking is softened.
                if vz < -5.5 {
                    vz *= 0.95;
                }
            } else {
                if vz < -0.6 {
                    vz *= 0.94;
                }
                if vz < -2.5 {
                    vz = -2.5;
                }
            }
            if vz > 0.0 {
                vz *= 0.91;
            }
            s.vel.z = vz;
        }
    }

    /// Station on a leader (OpenIL2's own formation keeping): aim at a point 300 m ahead of the
    /// slot, and match the leader's speed corrected by how far ahead or behind the slot we are.
    /// `slot` is the offset in the leader's heading frame (x forward, y left, z up).
    #[allow(clippy::too_many_arguments)]
    pub fn follow(
        &mut self,
        s: &Sim,
        lead_pos: DVec3,
        lead_vel: DVec3,
        slot: DVec3,
        ground: f64,
        terrain: &dyn Fn(f64, f64) -> f64,
        dt: f64,
    ) -> Inputs {
        let fwd = lead_vel.truncate().normalize_or(glam::DVec2::X);
        let left = glam::DVec2::new(-fwd.y, fwd.x);
        let station = lead_pos + (fwd * slot.x + left * slot.y).extend(slot.z);
        let rel = station - s.pos;
        let along = rel.truncate().dot(fwd);
        self.stab_speed =
            (lead_vel.length() + (0.05 * along).clamp(-15.0, 15.0)).max(s.ac.vmin_flaps * 1.1);
        self.stab_alt = station.z;
        let aim = station + (fwd * 300.0).extend(0.0);
        let mut ct = self.steer(s, aim, ground, terrain, dt);
        // Throttle with an integral term, so the slot is held without a standing error.
        let err = 0.02 * along + (lead_vel.length() - s.vel.length());
        self.thr_i = (self.thr_i + 0.02 * err * dt).clamp(0.0, 1.0);
        ct.throttle = (self.thr_i + 0.05 * err).clamp(0.0, 1.0);
        self.ct.throttle = ct.throttle;
        ct
    }

    /// Flies towards `wp` at `stab_alt` and `stab_speed` (the autopilot's control laws).
    fn steer(
        &mut self,
        s: &Sim,
        wp: DVec3,
        ground: f64,
        terrain: &dyn Fn(f64, f64) -> f64,
        dt: f64,
    ) -> Inputs {
        // OpenIL2's terrain floor: 150 m over the highest ground of the next 3 km of the track.
        let ahead = (s.vel.truncate().normalize_or_zero(), s.pos.truncate());
        let high = (0..=6)
            .map(|k| {
                let p = ahead.1 + ahead.0 * (500.0 * k as f64);
                terrain(p.x, p.y)
            })
            .fold(ground, f64::max);
        let alt_floor = if self.on_final {
            self.stab_alt.max(ground)
        } else {
            self.stab_alt.max(high + 150.0).max(ground + 5.0)
        };
        let speed = s.vel.length();
        let alt = s.pos.z;
        let tangage = pitch(s);
        let kren = s.bank_deg();
        let mass = s.mass();
        let ac = &s.ac;
        let vmin = ac.vmin_flaps;
        // Rates as the runtime's AI reads them, and their change.
        let wv = s.wtrue + s.w;
        let aw = (wv - self.prev_w) / dt.max(1e-3);
        self.prev_w = wv;
        let vx = (s.ori.inverse() * s.vel).x;
        // The runtime's forward accelerometer: aerodynamic and thrust force along x over weight,
        // that is the measured acceleration with gravity's share added back, in g.
        let forw_accel = (vx - self.prev_vx) / dt.max(1e-3) / 9.81 + pitch(s).to_radians().sin();
        self.prev_vx = vx;

        self.stab_dir = -(wp.y - s.pos.y).atan2(wp.x - s.pos.x).to_degrees();

        // Throttle holds the speed.
        self.ct.throttle = (0.3 - 0.04 * (speed - self.stab_speed)).clamp(0.0, 1.0);

        // OpenIL2: climbing far below the wanted height takes climb power.
        if alt_floor - alt > 100.0 {
            self.ct.throttle = self.ct.throttle.max(0.9);
        }
        // Elevator holds the altitude.
        let mut ev = self.ct.elevator;
        let dh = alt_floor - alt;
        let mut climb = 0.0;
        let mut descend = 0.0;
        if dh > -50.0 {
            let max_aoa = (5.0 + 2.5e-4 * alt + 0.02 * (250.0 - ac.vmax)).min(14.0);
            climb = (s.aoa - max_aoa).min(tangage - 1.0) * dt + 0.5 * forw_accel;
        }
        let min_pitch = (-15.0 + mass * 3.3e-4).min(-4.0);
        if dh < 50.0 {
            descend = (tangage - min_pitch) * 0.8 * dt;
        }
        let k = (0.01 * (dh + 50.0)).clamp(0.0, 1.0);
        ev -= k * climb + (1.0 - k) * descend;
        ev += wv.y + 0.5 * aw.y;
        if speed < 1.3 * vmin {
            ev -= 0.004 * dt;
        }
        let max_pitch = if vmin < 28.0 {
            10.0
        } else {
            (9.0 * speed / vmin).min(25.0)
        };
        ev = ev
            .min((max_pitch - tangage) * 0.1)
            .max((min_pitch - tangage) * 0.2);
        self.ct.elevator = 0.8 * self.ct.elevator + 0.2 * ev;

        // Ailerons turn towards the waypoint.
        let max_bank = (((speed - vmin) * 3.6 + s.vel.z * 40.0) * 0.25).clamp(15.0, 65.0);
        let err = wrap(azimut(s) - self.stab_dir).clamp(-max_bank, max_bank);
        // OpenIL2: a slow integral of small heading errors removes the standing offset the bank
        // needed against engine torque would leave.
        if err.abs() < 10.0 {
            self.hdg_i = (self.hdg_i + 0.5 * err * dt).clamp(-6.0, 6.0);
        }
        let ail =
            (-0.01 * (err + self.hdg_i + wrap(kren) + 3.0 * wv.x + 0.5 * aw.x)).clamp(-1.0, 1.0);
        let local = s.ori.inverse() * (wp - s.pos);
        self.ct.aileron = if local.y.abs() < 25.0 && local.x.abs() < 150.0 {
            -0.01 * kren
        } else {
            ail
        };
        self.ct.elevator += kren.abs() * 0.004 * dt;
        let aos = {
            let v = s.ori.inverse() * s.vel;
            v.y.atan2(v.x).to_degrees()
        };
        self.ct.rudder -= aos * 0.04 * dt;
        self.ct.elevator = self.ct.elevator.clamp(-1.0, 1.0);
        self.ct.rudder = self.ct.rudder.clamp(-1.0, 1.0);
        self.ct
    }
}
