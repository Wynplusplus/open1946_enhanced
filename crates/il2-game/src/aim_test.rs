//! Headless mouse-aim scenarios (`openil2 --aim-test`): an aircraft in level flight is given a
//! new target direction and flown onto it by `mouse_aim::AimPilot`; reports how fast the nose
//! gets there and settles, and what it cost (load, speed, stalls).

use crate::mouse_aim::{Agility, Aim, AimPilot, Params};
use glam::{DQuat, DVec3};
use il2_fm::{Aircraft, Inputs, Sim, TICK};

/// A target change: speed at the start (km/h), the target's heading change (degrees, + right)
/// and elevation above the horizon (degrees), and its turn rate for tracking runs (deg/s).
pub struct Scenario {
    pub name: &'static str,
    pub kmh: f64,
    pub turn: f64,
    pub elev: f64,
    pub sweep: f64,
    /// Mouse-like wandering of the target (amplitude, degrees): smooth heading and elevation
    /// swings of a few seconds' period, scored by tracking error.
    pub wander: f64,
}

pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "small right 3",
        kmh: 400.0,
        turn: 3.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "small down 4",
        kmh: 400.0,
        turn: 0.0,
        elev: -4.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "right 15",
        kmh: 400.0,
        turn: 15.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "up 20",
        kmh: 400.0,
        turn: 0.0,
        elev: 20.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "down 15",
        kmh: 400.0,
        turn: 0.0,
        elev: -15.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "right 45 up 10",
        kmh: 400.0,
        turn: 45.0,
        elev: 10.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "left 90",
        kmh: 400.0,
        turn: -90.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "right 150",
        kmh: 400.0,
        turn: 150.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "reverse 180",
        kmh: 400.0,
        turn: 180.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "down 60",
        kmh: 400.0,
        turn: 30.0,
        elev: -60.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "slow right 90",
        kmh: 250.0,
        turn: 90.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "fast right 90",
        kmh: 600.0,
        turn: 90.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "fast down 10",
        kmh: 600.0,
        turn: 5.0,
        elev: -10.0,
        sweep: 0.0,
        wander: 0.0,
    },
    Scenario {
        name: "track 12°/s",
        kmh: 400.0,
        turn: 0.0,
        elev: 0.0,
        sweep: 12.0,
        wander: 0.0,
    },
    Scenario {
        name: "wander 12",
        kmh: 400.0,
        turn: 0.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 12.0,
    },
    Scenario {
        name: "slow wander 10",
        kmh: 280.0,
        turn: 0.0,
        elev: 0.0,
        sweep: 0.0,
        wander: 10.0,
    },
];

#[derive(Default)]
pub struct Outcome {
    /// First time within 3° (s).
    pub reach: Option<f64>,
    /// Time after which the nose stays within 1° (s).
    pub settle: Option<f64>,
    /// Largest error after first reaching 3° (deg).
    pub overshoot: f64,
    pub max_g: f64,
    pub min_kmh: f64,
    /// Seconds spent past the stall angle.
    pub stall: f64,
    /// Seconds over the structure's limit load.
    pub over_g: f64,
    pub broken: bool,
    /// Tracking runs: RMS error after the first 4 s (deg).
    pub rms: f64,
}

