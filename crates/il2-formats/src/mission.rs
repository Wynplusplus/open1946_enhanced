//! Missions (`.mis`): `docs/formats/mission.md`.

use crate::sectfile::{atof, SectFile};

#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    pub kind: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// km/h
    pub speed: f64,
    /// The wing or object this waypoint is about (escort, attack), with the target's waypoint index.
    pub target: Option<(String, u32)>,
    /// The numbers of the `TRIGGERS` line after a waypoint with a subtype (`Way.load`): take-offs
    /// `trigger delay spacing ignoreAlt`, patterns `cycles delay orient size altDifference`.
    pub extra: Vec<f64>,
}

impl Waypoint {
    /// The runtime's `waypointType` from the kind's suffix (`Way.load`): take-offs `_001`…`_005`
    /// are 1–5, landings `_101`…`_104` 101–104, flight patterns `_401`…`_405` and `_407`
    /// 401–407; anything else 0.
    pub fn subtype(&self) -> u16 {
        let k = self.kind.to_ascii_uppercase();
        let suffix = |s: &[(&str, u16)]| {
            s.iter()
                .find(|(n, _)| k.ends_with(n))
                .map_or(0, |&(_, v)| v)
        };
        if k.starts_with("NORMFLY") {
            suffix(&[
                ("_401", 401),
                ("_402", 402),
                ("_403", 403),
                ("_404", 404),
                ("_405", 405),
                ("_407", 407),
            ])
        } else if k.starts_with("TAKEOFF") {
            suffix(&[
                ("_001", 1),
                ("_002", 2),
                ("_003", 3),
                ("_004", 4),
                ("_005", 5),
            ])
        } else if k.starts_with("LANDING") {
            suffix(&[("_101", 101), ("_102", 102), ("_103", 103), ("_104", 104)])
        } else {
            0
        }
    }

