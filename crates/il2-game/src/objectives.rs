//! Mission objectives (`[Target]`, `docs/behavior/campaign.md`): followed during the flight and
//! judged when it ends.

use crate::ground::Ground;
use crate::objects::MapObjects;
use crate::traffic::Traffic;
use il2_fm::Sim;
use il2_formats::mission::Objective;

pub struct Tracker {
    pub objectives: Vec<Objective>,
    /// Inspect: the player came within the radius (and landed there, if asked).
    inspected: Vec<bool>,
    /// Ground objects standing in the radius at the start.
    start: Vec<usize>,
    pub time: f64,
    /// The player has flown (inspections count only after that).
    flown: bool,
    /// Objectives whose outcome has been announced (Mission Info HUD).
    announced: Vec<bool>,
}

impl Tracker {
    pub fn new(objectives: Vec<Objective>, objects: &MapObjects) -> Self {
        let start = objectives
            .iter()
            .map(|o| objects.count_in(o.x, o.y, o.radius).0)
            .collect();
        Tracker {
            inspected: vec![false; objectives.len()],
            announced: vec![false; objectives.len()],
            objectives,
            start,
            time: 0.0,
            flown: false,
        }
    }

    pub fn update(&mut self, sim: &Sim, dt: f64) {
        self.time += dt;
        if !sim.on_ground && sim.vel.length() > 30.0 {
            self.flown = true;
        }
        if !self.flown {
            return;
        }
        for (i, o) in self.objectives.iter().enumerate() {
            if o.kind != 3
                || self.inspected[i]
                || o.timeout.is_some_and(|m| self.time > m as f64 * 60.0)
            {
                continue;
            }
            let near = (sim.pos.x - o.x).hypot(sim.pos.y - o.y) < o.radius;
            if near && (!o.land || (sim.on_ground && sim.vel.length() < 1.0)) {
                self.inspected[i] = true;
            }
        }
    }

    /// The Mission Info HUD's news (`ScoreCounter`): the control-log keys of objectives whose
    /// outcome is now settled, each announced once. An attack, bridge or inspection target is
    /// complete once met, failed when its time runs out first; an escort or defence target is
    /// failed once lost, complete when its time runs out with it still held. Hidden targets are
    /// announced only when complete.
    pub fn news(&mut self, met: &[bool]) -> Vec<&'static str> {
        let minutes = self.time / 60.0;
        let mut out = Vec::new();
        for (i, o) in self.objectives.iter().enumerate() {
            let Some(&ok) = met.get(i) else { continue };
            if self.announced[i] {
                continue;
            }
            let expired = o.timeout.is_some_and(|m| minutes >= m as f64);
            let defend = matches!(o.kind, 4..=7);
            let done = if defend {
                if !ok {
                    Some(false)
                } else if expired {
                    Some(true)
                } else {
                    None
                }
            } else if ok {
                Some(true)
            } else if expired {
                Some(false)
            } else {
                None
            };
            let Some(done) = done else { continue };
            self.announced[i] = true;
            let key = match (o.importance, done) {
                (0, true) => "PrimaryTargetComplete",
                (1, true) => "SecondaryTargetComplete",
                (2, true) => "SecretTargetComplete",
                (0, false) => "PrimaryTargetFailed",
                (1, false) => "SecondaryTargetFailed",
                _ => continue,
            };
            out.push(key);
        }
        out
    }

    /// Whether each objective is met now.
    pub fn judge(
        &self,
        traffic: Option<&Traffic>,
        ground: Option<&Ground>,
        objects: &MapObjects,
    ) -> Vec<bool> {
        self.objectives
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let need = o.percent.max(1) as f64 / 100.0;
                let name = o.object.as_deref().unwrap_or("");
                // Share of the named flight or column lost.
                let lost = || -> Option<f64> {
                    if let Some(t) = traffic {
                        let wing: Vec<_> = t
                            .planes
                            .iter()
                            .filter(|p| {
                                p.name.strip_suffix(|c: char| c.is_ascii_digit()) == Some(name)
                            })
                            .collect();
                        if !wing.is_empty() {
                            return Some(
                                wing.iter().filter(|p| p.sim.structure.destroyed).count() as f64
                                    / wing.len() as f64,
                            );
                        }
                    }
                    let col = ground?.columns.iter().find(|c| c.name == name)?;
                    Some(
                        col.units.iter().filter(|u| !u.alive).count() as f64
                            / col.units.len().max(1) as f64,
                    )
                };
                let (alive, _) = objects.count_in(o.x, o.y, o.radius);
                let destroyed = if self.start[i] == 0 {
                    0.0
                } else {
                    1.0 - alive as f64 / self.start[i] as f64
                };
                match o.kind {
                    0 => lost().is_some_and(|l| l >= need),
                    1 => self.start[i] > 0 && destroyed >= need,
                    3 => self.inspected[i],
                    4 | 5 => lost().is_none_or(|l| 1.0 - l >= need),
                    6 => destroyed <= 1.0 - need,
                    // A bridge counts as destroyed once any part of it is down.
                    2 => objects.bridge_damaged(name).unwrap_or(false),
                    7 => !objects.bridge_damaged(name).unwrap_or(false),
                    _ => true,
                }
            })
            .collect()
    }
}

