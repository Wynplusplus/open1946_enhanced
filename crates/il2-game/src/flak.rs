//! The guns of ground units and ships (`docs/behavior/ground.md`, "Gunfire"): they engage
//! enemy aircraft with lead and time-fused shells, and enemy ground units and ships in sight.

use crate::weapons::{self, Bullet, GunSpec, Rng};
use glam::DVec3;
use il2_formats::map::HeightField;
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
    /// What it engages: aircraft (fast targets) and ground units and ships (slow ones).
    air: bool,
    slow: bool,
}

/// A ground unit or ship as a target: id, position, velocity, army, top armour (m; 0 none)
/// and whether it is a ship.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub id: usize,
    pub pos: DVec3,
    pub vel: DVec3,
    pub army: u8,
    pub armour: f64,
    pub ship: bool,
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
    /// A gun on the ground firing at aircraft (`AAA`, the map pad's `antiaircraft` icon).
    pub fn is_aaa(&self) -> bool {
        self.air && self.mount.part.is_none()
    }

    pub fn spec(&self) -> Arc<GunSpec> {
        self.spec.clone()
    }
}

/// First owner id of anti-aircraft rounds.
pub const ID_BASE: usize = 2_000_000;

/// The guns of armed vehicles, column or fixed. Guns are `Gun`,
/// `Gun_1`, `Gun_2`, … with the other keys suffixed alike. Artillery classes fire at aircraft
/// unless `FireFastTargets` says no or their `PanzerType` is `Tank`; tanks and others only
/// with `FireFastTargets` (`ArtilleryGeneric`, `TankGeneric`). Every gun fires at ground units
/// and ships.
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
                // Guns for fast targets take every target; the others only slow ones.
                air: fast,
                slow: true,
            });
        }
    }
    eprintln!("flak: {} guns on vehicles", out.len());
    out
}

/// The guns of the mission's ships, numbered on from `first`. `FireFastTargets` 0 engages only
/// ships and ground units, 1 everything, 2 only aircraft.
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
        // 0: slow targets only, 1: all, 2: fast only.
        let fast = num("FireFastTargets", 1.0).round();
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
            air: fast >= 1.0,
            slow: fast <= 1.0,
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

/// One step for every gun: pick the nearest enemy in reach it may engage and fire at its future
/// position. `aircraft` lists (position, velocity, army) of everything flying, `ground` the
/// ground units and ships. Returns the ground units whose guns found a target.
pub fn step(
    batteries: &mut [Battery],
    aircraft: &[(DVec3, DVec3, u8)],
    ground: &[Contact],
    field: &HeightField,
    dt: f64,
    rng: &mut Rng,
    bullets: &mut Vec<Bullet>,
) -> Vec<usize> {
    let mut engaged = Vec::new();
    for b in batteries.iter_mut().filter(|b| b.alive) {
        b.cooldown -= dt;
        b.next_shot -= dt;
        let m = &b.mount;
        // Within the mount's traverse and elevation.
        let can_lay = |rel: DVec3| {
            let h = rel.truncate().length();
            let pitch = rel.z.atan2(h).to_degrees();
            let bearing = (rel.y.atan2(rel.x) - m.yaw).to_degrees();
            let bearing = (bearing + 540.0).rem_euclid(360.0) - 180.0;
            let (lo, hi) = m.yaw_lim;
            let in_arc = hi - lo >= 359.0
                || (lo..=hi).contains(&bearing)
                || (lo..=hi).contains(&(bearing + 360.0))
                || (lo..=hi).contains(&(bearing - 360.0));
            (in_arc && pitch >= m.min_pitch && pitch <= m.max_pitch).then_some(pitch)
        };
        let air = aircraft
            .iter()
            .filter(|_| b.air)
            .filter(|a| a.2 != b.army && a.2 != 0)
            .filter(|a| {
                let rel = a.0 - b.pos;
                if rel.length() >= b.reach || rel.z >= b.ceiling {
                    return false;
                }
                let Some(pitch) = can_lay(rel) else {
                    return false;
                };
                // Ships fire at anything 10 m up; vehicles keep their rounds off the ground
                // around them (20 m up, 8° over the horizon).
                if m.part.is_some() {
                    rel.z > 10.0
                } else {
                    rel.z > 20.0 && pitch > 8.0
                }
            })
            .map(|a| (a.0, a.1, true));
        // Ground units and ships it can hurt, in sight over the terrain.
        let e = b
            .spec
            .bullets
            .iter()
            .map(|t| 0.5 * t.mass * t.speed * t.speed)
            .fold(0.0, f64::max);
        let slow = ground
            .iter()
            .filter(|_| b.slow)
            .filter(|c| c.army != b.army && c.army != 0 && c.id != m.unit)
            .filter(|c| {
                let rel = c.pos - b.pos;
                rel.truncate().length() < b.reach
                    && can_lay(rel + DVec3::Z).is_some()
                    && if c.ship {
                        e >= 1.0e4
                    } else {
                        c.armour <= 0.0 || e > 1.5e8 * c.armour * c.armour
                    }
                    && clear_line(field, b.pos, c.pos + DVec3::new(0.0, 0.0, 1.5))
            })
            .map(|c| (c.pos + DVec3::new(0.0, 0.0, 1.0), c.vel, false));
        let target = air
            .chain(slow)
            .min_by(|x, y| (x.0 - b.pos).length().total_cmp(&(y.0 - b.pos).length()));
        let Some((tp, tv, in_air)) = target else {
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
            // Time fuses only against aircraft.
            let high_explosive = in_air && ty.power > 0.0 && ty.power_radius > 0.0;
            bullets.push(Bullet {
                pos: b.pos,
                prev: b.pos,
                vel: dir * ty.speed,
                life: ty.time_life,
                spec: b.spec.clone(),
                kind: ty_i,
                tracer: b.count.is_multiple_of(b.spec.trace_freq.max(1)),
                // Its own unit's rounds pass through it.
                owner: b.mount.unit,
                // Fused to burst where the target will be, give or take 10 %.
                fuse: high_explosive.then(|| ty.time_life - tof * (0.9 + 0.2 * rng.uniform())),
                id: crate::weapons::bullet_id(),
                arcade: false,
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

/// Whether the terrain leaves the line from `a` to `b` open (sampled every 25 m, 2 m margin).
pub(crate) fn clear_line(field: &HeightField, a: DVec3, b: DVec3) -> bool {
    let n = ((b - a).length() / 25.0).ceil().max(1.0) as usize;
    (1..n).all(|i| {
        let p = a.lerp(b, i as f64 / n as f64);
        field.height_at(p.x, p.y) < p.z - 2.0
    })
}
