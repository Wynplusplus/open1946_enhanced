//! Smoke, fire and leak trails of damaged aircraft (`docs/behavior/damage.md`, "Systems"): the
//! effects the runtime attaches to the tank, engine and oil hooks for each system state.

use crate::particles::Effects;
use glam::Mat4;
use il2_fm::Sim;
use std::collections::HashMap;

const DIR: &str = "3DO/Effects/Aircraft/";

/// Per tank state (0..6), three slots; first in flight, then below 10 m/s.
const TANK: [[&str; 21]; 2] = [
    [
        "",
        "",
        "",
        "RedLeakTSPD",
        "",
        "",
        "RedLeakTSPD",
        "",
        "",
        "TankBlackMediumSPD",
        "TankBlackMediumTSPD",
        "",
        "BlackHeavySPD",
        "BlackHeavyTSPD",
        "",
        "FireSPD",
        "BlackHeavySPD",
        "BlackHeavyTSPD",
        "FireSPDLong",
        "BlackHeavySPD",
        "BlackHeavyTSPD",
    ],
    [
        "",
        "",
        "",
        "RedLeakGND",
        "",
        "",
        "RedLeakGND",
        "",
        "",
        "BlackMediumGND",
        "",
        "",
        "BlackHeavyGND",
        "",
        "",
        "FireGND",
        "BlackHeavyGND",
        "",
        "FireGND",
        "BlackHeavyGND",
        "",
    ],
];

/// Per engine state (0..4), three slots; in flight, then below 10 m/s.
const ENGINE: [[&str; 15]; 2] = [
    [
        "",
        "",
        "",
        "GraySmallSPD",
        "GraySmallTSPD",
        "",
        "EngineBlackMediumSPD",
        "EngineBlackMediumTSPD",
        "",
        "BlackHeavySPD",
        "EngineBlackHeavyTSPD",
        "",
        "FireSPD",
        "BlackHeavySPD",
        "EngineBlackHeavyTSPD",
    ],
    [
        "",
        "",
        "",
        "GraySmallGND",
        "",
        "",
        "BlackMediumGND",
        "",
        "",
        "BlackHeavyGND",
        "",
        "",
        "FireGND",
        "BlackHeavyGND",
        "",
    ],
];

/// Oil leak (state 1), two slots; in flight, then below 10 m/s (none).
const OIL: [[&str; 2]; 2] = [["OilBlackMediumSPD", "OilBlackMediumTSPD"], ["", ""]];

/// Every effect file these tables (and the wing variants) can use, for preloading.
pub fn effect_files() -> Vec<String> {
    let mut v: Vec<String> = TANK
        .iter()
        .flatten()
        .chain(ENGINE.iter().flatten())
        .chain(OIL.iter().flatten())
        .chain(["FireSPDWing", "FireSPDWingLong", "BlackHeavySPDWing"].iter())
        .filter(|s| !s.is_empty())
        .map(|s| format!("{DIR}{s}.eff"))
        .collect();
    let all = Trails {
        nav_lights: true,
        landing_light: true,
        show_smoke: true,
        ..Trails::default()
    };
    v.extend(extras(&all).into_iter().map(|(_, f, _)| f.to_owned()));
    v.sort();
    v.dedup();
    v
}