pub fn fly(
    ac: &Aircraft,
    agility: &Agility,
    sc: &Scenario,
    params: &Params,
    trace: bool,
) -> Outcome {
    let flat = |_: f64, _: f64| 0.0;
    let heading = std::f64::consts::FRAC_PI_2;
    let mut sim = Sim::new(
        ac.clone(),
        DVec3::new(0.0, 0.0, 3000.0),
        DQuat::from_rotation_z(heading),
        sc.kmh / 3.6,
    );
    sim.ct.gear = 0.0;
    let inputs0 = Inputs {
        throttle: 1.0,
        ..Default::default()
    };
    // Settle into level flight first (a simple autopilot), so every run starts trimmed.
    let mut level = AimPilot::new(params.clone());
    level.agility = Some(agility.clone());
    let straight = Aim::from_angles(heading, 0.0);
    for _ in 0..(3.0 / TICK) as usize {
        let (a, e, r) = level.update(&sim, straight.dir, TICK);
        sim.tick(
            &Inputs {
                aileron: a,
                elevator: e,
                rudder: r,
                ..inputs0
            },
            &flat,
        );
    }
    let start_heading = {
        let f = sim.ori * DVec3::X;
        f.y.atan2(f.x)
    };
    let mut pilot = AimPilot::new(params.clone());
    pilot.agility = Some(agility.clone());
    let mut out = Outcome {
        min_kmh: f64::MAX,
        ..Default::default()
    };
    let tracking = sc.sweep != 0.0 || sc.wander != 0.0;
    let span = if tracking { 20.0 } else { 24.0 };
    let (mut t, mut last_bad, mut sq, mut n) = (0.0, 0.0, 0.0, 0);
    let (crit, _) = sim.aoa_crit();
    while t < span {
        let tau = std::f64::consts::TAU;
        let wh = sc.wander * ((tau * t / 6.0).sin() + 0.5 * (tau * t / 2.3 + 1.0).sin());
        let we = 0.5 * sc.wander * ((tau * t / 4.1).sin() + 0.4 * (tau * t / 1.7).sin());
        let hdg = start_heading - (sc.turn + sc.sweep * t + wh).to_radians();
        let aim = Aim::from_angles(hdg, (sc.elev + we).to_radians());
        let (a, e, r) = pilot.update(&sim, aim.dir, TICK);
        sim.tick(
            &Inputs {
                aileron: a,
                elevator: e,
                rudder: r,
                ..inputs0
            },
            &flat,
        );
        t += TICK;
        let off = (sim.ori * DVec3::X).angle_between(aim.dir).to_degrees();
        if trace && ((t / TICK) as usize).is_multiple_of(5) {
            eprintln!(
                "t {t:5.2} off {off:6.1} bank {:+6.1} aoa {:5.1} g {:+5.1} v {:4.0} ail {a:+.2} elev {e:+.2} rud {r:+.2} w {:+.2} {:+.2} {:+.2}{}{}",
                sim.bank_deg(),
                sim.aoa,
                sim.overload,
                sim.ias * 3.6,
                sim.w.x,
                -sim.w.y,
                -sim.w.z,
                if pilot.status.push { " push" } else { "" },
                if pilot.status.limited { " lim" } else { "" },
            );
        }
        if out.reach.is_none() && off < 3.0 {
            out.reach = Some(t);
        }
        if out.reach.is_some() {
            out.overshoot = out.overshoot.max(off);
        }
        if off >= 1.0 {
            last_bad = t;
        }
        if t > 4.0 {
            sq += off * off;
            n += 1;
        }
        out.max_g = out.max_g.max(sim.overload);
        out.min_kmh = out.min_kmh.min(sim.ias * 3.6);
        if sim.aoa > crit {
            out.stall += TICK;
        }
        if sim.overload > sim.structure.limit_load {
            out.over_g += TICK;
        }
        if sim.structure.destroyed || !sim.pos.is_finite() {
            out.broken = true;
            break;
        }
        // Diving runs end before the ground (not a failure).
        if sim.pos.z < 400.0 {
            break;
        }
    }
    if last_bad < t - 1.5 {
        out.settle = Some(last_bad);
    }
    out.rms = (sq / n.max(1) as f64).sqrt();
    out
}

/// One aircraft's table and score.
fn run_one(
    name: &str,
    ac: &Aircraft,
    agility: &Agility,
    params: &Params,
    only: Option<&str>,
    trace: bool,
) -> (String, f64) {
    let mut report = format!(
        "{name}\n  {:<16} {:>6} {:>6} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5}\n",
        "scenario", "reach", "settle", "over", "maxG", "minV", "stall", "overG", "rms"
    );
    let mut score = 0.0;
    for sc in SCENARIOS {
        if only.is_some_and(|o| !sc.name.contains(o)) {
            continue;
        }
        let o = fly(ac, agility, sc, params, trace);
        let f = |x: Option<f64>| x.map_or("  -".to_owned(), |v| format!("{v:.2}"));
        report += &format!(
            "  {:<16} {:>6} {:>6} {:>6.1} {:>5.1} {:>5.0} {:>5.1} {:>5.1} {:>5.2}{}\n",
            sc.name,
            f(o.reach),
            f(o.settle),
            o.overshoot,
            o.max_g,
            o.min_kmh,
            o.stall,
            o.over_g,
            o.rms,
            if o.broken { "  BROKEN" } else { "" }
        );
        score += if sc.sweep != 0.0 || sc.wander != 0.0 {
            o.rms * 2.0
        } else {
            o.settle.unwrap_or(30.0) + 0.5 * o.reach.unwrap_or(30.0)
        } + o.stall * 2.0
            + o.over_g * 2.0
            + if o.broken { 100.0 } else { 0.0 };
    }
    (report, score)
}