    /// Number `i` of the `TRIGGERS` line, or 0.
    pub fn extra(&self, i: usize) -> f64 {
        self.extra.get(i).copied().unwrap_or(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct Wing {
    pub name: String,
    pub class: String,
    pub planes: u32,
    pub fuel_percent: f64,
    /// Loadout name (`weapons`), e.g. `default`.
    pub weapons: String,
    pub waypoints: Vec<Waypoint>,
    /// AI skill per plane: 0 rookie, 1 average, 2 veteran, 3 ace (`Skill`, or `Skill0`..`Skill3`).
    pub skills: Vec<u8>,
    /// Per plane, a custom skin file of the aircraft's `PaintSchemes/Skins` folder (`skin0`…).
    pub skins: [Option<String>; 4],
    /// The crews have parachutes (`Parachute`, 1 by default): they can bail out.
    pub parachute: bool,
    /// Per plane, a parked aircraft of `[NStationary]` it starts in place of (`spawn0`…; the
    /// runtime's `spawnLocSingleCoop`): the static's name, x, y and yaw (degrees clockwise).
    pub spawns: [Option<(String, f64, f64, f64)>; 4],
    /// Minutes after the mission's start the wing appears (`StartTime`; 0 at once).
    pub start_time: f64,
}

/// A mission objective (`[Target]`): `type importance timed minutes pct·10+flag x y radius _ name`.
#[derive(Clone, Debug, PartialEq)]
pub struct Objective {
    /// 0 destroy, 1 destroy ground, 2 destroy bridge, 3 inspect, 4/5 escort, 6 defend ground,
    /// 7 defend bridge.
    pub kind: u8,
    /// 0 primary, 1 secondary, 2 secret.
    pub importance: u8,
    /// Time limit in minutes, when there is one.
    pub timeout: Option<u32>,
    /// Required share, percent.
    pub percent: u32,
    /// Inspect: the player has to land there.
    pub land: bool,
    pub x: f64,
    pub y: f64,
    pub radius: f64,
    /// The wing, column or bridge it is about.
    pub object: Option<String>,
}

/// A point of a ground or naval column's route (`[<name>_Road]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RoadPoint {
    pub x: f64,
    pub y: f64,
    /// Road width (negative: a bridge segment index).
    pub width: f64,
    /// Time to wait here, minutes.
    pub wait: f64,
    /// The mission builder's speed for the leg from here, m/s, when given.
    pub speed: Option<f64>,
}

/// A moving column (`[Chiefs]`): `name type army`, e.g. `0_Chief Armor.3-BT5 1`.
#[derive(Clone, Debug)]
pub struct Chief {
    pub name: String,
    /// `Category.Type` in `com/maddox/il2/objects/chief.ini`.
    pub kind: String,
    pub army: u8,
    pub road: Vec<RoadPoint>,
}

/// A placed object from `[NStationary]` or `[Buildings]`.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub name: String,
    /// Class relative to `com.maddox.il2.objects.` (`[NStationary]`, e.g. `ships.Ship$USSEssexCV9`) or
    /// to `com.maddox.il2.objects.buildings.` (`[Buildings]`, e.g. `House$Hangar1`).
    pub class: String,
    /// `[NStationary]`: army; `[Buildings]`: 1 alive, 0 destroyed.
    pub flag: i32,
    pub x: f64,
    pub y: f64,
    /// Degrees, **clockwise** from east (the runtime passes it through `Orient.set`).
    pub yaw: f64,
}

fn placed(f: &SectFile, sect: &str) -> Vec<Placed> {
    let Some(s) = f.section_ci(sect) else {
        return Vec::new();
    };
    s.entries
        .iter()
        .filter_map(|(name, v)| {
            let mut t = v.split_whitespace();
            let class = t.next()?.to_owned();
            let mut num = || {
                t.next().map_or(0.0, |v| {
                    v.parse::<f64>()
                        .ok()
                        .or_else(|| atof(v).map(f64::from))
                        .unwrap_or(0.0)
                })
            };
            let (flag, x, y, yaw) = (num() as i32, num(), num(), num());
            Some(Placed {
                name: name.clone(),
                class,
                flag,
                x,
                y,
                yaw,
            })
        })
        .collect()
}

/// The kinds of `[RespawnTime]`, in `Mission::respawn` order.
pub const RESPAWN_KINDS: [&str; 5] = [
    "Bigship",
    "Ship",
    "Aeroanchored",
    "Artillery",
    "Searchlight",
];

#[derive(Clone, Debug)]
pub struct Mission {
    pub stationary: Vec<Placed>,
    pub buildings: Vec<Placed>,
    /// Relative to `maps/`.
    pub map: String,
    pub time_hours: f64,
    /// `[SEASON] Month`, `Day` if given.
    pub date: Option<(u32, u32)>,
    /// `[SEASON] Year` (the runtime's `Mission.curYear`, 1940 without it).
    pub year: u32,
    /// `[MAIN] CloudType` (0 clear … 6) and `CloudHeight` (m, 1000 without it).
    pub cloud_type: i32,
    pub cloud_height: f64,
    /// `[MAIN] ShipHP` (0.001–100, 1 without it): big ships' hit points scale.
    pub ship_hp: f64,
    /// A dogfight: the mission has born places (`[BornPlace]`).
    pub dogfight: bool,
    /// `[RespawnTime]` (s, 20–1 000 000, 1800 without it) of destroyed objects in dogfights:
    /// Bigship, Ship, Aeroanchored, Artillery, Searchlight (`Mission.respawnTime`).
    pub respawn: [f64; 5],
    /// `[WEATHER]` WindDirection (degrees it blows from), WindSpeed (m/s at 10 m), Gust and
    /// Turbulence, when given (the runtime derives the missing ones from the clouds).
    pub wind: [Option<f64>; 4],
    pub player_wing: Option<String>,
    /// The player's plane in the wing (`playerNum`).
    pub player_num: u32,
    pub wings: Vec<Wing>,
    pub chiefs: Vec<Chief>,
    pub objectives: Vec<Objective>,
    /// `[StaticCamera]` view points (`loadViewPoint`): x, y, height above the ground (100 by
    /// default, 2…10000) and army (0…16).
    pub static_cameras: Vec<(f64, f64, f64, u8)>,
}

impl Mission {
    pub fn parse(data: &[u8]) -> Self {
        let f = SectFile::parse(data);
        let main = f.section_ci("MAIN");
        let get = |k: &str| main.and_then(|s| s.get_ci(k)).map(str::trim);
        let stationary = placed(&f, "NStationary");
        let wings = f
            .section_ci("Wing")
            .map(|s| s.entries.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|name| {
                let s = f.section(&name)?;
                let num = |k: &str, d: f64| s.get_ci(k).and_then(atof).map_or(d, f64::from);
                let waypoints = f
                    .section(&format!("{name}_Way"))
                    .map(|w| {
                        let mut out: Vec<Waypoint> = Vec::new();
                        for (kind, v) in &w.entries {
                            // A `TRIGGERS` line belongs to the waypoint before it (read when that
                            // one has a subtype; the builder writes them only then).
                            if kind.eq_ignore_ascii_case("TRIGGERS") {
                                if let Some(last) = out.last_mut().filter(|l| {
                                    (l.subtype() > 0 && l.subtype() < 101) || l.subtype() > 104
                                }) {
                                    last.extra = v
                                        .split_whitespace()
                                        .map(|t| atof(t).map_or(0.0, f64::from))
                                        .collect();
                                }
                                continue;
                            }
                            out.push({
                                let n: Vec<f64> = v
                                    .split_whitespace()
                                    .take(4)
                                    .map(|t| atof(t).map_or(0.0, f64::from))
                                    .collect();
                                let at = |i: usize| n.get(i).copied().unwrap_or(0.0);
                                let rest: Vec<&str> = v.split_whitespace().skip(4).collect();
                                let target =
                                    rest.first().filter(|t| !t.starts_with('&')).map(|t| {
                                        (
                                            t.to_string(),
                                            rest.get(1).and_then(|i| i.parse().ok()).unwrap_or(0),
                                        )
                                    });
                                Waypoint {
                                    kind: kind.clone(),
                                    x: at(0),
                                    y: at(1),
                                    z: at(2),
                                    speed: at(3),
                                    target,
                                    extra: Vec::new(),
                                }
                            });
                        }
                        out
                    })
                    .unwrap_or_default();
                let base = num("Skill", 1.0) as u8;
                let skills = (0..4)
                    .map(|i| num(&format!("Skill{i}"), base as f64) as u8)
                    .collect();
                let skins = std::array::from_fn(|i| {
                    s.get_ci(&format!("skin{i}"))
                        .map(|v| v.trim().to_owned())
                        .filter(|v| !v.is_empty())
                });
                // `spawnN`: only a static aircraft of `vehicles.planes.Plane…` counts.
                let spawns = std::array::from_fn(|i| {
                    let name = s.get_ci(&format!("spawn{i}"))?.trim();
                    stationary
                        .iter()
                        .find(|p| p.name == name && p.class.starts_with("vehicles.planes.Plane"))
                        .map(|p| (p.name.clone(), p.x, p.y, p.yaw))
                });
                Some(Wing {
                    start_time: num("StartTime", 0.0).max(0.0),
                    spawns,
                    skills,
                    skins,
                    parachute: num("Parachute", 1.0) != 0.0,
                    class: s.get_ci("Class")?.trim().to_owned(),
                    planes: num("Planes", 1.0) as u32,
                    fuel_percent: num("Fuel", 100.0),
                    weapons: s
                        .get_ci("weapons")
                        .map_or("default".to_owned(), |w| w.trim().to_owned()),
                    waypoints,
                    name,
                })
            })
            .collect();
        Mission {
            static_cameras: f
                .section_ci("StaticCamera")
                .map(|s| {
                    s.entries
                        .iter()
                        .map(|(k, v)| {
                            let line = format!("{k} {v}");
                            let n: Vec<f64> = line
                                .split_whitespace()
                                .map(|t| atof(t).map_or(0.0, f64::from))
                                .collect();
                            let at = |i: usize, d: f64| n.get(i).copied().unwrap_or(d);
                            (
                                at(0, 0.0),
                                at(1, 0.0),
                                at(2, 100.0).clamp(2.0, 10_000.0),
                                at(3, 0.0).clamp(0.0, 16.0) as u8,
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            stationary,
            buildings: placed(&f, "Buildings"),
            map: get("MAP").unwrap_or_default().to_owned(),
            time_hours: get("TIME").and_then(atof).map_or(12.0, f64::from),
            date: f.section_ci("SEASON").and_then(|s| {
                let n = |k: &str| s.get_ci(k).and_then(atof).map(|v| v as u32);
                Some((n("Month")?, n("Day").unwrap_or(15)))
            }),
            year: f
                .section_ci("SEASON")
                .and_then(|s| s.get_ci("Year").and_then(atof))
                .map_or(1940, |v| v as u32),
            cloud_type: get("CloudType").and_then(atof).map_or(0, |v| v as i32),
            cloud_height: get("CloudHeight").and_then(atof).map_or(1000.0, f64::from),
            ship_hp: get("ShipHP")
                .and_then(atof)
                .map(f64::from)
                .filter(|v| (0.001..=100.0).contains(v))
                .unwrap_or(1.0),
            dogfight: f
                .section_ci("BornPlace")
                .is_some_and(|s| !s.entries.is_empty()),
            respawn: RESPAWN_KINDS.map(|k| {
                f.section_ci("RespawnTime")
                    .and_then(|s| s.get_ci(k).and_then(atof))
                    .map_or(1800.0, |v| f64::from(v).clamp(20.0, 1_000_000.0))
            }),
            wind: ["WindDirection", "WindSpeed", "Gust", "Turbulence"].map(|k| {
                f.section_ci("WEATHER")
                    .and_then(|s| s.get_ci(k).and_then(atof))
                    .map(f64::from)
            }),
            player_wing: get("player").map(str::to_owned),
            player_num: get("playerNum").and_then(atof).map_or(0, |v| v as u32),
            wings,
            chiefs: chiefs(&f),
            objectives: objectives(&f),
        }
    }

    pub fn player(&self) -> Option<&Wing> {
        let p = self.player_wing.as_deref()?;
        self.wings.iter().find(|w| w.name == p)
    }
}

fn objectives(f: &SectFile) -> Vec<Objective> {
    let Some(sect) = f.section_ci("Target") else {
        return Vec::new();
    };
    sect.entries
        .iter()
        .filter_map(|(k, v)| {
            let toks: Vec<&str> = std::iter::once(k.as_str())
                .chain(v.split_whitespace())
                .collect();
            let n = |i: usize, d: f64| toks.get(i).and_then(|t| atof(t)).map_or(d, f64::from);
            let kind = n(0, 0.0).clamp(0.0, 7.0) as u8;
            let flags = n(4, 0.0) as i64;
            Some(Objective {
                kind,
                importance: n(1, 0.0).clamp(0.0, 2.0) as u8,
                timeout: (n(2, 0.0) as i64 == 1).then(|| n(3, 0.0).clamp(0.0, 720.0) as u32),
                percent: (flags / 10).clamp(0, 100) as u32,
                land: flags & 1 == 1,
                x: n(5, 0.0),
                y: n(6, 0.0),
                radius: n(7, 1000.0).clamp(2.0, 3000.0),
                object: toks.get(9).map(|s| s.to_string()),
            })
        })
        .collect()
}

fn chiefs(f: &SectFile) -> Vec<Chief> {
    let Some(sect) = f.section_ci("Chiefs") else {
        return Vec::new();
    };
    sect.entries
        .iter()
        .filter_map(|(name, v)| {
            let mut t = v.split_whitespace();
            let kind = t.next()?.to_owned();
            let army = t.next().and_then(|a| a.parse().ok()).unwrap_or(1);
            let road = f
                .section(&format!("{name}_Road"))
                .map(|r| {
                    r.entries
                        .iter()
                        .filter_map(|(k, v)| {
                            let n: Vec<f64> = std::iter::once(k.as_str())
                                .chain(v.split_whitespace())
                                .map(|t| atof(t).map_or(f64::NAN, f64::from))
                                .collect();
                            (n.len() >= 3 && n[0].is_finite() && n[1].is_finite()).then(|| {
                                RoadPoint {
                                    x: n[0],
                                    y: n[1],
                                    width: n[2],
                                    wait: n
                                        .get(3)
                                        .copied()
                                        .filter(|w| w.is_finite())
                                        .unwrap_or(0.0),
                                    speed: if n.len() >= 6 {
                                        n.last().copied().filter(|v| v.is_finite() && *v > 0.0)
                                    } else {
                                        None
                                    },
                                }
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(Chief {
                name: name.clone(),
                kind,
                army,
                road,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// A `TRIGGERS` line is its waypoint's numbers, not a waypoint.
    #[test]
    fn triggers_belong_to_their_waypoint() {
        let m = super::Mission::parse(
            b"[MAIN]\n  MAP Kuban/load.ini\n  player sk0100\n[Wing]\n  sk0100\n[sk0100]\n  Planes 2\n  Class air.BF_109F4\n\
              [sk0100_Way]\n  TAKEOFF_002 1000 2000 0 0 &0\n  TRIGGERS 0 2 20 0\n  NORMFLY_401 5000 6000 1500 400 &0\n  TRIGGERS 1 10 45 5 300\n  LANDING_104 1000 2000 0 0 &0\n",
        );
        let w = &m.player().unwrap().waypoints;
        assert_eq!(w.len(), 3);
        assert_eq!(
            (w[0].subtype(), w[0].extra(1), w[0].extra(2)),
            (2, 2.0, 20.0)
        );
        assert_eq!(
            (w[1].subtype(), w[1].extra(0), w[1].extra(4)),
            (401, 1.0, 300.0)
        );
        assert_eq!(w[2].subtype(), 104);
    }

    #[test]
    fn parses_player_wing() {
        let m = super::Mission::parse(
            b"[MAIN]\n  MAP Kuban/load.ini\n  TIME 7.08\n  player sk0100\n[Wing]\n  sk0100\n[sk0100]\n  Planes 2\n  Class air.BF_109F4\n  Fuel 80\n\
              [sk0100_Way]\n  TAKEOFF 173452.33 132971.58 0 0 &0\n  NORMFLY 170000 140000 1500.00 400.00 &0\n",
        );
        assert_eq!(m.map, "Kuban/load.ini");
        let w = m.player().unwrap();
        assert_eq!(w.class, "air.BF_109F4");
        assert_eq!(w.planes, 2);
        assert_eq!(w.waypoints[0].kind, "TAKEOFF");
        assert_eq!(w.waypoints[1].z, 1500.0);
        let m = super::Mission::parse(b"[NStationary]\n  0_Static ships.Ship$USSEssexCV9 1 8015.45 4946.58 580.00 0.0 0 2\n[Buildings]\n  0_bld House$Hangar 0 10 20 90\n");
        assert_eq!(m.stationary[0].class, "ships.Ship$USSEssexCV9");
        assert_eq!(
            (m.stationary[0].flag, m.stationary[0].x, m.stationary[0].yaw),
            (1, 8015.45, 580.0)
        );
        assert_eq!((m.buildings[0].flag, m.buildings[0].y), (0, 20.0));
    }
}