/// The trails one aircraft shows.
#[derive(Default)]
pub struct Trails {
    /// (system 0 tank / 1 engine / 2 oil, index, slot) → (effect, emitter).
    live: HashMap<(u8, u8, u8), (&'static str, u64)>,
    /// A hard landing's fire (`Gear.processingCollisionEffect`): once a flight; seconds left to
    /// the explosion and the fire and smoke emitters.
    pub crash_used: bool,
    pub crash: Option<(f64, Vec<u64>)>,
    /// Navigation lights (`AS.bNavLightsOn`): flares on `_NavLight0..5`, red, red, green,
    /// green, white, white.
    pub nav_lights: bool,
    /// Landing lights (`AS.bLandingLightOn`): wide white flares on `_LandingLight00..03`.
    pub landing_light: bool,
    /// Air-show smoke (`AS.bShowSmokesOn`): red from `_WingTipL`, green from `_WingTipR`.
    pub show_smoke: bool,
}

/// The light and air-show effects: (kind, index, file, hook).
fn extras(t: &Trails) -> Vec<((u8, u8, u8), &'static str, String)> {
    let mut v = Vec::new();
    if t.nav_lights {
        for i in 0..6u8 {
            let f = match i {
                0 | 1 => "3DO/Effects/Fireworks/FlareRed.eff",
                2 | 3 => "3DO/Effects/Fireworks/FlareGreen.eff",
                _ => "3DO/Effects/Fireworks/FlareWhite.eff",
            };
            v.push(((3, i, 0), f, format!("_NavLight{i}")));
        }
    }
    if t.landing_light {
        for i in 0..4u8 {
            v.push((
                (4, i, 0),
                "3DO/Effects/Fireworks/FlareWhiteWide.eff",
                format!("_LandingLight0{i}"),
            ));
        }
    }
    if t.show_smoke {
        v.push((
            (5, 0, 0),
            "3DO/Effects/Aircraft/AirShowRedTSPD.eff",
            "_WingTipL".to_owned(),
        ));
        v.push((
            (5, 1, 0),
            "3DO/Effects/Aircraft/AirShowGreenTSPD.eff",
            "_WingTipR".to_owned(),
        ));
    }
    v
}

impl Trails {
    /// Starts, moves and stops the trails for the aircraft's system states. `hooks` are the
    /// aircraft's hook frames in body coordinates; `wing_tank[t]`: tank `t` is in a wing.
    pub fn update(
        &mut self,
        fx: &mut Effects,
        sim: &Sim,
        hooks: &[(String, Mat4)],
        wing_tank: &[bool; 4],
    ) {
        let ground = usize::from(sim.vel.length() <= 10.0);
        let mut want: Vec<((u8, u8, u8), &'static str, String)> = Vec::new();
        let sys = &sim.systems;
        for (t, &s) in sys.tanks.iter().enumerate() {
            for slot in 0..3 {
                let mut name = TANK[ground][s as usize * 3 + slot];
                // Burning wing tanks use the wing fire.
                if ground == 0 && s > 2 && wing_tank[t] {
                    name = match name {
                        "FireSPD" => "FireSPDWing",
                        "FireSPDLong" => "FireSPDWingLong",
                        "BlackHeavySPD" if s == 5 => "",
                        "BlackHeavySPD" => "BlackHeavySPDWing",
                        n => n,
                    };
                }
                if !name.is_empty() {
                    want.push((
                        (0, t as u8, slot as u8),
                        name,
                        format!("_Tank{}Burn", t + 1),
                    ));
                }
            }
        }
        for (e, &s) in sys.engines.iter().enumerate() {
            for slot in 0..3 {
                let name = ENGINE[ground][s as usize * 3 + slot];
                if !name.is_empty() {
                    want.push((
                        (1, e as u8, slot as u8),
                        name,
                        format!("_Engine{}Smoke", e + 1),
                    ));
                }
            }
        }
        for (e, &s) in sys.oil.iter().enumerate() {
            if s > 0 {
                for slot in 0..2 {
                    let name = OIL[ground][slot];
                    if !name.is_empty() {
                        want.push((
                            (2, e as u8, slot as u8),
                            name,
                            format!("_Engine{}Oil", e + 1),
                        ));
                    }
                }
            }
        }
        want.extend(extras(self));
        // Stop what is no longer wanted (or changed).
        self.live.retain(|k, (name, id)| {
            let keep = want.iter().any(|(wk, wn, _)| wk == k && wn == name);
            if !keep {
                fx.detach(*id);
            }
            keep
        });
        for (k, name, hook) in want {
            let Some((_, m)) = hooks.iter().find(|(h, _)| h.eq_ignore_ascii_case(&hook)) else {
                continue;
            };
            let at = sim.pos + sim.ori * m.w_axis.truncate().as_dvec3();
            let axis = sim.ori * m.x_axis.truncate().as_dvec3();
            match self.live.get(&k) {
                Some(&(_, id)) => fx.follow(id, at, axis),
                None => {
                    let file = if name.starts_with("3DO/") {
                        name.to_owned()
                    } else {
                        format!("{DIR}{name}.eff")
                    };
                    if let Some(id) = fx.attach(&file, at, axis, 1.0) {
                        self.live.insert(k, (name, id));
                    }
                }
            }
        }
    }

    /// Stops every trail (the aircraft is gone).
    pub fn clear(&mut self, fx: &mut Effects) {
        for (_, (_, id)) in self.live.drain() {
            fx.detach(id);
        }
    }
}
