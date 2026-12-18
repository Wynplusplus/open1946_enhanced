//! What AI pilots and gunners can see (`docs/behavior/ai.md`, "Seeing"): daylight, sun glare,
//! night and moonlight, and the chance of noticing an aircraft by where it is in the field of
//! view (`VisCheck`).

use glam::{DQuat, DVec3};

/// The offline icon range (`DotRange.dot`), m: the daylight sight range is 0.7 of it.
pub const DOT_RANGE: f64 = 14000.0;

/// Sun and moon, and how much light there is above and below the cloud layer (`Sun`).
#[derive(Clone, Debug)]
pub struct Light {
    pub to_sun: DVec3,
    pub to_moon: DVec3,
    /// The main light's direction (`ToLight`): sun and moon weighted by their light.
    pub to_light: DVec3,
    ai_low: f64,
    ai_high: f64,
    cl_low: f64,
    cl_high: f64,
}

/// Log brightness of a light source `z` up from the horizon (`zLight`).
fn z_light(z: f64) -> f64 {
    if z > -0.104 {
        12.9364 - 1.43485 / (z + 0.22759545)
    } else if z > -0.31 {
        0.4315 + z * (-132.66 + z * (-1830.9 + z * (-6972.2 + z * -8738.5)))
    } else {
        -1.0e9
    }
}

fn level(l: f64) -> f64 {
    ((if l < 0.0 { l / 6.0 } else { l }) * 0.11 + 0.211).clamp(0.0, 1.0)
}

/// Fraction of the lunar cycle since new moon (0.5 full), OpenIL2's own mean-cycle model.
pub fn moon_phase(year: u32, month: u32, day: u32, hours: f64) -> f64 {
    // Days from 1970-01-01 (civil calendar).
    let (y, m) = if month <= 2 {
        (year as i64 - 1, month as i64 + 9)
    } else {
        (year as i64, month as i64 - 3)
    };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = (era * 146097 + doe - 719468) as f64 + hours / 24.0;
    // A new moon: 2000-01-06 18:14 UTC.
    let since = days - (10962.0 + 18.233 / 24.0);
    (since / 29.530588853).rem_euclid(1.0)
}

impl Light {
    /// The light at local time `hours` on the given date at latitude `lat`, under clouds of
    /// mission type `cloud_type` with their base at `cloud_h`.
    pub fn new(
        hours: f64,
        (year, month, day): (u32, u32, u32),
        lat: f64,
        cloud_type: i32,
        cloud_h: f64,
    ) -> Light {
        let doy = crate::sky::day_of_year(month, day);
        let to_sun = crate::sky::sun_direction(hours, doy, lat).as_dvec3();
        let phase = moon_phase(year, month, day, hours);
        // The moon runs the sun's daily path `phase` of a day behind.
        let to_moon = crate::sky::sun_direction(hours - phase * 24.0, doy, lat).as_dvec3();
        let moon = if to_moon.z > -0.31 {
            let m = 1.0000001 - 2.0 * (phase - 0.5).abs();
            (z_light(to_moon.z) - 11.7675705 - 1.0661812 - 0.01 / m - 5.225 + m * 5.235).exp()
        } else {
            0.0
        };
        let sun = if to_sun.z > -0.31 {
            z_light(to_sun.z).exp()
        } else {
            0.0
        };
        let l = (moon + sun + 0.001076).ln();
        let (cl_low, cl_high, dim) = match cloud_type {
            3 => (cloud_h + 200.0, cloud_h + 1000.0, 4.8),
            4 => (cloud_h + 200.0, cloud_h + 1600.0, 8.0),
            5 => (cloud_h + 100.0, cloud_h + 1900.0, 12.8),
            6 => (cloud_h, cloud_h + 1200.0, 16.0),
            _ => (-1.0, -1.0, 0.0),
        };
        let mut to_light = (to_sun * (sun + 0.001) + to_moon * (moon + 0.001)).normalize_or_zero();
        if to_light.z < 0.05 {
            let h = to_light.truncate().normalize_or_zero() * 0.998749;
            to_light = DVec3::new(h.x, h.y, 0.05);
        }
        Light {
            to_sun,
            to_moon,
            to_light,
            ai_low: level(l - dim),
            ai_high: level(l),
            cl_low,
            cl_high,
        }
    }

