//! Aircraft guns and bullets (`docs/behavior/weapons.md`).

use glam::{DMat3, DMat4, DQuat, DVec3, Mat4};
use il2_data::anim::Value;
use il2_formats::map::HeightField;
use std::collections::HashMap;
use std::sync::Arc;

/// All of a round's data; not every field is used yet.
#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct BulletType {
    pub mass: f64,
    /// `kalibr` as stored (an area-like figure used only for drag).
    pub kalibr: f64,
    pub speed: f64,
    /// Explosive charge (kg TNT) and its kind and radius.
    pub power: f64,
    pub power_type: i32,
    pub power_radius: f64,
    pub time_life: f64,
    /// Tracer colour as ARGB.
    pub trace_color: u32,
    pub trace_mesh: Option<String>,
    /// Drag factor: `dv = kv·|v|·v·dt`.
    pub kv: f64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct GunSpec {
    pub name: String,
    /// Seconds between rounds.
    pub shot_step: f64,
    /// Dispersion, degrees.
    pub max_delta_angle: f64,
    pub cannon: bool,
    pub trace_freq: u32,
    pub bullets: Vec<BulletType>,
    /// Sound preset while firing (`weapon.mgun_13_800`).
    pub sound: Option<String>,
    /// Converges sideways as well (`bUseHookAsRel`).
    pub hook_rel: bool,
}

impl GunSpec {
    pub fn from_value(name: &str, v: &Value) -> Option<Self> {
        let bullets: Vec<BulletType> = v
            .list("bullet")
            .iter()
            .map(|b| {
                let mass = b.num("massa").unwrap_or(0.01).max(1e-6);
                let kalibr = b.num("kalibr").unwrap_or(0.0);
                BulletType {
                    mass,
                    kalibr,
                    speed: b.num("speed").unwrap_or(800.0),
                    power: b.num("power").unwrap_or(0.0),
                    power_type: b.num("powerType").unwrap_or(0.0) as i32,
                    power_radius: b.num("powerRadius").unwrap_or(0.0),
                    time_life: b.num("timeLife").unwrap_or(2.0),
                    trace_color: b.num("traceColor").unwrap_or(0.0) as i64 as u32,
                    trace_mesh: b.str("traceMesh").map(str::to_owned),
                    kv: -1.346_275_1 * kalibr * kalibr / (8.0 * mass),
                }
            })
            .collect();
        if bullets.is_empty() {
            return None;
        }
        let freq = v.num("shotFreq").unwrap_or(10.0).max(0.001);
        Some(GunSpec {
            name: name.to_owned(),
            shot_step: 1.0 / freq,
            max_delta_angle: v.num("maxDeltaAngle").unwrap_or(0.0),
            cannon: v.num("bCannon").unwrap_or(0.0) != 0.0,
            trace_freq: (v.num("traceFreq").unwrap_or(1.0) as u32).max(1),
            bullets,
            sound: v.str("sound").map(str::to_owned),
            hook_rel: v.num("bUseHookAsRel").unwrap_or(0.0) != 0.0,
        })
    }
}

/// A gun mounted on the aircraft.
#[derive(Clone, Debug)]
pub struct Gun {
    pub spec: Arc<GunSpec>,
    /// The aircraft hook the gun sits on (`_MGUN01`, …).
    pub hook: Option<String>,
    /// Fired during the last step.
    pub firing: bool,
    /// Hook frame in body coordinates (fires along its +x).
    pub frame: Mat4,
    pub trigger: i32,
    pub ammo: i32,
    pub(crate) next_shot: f64,
    pub(crate) index: usize,
    pub(crate) count: u32,
}

/// Puts out of action the guns a hit destroyed (`setJamBullets(trigger, n)`: the `n`-th gun on
/// that trigger loses its ammunition).
pub fn jam(guns: &mut [Gun], jams: &[(i32, i32)]) {
    for &(trigger, n) in jams {
        if let Some(g) = guns
            .iter_mut()
            .filter(|g| g.trigger == trigger)
            .nth(n.max(0) as usize)
        {
            g.ammo = 0;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bullet {
    pub pos: DVec3,
    pub prev: DVec3,
    pub vel: DVec3,
    pub life: f64,
    pub spec: Arc<GunSpec>,
    pub kind: usize,
    pub tracer: bool,
    /// Index of the firing aircraft (to skip self-hits).
    pub owner: usize,
    /// Time fuse: explodes in the air when `life` falls to this (anti-aircraft shells).
    pub fuse: Option<f64>,
    /// Unique, increasing serial (track recording).
    pub id: u64,
    /// The player's round with Realistic Gunnery off: no drag, no drop, and near misses on
    /// enemies count (`Bullet` flag 0x40000000, `bulletAG`/`bulletKV` 0).
    pub arcade: bool,
}

static NEXT_BULLET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// A fresh bullet serial.
pub fn bullet_id() -> u64 {
    NEXT_BULLET.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Bullet {
    pub fn ty(&self) -> &BulletType {
        &self.spec.bullets[self.kind]
    }

    /// Kinetic energy, J.
    pub fn energy(&self) -> f64 {
        0.5 * self.ty().mass * self.vel.length_squared()
    }
}

/// Gun data cache: one evaluation per weapon class.
#[derive(Default)]
pub struct Armoury {
    specs: HashMap<String, Option<Arc<GunSpec>>>,
}

impl Armoury {
    pub fn gun(&mut self, classes: &il2_data::Classes, name: &str) -> Option<Arc<GunSpec>> {
        self.specs
            .entry(name.to_owned())
            .or_insert_with(|| match classes.gun_properties(name) {
                Ok(v) => GunSpec::from_value(name, &v).map(Arc::new),
                Err(e) => {
                    if std::env::var_os("IL2_TRACE").is_some() {
                        eprintln!("weapon {name}: {e}");
                    }
                    None
                }
            })
            .clone()
    }
}

/// Guns of one aircraft with a loadout applied.
pub fn mount(
    armoury: &mut Armoury,
    classes: &il2_data::Classes,
    weapons: &il2_data::AircraftWeapons,
    loadout: &str,
    hooks: &[(String, Mat4)],
) -> Vec<Gun> {
    let slots = weapons
        .loadouts
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(loadout))
        .or_else(|| weapons.loadouts.first())
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let Some((gun, count)) = slot else { continue };
        // Guns only for now; bombs, rockets and pylons are other weapon kinds.
        if !gun.starts_with("MGun") && !gun.starts_with("Cannon") {
            continue;
        }
        let Some(spec) = armoury.gun(classes, gun) else {
            continue;
        };
        let hook = weapons.hooks.get(i).cloned().unwrap_or_default();
        let Some((_, frame)) = hooks.iter().find(|(n, _)| n.eq_ignore_ascii_case(&hook)) else {
            continue;
        };
        // The belt starts before its first bullet type: the first round fired is type 0 (with
        // `traceFreq`, which counts from round 0, belts whose type 0 carries the tracer show it).
        let last = spec.bullets.len().saturating_sub(1);
        out.push(Gun {
            spec,
            firing: false,
            frame: *frame,
            trigger: weapons.triggers.get(i).copied().unwrap_or(0),
            ammo: *count,
            next_shot: 0.0,
            hook: Some(hook.clone()),
            index: last,
            count: 0,
        });
    }
    out
}

/// The player's convergence (`setConvDistance`, docs/behavior/weapons.md "Convergence"):
/// machine guns (trigger 0) to `mg` metres, cannons (trigger 1) to `cannon`; `los` is the
/// aircraft's `LOSElevation`, the sight line's height above the gun datum. Each gun pitches up
/// so that its rounds, dropping as they fly, cross the sight line at that distance; guns that
/// converge sideways (`bUseHookAsRel`) also turn towards the centre line.
pub fn converge(guns: &mut [Gun], mg: f64, cannon: f64, los: f64) {
    for g in guns.iter_mut() {
        let dist = match g.trigger {
            0 => mg,
            1 => cannon,
            _ => continue,
        };
        let p = g.frame.w_axis.truncate().as_dvec3();
        let (mut yaw, mut range) = (0.0, dist);
        if g.spec.hook_rel {
            yaw = (-p.y / dist).atan();
            range = (p.y * p.y + dist * dist).sqrt();
        }
        let b = &g.spec.bullets[0];
        let rise = drop_at(b.speed, b.kv, range) + los - p.z;
        let pitch = (rise / range).atan();
        let r = DQuat::from_rotation_z(yaw) * DQuat::from_rotation_y(-pitch);
        let axes = DMat3::from_quat(r) * DMat3::from_mat4(g.frame.as_dmat4());
        let mut m = DMat4::from_mat3(axes);
        m.w_axis = g.frame.as_dmat4().w_axis;
        g.frame = m.as_mat4();
    }
}

/// How far a round fired level falls over `range` metres, with the flight's drag and gravity.
fn drop_at(speed: f64, kv: f64, range: f64) -> f64 {
    let dt = 0.01;
    let (mut v, mut x, mut vz, mut z) = (speed, 0.0, 0.0, 0.0);
    while x < range && v > 1.0 {
        v += kv * v * v * dt;
        vz += 9.8 * dt;
        x += v * dt;
        z += vz * dt;
    }
    z
}

/// Gaussian random numbers (Box–Muller) from a small xorshift generator.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    /// Uniform in `a..b`.
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.uniform()
    }

    pub fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn gaussian(&mut self) -> f64 {
        let (u, v) = (self.uniform().max(1e-12), self.uniform());
        (-2.0 * u.ln()).sqrt() * (2.0 * std::f64::consts::PI * v).cos()
    }
}

/// Fires the guns whose trigger groups are pressed; returns the recoil impulse (body frame, N·s).
#[allow(clippy::too_many_arguments)]
pub fn fire(
    guns: &mut [Gun],
    triggers: &[bool; 4],
    pos: DVec3,
    ori: DQuat,
    vel: DVec3,
    dt: f64,
    rng: &mut Rng,
    owner: usize,
    out: &mut Vec<Bullet>,
) -> DVec3 {
    let mut recoil = DVec3::ZERO;
    for g in guns.iter_mut() {
        let pressed = triggers.get(g.trigger as usize).copied().unwrap_or(false);
        g.next_shot = (g.next_shot - dt).max(if pressed { -dt } else { 0.0 });
        g.firing = pressed && g.ammo > 0;
        if !pressed {
            continue;
        }
        while g.next_shot <= 0.0 && g.ammo > 0 {
            // Bullet types cycle; the counter is advanced before use (it starts on the last).
            g.index = (g.index + 1) % g.spec.bullets.len();
            let b = &g.spec.bullets[g.index];
            let d = g.spec.max_delta_angle;
            let yaw = (rng.gaussian() * d * 0.37)
                .clamp(-3.0 * d, 3.0 * d)
                .to_radians();
            let pitch = (rng.gaussian() * d * 0.173)
                .clamp(-2.0 * d, 2.0 * d)
                .to_radians();
            let axes = DMat3::from_mat4(g.frame.as_dmat4());
            let dir_body =
                axes * (DQuat::from_rotation_z(yaw) * DQuat::from_rotation_y(-pitch) * DVec3::X);
            let dir = (ori * dir_body).normalize();
            let muzzle = pos + ori * g.frame.w_axis.truncate().as_dvec3();
            // A round fired partway through the step has already flown the rest of it.
            let late = (-g.next_shot).clamp(0.0, dt);
            let v = dir * b.speed + vel;
            let start = muzzle + v * late;
            out.push(Bullet {
                pos: start,
                prev: muzzle,
                vel: v,
                life: b.time_life - late,
                spec: g.spec.clone(),
                kind: g.index,
                tracer: g.count.is_multiple_of(g.spec.trace_freq),
                owner,
                fuse: None,
                id: bullet_id(),
                arcade: false,
            });
            recoil -= dir_body * (b.mass * b.speed);
            g.count += 1;
            g.ammo -= 1;
            g.next_shot += g.spec.shot_step;
        }
    }
    recoil
}