/// The score lines of the flight report (`docs/behavior/campaign.md`, "Score"): `score <n>`,
/// `kills <aircraft> <ground>` (shared aircraft count half) and `friendly <n>`.
pub fn score_report(t: &Tracker, met: &[bool], tally: &crate::score::Tally, sim: &Sim) -> String {
    let objectives: Vec<(i32, bool)> = t
        .objectives
        .iter()
        .zip(met)
        .map(|(o, &m)| (o.importance as i32, m))
        .collect();
    let dead = sim.systems.crew.first().is_some_and(|&w| w >= 100);
    let score = tally.score(&objectives, dead, sim.systems.bailing_out);
    let (air, ground) = tally.kills();
    format!(
        "score {score}\nkills {air} {ground}\nfriendly {}\n{}",
        tally.friend.len(),
        tally.kill_lines()
    )
}

/// The flight's outcome as the menu reads it: `result success|failure`, then one line per
/// objective (`objective <kind> <importance> <met>`).
///
/// A mission is complete (`GUICampaignStat`) when the pilot came through and either the primary
/// objectives were met, the flight lasted more than 20 minutes, or the difficulty's No Instant
/// Success is off (`instant`: then surviving is enough).
pub fn report(t: &Tracker, met: &[bool], player_lost: bool, minutes: f64, instant: bool) -> String {
    let primary_ok = t
        .objectives
        .iter()
        .zip(met)
        .filter(|(o, _)| o.importance == 0)
        .all(|(_, &m)| m);
    let success = !player_lost && (primary_ok || minutes > 20.0 || instant);
    let mut s = format!("result {}\n", if success { "success" } else { "failure" });
    s += &format!("player {}\n", if player_lost { "lost" } else { "alive" });
    s += &format!("minutes {minutes:.1}\n");
    for (o, m) in t.objectives.iter().zip(met) {
        s += &format!("objective {} {} {}\n", o.kind, o.importance, *m as u8);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(kind: u8, importance: u8, timeout: Option<u32>) -> Objective {
        Objective {
            kind,
            importance,
            timeout,
            percent: 50,
            land: false,
            x: 0.0,
            y: 0.0,
            radius: 100.0,
            object: None,
        }
    }

    #[test]
    fn mission_info_news() {
        let mut t = Tracker {
            objectives: vec![obj(1, 0, None), obj(6, 1, Some(10)), obj(1, 2, Some(5))],
            inspected: vec![false; 3],
            start: vec![1; 3],
            time: 0.0,
            flown: true,
            announced: vec![false; 3],
        };
        assert!(t.news(&[false, true, false]).is_empty());
        assert_eq!(t.news(&[true, true, false]), ["PrimaryTargetComplete"]);
        assert!(t.news(&[true, true, false]).is_empty());
        // The hidden target's time runs out unannounced; the defended one is held to the end.
        t.time = 600.0;
        assert_eq!(t.news(&[true, true, false]), ["SecondaryTargetComplete"]);
        assert!(t.announced[2]);
    }
}