    /// Light at height `z` (`lightAtAlt`): dimmed below the cloud layer, full above it.
    pub fn at_alt(&self, z: f64) -> f64 {
        if z > self.cl_high {
            self.ai_high
        } else if z < self.cl_low {
            self.ai_low
        } else {
            let k = (z - self.cl_low) / (self.cl_high - self.cl_low).max(1e-9);
            self.ai_low + (self.ai_high - self.ai_low) * k
        }
    }

    pub fn day(&self) -> bool {
        self.to_sun.z > 0.0
    }

    /// Looking within 5.7° of the sun (`checkVisibilityFactors`).
    pub fn glare(&self, dir: DVec3) -> bool {
        self.day() && dir.dot(self.to_sun).abs() > 0.995
    }

    /// How far one sees `to` from `from` (`checkAmbientPos`), m. `bright`: the other aircraft
    /// shows lights, fire, gunfire or a burning engine; `extra` adds 150 m each at night.
    pub fn range(&self, from: DVec3, to: DVec3, bright: bool, extra: f64) -> f64 {
        let dir = (to - from).normalize_or_zero();
        let mut env = self.at_alt(to.z);
        if dir.z >= from.z * -1.296e-5 {
            env += 0.05;
        }
        if self.day() {
            return env * 0.7 * DOT_RANGE;
        }
        if bright {
            env = 6000.0;
        } else {
            env *= 2500.0;
            // A silhouette against the moon (or the main light).
            if dir.dot(self.to_moon).abs() > 0.966 || dir.dot(self.to_light).abs() > 0.966 {
                env = 0.5 * DOT_RANGE;
            }
        }
        env + extra * 150.0
    }

    /// `VisCheck.visCheck` without its terrain and cloud tests: not into the sun, and within
    /// the light's range.
    pub fn in_view(&self, from: DVec3, to: DVec3, bright: bool) -> bool {
        let rel = to - from;
        !self.glare(rel.normalize_or_zero()) && self.range(from, to, bright, 1.0) > rel.length()
    }
}

/// How hard a pilot looks each way (`commonCheck`'s factors).
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub front: f64,
    pub rear: f64,
    pub right: f64,
    pub left: f64,
    pub down: f64,
}

impl Look {
    /// `checkGroup`: even all round, twice as hard behind while fishtailing (88/89).
    pub fn group(maneuver: i32) -> Look {
        Look {
            front: 1.0,
            rear: if matches!(maneuver, 88 | 89) {
                2.0
            } else {
                1.0
            },
            right: 1.0,
            left: 1.0,
            down: 1.0,
        }
    }

    /// Adds the AI gunners keeping watch (`obsDir`): each operable turret raises the factor of
    /// the side its gun faces at rest by 0.2, up to 2. `dirs` are 1 front, 2 rear, 3 left,
    /// 4 right.
    pub fn with_gunners(mut self, dirs: impl Iterator<Item = u8>) -> Look {
        for d in dirs {
            let f = match d {
                1 => &mut self.front,
                2 => &mut self.rear,
                3 => &mut self.left,
                4 => &mut self.right,
                _ => continue,
            };
            if *f < 2.0 {
                *f += 0.2;
            }
        }
        self
    }

    /// `seekCheck`: hunting a lost target, mostly ahead.
    pub const SEEK: Look = Look {
        front: 3.0,
        rear: 1.0,
        right: 2.0,
        left: 2.0,
        down: 1.0,
    };
}