/// Runs every scenario for every aircraft (in parallel); returns the report and a score (lower
/// is better: settle and reach times, with penalties for stalls, overload and failures).
pub fn run(
    aircraft: &[(String, Aircraft, Agility)],
    params: &Params,
    only: Option<&str>,
) -> (String, f64) {
    let trace = std::env::var_os("IL2_AIM_TRACE").is_some();
    let results: Vec<(String, f64)> = std::thread::scope(|sc| {
        let jobs: Vec<_> = aircraft
            .iter()
            .map(|(n, ac, ag)| sc.spawn(move || run_one(n, ac, ag, params, only, trace)))
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let mut report = String::new();
    let mut score = 0.0;
    for (r, s) in results {
        report += &r;
        score += s;
    }
    report += &format!("score {score:.2}\n");
    (report, score)
}

/// Coordinate search over the gains, starting from `params`: each round tries every gain a
/// step up and down and keeps what lowers the score. Prints progress; returns the best.
pub fn tune(aircraft: &[(String, Aircraft, Agility)], mut params: Params, rounds: usize) -> Params {
    let names = [
        "speed_exp",
        "roll_acc",
        "roll_lin",
        "roll_p",
        "roll_lead",
        "blend_lo",
        "blend_hi",
        "fine_turn",
        "fine_bank_max",
        "int_pitch",
        "int_yaw",
        "int_roll",
        "int_band",
        "aim_ff",
        "behind_bias",
        "pitch_k",
        "pitch_ff",
        "pitch_p",
        "aoa_margin",
        "lim_lead",
        "lim_rate",
        "push_max",
        "yaw_k",
        "beta_k",
        "yaw_d",
        "rud_coarse",
    ];
    let get = |p: &Params, n: &str| -> f64 {
        let d = |r: f64| r.to_degrees();
        match n {
            "speed_exp" => p.speed_exp,
            "roll_acc" => p.roll_acc,
            "roll_lin" => p.roll_lin,
            "roll_p" => p.roll_p,
            "roll_lead" => p.roll_lead,
            "blend_lo" => d(p.blend_lo),
            "blend_hi" => d(p.blend_hi),
            "fine_turn" => p.fine_turn,
            "fine_bank_max" => d(p.fine_bank_max),
            "int_pitch" => p.int_pitch,
            "int_yaw" => p.int_yaw,
            "int_roll" => p.int_roll,
            "int_band" => d(p.int_band),
            "aim_ff" => p.aim_ff,
            "behind_bias" => d(p.behind_bias),
            "pitch_k" => p.pitch_k,
            "pitch_ff" => p.pitch_ff,
            "pitch_p" => p.pitch_p,
            "aoa_margin" => p.aoa_margin,
            "lim_lead" => p.lim_lead,
            "lim_rate" => p.lim_rate,
            "push_max" => d(p.push_max),
            "yaw_k" => p.yaw_k,
            "beta_k" => p.beta_k,
            "yaw_d" => p.yaw_d,
            "rud_coarse" => p.rud_coarse,
            _ => unreachable!(),
        }
    };
    let (_, mut best) = run(aircraft, &params, None);
    eprintln!("start score {best:.2}");
    let mut step = 0.3;
    for round in 0..rounds {
        let mut improved = false;
        for n in names {
            let cur = get(&params, n);
            let base = if cur.abs() < 1e-3 { 0.1 } else { cur };
            for f in [1.0 + step, 1.0 / (1.0 + step)] {
                let v = if cur.abs() < 1e-3 {
                    base * (f - 1.0) * 3.0
                } else {
                    cur * f
                };
                let cand = params.clone().with_overrides(&format!("{n}={v}"));
                let (_, sc) = run(aircraft, &cand, None);
                if sc < best - 0.05 {
                    eprintln!("round {round}: {n} {cur:.3} -> {v:.3}: {best:.2} -> {sc:.2}");
                    best = sc;
                    params = cand;
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            step *= 0.5;
            eprintln!("round {round}: no gain, step {step:.3}");
            if step < 0.04 {
                break;
            }
        }
    }
    let list: Vec<String> = names
        .iter()
        .map(|n| format!("{n}={:.4}", get(&params, n)))
        .collect();
    eprintln!("best {best:.2}: IL2_AIM=\"{}\"", list.join(","));
    params
}

/// Mouse-aim take-off: parked on flat ground (`parked` = gear height and pitch), full throttle,
/// the target on the runway heading 6° above the horizon. Reports the lift-off time, the
/// largest sideways drift and heading swing on the ground, and the height after 60 s.
pub fn takeoff(
    ac: &Aircraft,
    agility: &Agility,
    params: &Params,
    (h, pitch): (f64, f64),
) -> String {
    let flat = |_: f64, _: f64| 0.0;
    let heading = std::f64::consts::FRAC_PI_2;
    let ori = DQuat::from_rotation_z(heading) * DQuat::from_rotation_y(-pitch.to_radians());
    let mut sim = Sim::new(ac.clone(), DVec3::new(0.0, 0.0, h), ori, 0.0);
    sim.set_engines_idle(true);
    let mut pilot = AimPilot::new(params.clone());
    pilot.agility = Some(agility.clone());
    let aim = Aim::from_angles(heading, 6f64.to_radians());
    let trace = std::env::var_os("IL2_AIM_TRACE").is_some();
    let (mut t, mut lift_off, mut air_time) = (0.0, None, 0.0);
    let (mut drift, mut swing): (f64, f64) = (0.0, 0.0);
    while t < 60.0 {
        let (a, e, r) = pilot.update(&sim, aim.dir, TICK);
        let inputs = Inputs {
            aileron: a,
            elevator: e,
            rudder: r,
            throttle: 1.0,
            gear: if lift_off.is_some() && t > lift_off.unwrap() + 3.0 {
                0.0
            } else {
                1.0
            },
            tail_lock: pilot.wants_tail_lock(),
            ..Default::default()
        };
        sim.tick(&inputs, &flat);
        t += TICK;
        let f = sim.ori * DVec3::X;
        if sim.on_ground {
            air_time = 0.0;
            drift = drift.max(sim.pos.x.abs());
            swing = swing.max((f.x.atan2(f.y)).to_degrees().abs());
        } else {
            air_time += TICK;
            if air_time > 2.0 && lift_off.is_none() {
                lift_off = Some(t - 2.0);
            }
        }
        if trace && ((t / TICK) as usize).is_multiple_of(10) {
            eprintln!(
                "t {t:5.1} v {:4.0} z {:6.1} x {:+6.1} pitch {:+5.1} bank {:+5.1} ail {a:+.2} elev {e:+.2} rud {r:+.2} ground {} thrust {:.0} rpm {:.0}",
                sim.ias * 3.6,
                sim.pos.z,
                sim.pos.x,
                f.z.asin().to_degrees(),
                sim.bank_deg(),
                sim.on_ground,
                sim.thrust,
                sim.engines.first().map_or(0.0, |e| e.rpm())
            );
        }
        if sim.structure.destroyed {
            return format!("  take-off: destroyed at {t:.1} s\n");
        }
    }
    format!(
        "  take-off: lift-off {}  drift {drift:.1} m  heading swing {swing:.1}°  height after 60 s {:.0} m{}\n",
        lift_off.map_or("never".to_owned(), |t| format!("{t:.1} s")),
        sim.pos.z,
        if sim.structure.destroyed { "  DESTROYED" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With the install present: fighters and a bomber reach and hold every fixed target
    /// within 1° without stalling or overstressing, and take off straight.
    #[test]
    fn mouse_aim_reaches_every_target() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let Ok(vfs) = il2_vfs::Vfs::open_install(std::path::Path::new(&root)) else {
            return;
        };
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let params = Params::default();
        for class in ["air.BF_109G6", "air.SPITFIRE9C", "air.LA_7", "air.B_25J1"] {
            let a = crate::world::load_aircraft_with(&vfs, &fms, class, false).unwrap();
            let ag = Agility::measure(&a.fm);
            for sc in SCENARIOS
                .iter()
                .filter(|s| s.sweep == 0.0 && s.wander == 0.0)
            {
                let o = fly(&a.fm, &ag, sc, &params, false);
                assert!(o.settle.is_some(), "{class} {}: never settles", sc.name);
                assert!(!o.broken, "{class} {}", sc.name);
                assert!(
                    o.stall < 0.5 && o.over_g < 0.5,
                    "{class} {}: stall {} over-g {}",
                    sc.name,
                    o.stall,
                    o.over_g
                );
            }
            let t = takeoff(&a.fm, &ag, &params, a.parked);
            assert!(
                !t.contains("never") && !t.contains("destroyed"),
                "{class}: {t}"
            );
        }
    }
}
