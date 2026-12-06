//! Anti-aircraft guns of a mission's `[NStationary]` artillery (`docs/behavior/ground.md`,
//! "Anti-aircraft fire"): they engage enemy aircraft in reach with lead and time-fused shells.

use crate::weapons::{self, Bullet, GunSpec, Rng};
use glam::DVec3;
use il2_formats::SectFile;
use il2_vfs::Vfs;
use std::sync::Arc;

pub struct Battery {
    pub pos: DVec3,
    pub army: u8,
    spec: Arc<GunSpec>,
    reach: f64,
    ceiling: f64,
    /// Seconds of continuous fire per burst (0: single shots) and the pause after it.
    chainfire: f64,
    delay: f64,
    burst_left: f64,
    cooldown: f64,
    next_shot: f64,
    count: u32,
    /// Owner id of its rounds (`hitbox::Target::id` space).
    pub id: usize,
    pub alive: bool,
    /// The unit carrying it (a destroyed one stops firing).
    mount: Mount,
}

/// A gun's carrier: the ground unit (and ship part), the head's place on it, the unit's
/// heading, the traverse limits (° from the bow, anticlockwise) and the elevation limits.
struct Mount {
    unit: usize,
    /// The ship part carrying it (none for a vehicle).
    part: Option<usize>,
    head: DVec3,
    yaw: f64,
    yaw_lim: (f64, f64),
    min_pitch: f64,
    max_pitch: f64,
}

impl Battery {
    pub fn spec(&self) -> Arc<GunSpec> {
        self.spec.clone()
    }
}

/// First owner id of anti-aircraft rounds.
pub const ID_BASE: usize = 2_000_000;

/// The guns of armed vehicles, column or fixed, that fire at aircraft. Guns are `Gun`,
/// `Gun_1`, `Gun_2`, … with the other keys suffixed alike. Artillery classes fire at aircraft
/// unless `FireFastTargets` says no or their `PanzerType` is `Tank`; tanks and others only
/// with `FireFastTargets` (`ArtilleryGeneric`, `TankGeneric`).
pub fn batteries(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    ground: &crate::ground::Ground,
) -> Vec<Battery> {
    let technics = vfs
        .read("com/maddox/il2/objects/technics.ini")
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let mut armoury = weapons::Armoury::default();
    let mut out = Vec::new();
    for (unit, army, short, artillery) in ground.vehicles() {
        let Some(sect) = technics.section(&short) else {
            continue;
        };
        let tank = sect
            .get("PanzerType")
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("Tank"));
        for k in 0.. {
            let sfx = if k == 0 {
                String::new()
            } else {
                format!("_{k}")
            };
            let Some(gun) = sect
                .get(&format!("Gun{sfx}"))
                .and_then(|g| g.split_whitespace().next())
            else {
                break;
            };
            let num = |key: &str, d: f64| {
                sect.get(&format!("{key}{sfx}"))
                    .and_then(il2_formats::sectfile::atof)
                    .map_or(d, f64::from)
            };
            let fast = match sect
                .get(&format!("FireFastTargets{sfx}"))
                .and_then(il2_formats::sectfile::atof)
            {
                Some(v) => v > 0.5,
                None => artillery && !tank,
            };
            if !fast {
                continue;
            }
            let Some(spec) = armoury.gun(&classes, gun) else {
                continue;
            };
            let half = num("HeadYawHalfRange", 180.0);
            out.push(Battery {
                pos: DVec3::ZERO,
                army,
                alive: true,
                spec,
                reach: num("AttackMaxRadius", num("AttackMaxDistance", 2000.0)),
                ceiling: num("AttackMaxHeight", 2000.0),
                chainfire: num("ChainfireTime", 0.0),
                delay: num("DelayAfterShoot", 2.0).max(0.2),
                burst_left: 0.0,
                cooldown: 0.0,
                next_shot: 0.0,
                count: 0,
                id: ID_BASE + out.len(),
                mount: Mount {
                    unit,
                    part: None,
                    head: DVec3::new(0.0, 0.0, 1.5),
                    yaw: 0.0,
                    yaw_lim: (-half, half),
                    min_pitch: num("GunMinPitch", -10.0),
                    max_pitch: num("GunMaxPitch", 89.0),
                },
            });
        }
    }
    eprintln!("flak: {} anti-aircraft guns on vehicles", out.len());
    out
}

/// The guns of the mission's ships that fire at aircraft (`FireFastTargets` 1 or 2; 0 only
/// engages ships and ground units), numbered on from `first`.
pub fn ship_batteries(
    vfs: &Vfs,
    fms: &il2_data::FlightModels,
    ground: &crate::ground::Ground,
    first: usize,
) -> Vec<Battery> {
    let ships = vfs
        .read("com/maddox/il2/objects/ships.ini")
        .map(|d| SectFile::parse(&d))
        .unwrap_or_default();
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let mut armoury = weapons::Armoury::default();
    let mut out = Vec::new();
    for (unit, part, army, g) in ground.ship_guns() {
        let Some(sect) = ships.section(&g.section) else {
            continue;
        };
        let num = |k: &str, d: f64| {
            sect.get(k)
                .and_then(il2_formats::sectfile::atof)
                .map_or(d, f64::from)
        };
        if num("FireFastTargets", 1.0) < 0.5 {
            continue;
        }
        let Some(gun) = sect.get("Gun").and_then(|g| g.split_whitespace().next()) else {
            continue;
        };
        let Some(spec) = armoury.gun(&classes, gun) else {
            continue;
        };
        let yaw_lim = g
            .yaw
            .unwrap_or((num("HeadMinYaw", -360.0), num("HeadMaxYaw", 360.0)));
        out.push(Battery {
            pos: DVec3::ZERO,
            army,
            alive: true,
            spec,
            reach: num("AttackMaxRadius", num("AttackMaxDistance", 2000.0)),
            ceiling: num("AttackMaxHeight", 2000.0),
            chainfire: num("ChainfireTime", 0.0),
            delay: num("DelayAfterShoot", 2.0).max(0.2),
            burst_left: 0.0,
            cooldown: 0.0,
            next_shot: 0.0,
            count: 0,
            id: ID_BASE + first + out.len(),
            mount: Mount {
                unit,
                part: Some(part),
                head: g.head,
                yaw: 0.0,
                yaw_lim,
                min_pitch: num("GunMinPitch", 0.0),
                max_pitch: num("GunMaxPitch", 90.0),
            },
        });
    }
    eprintln!("flak: {} ship guns", out.len());
    out
}