/// The other aircraft as the eye takes it in.
pub struct Seen {
    pub pos: DVec3,
    pub half_span: f64,
    /// Smoke, fire, lights or gunfire (`commonCheck`'s conspicuous aircraft).
    pub conspicuous: bool,
    /// Lights, fire, gunfire or a burning engine (the night test; smoke alone does not count).
    pub bright: bool,
}

/// `VisCheck.visCheck`'s cloud test: hidden when less than 0.5 − 100·atan(half span / distance)
/// of the view gets through.
pub fn cloud_hides(
    sky: Option<&crate::clouds::Sky>,
    from: DVec3,
    to: DVec3,
    half_span: f64,
) -> bool {
    sky.is_some_and(|s| {
        let need = (0.5 - half_span.atan2((to - from).length()) * 100.0).max(0.0);
        s.visibility(to, from) <= need
    })
}

/// `VisCheck.commonCheck` up to the terrain and blocking tests: whether `me` (sight sub-skill
/// `sight`, flying maneuver `maneuver`) notices `t` with the uniform 0..100 draw `roll`. A cloud
/// within 12 km behind the target shows it up as the sky does, and lets it be seen 15 % farther;
/// a cloud in between hides it (`cloud_hides`).
#[allow(clippy::too_many_arguments)]
pub fn notices(
    me_pos: DVec3,
    me_ori: DQuat,
    maneuver: i32,
    sight: i32,
    look: Look,
    t: &Seen,
    roll: f64,
    light: &Light,
    sky: Option<&crate::clouds::Sky>,
) -> bool {
    let rel = t.pos - me_pos;
    let dist = rel.length();
    let half = t.half_span.max(0.5);
    let ang = half.atan2(dist) / half;
    if ang < 1.5e-4 {
        return false;
    }
    let mut k = ((ang * 4000.0).powi(5) * light.at_alt(t.pos.z)).min(50.0);
    if t.conspicuous {
        k *= 10.0;
    }
    let dir = rel.normalize_or_zero();
    // Looking down (90/91) the pilot leans out: directions are taken in the world frame.
    let (body, down) = if matches!(maneuver, 90 | 91) {
        (dir, 3.0)
    } else {
        ((me_ori.inverse() * rel).normalize_or_zero(), look.down)
    };
    let behind = sky.is_some_and(|s| s.visibility(t.pos + dir * 12_000.0, t.pos) < 1.0);
    let cloud = sky;
    let sky = dir.z >= me_pos.z * -1.296e-5 || behind;
    let (f, m) = if dir.z < -0.9 {
        (if behind { 1.0 } else { 0.1 }, down)
    } else if body.x > 0.9 {
        (if sky { 3.0 } else { 1.2 }, look.front)
    } else if body.x > -0.5 {
        (
            if sky { 1.3 } else { 0.5 },
            if body.y < 0.0 { look.left } else { look.right },
        )
    } else {
        (if sky { 0.2 } else { 0.05 }, look.rear)
    };
    let s = sight as f64;
    let p = s * 0.3 * f * m + (s + 1.0) * 0.5 * f * k * m;
    if roll > p || cloud_hides(cloud, me_pos, t.pos, half) {
        return false;
    }
    let range = light.range(me_pos, t.pos, t.bright, 1.0) * if behind { 1.15 } else { 1.0 };
    !light.glare(dir) && range > dist
}