/// What a bullet hit this step.
pub enum Hit {
    Ground(DVec3),
    /// A map object (index) at a point; whether it was destroyed.
    Object(usize, DVec3, bool),
    /// An aircraft (owner id, see `hitbox::Target::id`), the chunk node hit, the point and the
    /// collision parts the round passes through (`hitbox::Target::shot_trace`).
    Aircraft(usize, usize, DVec3, Vec<crate::hitbox::PartHit>),
    /// A time-fused shell burst in the air.
    Air(DVec3),
}

impl BulletType {
    /// The runtime's shot type for a hit: 1 shaped charge, 0 high explosive, 3 with filler, 2 plain.
    pub fn shot_type(&self) -> i32 {
        if self.power_radius > 0.0 {
            0
        } else if self.power > 0.0 {
            3
        } else {
            2
        }
    }
}

/// Moves bullets one step (drag and gravity), resolves hits on map objects and the ground, and
/// removes spent rounds.
pub fn advance(
    bullets: &mut Vec<Bullet>,
    dt: f64,
    field: &HeightField,
    objects: &mut crate::objects::MapObjects,
    rng: &mut Rng,
    targets: &[crate::hitbox::Target],
    hits: &mut Vec<(Bullet, Hit)>,
) {
    let mut i = 0;
    while i < bullets.len() {
        let b = &mut bullets[i];
        b.prev = b.pos;
        if !b.arcade {
            let kv = b.ty().kv;
            let speed = b.vel.length();
            b.vel += b.vel * (kv * dt * speed);
            b.vel.z -= 9.8 * dt;
        }
        b.pos += b.vel * dt;
        b.life -= dt;
        if b.fuse.is_some_and(|f| b.life <= f) {
            let at = b.pos;
            let b = bullets.swap_remove(i);
            hits.push((b, Hit::Air(at)));
            continue;
        }
        // Rounds of other machines and played-back tracks are for show.
        let visual = b.owner == usize::MAX;
        if let Some((id, node, at, parts)) =
            crate::hitbox::first_hit(targets, b.prev, b.pos, b.owner).filter(|_| !visual)
        {
            let b = bullets.swap_remove(i);
            hits.push((b, Hit::Aircraft(id, node, at, parts)));
            continue;
        }
        if b.arcade {
            if let Some((id, node, at, parts)) = crate::hitbox::arcade_hit(targets, b.prev, b.pos) {
                // An arcade hit strikes at twice the speed.
                let mut b = bullets.swap_remove(i);
                b.vel *= 2.0;
                hits.push((b, Hit::Aircraft(id, node, at, parts)));
                continue;
            }
        }
        if let Some((obj, at)) = objects.hit(b.prev, b.pos).filter(|_| !visual) {
            let at = DVec3::new(at.x, at.y, at.z.max(field.height_at(at.x, at.y)));
            let ty = b.ty().clone();
            let speed = b.vel.length();
            let mut killed = objects.shot(
                obj,
                at,
                0.5 * ty.mass * speed * speed,
                ty.shot_type(),
                speed,
                rng,
            );
            if ty.power > 0.0 && ty.power_radius > 0.0 {
                killed |= objects.explode(at, ty.power + 0.03 * ty.mass, ty.power_radius, rng) > 0;
            }
            let b = bullets.swap_remove(i);
            hits.push((b, Hit::Object(obj, at, killed)));
            continue;
        }
        let ground = field.height_at(b.pos.x, b.pos.y);
        if b.pos.z <= ground {
            // Point of impact along the segment.
            let g0 = field.height_at(b.prev.x, b.prev.y);
            let (h0, h1) = (b.prev.z - g0, b.pos.z - ground);
            let t = if (h0 - h1).abs() > 1e-6 {
                (h0 / (h0 - h1)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let at = b.prev.lerp(b.pos, t);
            let ty = b.ty().clone();
            // Tracer rounds without a blast may ricochet off a glancing hit.
            if ty.trace_mesh.is_some() && ty.power_radius == 0.0 {
                let n = ground_normal(field, at.x, at.y);
                let speed = b.vel.length();
                let dir = b.vel / speed.max(1e-9);
                let c = n.dot(dir);
                if c >= -0.25 && rng.uniform() - 0.666 >= -c {
                    let mut v = b.vel - n * (1.1 * n.dot(b.vel));
                    let side = dir.cross(n);
                    let r1 = rng.uniform() * 2.4 - 1.2;
                    v += side * (r1 * r1 * r1 * speed);
                    let r2 = rng.uniform() * 1.2;
                    v += n * (r2 * r2 * r2 * speed);
                    let v = v.normalize_or(n);
                    let keep = dir.dot(v);
                    b.vel = v * (keep * keep * speed);
                    b.pos = at + n * 0.05;
                    i += 1;
                    continue;
                }
            }
            if ty.power > 0.0 && ty.power_radius > 0.0 {
                objects.explode(at, ty.power + 0.03 * ty.mass, ty.power_radius, rng);
            }
            let b = bullets.swap_remove(i);
            hits.push((b, Hit::Ground(at)));
            continue;
        }
        if b.life <= 0.0 {
            bullets.swap_remove(i);
            continue;
        }
        i += 1;
    }
}

/// Moves bullets for show only (track playback): drag, gravity, gone at the ground or the end of
/// their life.
pub fn advance_visual(bullets: &mut Vec<Bullet>, dt: f64, field: &HeightField) {
    bullets.retain_mut(|b| {
        b.prev = b.pos;
        let speed = b.vel.length();
        b.vel += b.vel * (b.ty().kv * dt * speed);
        b.vel.z -= 9.8 * dt;
        b.pos += b.vel * dt;
        b.life -= dt;
        b.life > 0.0
            && b.pos.z > field.height_at(b.pos.x, b.pos.y)
            && !b.fuse.is_some_and(|f| b.life <= f)
    });
}

fn ground_normal(field: &HeightField, x: f64, y: f64) -> DVec3 {
    let e = 1.0;
    DVec3::new(
        field.height_at(x - e, y) - field.height_at(x + e, y),
        field.height_at(x, y - e) - field.height_at(x, y + e),
        2.0 * e,
    )
    .normalize()
}

/// A bomb fuze's delays (`fixedDelay`, `minDelay`…`maxDelay`).
#[derive(Clone, Debug, PartialEq)]
pub enum Delays {
    None,
    Fixed(Vec<f64>),
    Range(f64, f64),
}

/// A bomb fuze class (`Fuze`, docs/behavior/weapons.md, "Fuzes").
#[derive(Clone, Debug)]
pub struct FuzeSpec {
    /// The class's short name (`Fuze_EL_AZ25`).
    pub class: String,
    /// `type`: 0 instant, 1 delay, 2 low level, 3 long delay, 4 electric, 5 electric (sea),
    /// 6 electric long delay, 7 electric air burst, 8 barometric.
    pub kind: i32,
    /// `armingTime`, seconds (2 without it).
    pub arming: f64,
    /// `airTravelToArm`, metres (−1 without it: armed by time).
    pub air_travel: f64,
    pub delays: Delays,
    /// `dateStart`, `dateEnd` (yyyymmdd).
    pub dates: (u32, u32),
    /// `fuzeSelectionMode`: the fuze has a mode switch in the cockpit.
    pub selection_mode: i32,
    /// Electric fuzes (`Fuze_EL_AZ`): for the instant, short-delay and long-delay modes, the
    /// window in which the capacitor charges (ms after release, `getProbableArmingMin`/`Max`)
    /// and the detonation delay (s, `getDetonationDelay`).
    pub el_az: Option<[(f64, f64, f64); 3]>,
}

impl FuzeSpec {
    fn load(classes: &il2_data::Classes, full: &str) -> Option<FuzeSpec> {
        let p = classes.class_properties(full);
        if p.is_empty() {
            return None;
        }
        let num = |k: &str| match p.get(k) {
            Some(Value::Num(v)) => Some(*v),
            _ => None,
        };
        let delays = match (num("minDelay"), num("maxDelay"), p.get("fixedDelay")) {
            (Some(a), Some(b), _) if a != -1.0 || b != -1.0 => Delays::Range(a, b),
            (_, _, Some(Value::List(l))) => Delays::Fixed(
                l.iter()
                    .filter_map(|v| match v {
                        Value::Num(n) => Some(*n),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => Delays::None,
        };
        let el_az = classes
            .lineage(full)
            .iter()
            .any(|c| c.ends_with("Fuze_EL_AZ"))
            .then(|| {
                std::array::from_fn(|m| {
                    let f = [("releasedBombMode", m as i32 + 1)];
                    let get = |name: &str, desc: &str| {
                        classes.method_number(full, name, desc, &f).unwrap_or(0.0)
                    };
                    (
                        get("getProbableArmingMin", "()I"),
                        get("getProbableArmingMax", "()I"),
                        get("getDetonationDelay", "()F"),
                    )
                })
            });
        Some(FuzeSpec {
            class: full.rsplit('.').next().unwrap_or(full).to_owned(),
            kind: num("type").unwrap_or(0.0) as i32,
            arming: num("armingTime").unwrap_or(2000.0) / 1000.0,
            air_travel: num("airTravelToArm").unwrap_or(-1.0),
            delays,
            dates: (
                num("dateStart").unwrap_or(0.0) as u32,
                num("dateEnd").unwrap_or(19_999_999.0) as u32,
            ),
            selection_mode: num("fuzeSelectionMode").unwrap_or(0.0) as i32,
            el_az,
        })
    }

    /// Whether `delay` is one this fuze can be set to.
    fn takes(&self, delay: f64) -> bool {
        match &self.delays {
            Delays::Range(a, b) => delay >= *a && delay <= *b,
            Delays::Fixed(v) => {
                v.first().is_none_or(|f| delay >= *f) && v.last().is_none_or(|l| delay <= *l)
            }
            Delays::None => true,
        }
    }

    /// The nearest delay this fuze can be set to.
    fn clamp_delay(&self, delay: f64) -> f64 {
        match &self.delays {
            Delays::Range(a, b) => delay.clamp(*a, *b),
            Delays::Fixed(v) if v.is_empty() => 0.0,
            Delays::Fixed(v) => *v
                .iter()
                .min_by(|a, b| (*a - delay).abs().total_cmp(&(*b - delay).abs()))
                .expect("not empty"),
            Delays::None => 0.0,
        }
    }

    /// The delays the arming screen offers (`addDelayValues`): the fixed ones, or the range in
    /// steps of 0.5 s (0.1 s under half a second, 5 s over 30 s) and its end.
    pub fn delay_choices(&self) -> Vec<f64> {
        match &self.delays {
            Delays::Fixed(v) => v.clone(),
            Delays::Range(a, b) => {
                let step = if b - a < 0.5 {
                    0.1
                } else if b - a > 30.0 {
                    5.0
                } else {
                    0.5
                };
                let mut out = Vec::new();
                let mut x = *a;
                while x < *b {
                    out.push(x);
                    x += step;
                }
                out.push(*b);
                out
            }
            Delays::None => Vec::new(),
        }
    }

    /// `isFuzeArmed` at impact, `t` seconds and `travelled` metres after release. An electric
    /// fuze whose capacitor hasn't charged in its mode falls back to the long delay
    /// (`switchToBackupMode`), which `mode` then holds.
    fn armed(&self, mode: &mut u8, t: f64, travelled: f64, rng: &mut Rng) -> bool {
        if let Some(tab) = &self.el_az {
            let ms = t * 1000.0;
            loop {
                let (lo, hi, _) = tab[(*mode as usize).clamp(1, 3) - 1];
                let armed = if ms < lo {
                    false
                } else if ms > hi {
                    true
                } else {
                    let span = hi - lo;
                    rng.uniform() < (ms - span) / span + 0.1
                };
                if armed {
                    return true;
                }
                if *mode == 3 {
                    return false;
                }
                *mode = 3;
            }
        }
        if self.air_travel == 0.0 {
            true
        } else if self.air_travel < 0.0 {
            t >= self.arming
        } else {
            travelled >= self.air_travel
        }
    }
}

/// `Fuze.selectFuze`: of a bomb's fuzes, the last of type `kind` that takes `delay` and is in
/// service on `date`; else the first fuze (or, asked for type 1 or 2, the last of the other),
/// with the delay brought into its range. Returns the fuze and its delay.
pub fn select_fuze(
    fuzes: &[Arc<FuzeSpec>],
    kind: i32,
    delay: f64,
    date: u32,
) -> Option<(Arc<FuzeSpec>, f64)> {
    let mut chosen = None;
    let mut fallback = 0;
    for (i, f) in fuzes.iter().enumerate() {
        if f.kind != kind {
            if (kind == 2 && f.kind == 1) || (kind == 1 && f.kind == 2) {
                fallback = i;
            }
        } else if f.takes(delay) && date >= f.dates.0 && date <= f.dates.1 {
            chosen = Some(f.clone());
        }
    }
    match chosen {
        Some(f) => Some((f, delay)),
        None => {
            let f = fuzes.get(fallback)?.clone();
            let d = f.clamp_delay(delay);
            Some((f, d))
        }
    }
}

/// The fuze types the arming screen offers for a bomb (`populateFuzes`): those of its fuzes in
/// service on `date`, or the first fuze's type when none is.
pub fn fuze_types(fuzes: &[Arc<FuzeSpec>], date: u32) -> Vec<i32> {
    let mut out: Vec<i32> = fuzes
        .iter()
        .filter(|f| date >= f.dates.0 && date <= f.dates.1)
        .map(|f| f.kind)
        .collect();
    if out.is_empty() {
        out.extend(fuzes.first().map(|f| f.kind));
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// A bomb or rocket type (`docs/behavior/weapons.md`, "Bombs and rockets").
#[derive(Clone, Debug)]
pub struct OrdnanceSpec {
    pub name: String,
    /// The rack holds a cassette (`cassette`): a release takes one round from it and goes on to
    /// the next rack, where a plain rack stops the search.
    pub cassette: bool,
    /// Seconds after release before the fuze is armed (Bomb Fuzes), for bombs without a fuze
    /// list of their own.
    pub arm_time: f64,
    /// The bomb's own fuzes (`fuze`), if it lists any.
    pub fuzes: Vec<Arc<FuzeSpec>>,
    pub rocket: bool,
    pub mesh: Option<String>,
    pub mass: f64,
    pub mass_end: f64,
    pub kalibr: f64,
    /// kg TNT, its kind (0 splash, 1 splinters, 2 napalm) and blast radius (m).
    pub power: f64,
    pub power_type: i32,
    pub radius: f64,
    /// Rocket thrust (N), burn and life time (s).
    pub force: f64,
    pub time_fire: f64,
    pub time_life: f64,
    /// Seconds between releases from one slot.
    pub shot_step: f64,
    /// Torpedoes run in the water once they enter it.
    pub torpedo: Option<TorpedoSpec>,
    /// A guided bomb (`RocketBomb`): the Hs 293 rocket bomb, or the Fritz X.
    pub guided: bool,
    /// The unpowered Fritz X (`RocketFritzX`).
    pub fritz: bool,
}

/// A guided rocket bomb's link to the aircraft steering it (`RocketHS_293`): the owner's id, the
/// point it steers for, its dead band (m) and whether the owner can still steer.
#[derive(Clone, Debug, Default)]
pub struct Guide {
    pub owner: usize,
    /// The ground unit it was launched at (`doStart` takes the owner's target then).
    pub unit: Option<usize>,
    pub target: Option<DVec3>,
    pub dead_band: f64,
    /// Whether the owner can steer it now.
    pub owner_ok: bool,
    /// Whether the owner is still in the world; without it the bomb bursts.
    pub here: bool,
}

/// A torpedo's run (`Torpedo`): speed, how long it runs, the push it gets on release, the time
/// in water before it is armed, and the drop the AI flies for it.
#[derive(Clone, Debug, PartialEq)]
pub struct TorpedoSpec {
    pub velocity: f64,
    pub travel_time: f64,
    pub starting_speed: f64,
    pub arming_time: f64,
    /// km/h and m.
    pub drop_speed: f64,
    pub drop_altitude: f64,
    /// Gyro turn rate on entering the water, degrees per runtime tick (0.03 s).
    pub turn_speed: f32,
    /// The circling torpedoes (`BombParaTorp`, `BombTorpFFF`): the speed they settle to on
    /// entering the water, how much the turn rate drops a tick and its floor, and the way
    /// they turn (−1 left of their run, +1 right).
    pub circling: Option<Circling>,
    /// Water entry limits with Fragile Torpedoes (`impactAngleMin`, `impactAngleMax` in
    /// degrees, `impactSpeed` in m/s; 1 when the class chain gives none), and whether it is a
    /// parachute torpedo (never fragile).
    pub impact_angle: (f64, f64),
    pub impact_speed: f64,
    pub para: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circling {
    pub entry_speed: f64,
    pub decay: f32,
    pub min_turn: f32,
    pub dir: f32,
}

/// A bomb rack or rocket rail with its remaining rounds.
#[derive(Clone, Debug)]
pub struct Store {
    pub spec: Arc<OrdnanceSpec>,
    pub frame: Mat4,
    pub trigger: i32,
    pub count: i32,
    pub(crate) next: f64,
    /// Carried in a bomb bay (hook `_BombSpawn…`): its doors open to release it.
    pub in_bay: bool,
    /// The player's rocket lifetime (`setRocketTimeLife`), instead of the rocket's own.
    pub life: Option<f64>,
    /// The player's bomb fuze delay (`setBombDelay`), seconds.
    pub delay: f64,
    /// The fuze the bombs carry (Bomb Fuzes), and an electric fuze's mode switch (1 instant,
    /// 2 short delay, 3 long delay; `Fuze_EL_AZ.selectedFuzeMode`).
    pub fuze: Option<Arc<FuzeSpec>>,
    pub el_mode: u8,
    /// The hook it hangs on, and where that is: on a wing, on the fuselage, or elsewhere.
    pub hook: String,
    pub place: Place,
    /// Released by the player's release modes (`ReleaseModes`) instead of while the trigger is
    /// held, and the rounds those have asked for.
    pub(crate) moded: bool,
    pub(crate) pending: i32,
}

/// Where a rack hangs (`Controls.isWingBomb` / `isFuselageBomb`): its hook's chunk name starts
/// with `wing` or `cf`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Place {
    Wing,
    Fuselage,
    #[default]
    Other,
}

impl Place {
    pub fn of_chunk(chunk: &str) -> Place {
        let c = chunk.to_ascii_lowercase();
        if c.starts_with("wing") {
            Place::Wing
        } else if c.starts_with("cf") {
            Place::Fuselage
        } else {
            Place::Other
        }
    }
}

/// Bomb train delays, milliseconds (`Controls.bombTrainDelays`).
pub const TRAIN_DELAYS: [u32; 11] = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000];

/// The player's bomb and rocket release modes (`Controls.bombReleaseMode`,
/// `rocketReleaseMode`, the intervalometer's train), `docs/behavior/weapons.md`.
#[derive(Clone, Debug)]
pub struct ReleaseModes {
    /// 0 salvo, 1 single (wings first), 2 single (fuselage first), 3 pairs (wings first),
    /// 4 pairs (fuselage first), 5 train.
    pub bomb: u8,
    /// 0 salvo, 1 single, 2 pairs.
    pub rocket: u8,
    pub train_amount: i32,
    pub train_delay: usize,
    /// The defaults have been set (`setBombModeDefaults`, on the first step).
    pub ready: bool,
    held: [bool; 4],
    /// Bombs dropped in the train under way, and the time since the last.
    train_released: i32,
    train_since: f64,
    train_on: bool,
    /// A rocket salvo under way, and the time since its last ripple.
    salvo_on: bool,
    salvo_since: f64,
}

impl Default for ReleaseModes {
    fn default() -> Self {
        ReleaseModes {
            bomb: 3,
            rocket: 2,
            train_amount: 1,
            train_delay: 0,
            ready: false,
            held: [false; 4],
            train_released: 0,
            train_since: 0.0,
            train_on: false,
            salvo_on: false,
            salvo_since: 0.0,
        }
    }
}

/// The rounds left on the moded racks of a trigger, not yet asked for.
fn rounds(stores: &[Store], trigger: i32) -> i32 {
    stores
        .iter()
        .filter(|s| s.moded && s.trigger == trigger)
        .map(|s| s.count - s.pending)
        .sum()
}

impl ReleaseModes {
    /// The bomb train is dropping (`isTrainStillDropping`).
    pub fn train_dropping(&self) -> bool {
        self.bomb == 5 && self.train_on && self.train_released > 0
    }

    /// `setRocketModeDefaults` / `setBombModeDefaults`: single for four-rocket racks, guided
    /// bombs and flares; the train for a bomber with an intervalometer; the train shares the
    /// bombs between the route's bombing waypoints, 200 ms apart.
    pub fn set_defaults(&mut self, stores: &mut [Store], intervalometer: bool, bomb_points: usize) {
        self.ready = true;
        for s in stores.iter_mut() {
            s.moded = (s.trigger == 2 || s.trigger == 3) && !s.spec.name.contains("FuelTank");
        }
        let live = |t: i32| {
            stores
                .iter()
                .filter(move |s| s.moded && s.trigger == t && s.count > 0)
        };
        if live(2).any(|s| s.spec.name.starts_with("RocketGunX4")) {
            self.rocket = 1;
        }
        if live(3).any(|s| s.spec.guided || s.spec.name.starts_with("FlareBombGun")) {
            self.bomb = 1;
            return;
        }
        if intervalometer {
            self.bomb = 5;
        }
        self.train_amount = (rounds(stores, 3) / bomb_points.max(1) as i32).max(1);
        self.train_delay = TRAIN_DELAYS.iter().position(|&d| d >= 200).unwrap_or(0);
    }

    /// Wing and fuselage racks with bombs left.
    fn places(stores: &[Store]) -> (bool, bool) {
        let live = |p| {
            stores
                .iter()
                .any(|s| s.moded && s.trigger == 3 && s.count > s.pending && s.place == p)
        };
        (live(Place::Wing), live(Place::Fuselage))
    }

    /// The next bomb release mode (`toggleBombReleaseMode`); the control log key, or none when
    /// it can't change (a train dropping, fewer than two bombs).
    pub fn toggle_bomb(&mut self, stores: &[Store], intervalometer: bool) -> Option<&'static str> {
        if self.train_dropping() || rounds(stores, 3) <= 1 {
            return None;
        }
        let (wing, fus) = Self::places(stores);
        let mut m = self.bomb + 1;
        if (m == 2 || m == 4) && wing != fus {
            m += 1;
        }
        if m > 5 || m == 5 && !intervalometer {
            m = 0;
        }
        if m == 5 {
            self.train_on = false;
            self.train_released = 0;
        }
        self.bomb = m;
        let both = wing && fus;
        Some(match (m, both) {
            (0, _) => "BombReleaseSalvo",
            (1, true) => "BombReleaseSingleWF",
            (2, true) => "BombReleaseSingleFF",
            (1 | 2, false) => "BombReleaseSingle",
            (3, true) => "BombReleasePairsWF",
            (4, true) => "BombReleasePairsFF",
            (3 | 4, false) => "BombReleasePairs",
            _ => "BombReleaseTrain",
        })
    }

    /// The next rocket release mode (`toggleRocketReleaseMode`); none with fewer than two
    /// rockets.
    pub fn toggle_rocket(&mut self, stores: &[Store]) -> Option<&'static str> {
        if rounds(stores, 2) <= 1 {
            return None;
        }
        self.rocket = (self.rocket + 1) % 3;
        self.salvo_on = false;
        Some(match self.rocket {
            0 => "RocketReleaseSalvo",
            1 => "RocketReleaseSingle",
            _ => "RocketReleasePairs",
        })
    }

    /// More bombs in the train (`toggleBombTrainAmount`): switches to the train, wraps to one
    /// past the bombs left. The amount, whether that is all of them, and whether the mode
    /// switched to the train.
    pub fn toggle_train_amount(&mut self, stores: &[Store]) -> Option<(i32, bool, bool)> {
        let n = rounds(stores, 3);
        if self.train_dropping() || n <= 1 {
            return None;
        }
        let switched = std::mem::replace(&mut self.bomb, 5) != 5;
        self.train_amount += 1;
        if self.train_amount > n {
            self.train_amount = 1;
        }
        Some((self.train_amount, self.train_amount == n, switched))
    }

    /// The next train delay (`toggleBombTrainDelay`), milliseconds, and whether the mode
    /// switched to the train.
    pub fn toggle_train_delay(&mut self, stores: &[Store]) -> Option<(u32, bool)> {
        if self.train_dropping() || rounds(stores, 3) <= 1 {
            return None;
        }
        let switched = std::mem::replace(&mut self.bomb, 5) != 5;
        self.train_delay = (self.train_delay + 1) % TRAIN_DELAYS.len();
        Some((TRAIN_DELAYS[self.train_delay], switched))
    }

    /// One pass over a trigger's racks (`weaponReleaseCycle`): from rack `start`, every
    /// `step`th, asks for a round (salvo: all of them) from the first with any left that the
    /// mode doesn't skip; plain racks end the pass, cassettes go on. The rounds asked for.
    /// `places` is wing and fuselage bombs left, taken once before the press's passes.
    fn cycle(
        stores: &mut [Store],
        trigger: i32,
        mode: u8,
        start: usize,
        step: usize,
        (wing, fus): (bool, bool),
    ) -> i32 {
        let idx: Vec<usize> = (0..stores.len())
            .filter(|&i| stores[i].moded && stores[i].trigger == trigger)
            .collect();
        let bombs = trigger == 3;
        let mut asked = 0;
        let mut k = start;
        while k < idx.len() {
            let i = idx[k];
            let s = &stores[i];
            let left = s.count - s.pending;
            let skip = bombs
                && mode != 0
                && mode != 5
                && (fus && (mode == 2 || mode == 4) && s.place == Place::Wing
                    || wing && (mode == 1 || mode == 3) && s.place == Place::Fuselage);
            if left > 0 && !skip {
                let s = &mut stores[i];
                if mode == 0 {
                    s.pending += left;
                    asked += left;
                } else {
                    s.pending += 1;
                    asked += 1;
                    // A bay rack's partner on the next hook (`…a`) lets go with it.
                    if bombs && s.hook.to_ascii_lowercase().starts_with("_bombspawn") {
                        if let Some(&j) = idx.get(k + 1) {
                            let p = &mut stores[j];
                            if p.hook.ends_with('a') && p.count > p.pending {
                                p.pending += 1;
                                asked += 1;
                            }
                        }
                    }
                }
                let plain = !stores[i].spec.cassette;
                if plain && (!bombs || mode != 0) {
                    return asked;
                }
            }
            k += step;
        }
        asked
    }

    /// Turns the player's trigger presses into rounds asked of the racks (`doBombRelease`,
    /// `doRocketRelease`). A press acts once; `sight` is the bomb sight holding the bomb
    /// trigger, which acts every step as the original's does.
    pub fn update(&mut self, stores: &mut [Store], triggers: &[bool; 4], sight: bool, dt: f64) {
        let pressed = |t: usize, held: &[bool; 4]| triggers[t] && (!held[t] || t == 3 && sight);
        let (bomb_press, rocket_press) = (pressed(3, &self.held), pressed(2, &self.held));
        self.held = *triggers;
        self.train_since += dt;
        self.salvo_since += dt;
        // Bombs.
        if self.bomb == 5 {
            if bomb_press && !self.train_on {
                self.train_on = true;
                self.train_released = 0;
            }
            if self.train_on
                && (self.train_released == 0
                    || self.train_since * 1000.0 >= f64::from(TRAIN_DELAYS[self.train_delay]))
            {
                let n = Self::cycle(stores, 3, 5, 0, 1, (false, false));
                if n > 0 {
                    self.train_released += n;
                    self.train_since = 0.0;
                }
                if n == 0 || self.train_released >= self.train_amount {
                    self.train_on = false;
                    self.train_released = 0;
                }
            }
        } else if bomb_press {
            let places = Self::places(stores);
            match self.bomb {
                3 | 4 => {
                    Self::cycle(stores, 3, self.bomb, 0, 2, places);
                    Self::cycle(stores, 3, self.bomb, 1, 2, places);
                }
                m => {
                    Self::cycle(stores, 3, m, 0, 1, places);
                }
            }
        }
        // Rockets.
        if rocket_press && self.rocket == 0 {
            self.salvo_on = true;
            self.salvo_since = f64::MAX;
        }
        if self.salvo_on {
            if self.salvo_since >= 0.1 {
                self.salvo_since = 0.0;
                let none = (false, false);
                let n =
                    Self::cycle(stores, 2, 0, 0, 2, none) + Self::cycle(stores, 2, 0, 1, 2, none);
                if n == 0 {
                    self.salvo_on = false;
                }
            }
        } else if rocket_press {
            let none = (false, false);
            if self.rocket == 1 {
                Self::cycle(stores, 2, 1, 0, 1, none);
            } else {
                Self::cycle(stores, 2, 2, 0, 2, none);
                Self::cycle(stores, 2, 2, 1, 2, none);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Projectile {
    pub spec: Arc<OrdnanceSpec>,
    pub pos: DVec3,
    pub prev: DVec3,
    pub vel: DVec3,
    /// Nose direction.
    pub dir: DVec3,
    rot_axis: DVec3,
    mass: f64,
    dm: f64,
    t: f64,
    /// Running in the water (torpedoes), and since when.
    running: Option<f64>,
    /// Guided rocket bombs steered by an AI aircraft.
    pub guide: Option<Guide>,
    /// Torpedoes: the gyro angle set on the aircraft that dropped it (`TypeHasToKG`, degrees,
    /// + right), and the gyro's angle and turn rate now.
    pub gyro_set: f32,
    gyro: f32,
    turn: f32,
    /// Who released it: 0 the player, 1 + n AI aircraft n (`usize::MAX` unknown).
    pub owner: usize,
    /// Seconds before it bursts in the air (rockets) or ends.
    life: f64,
    /// A delayed fuze: seconds from impact to explosion, and whether it lies there waiting.
    delay: f64,
    parked: bool,
    /// The bomb's fuze and its mode, and where it was released.
    fuze: Option<(Arc<FuzeSpec>, u8)>,
    start: DVec3,
    /// Its strike was counted for the player's statistics.
    counted: bool,
    /// Sent to the other pilots of a network game, or came from one.
    pub shared: bool,
    /// Jettisoned (`Bomb.setJettisoned`): never armed, it breaks up where it lands.
    pub jettisoned: bool,
}

impl Projectile {
    /// What the other pilots of a network game are sent of it.
    pub fn spawn(&self) -> crate::track::OrdnanceSpawn {
        crate::track::OrdnanceSpawn {
            gun: self.spec.name.clone(),
            pos: self.pos,
            vel: self.vel.as_vec3(),
            dir: self.dir.as_vec3(),
            delay: self.delay as f32,
            life: self.life as f32,
            jettisoned: self.jettisoned,
        }
    }

    /// Another pilot's bomb or rocket, from what was sent of it (its owner unknown).
    pub fn remote(spec: Arc<OrdnanceSpec>, o: &crate::track::OrdnanceSpawn) -> Projectile {
        let dm = if spec.time_fire <= 0.0 {
            0.0
        } else if spec.guided {
            (spec.mass - spec.mass_end) / spec.time_fire
        } else if spec.rocket {
            (spec.mass - spec.mass_end) / (spec.time_fire / 0.03)
        } else {
            0.0
        };
        let pos = o.pos;
        Projectile {
            owner: usize::MAX,
            counted: false,
            shared: true,
            jettisoned: o.jettisoned,
            mass: spec.mass,
            spec,
            pos,
            prev: pos,
            vel: o.vel.as_dvec3(),
            dir: o.dir.as_dvec3().normalize_or(DVec3::X),
            rot_axis: DVec3::ZERO,
            dm,
            t: 0.0,
            running: None,
            guide: None,
            gyro_set: 0.0,
            gyro: 0.0,
            turn: 0.0,
            life: f64::from(o.life),
            delay: f64::from(o.delay),
            parked: false,
            fuze: None,
            start: pos,
        }
    }

    /// Whether this is a guided rocket bomb steered by aircraft `owner`.
    pub fn guided_by(&self, owner: usize) -> bool {
        self.guide.as_ref().is_some_and(|g| g.owner == owner)
    }
}

fn num(p: &HashMap<String, Value>, k: &str, d: f64) -> f64 {
    match p.get(k) {
        Some(Value::Num(n)) => *n,
        _ => d,
    }
}

/// Data of a bomb or rocket weapon class (`BombGunSC250`, `RocketGunRS82`), with its round class.
pub fn ordnance(classes: &il2_data::Classes, gun: &str) -> Option<OrdnanceSpec> {
    let rocket = gun.starts_with("RocketGun");
    // External fuel tanks (`FuelTankGun`) are carried like bombs, on their own trigger.
    if !rocket && !gun.starts_with("BombGun") && !gun.starts_with("FuelTankGun") {
        return None;
    }
    let gp = classes.class_properties(&format!("com.maddox.il2.objects.weapons.{gun}"));
    let Some(Value::Str(round)) = gp.get("bulletClass") else {
        return None;
    };
    let p = classes.class_properties(round);
    let mass = num(&p, "massa", 6.8);
    let torpedo = classes
        .lineage(round)
        .iter()
        .any(|c| c == "Torpedo")
        .then(|| TorpedoSpec {
            velocity: num(&p, "velocity", 1.0),
            // Whole seconds, as the runtime truncates them to milliseconds.
            travel_time: num(&p, "traveltime", 1.0).trunc(),
            starting_speed: num(&p, "startingspeed", 0.0),
            arming_time: num(&p, "armingTime", 1.0).trunc(),
            drop_speed: num(&p, "dropSpeed", 370.0),
            drop_altitude: num(&p, "dropAltitude", 50.0),
            turn_speed: 0.1,
            circling: None,
            impact_angle: (1.0, 1.0),
            impact_speed: 1.0,
            para: false,
        })
        .map(|mut t| {
            // `Torpedo.surface` and `interpolateTick`.
            let line = classes.lineage(round);
            let is = |c: &str| line.iter().any(|l| l == c);
            // `Property` values come from the nearest class in the chain that sets them.
            let inherited = |k: &str| {
                line.iter().find_map(|c| {
                    match classes
                        .class_properties(&format!("com.maddox.il2.objects.weapons.{c}"))
                        .get(k)
                    {
                        Some(Value::Num(n)) => Some(*n),
                        _ => None,
                    }
                })
            };
            t.impact_angle = (
                inherited("impactAngleMin").unwrap_or(1.0),
                inherited("impactAngleMax").unwrap_or(1.0),
            );
            t.impact_speed = inherited("impactSpeed").unwrap_or(1.0);
            t.para = is("BombParaTorp");
            if is("BombTorpFFF1") {
                t.turn_speed = 0.12;
                t.circling = Some(Circling {
                    entry_speed: 5.2,
                    decay: 7.8e-6,
                    min_turn: 0.0084,
                    dir: -1.0,
                });
            } else if is("BombParaTorp") {
                t.turn_speed = if is("BombTorpFFF") { 0.1 } else { 0.08 };
                t.circling = Some(Circling {
                    entry_speed: 5.0,
                    decay: 1.0e-5,
                    min_turn: 0.05,
                    dir: if is("BombTorp45_36AV_A1") { -1.0 } else { 1.0 },
                });
            }
            t
        });
    let line = classes.lineage(round);
    // The fuze's arming time (`Fuze.selectFuze` with the default fuze type): SC 50 carries
    // the El.AZ 25 (1 s), the Parafrag 8 the M120 (2.5 s), every other bomb a generic fuze of
    // 1 s below 75 kg and 2 s from there.
    let arm_time = if line.iter().any(|c| c == "BombSC50") {
        1.0
    } else if line.iter().any(|c| c == "BombParafrag8") {
        2.5
    } else if mass < 75.0 {
        1.0
    } else {
        2.0
    };
    let fuzes: Vec<Arc<FuzeSpec>> = match p.get("fuze") {
        Some(Value::List(l)) => l
            .iter()
            .filter_map(|v| match v {
                Value::Str(c) => FuzeSpec::load(classes, c).map(Arc::new),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let guided = classes.lineage(round).iter().any(|c| c == "RocketBomb");
    let fritz = classes.lineage(round).iter().any(|c| c == "RocketFritzX");
    Some(OrdnanceSpec {
        arm_time,
        fuzes,
        guided,
        fritz,
        name: gun.to_owned(),
        cassette: num(&gp, "cassette", 0.0) != 0.0,
        rocket,
        mesh: match p.get("mesh") {
            Some(Value::Str(m)) => Some(m.clone()),
            _ => None,
        },
        mass,
        mass_end: num(&p, "massaEnd", 2.52),
        kalibr: num(&p, "kalibr", 0.082),
        power: num(&p, "power", if rocket { 1000.0 } else { 0.0 }),
        power_type: num(&p, "powerType", 0.0) as i32,
        radius: num(&p, "radius", if rocket { 0.0 } else { 7.07 * mass.sqrt() }),
        force: num(&p, "force", 500.0),
        time_fire: num(&p, "timeFire", 4.0),
        // `RocketGunHS_293` and `RocketGunFritzX` give their bombs 30 s.
        time_life: if guided {
            30.0
        } else {
            num(&p, "timeLife", if rocket { 45.0 } else { 120.0 })
        },
        shot_step: 1.0 / num(&gp, "shotFreq", 1.0).max(0.001),
        torpedo,
    })
}

/// Bomb racks and rocket rails of a loadout.
pub fn mount_stores(
    classes: &il2_data::Classes,
    weapons: &il2_data::AircraftWeapons,
    loadout: &str,
    hooks: &[(String, Mat4)],
) -> Vec<Store> {
    let slots = weapons
        .loadouts
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(loadout))
        .or_else(|| weapons.loadouts.first())
        .map(|(_, s)| s.clone())
        .unwrap_or_default();
    let mut cache: HashMap<String, Option<Arc<OrdnanceSpec>>> = HashMap::new();
    let mut out = Vec::new();
    for (i, slot) in slots.iter().enumerate() {
        let Some((gun, count)) = slot else { continue };
        let Some(spec) = cache
            .entry(gun.clone())
            .or_insert_with(|| ordnance(classes, gun).map(Arc::new))
            .clone()
        else {
            continue;
        };
        let hook = weapons.hooks.get(i).cloned().unwrap_or_default();
        let frame = hooks
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&hook))
            .map_or(Mat4::IDENTITY, |(_, f)| *f);
        out.push(Store {
            frame,
            trigger: weapons.triggers.get(i).copied().unwrap_or(3),
            count: (*count).max(1),
            next: 0.0,
            in_bay: hook.to_ascii_lowercase().starts_with("_bombspawn"),
            life: None,
            delay: 0.0,
            // `selectFuzeAutomatically` with the default type.
            fuze: select_fuze(&spec.fuzes, 0, 0.0, 0).map(|f| f.0),
            el_mode: 1,
            hook,
            place: Place::Other,
            moded: false,
            pending: 0,
            spec,
        });
    }
    out
}

/// Jettisons the bombs and torpedoes (`Aircraft.dropExternalStores`; not drop tanks, rockets or
/// guided bombs): every rack lets go of all it holds, unarmed; with none, the WfrGr 21 tubes
/// go. Whether anything went, and whether from a bomb bay (its doors open).
pub fn jettison(
    stores: &mut [Store],
    pos: DVec3,
    ori: DQuat,
    vel: DVec3,
    rng: &mut Rng,
    out: &mut Vec<Projectile>,
) -> (bool, bool) {
    let before = out.len();
    let mut from_bay = false;
    for st in stores.iter_mut() {
        let sp = &st.spec;
        if sp.rocket || sp.guided || sp.name.contains("FuelTank") || st.count <= 0 {
            continue;
        }
        let (trigger, moded) = (st.trigger, st.moded);
        st.trigger = 3;
        st.moded = false;
        st.pending = 0;
        while st.count > 0 {
            st.next = 0.0;
            from_bay |= release(
                std::slice::from_mut(st),
                &[false, false, false, true],
                pos,
                ori,
                vel,
                0.0,
                rng,
                out,
            );
        }
        (st.trigger, st.moded) = (trigger, moded);
    }
    for p in &mut out[before..] {
        p.jettisoned = true;
    }
    // No bomb went: the WfrGr 21 rocket tubes are dropped instead, with their rockets
    // (`dropWfrGr21`).
    if out.len() == before {
        let mut dropped = false;
        for st in stores.iter_mut() {
            if st.spec.name.contains("WfrGr21") && st.count != 0 {
                st.count = 0;
                dropped = true;
            }
        }
        return (dropped, false);
    }
    (true, from_bay)
}

/// Releases bombs (trigger 3) and fires rockets (trigger 2). True when something left a bomb
/// bay (its doors open, `Controls`' release code).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn release(
    stores: &mut [Store],
    triggers: &[bool; 4],
    pos: DVec3,
    ori: DQuat,
    vel: DVec3,
    dt: f64,
    rng: &mut Rng,
    out: &mut Vec<Projectile>,
) -> bool {
    let mut from_bay = false;
    for s in stores.iter_mut() {
        s.next = (s.next - dt).max(0.0);
        let pressed = if s.moded {
            s.pending > 0
        } else {
            triggers.get(s.trigger as usize).copied().unwrap_or(false)
        };
        if !pressed || s.count <= 0 || s.next > 0.0 {
            continue;
        }
        from_bay |= s.in_bay;
        s.count -= 1;
        if s.moded {
            s.pending -= 1;
        }
        s.next = s.spec.shot_step;
        let sp = &s.spec;
        let life = s
            .life
            .filter(|_| sp.rocket && !sp.guided)
            .unwrap_or(sp.time_life);
        let delay = if sp.rocket || sp.guided || sp.torpedo.is_some() {
            0.0
        } else {
            s.delay
        };
        let at = pos + ori * s.frame.w_axis.truncate().as_dvec3();
        let fwd = ori * DVec3::X;
        let sign = |rng: &mut Rng, a: f64, b: f64| {
            let v = a + (b - a) * rng.uniform();
            if rng.uniform() > 0.5 {
                v
            } else {
                -v
            }
        };
        if sp.guided {
            // A rocket bomb drops away with the aircraft's speed, 3.5 m/s down
            // (`RocketBomb.start`); its motor lights after a second.
            let mut v_body = ori.inverse() * vel;
            v_body.z -= 3.5;
            let v = ori * v_body;
            out.push(Projectile {
                owner: usize::MAX,
                counted: false,
                shared: false,
                jettisoned: false,
                spec: sp.clone(),
                pos: at,
                prev: at,
                vel: v,
                dir: v.normalize_or(fwd),
                rot_axis: DVec3::ZERO,
                mass: sp.mass,
                dm: if sp.time_fire > 0.0 {
                    (sp.mass - sp.mass_end) / sp.time_fire
                } else {
                    0.0
                },
                t: 0.0,
                running: None,
                guide: None,
                gyro_set: 0.0,
                gyro: 0.0,
                turn: 0.0,
                life,
                delay,
                parked: false,
                fuze: None,
                start: at,
            });
        } else if sp.rocket {
            // Launch along the aircraft axis at 200 m/s more, a third of the vertical speed kept.
            let mut v_body = ori.inverse() * vel;
            v_body.z /= 3.0;
            v_body.x += 200.0;
            let dm = if sp.time_fire > 0.0 {
                (sp.mass - sp.mass_end) / (sp.time_fire / 0.03)
            } else {
                0.0
            };
            out.push(Projectile {
                owner: usize::MAX,
                counted: false,
                shared: false,
                jettisoned: false,
                spec: sp.clone(),
                pos: at,
                prev: at,
                vel: ori * v_body,
                dir: fwd,
                rot_axis: DVec3::ZERO,
                mass: sp.mass,
                dm,
                t: 0.0,
                running: None,
                guide: None,
                gyro_set: 0.0,
                gyro: 0.0,
                turn: 0.0,
                life,
                delay,
                parked: false,
                fuze: None,
                start: at,
            });
        } else {
            let k = 0.04;
            let dir = (fwd + DVec3::new(sign(rng, 0.0, k), sign(rng, 0.0, k), sign(rng, 0.0, k)))
                .normalize();
            let axis = DVec3::new(
                sign(rng, 0.1, 1.0),
                sign(rng, 0.1, 1.0),
                sign(rng, 0.1, 1.0),
            )
            .normalize();
            let speed = vel.length();
            let mut angle = sign(rng, 2.0, 35.0).to_radians();
            if speed > 60.0 {
                let f = if speed < 350.0 {
                    (1.0 - (speed - 60.0) / 290.0) * 0.95 + 0.05
                } else {
                    0.05
                };
                angle *= f;
            }
            let mass = sp.mass * (1.0 + 0.06 * rng.uniform());
            let vel = vel + fwd * sp.torpedo.as_ref().map_or(0.0, |t| t.starting_speed);
            out.push(Projectile {
                owner: usize::MAX,
                counted: false,
                shared: false,
                jettisoned: false,
                spec: sp.clone(),
                pos: at,
                prev: at,
                vel,
                dir,
                rot_axis: axis * angle,
                mass,
                dm: 0.0,
                t: 0.0,
                running: None,
                guide: None,
                gyro_set: 0.0,
                gyro: 0.0,
                turn: 0.0,
                life,
                delay,
                parked: false,
                fuze: s.fuze.clone().map(|f| (f, s.el_mode)),
                start: at,
            });
        }
    }
    from_bay
}

fn kd(z: f64) -> f64 {
    1.0 + z * (-9.59387e-5 + z * (3.53118e-9 + z * -5.83556e-14))
}

fn kf(v: f64) -> f64 {
    (608.5 + (-1.81327 + 0.001_651_14 * v) * v) * v
}

/// Flies bombs and rockets one step; impacts and burnt-out rockets explode against map objects.
/// Returns the explosions: point, kg TNT and objects destroyed.
/// The world's difficulty for falling ordnance (`World.diffCur`, read by `Ballistics` for every
/// bomb): Realistic Gunnery, and the wind bombs drift in when Wind & Turbulence is on too.
pub struct Ballistics {
    pub realistic: bool,
    /// Bomb Fuzes: a bomb striking before its fuze armed does not go off.
    pub fuzes: bool,
    /// Fragile Torpedoes: dropped too fast or at a bad angle, an aircraft's torpedo breaks up.
    pub fragile: bool,
    pub wind: Option<il2_fm::wind::Wind>,
}

/// Where the player's bombs and rockets came down since last taken (`ScoreCounter.bombHit`,
/// `rocketsHit`): rocket or guided bomb, the point, and whether they struck an object rather than
/// the ground.
pub static PLAYER_IMPACTS: std::sync::Mutex<Vec<(bool, DVec3, bool)>> =
    std::sync::Mutex::new(Vec::new());

/// The player's weapon messages for the control log (`HUD.log` keys of `i18n/hud_log`).
pub static PLAYER_LOG: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

fn player_log(p: &Projectile, key: &'static str) {
    if p.owner == 0 {
        if let Ok(mut v) = PLAYER_LOG.lock() {
            v.push(key);
        }
    }
}

fn player_impact(p: &Projectile, at: DVec3, struck: bool) {
    if p.owner == 0 {
        if let Ok(mut v) = PLAYER_IMPACTS.lock() {
            v.push((p.spec.rocket || p.spec.guided, at, struck));
        }
    }
}

pub static BALLISTICS: std::sync::RwLock<Ballistics> = std::sync::RwLock::new(Ballistics {
    realistic: true,
    fuzes: false,
    fragile: false,
    wind: None,
});

pub fn fly(
    projectiles: &mut Vec<Projectile>,
    dt: f64,
    field: &HeightField,
    objects: &mut crate::objects::MapObjects,
    rng: &mut Rng,
    mut blasts: Option<&mut Vec<crate::blast::Blast>>,
) -> Vec<(DVec3, f64, usize, usize)> {
    let mut booms = Vec::new();
    let world = BALLISTICS.read().ok();
    let realistic = world.as_ref().is_none_or(|w| w.realistic);
    let wind = world.as_ref().and_then(|w| w.wind.clone());
    let fuzes = world.as_ref().is_some_and(|w| w.fuzes);
    let fragile = world.as_ref().is_some_and(|w| w.fragile);
    drop(world);
    let mut i = 0;
    while i < projectiles.len() {
        let p = &mut projectiles[i];
        if p.running.is_some() {
            i += 1;
            continue;
        }
        p.prev = p.pos;
        p.t += dt;
        let sp = p.spec.clone();
        if p.parked {
            // A delayed fuze: it lies where it struck until its time is up.
            if p.t < p.delay {
                i += 1;
                continue;
            }
            p.parked = false;
            p.delay = 0.0;
            p.life = -1.0;
            p.counted = true;
        }
        let s = std::f64::consts::PI * sp.kalibr * sp.kalibr / 4.0;
        let speed = p.vel.length();
        if sp.guided {
            // Its owner gone, or its life over: it bursts in the air (`doExplosionAir`).
            let lost = p.guide.as_ref().is_some_and(|g| !g.here);
            if lost || p.t > p.life {
                let at = p.pos;
                booms.push((at, sp.power, 0, p.owner));
                if let Some(b) = blasts.as_deref_mut() {
                    b.push(crate::blast::Blast {
                        at,
                        power: sp.power,
                        power_type: sp.power_type,
                        radius: if sp.radius > 0.0 { sp.radius } else { 150.0 },
                        mass: p.mass,
                        direct: None,
                        owner: p.owner,
                    });
                }
                projectiles.swap_remove(i);
                continue;
            }
            rocket_bomb_step(p, s, dt);
        } else if sp.rocket {
            let thrust = if p.t < sp.time_fire {
                p.mass -= p.dm;
                sp.force
            } else {
                0.0
            };
            let drag = if speed > 330.0 {
                kf(speed) * kd(p.pos.z) * s
            } else {
                0.2 * s * 1.225 * kd(p.pos.z) * speed * speed / 2.0
            };
            p.vel += p.dir * ((thrust - drag) / p.mass * dt);
            p.vel.z -= 9.80665 * dt;
            p.pos += p.vel * dt;
            p.dir = p.vel.normalize_or(p.dir);
        } else {
            // The airflow: against the wind above 35 m/s when gunnery and wind are realistic.
            let mut air = p.vel;
            if let Some(w) = wind.as_ref().filter(|_| speed > 35.0 && realistic) {
                air -= w.steady_at(p.pos, field.height_at(p.pos.x, p.pos.y));
            }
            let speed = air.length();
            let dir_w = if speed < 0.001 {
                DVec3::NEG_Z
            } else {
                air / speed
            };
            let c = p.dir.dot(dir_w);
            let drag = if speed > 330.0 {
                kf(speed) * kd(p.pos.z) * s
            } else {
                0.06 * s * 1.225 * kd(p.pos.z) * speed * speed / 2.0
            };
            let a = drag / p.mass;
            // Without Realistic Gunnery bombs fall without air forces.
            if realistic {
                p.vel += (p.dir * (6.0 * c) - dir_w * 7.0) * (a * dt);
            }
            p.vel.z -= 9.80665 * dt;
            p.pos += p.vel * dt;
            // The fins turn the nose into the wind.
            if p.t > 0.35 {
                let sin = if c <= -0.996 {
                    0.08
                } else {
                    (1.0 - c * c).max(0.0).sqrt()
                };
                let force = dir_w * -(drag * 0.07 * sin);
                let arm = p.dir * -(0.2 * sp.kalibr);
                let j = p.mass * 0.1 * sp.kalibr.powi(4);
                p.rot_axis += arm.cross(force) / j.max(1e-6) * dt;
                p.rot_axis *= 0.96;
            }
            let angle = p.rot_axis.length() * dt;
            if angle > 1e-9 {
                p.dir = (DQuat::from_axis_angle(p.rot_axis.normalize(), angle) * p.dir).normalize();
            }
        }
        let ground = field.height_at(p.pos.x, p.pos.y);
        let hit_obj = objects.hit(p.prev, p.pos).map(|(_, at)| at);
        let at = if let Some(at) = hit_obj {
            // Object spheres may reach below the surface.
            Some(DVec3::new(at.x, at.y, at.z.max(ground)))
        } else if p.pos.z <= ground {
            Some(DVec3::new(p.pos.x, p.pos.y, ground))
        } else if p.t > p.life {
            Some(p.pos)
        } else {
            None
        };
        if let (Some(at), Some(_)) = (at, &sp.torpedo) {
            // A torpedo that meets the water runs on; on land or against an object it breaks up.
            // With Fragile Torpedoes it also breaks if it entered too fast, too steep or too
            // flat (`Torpedo.surface`; AI drops get 20 % more room).
            let broken = sp.torpedo.as_ref().is_some_and(|t| {
                if !fragile || t.para || p.owner == usize::MAX {
                    return false;
                }
                let ai = p.owner != 0;
                let (lo, hi, vmax) = if ai {
                    (
                        t.impact_angle.0 * 0.8,
                        t.impact_angle.1 * 1.2,
                        t.impact_speed * 1.2,
                    )
                } else {
                    (t.impact_angle.0, t.impact_angle.1, t.impact_speed)
                };
                let speed = p.vel.length();
                if speed > vmax {
                    player_log(p, "TorpedoBrokenOnEntryIntoWater");
                    return true;
                }
                let sin = if speed > 0.001 { p.vel.z / speed } else { -1.0 };
                let angle = sin.asin().abs().to_degrees();
                let failed = angle > hi || sin < -0.99 || angle < lo;
                if failed {
                    player_log(p, "TorpedoFailedEntryIntoWater");
                }
                failed
            });
            if broken {
                projectiles.swap_remove(i);
                continue;
            }
            if hit_obj.is_none() && field.is_water(at.x, at.y) {
                p.pos = at;
                p.vel.z = 0.0;
                p.running = Some(p.t);
                if let Some(t) = &sp.torpedo {
                    p.turn = t.turn_speed;
                    if let Some(c) = t.circling {
                        p.vel = p.vel.normalize_or_zero() * c.entry_speed;
                    }
                }
                i += 1;
            } else {
                projectiles.swap_remove(i);
            }
            continue;
        }
        // A jettisoned bomb breaks up where it lands.
        if at.is_some() && p.jettisoned {
            projectiles.swap_remove(i);
            continue;
        }
        // A strike, not a burst at the end of its life, counts once.
        if let Some(at) = at.filter(|_| !p.counted && !(hit_obj.is_none() && p.pos.z > ground)) {
            p.counted = true;
            player_impact(p, at, hit_obj.is_some());
        }
        // A bomb whose fuze had not armed is a dud (`Bomb.isArmed`).
        if let (Some(hit), true) = (at, fuzes && !sp.rocket && sp.torpedo.is_none()) {
            let (t, start) = (p.t, p.start);
            let armed = match p.fuze.as_mut() {
                Some((f, mode)) => {
                    let ok = f.armed(mode, t, start.distance(hit), rng);
                    // An electric fuze goes off after its mode's delay.
                    if let (true, Some(tab)) = (ok, &f.el_az) {
                        p.delay = tab[(*mode as usize).clamp(1, 3) - 1].2;
                    }
                    ok
                }
                None => t >= sp.arm_time,
            };
            if !armed {
                projectiles.swap_remove(i);
                continue;
            }
        }
        if let (Some(at), true) = (at, p.delay > 0.0) {
            p.pos = at;
            p.prev = at;
            p.vel = DVec3::ZERO;
            p.t = 0.0;
            p.parked = true;
            i += 1;
            continue;
        }
        if let Some(at) = at {
            if sp.guided && std::env::var_os("IL2_TRACE").is_some() {
                eprintln!(
                    "guided bomb impact at {at:.0?}, steering for {:.0?}",
                    p.guide.as_ref().and_then(|g| g.target)
                );
            }
            if sp.power > 0.0 {
                let killed = objects.explode(at, sp.power, sp.radius.max(1.0), rng);
                booms.push((at, sp.power, killed, p.owner));
                if let Some(b) = blasts.as_deref_mut() {
                    b.push(crate::blast::Blast {
                        at,
                        power: sp.power,
                        power_type: sp.power_type,
                        radius: sp.radius,
                        mass: sp.mass,
                        direct: None,
                        owner: p.owner,
                    });
                }
            }
            projectiles.swap_remove(i);
            continue;
        }
        i += 1;
    }
    booms
}

/// Runs the torpedoes in the water one step (`Torpedo.interpolateTick`).
///
/// A torpedo eases to its running speed by 1 % a tick and runs straight on. It explodes on a ship
/// (`ship_at` gives the ship's centre) or a map object once armed, and harmlessly at the end of
/// its run or when it leaves the water. Before it is armed it breaks up on what it meets. Returns
/// the explosions as `fly` does.
pub fn run_torpedoes(
    projectiles: &mut Vec<Projectile>,
    dt: f64,
    field: &HeightField,
    objects: &mut crate::objects::MapObjects,
    rng: &mut Rng,
    ship_at: &dyn Fn(DVec3) -> Option<DVec3>,
) -> Vec<(DVec3, f64, usize, usize)> {
    let mut booms = Vec::new();
    let mut i = 0;
    while i < projectiles.len() {
        let p = &mut projectiles[i];
        let (Some(since), Some(t)) = (p.running, p.spec.torpedo.clone()) else {
            i += 1;
            continue;
        };
        p.prev = p.pos;
        p.t += dt;
        let k = dt / 0.03;
        let speed = p.vel.length();
        if speed > t.velocity {
            p.vel *= 0.99f64.powf(k);
        } else if speed < t.velocity {
            p.vel *= 1.01f64.powf(k);
        }
        // The gyro (`Torpedo.interpolateTick`): it turns towards its setting by the turn rate
        // a tick, or for ever one way on a circling torpedo, and the torpedo runs that far off
        // its course; its velocity itself is left as it was. At no setting it runs straight.
        let ticks = (dt / 0.03).round().max(1.0) as i32;
        let mut step = DVec3::ZERO;
        for _ in 0..ticks {
            let mut want = p.gyro_set - p.gyro;
            if let Some(c) = t.circling {
                p.turn = (p.turn - c.decay).max(c.min_turn);
                want = c.dir;
            }
            let run = if want != 0.0 {
                if want < 0.0 {
                    p.gyro -= p.turn;
                } else {
                    p.gyro += p.turn;
                }
                let a = -(p.gyro as f64).to_radians();
                let (sin, cos) = a.sin_cos();
                DVec3::new(
                    p.vel.x * cos - p.vel.y * sin,
                    p.vel.x * sin + p.vel.y * cos,
                    0.0,
                )
            } else {
                p.vel
            };
            step += run * (dt / ticks as f64);
        }
        p.pos += step;
        let armed = p.t - since >= t.arming_time;
        let hit = ship_at(p.pos).or_else(|| objects.hit(p.prev, p.pos).map(|(_, at)| at));
        let end = p.t > t.travel_time || !field.is_water(p.pos.x, p.pos.y);
        let at = match hit {
            Some(c) if armed => Some(c),
            Some(_) => {
                player_log(p, "TorpedoDidNotArm");
                projectiles.swap_remove(i);
                continue;
            }
            None if end => Some(p.pos),
            None => None,
        };
        if let Some(at) = at {
            if hit.is_some() {
                player_impact(p, at, true);
                player_log(p, "TorpedoHit");
            }
            let sp = p.spec.clone();
            let killed = objects.explode(at, sp.power, sp.radius.max(1.0), rng);
            booms.push((at, sp.power, killed, p.owner));
            projectiles.swap_remove(i);
            continue;
        }
        i += 1;
    }
    booms
}

/// One step of a guided bomb (`RocketHS_293`/`RocketFritzX.interpolateStep`,
/// `updateRocketBomb`).
///
/// Steering: the owner nudges it 0.002 rad per runtime tick (0.03 s) towards the target once
/// the target is off its nose by more than the dead band, sideways and up or down. The Hs 293
/// aims 2.5 m above the target; each nudge costs 0.08 % of its speed; its wings hold up 0.18 %
/// of its weight per unit speed and the motor another 3.2 %, both scaled by launch mass over
/// mass. The Fritz X aims at the target, steers at 0.9 of the rate, and has no lift or motor.
/// Its speed after steering stays what it was. Then the motor (Hs 293: 17.5 kN from 1 s until
/// the burn ends), drag (0.2 coefficient below 330 m/s) and gravity.
fn rocket_bomb_step(p: &mut Projectile, s: f64, dt: f64) {
    const G: f64 = 9.80665;
    let sp = p.spec.clone();
    let ticks = dt / 0.03;
    let thrusting = p.t < sp.time_fire && !sp.fritz;
    if thrusting {
        p.mass = (p.mass - p.dm * dt).max(sp.mass_end);
    }
    let mut v = p.vel.length();
    let fwd = p.vel.normalize_or(p.dir);
    // The rocket's frame: nose along its flight, wings level.
    let left = DVec3::Z.cross(fwd).normalize_or(DVec3::Y);
    let up = fwd.cross(left);
    let (mut d_az, mut d_tg) = (0.0, 0.0);
    if let Some(g) = &p.guide {
        if let (Some(t), true) = (g.target, g.owner_ok) {
            let above = if sp.fritz { 0.0 } else { 2.5 };
            let rel = t + DVec3::new(0.0, 0.0, above) - p.pos;
            let (x, y, z) = (rel.dot(fwd), rel.dot(left), rel.dot(up));
            if x > -10.0 {
                if y > g.dead_band {
                    d_az = -0.002;
                }
                if y < -g.dead_band {
                    d_az = 0.002;
                }
                if z < -g.dead_band {
                    d_tg = -0.002;
                }
                if z > g.dead_band {
                    d_tg = 0.002;
                }
            }
        }
    }
    let scale = if sp.fritz { 0.9 } else { 1.0 };
    let mut w = left * (-v * d_az * ticks * scale) + up * (v * d_tg * ticks * scale);
    if !sp.fritz {
        if d_az != 0.0 || d_tg != 0.0 {
            v *= 0.9992f64.powf(ticks);
        }
        let lift = sp.mass / p.mass * G * dt;
        w.z += v * 0.0018 * lift;
        if thrusting {
            w.z += 0.032 * lift;
        }
    }
    let steered = p.vel + w;
    p.vel = steered.normalize_or(fwd) * v;
    // `Ballistics.updateRocketBomb`.
    let speed = p.vel.length();
    let force = if p.t > 1.0 && thrusting { 17500.0 } else { 0.0 };
    let drag = if speed > 330.0 {
        kf(speed) * kd(p.pos.z) * s
    } else {
        0.2 * s * 1.225 * kd(p.pos.z) * speed * speed / 2.0
    };
    let nose = p.vel.normalize_or(p.dir);
    p.vel += nose * ((force - drag) / p.mass * dt);
    p.vel.z -= G * dt;
    p.pos += p.vel * dt;
    p.dir = p.vel.normalize_or(p.dir);
}

#[cfg(test)]
mod tracer_tests {
    use super::*;

    /// Every aircraft gun shows tracers: some rounds of a burst are both tracer rounds and of a
    /// bullet type with a tracer mesh (UB and .50 Browning showed none when belts started at type 1).
    #[test]
    fn bursts_show_tracers() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(std::path::Path::new(&root)).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let classes = il2_data::Classes::new(&vfs, &fms.keys);
        for class in [
            "air.MIG_3UB",
            "air.YAK_1B",
            "air.P_39N",
            "air.BI_1",
            "air.BF_109G6",
        ] {
            let assets = crate::world::load_aircraft_with(&vfs, &fms, class, false).unwrap();
            let w = classes.aircraft_weapons(class).unwrap_or_default();
            let mut armoury = Armoury::default();
            let mut guns = mount(&mut armoury, &classes, &w, "default", &assets.hook_frames);
            assert!(!guns.is_empty(), "{class}: no guns");
            for g in guns.iter_mut() {
                let name = g.spec.name.clone();
                let mut one = vec![g.clone()];
                one[0].trigger = 0;
                let mut out = Vec::new();
                let mut rng = Rng::new(1);
                for _ in 0..200 {
                    fire(
                        &mut one,
                        &[true; 4],
                        DVec3::ZERO,
                        DQuat::IDENTITY,
                        DVec3::X * 100.0,
                        0.01,
                        &mut rng,
                        0,
                        &mut out,
                    );
                }
                let shown = out
                    .iter()
                    .filter(|b| b.tracer && b.ty().trace_mesh.is_some())
                    .count();
                assert!(
                    shown * 20 >= out.len(),
                    "{class} {name}: {shown} tracers in {}",
                    out.len()
                );
            }
        }
    }
}

#[cfg(test)]
mod convergence_tests {
    use super::*;

    #[test]
    fn converged_rounds_cross_the_sight_line() {
        let kv = -1.346_275_1 * 1e-4 * 1e-4 / (8.0 * 0.012);
        let spec = Arc::new(GunSpec {
            name: "test".into(),
            shot_step: 0.1,
            max_delta_angle: 0.0,
            cannon: false,
            trace_freq: 1,
            bullets: vec![BulletType {
                mass: 0.012,
                kalibr: 1e-4,
                speed: 830.0,
                power: 0.0,
                power_type: 0,
                power_radius: 0.0,
                time_life: 3.0,
                trace_color: 0,
                trace_mesh: None,
                kv,
            }],
            sound: None,
            hook_rel: true,
        });
        let mut guns = vec![Gun {
            spec,
            hook: None,
            firing: false,
            frame: Mat4::from_translation(glam::Vec3::new(1.0, 2.0, -0.3)),
            trigger: 0,
            ammo: 10,
            next_shot: 0.0,
            index: 0,
            count: 0,
        }];
        converge(&mut guns, 400.0, 600.0, 0.75);
        // Fly one round with the flight's ballistics and see where it is at 400 m.
        let axes = DMat3::from_mat4(guns[0].frame.as_dmat4());
        let mut p = guns[0].frame.w_axis.truncate().as_dvec3();
        let mut v = axes * DVec3::X * 830.0;
        while p.x < 401.0 {
            let speed = v.length();
            v += v * (kv * 0.001 * speed);
            v.z -= 9.8 * 0.001;
            p += v * 0.001;
        }
        assert!((p.z - 0.75).abs() < 0.1, "{p:?}");
        assert!(p.y.abs() < 0.1, "{p:?}");
    }
}

#[cfg(test)]
mod fuze_tests {
    use super::*;

    fn el(kind: i32, dates: (u32, u32)) -> Arc<FuzeSpec> {
        Arc::new(FuzeSpec {
            class: format!("EL{kind}"),
            kind,
            arming: 1.0,
            air_travel: -1.0,
            delays: Delays::None,
            dates,
            selection_mode: 1,
            el_az: Some([
                (1000.0, 2000.0, 0.0),
                (1500.0, 2500.0, 0.1),
                (500.0, 900.0, 10.0),
            ]),
        })
    }

    #[test]
    fn selection_by_type_date_and_delay() {
        let a = el(4, (19410101, 19990101));
        let b = el(5, (0, 19999999));
        let c = el(4, (0, 19410101));
        let all = [a.clone(), b.clone(), c.clone()];
        // Type 4 in 1942: the one in service (the last match wins, here the first).
        assert_eq!(select_fuze(&all, 4, 0.0, 19420615).unwrap().0.class, "EL4");
        assert!(Arc::ptr_eq(
            &select_fuze(&all, 4, 0.0, 19420615).unwrap().0,
            &a
        ));
        // In 1940 the older fuze of the type.
        assert!(Arc::ptr_eq(
            &select_fuze(&all, 4, 0.0, 19400615).unwrap().0,
            &c
        ));
        // A type it doesn't carry: the first.
        assert!(Arc::ptr_eq(
            &select_fuze(&all, 0, 0.0, 19420615).unwrap().0,
            &a
        ));
        assert_eq!(fuze_types(&all, 19420615), vec![4, 5]);
        // A fixed-delay fuze: the delay goes to the nearest it has.
        let f = Arc::new(FuzeSpec {
            delays: Delays::Fixed(vec![0.0, 0.5, 2.0]),
            el_az: None,
            kind: 1,
            ..(*a).clone()
        });
        assert_eq!(select_fuze(&[f.clone()], 0, 0.7, 0).unwrap().1, 0.5);
        assert_eq!(f.delay_choices(), vec![0.0, 0.5, 2.0]);
        let r = FuzeSpec {
            delays: Delays::Range(0.0, 2.0),
            ..(*f).clone()
        };
        assert_eq!(r.delay_choices().len(), 5);
    }

    #[test]
    fn electric_fuze_falls_back_to_long_delay() {
        let f = el(4, (0, 19999999));
        let mut rng = Rng::new(7);
        // Too soon for instant mode, but past the long delay's window: armed, long delay.
        let mut mode = 1;
        assert!(f.armed(&mut mode, 0.95, 0.0, &mut rng));
        assert_eq!(mode, 3);
        // Too soon for every mode: a dud.
        let mut mode = 1;
        assert!(!f.armed(&mut mode, 0.3, 0.0, &mut rng));
        // Well past the window: armed in its own mode.
        let mut mode = 2;
        assert!(f.armed(&mut mode, 3.0, 0.0, &mut rng));
        assert_eq!(mode, 2);
        // A plain fuze arms by time.
        let g = FuzeSpec {
            el_az: None,
            ..(*f).clone()
        };
        let mut m = 1;
        assert!(!g.armed(&mut m, 0.5, 0.0, &mut rng));
        assert!(g.armed(&mut m, 1.0, 0.0, &mut rng));
    }
}

#[cfg(test)]
mod release_mode_tests {
    use super::*;

    fn rack(hook: &str, place: Place, trigger: i32, count: i32) -> Store {
        let spec = Arc::new(OrdnanceSpec {
            name: if trigger == 2 {
                "RocketGunTest"
            } else {
                "BombGunTest"
            }
            .into(),
            cassette: false,
            arm_time: 0.0,
            fuzes: Vec::new(),
            rocket: trigger == 2,
            mesh: None,
            mass: 50.0,
            mass_end: 50.0,
            kalibr: 0.2,
            power: 25.0,
            power_type: 0,
            radius: 50.0,
            force: 0.0,
            time_fire: 0.0,
            time_life: 120.0,
            shot_step: 0.01,
            torpedo: None,
            guided: false,
            fritz: false,
        });
        Store {
            spec,
            frame: Mat4::IDENTITY,
            trigger,
            count,
            next: 0.0,
            in_bay: hook.starts_with("_BombSpawn"),
            life: None,
            delay: 0.0,
            fuze: None,
            el_mode: 1,
            hook: hook.into(),
            place,
            moded: false,
            pending: 0,
        }
    }

    /// Four wing bombs and one under the fuselage, as a Ju 87's 1 × 250 + 4 × 50.
    fn stuka() -> Vec<Store> {
        let mut v: Vec<Store> = (1..=4)
            .map(|i| rack(&format!("_ExternalBomb0{i}"), Place::Wing, 3, 1))
            .collect();
        v.push(rack("_ExternalBomb05", Place::Fuselage, 3, 1));
        v
    }

    fn press(m: &mut ReleaseModes, s: &mut [Store], t: usize) -> Vec<i32> {
        let mut tr = [false; 4];
        tr[t] = true;
        m.update(s, &tr, false, 0.03);
        let out = s.iter().map(|s| s.pending).collect();
        for st in s.iter_mut() {
            st.count -= st.pending;
            st.pending = 0;
        }
        m.update(s, &[false; 4], false, 0.03);
        out
    }

    #[test]
    fn pairs_and_singles_pick_wings_or_fuselage_first() {
        let mut s = stuka();
        let mut m = ReleaseModes::default();
        m.set_defaults(&mut s, false, 0);
        assert_eq!(m.bomb, 3);
        assert_eq!(press(&mut m, &mut s, 3), [1, 1, 0, 0, 0]);
        assert_eq!(press(&mut m, &mut s, 3), [0, 0, 1, 1, 0]);
        assert_eq!(press(&mut m, &mut s, 3), [0, 0, 0, 0, 1]);

        // Fuselage first: the 250 alone (the wing racks wait while it hangs there).
        let mut s = stuka();
        let mut m = ReleaseModes::default();
        m.set_defaults(&mut s, false, 0);
        assert_eq!(m.toggle_bomb(&s, false), Some("BombReleasePairsFF"));
        assert_eq!(press(&mut m, &mut s, 3), [0, 0, 0, 0, 1]);
        assert_eq!(press(&mut m, &mut s, 3), [1, 1, 0, 0, 0]);

        // Then salvo (no intervalometer: the train is skipped), single wings first.
        assert_eq!(m.toggle_bomb(&s, false), Some("BombReleaseSalvo"));
        assert_eq!(m.toggle_bomb(&s, false), Some("BombReleaseSingle"));
        assert_eq!(press(&mut m, &mut s, 3), [0, 0, 1, 0, 0]);
        // Holding the trigger releases nothing more.
        let held = [false, false, false, true];
        m.update(&mut s, &held, false, 0.03);
        m.update(&mut s, &held, false, 0.03);
        assert_eq!(s[3].pending, 1);
    }

    #[test]
    fn salvo_drops_everything_at_once() {
        let mut s = stuka();
        let mut m = ReleaseModes::default();
        m.set_defaults(&mut s, false, 0);
        m.bomb = 0;
        assert_eq!(press(&mut m, &mut s, 3), [1, 1, 1, 1, 1]);
    }

    #[test]
    fn the_train_drops_its_amount_at_its_delay() {
        let mut s: Vec<Store> = (1..=4)
            .map(|i| rack(&format!("_BombSpawn0{i}"), Place::Fuselage, 3, 3))
            .collect();
        let mut m = ReleaseModes::default();
        // A bomber with an intervalometer, two bombing waypoints: trains of 6, 200 ms apart.
        m.set_defaults(&mut s, true, 2);
        assert_eq!((m.bomb, m.train_amount), (5, 6));
        assert_eq!(TRAIN_DELAYS[m.train_delay], 200);
        let mut tr = [false, false, false, true];
        let mut asked = Vec::new();
        for step in 0..200 {
            m.update(&mut s, &tr, false, 0.01);
            tr[3] = false;
            let n: i32 = s.iter().map(|s| s.pending).sum();
            if n > 0 {
                asked.push(step);
            }
            for st in &mut s {
                st.count -= st.pending;
                st.pending = 0;
            }
        }
        assert_eq!(asked.len(), 6);
        assert!(asked.windows(2).all(|w| (19..=21).contains(&(w[1] - w[0]))));
        assert_eq!(s.iter().map(|s| s.count).sum::<i32>(), 6);
        // Amount wraps past the bombs left.
        assert_eq!(m.toggle_train_amount(&s), Some((1, false, false)));
    }

    #[test]
    fn rocket_pairs_and_salvo() {
        let mut s: Vec<Store> = (1..=6)
            .map(|i| rack(&format!("_ExternalRock0{i}"), Place::Wing, 2, 1))
            .collect();
        let mut m = ReleaseModes::default();
        m.set_defaults(&mut s, false, 0);
        assert_eq!(press(&mut m, &mut s, 2), [1, 1, 0, 0, 0, 0]);
        assert_eq!(m.toggle_rocket(&s), Some("RocketReleaseSalvo"));
        // A salvo ripples a pair every 0.1 s until the rails are empty.
        let mut tr = [false, false, true, false];
        let mut fired = 0;
        for _ in 0..30 {
            m.update(&mut s, &tr, false, 0.03);
            tr[2] = false;
            for st in &mut s {
                fired += st.pending;
                st.count -= st.pending;
                st.pending = 0;
            }
        }
        assert_eq!(fired, 4);
    }
}