/// Moves ship guns with their ships; a gun whose part or ship is lost falls silent, as does a
/// stationary gun whose mission object was destroyed.
pub fn follow(batteries: &mut [Battery], ground: &crate::ground::Ground) {
    for b in batteries.iter_mut() {
        let m = &mut b.mount;
        match ground.gun_at(m.unit, m.part) {
            Some((pos, yaw, ok)) => {
                b.pos = pos + glam::DQuat::from_rotation_z(yaw) * m.head;
                m.yaw = yaw;
                b.alive = b.alive && ok;
            }
            None => b.alive = false,
        }
    }
}

/// One step for every battery: pick the nearest enemy aircraft in reach and fire at its future
/// position. `aircraft` lists (position, velocity, army) of everything flying. Returns the
/// ground units whose guns found a target.
pub fn step(
    batteries: &mut [Battery],
    aircraft: &[(DVec3, DVec3, u8)],
    dt: f64,
    rng: &mut Rng,
    bullets: &mut Vec<Bullet>,
) -> Vec<usize> {
    let mut engaged = Vec::new();
    for b in batteries.iter_mut().filter(|b| b.alive) {
        b.cooldown -= dt;
        b.next_shot -= dt;
        let target = aircraft
            .iter()
            .filter(|a| a.2 != b.army && a.2 != 0)
            .filter(|a| {
                let rel = a.0 - b.pos;
                if rel.length() >= b.reach || rel.z >= b.ceiling {
                    return false;
                }
                {
                    // Within the mount's traverse and elevation.
                    let m = &b.mount;
                    let h = rel.truncate().length();
                    let pitch = rel.z.atan2(h).to_degrees();
                    let bearing = (rel.y.atan2(rel.x) - m.yaw).to_degrees();
                    let bearing = (bearing + 540.0).rem_euclid(360.0) - 180.0;
                    let (lo, hi) = m.yaw_lim;
                    let in_arc = hi - lo >= 359.0
                        || (lo..=hi).contains(&bearing)
                        || (lo..=hi).contains(&(bearing + 360.0))
                        || (lo..=hi).contains(&(bearing - 360.0));
                    // Ships fire at anything 10 m up; vehicles keep their rounds off the
                    // ground around them (20 m up, 8° over the horizon).
                    let up = if m.part.is_some() {
                        rel.z > 10.0
                    } else {
                        rel.z > 20.0 && pitch > 8.0
                    };
                    up && in_arc && pitch >= m.min_pitch && pitch <= m.max_pitch
                }
            })
            .min_by(|x, y| (x.0 - b.pos).length().total_cmp(&(y.0 - b.pos).length()));
        let Some(&(tp, tv, _)) = target else {
            b.burst_left = 0.0;
            continue;
        };
        engaged.push(b.mount.unit);
        if b.cooldown > 0.0 {
            continue;
        }
        if b.burst_left <= 0.0 {
            b.burst_left = if b.chainfire > 0.0 { b.chainfire } else { 1e-3 };
        }
        while b.next_shot <= 0.0 && b.burst_left > 0.0 {
            b.count += 1;
            let ty_i = (b.count as usize) % b.spec.bullets.len();
            let ty = &b.spec.bullets[ty_i];
            // Lead: two refinements of the time of flight, then scatter.
            let mut tof = (tp - b.pos).length() / ty.speed.max(1.0);
            for _ in 0..2 {
                tof = (tp + tv * tof - b.pos).length() / ty.speed.max(1.0);
            }
            let aim = tp + tv * tof + DVec3::new(0.0, 0.0, 0.5 * 9.81 * tof * tof);
            let spread = (b.spec.max_delta_angle.max(0.3) * 3.0).to_radians();
            let dir = ((aim - b.pos).normalize()
                + DVec3::new(rng.gaussian(), rng.gaussian(), rng.gaussian()) * spread)
                .normalize();
            let high_explosive = ty.power > 0.0 && ty.power_radius > 0.0;
            bullets.push(Bullet {
                pos: b.pos,
                prev: b.pos,
                vel: dir * ty.speed,
                life: ty.time_life,
                spec: b.spec.clone(),
                kind: ty_i,
                tracer: b.count.is_multiple_of(b.spec.trace_freq.max(1)),
                owner: b.id,
                // Fused to burst where the target will be, give or take 10 %.
                fuse: high_explosive.then(|| ty.time_life - tof * (0.9 + 0.2 * rng.uniform())),
                id: crate::weapons::bullet_id(),
            });
            b.next_shot += b.spec.shot_step.max(0.05);
            if b.chainfire > 0.0 {
                b.burst_left -= b.spec.shot_step.max(0.05);
            } else {
                b.burst_left = 0.0;
            }
        }
        if b.burst_left <= 0.0 {
            b.cooldown = b.delay;
            b.next_shot = b.next_shot.max(0.0);
        }
    }
    engaged
}