/// `VisCheck.visCheckTurret`: not when less than 5 % of the view gets through the clouds
/// (`sky`); a gunner (`skill`, `health`) picks up `to`. A
/// first sighting (`acquire`) is a draw within the night range, halved when the gunner's
/// flight does not know that enemy yet; `u` is a uniform 0..1 draw.
pub fn gunner_sees(
    light: &Light,
    from: DVec3,
    to: DVec3,
    bright: bool,
    skill_health: f64,
    acquire: Option<(f64, bool)>,
    sky: Option<&crate::clouds::Sky>,
) -> bool {
    if sky.is_some_and(|s| s.visibility(from, to) < 0.05) {
        return false;
    }
    let rel = to - from;
    if light.glare(rel.normalize_or_zero()) {
        return false;
    }
    let mut env = light.range(from, to, bright, skill_health);
    if light.day() {
        return env > rel.length();
    }
    match acquire {
        Some((u, known)) => {
            if !known {
                env *= 0.5;
            }
            u * env > rel.length()
        }
        None => env > rel.length(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn daylight_sees_ten_km_and_overcast_much_less() {
        let noon = Light::new(12.0, (1943, 6, 21), 50.0, 0, 1000.0);
        let r = noon.range(
            DVec3::new(0.0, 0.0, 3000.0),
            DVec3::new(9000.0, 0.0, 3000.0),
            false,
            1.0,
        );
        assert!((r - 1.05 * 9800.0).abs() < 1.0, "{r}");
        let grey = Light::new(12.0, (1943, 6, 21), 50.0, 6, 1000.0);
        assert!(grey.at_alt(500.0) < 0.2 && grey.at_alt(3000.0) > 0.99);
    }

    #[test]
    fn night_is_short_unless_burning() {
        let night = Light::new(0.0, (1943, 1, 6), 50.0, 0, 1000.0);
        // Looking east: across the line of the glow where the sun is below the horizon (the
        // runtime takes either way along that line).
        let (a, b) = (DVec3::new(0.0, 0.0, 2000.0), DVec3::new(900.0, 0.0, 2000.0));
        assert!(!night.day());
        let r = night.range(a, b, false, 1.0);
        assert!(r < 900.0, "{r}");
        assert!(night.range(a, b, true, 1.0) > 6000.0);
        // Towards the glow (`ToLight` held 3° up at night) a silhouette shows far off.
        let north = DVec3::new(0.0, 900.0, 2000.0);
        assert!((night.range(a, north, false, 1.0) - 7150.0).abs() < 1.0);
    }

    #[test]
    fn full_moon_twelve_hours_from_the_sun() {
        // 2000-01-21 was a full moon.
        let p = moon_phase(2000, 1, 21, 4.7);
        assert!((p - 0.5).abs() < 0.03, "{p}");
        let l = Light::new(0.0, (2000, 1, 21), 50.0, 0, 0.0);
        assert!(l.to_moon.z > 0.3 && l.to_sun.z < 0.0);
    }

    #[test]
    fn no_one_is_seen_in_the_sun() {
        let l = Light::new(12.0, (1943, 6, 21), 50.0, 0, 0.0);
        let at = DVec3::new(0.0, 0.0, 1000.0) + l.to_sun * 1000.0;
        assert!(!l.in_view(DVec3::new(0.0, 0.0, 1000.0), at, false));
    }
}

/// `Turret.setObservingDirection`: the side a turret's gun (`Turret<n>B_D0`) faces at rest, from
/// its azimuth clockwise from the nose: within 45° of the nose front (1), 45–135° right (4),
/// 225–315° left (3), else rear (2). `dir` is the gun's rest direction in the body frame.
pub fn obs_dir(dir: glam::DVec3) -> u8 {
    let yaw = dir.y.atan2(dir.x).to_degrees();
    let az = (360.0 - yaw).rem_euclid(360.0);
    if !(45.0..=315.0).contains(&az) {
        1
    } else if az > 45.0 && az < 135.0 {
        4
    } else if az > 225.0 && az < 315.0 {
        3
    } else {
        2
    }
}

#[cfg(test)]
mod obs_tests {
    use super::obs_dir;
    use glam::DVec3;

    #[test]
    fn sides() {
        assert_eq!(obs_dir(DVec3::X), 1);
        assert_eq!(obs_dir(-DVec3::X), 2);
        // Body y points left.
        assert_eq!(obs_dir(DVec3::Y), 3);
        assert_eq!(obs_dir(-DVec3::Y), 4);
    }
}
