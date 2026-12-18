//! Mission score (`docs/behavior/campaign.md`, "Score"): the runtime's `ScoreCounter` and
//! `Scores.compute`, on the score database the install's `ScoreRegister` class defines.

use std::collections::HashMap;

/// `ScoreRegister`: per class its score type (`ScoreItem`: 0 aircraft, 1 tank, 2 car,
/// 3 artillery, 4 AAA, 5 bridge, 6 train, 7 ship, 8 parked aircraft, 9 radio) and the points
/// for destroying one as an enemy and as a friend. Keyed by the class's short name.
pub struct ScoreDb {
    map: HashMap<String, (i32, f64, f64)>,
}

impl ScoreDb {
    pub fn new(classes: &il2_data::Classes) -> Self {
        let map = classes
            .score_register()
            .into_iter()
            .map(|(k, v)| (k.rsplit('.').next().unwrap_or(&k).to_owned(), v))
            .collect();
        ScoreDb { map }
    }

    /// The entry of `class` or its nearest registered superclass (`Property.value` looks up
    /// the class chain).
    pub fn lookup(&self, classes: &il2_data::Classes, class: &str) -> Option<(i32, f64, f64)> {
        let full = if class.starts_with("com.") {
            class.to_owned()
        } else {
            format!("com.maddox.il2.objects.{class}")
        };
        classes.lineage(&full).iter().find_map(|c| {
            self.map
                .get(c.rsplit(['.', '/']).next().unwrap_or(c))
                .copied()
        })
    }
}

/// What the player did in one flight (`ScoreCounter`).
#[derive(Default, Debug, Clone)]
pub struct Tally {
    /// Enemies destroyed: score type, points (halved for a shared kill), shared.
    pub enemy: Vec<(i32, f64, bool)>,
    /// Per enemy aircraft destroyed: its regiment's branch (`ScoreItem.targetArmy`).
    pub enemy_branch: Vec<String>,
    /// The branch of the next victim credited (set before `credit`).
    pub victim: String,
    /// Friends destroyed: points lost.
    pub friend: Vec<f64>,
    /// Enemy aircraft and ground units destroyed by each AI aircraft (by index), for the
    /// dynamic campaign's roster.
    pub by_ai: HashMap<usize, (f64, u32)>,
    /// The difficulty's Shared Kills: off, a kill has no assister (`World.onActorDied`), so the
    /// killer gets it whole and an assisting player nothing.
    pub no_shared: bool,
    /// Shared Kills Historical, and the player's regiment country.
    pub historical: bool,
    pub player_country: String,
}

/// Shared Kills Historical (`World.sharedKillUsers`): only aircraft of these countries' air forces
/// shared victories (Finland, Britain, Hungary, Poland, Romania, Russia, New Zealand, the USA).
pub fn shares_historically(country: &str) -> bool {
    matches!(
        country,
        "fi" | "gb" | "hu" | "pl" | "ro" | "ru" | "rz" | "us"
    )
}

impl Tally {
    /// Credits a destruction to the player when the player is its `killer` or `assist`:
    /// `entry` is the victim's score entry, `enemy` whether it was of the other side.
    pub fn credit(
        &mut self,
        entry: Option<(i32, f64, f64)>,
        enemy: bool,
        killer: Option<usize>,
        assist: Option<usize>,
    ) {
        let Some((kind, e, f)) = entry else { return };
        let assist = if self.no_shared { None } else { assist };
        if let (true, Some(k)) = (enemy, killer.filter(|&k| k >= 1 && k != usize::MAX)) {
            let c = self.by_ai.entry(k - 1).or_default();
            if kind == 0 {
                c.0 += 1.0;
            } else {
                c.1 += 1;
            }
        }
        let mine = killer == Some(0);
        if !mine && assist != Some(0) {
            return;
        }
        if enemy {
            // Shared when someone else also damaged it (`ScoreItem` halves it).
            let shared = !mine || assist.is_some();
            self.enemy
                .push((kind, if shared { 0.5 * e } else { e }, shared));
            if kind == 0 {
                self.enemy_branch.push(std::mem::take(&mut self.victim));
            }
        } else if mine {
            self.friend.push(f);
        }
    }

    /// The debriefing's lines: `airkill <branch> <0.5|1>` per enemy aircraft and
    /// `groundkill <type>` per ground unit, in the order destroyed.
    pub fn kill_lines(&self) -> String {
        let mut out = String::new();
        let mut b = self.enemy_branch.iter();
        for k in &self.enemy {
            if k.0 == 0 {
                let br = b.next().map_or("-", |s| if s.is_empty() { "-" } else { s });
                out += &format!("airkill {br} {}\n", if k.2 { 0.5 } else { 1.0 });
            } else {
                out += &format!("groundkill {}\n", k.0);
            }
        }
        out
    }

    /// Enemy aircraft destroyed (shared ones count half) and ground units destroyed.
    pub fn kills(&self) -> (f64, usize) {
        let air = self
            .enemy
            .iter()
            .filter(|k| k.0 == 0)
            .map(|k| if k.2 { 0.5 } else { 1.0 })
            .sum::<f64>()
            + 0.0;
        (air, self.enemy.iter().filter(|k| k.0 != 0).count())
    }

    /// `Scores.compute`: kills plus objectives met (primary and secondary 50, hidden 100),
    /// less friends destroyed; the gain is cut to a tenth if the player died, half if the
    /// pilot bailed out.
    pub fn score(&self, objectives_met: &[(i32, bool)], dead: bool, bailed: bool) -> i32 {
        let mut up: f64 = self.enemy.iter().map(|k| k.1).sum();
        for &(importance, met) in objectives_met {
            if met {
                up += if importance == 2 { 100.0 } else { 50.0 };
            }
        }
        let down: f64 = self.friend.iter().sum();
        if dead {
            up /= 10.0;
        } else if bailed {
            up /= 2.0;
        }
        (up - down).round() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_and_score() {
        let mut t = Tally::default();
        // Own kill, shared kill (we hit it first), someone else's kill, a friend downed.
        t.victim = "un".into();
        t.credit(Some((0, 100.0, 300.0)), true, Some(0), None);
        t.credit(Some((0, 200.0, 400.0)), true, Some(3), Some(0));
        t.credit(Some((1, 50.0, 100.0)), true, Some(4), None);
        t.credit(Some((0, 100.0, 300.0)), false, Some(0), None);
        assert_eq!(t.kills(), (1.5, 0));
        t.credit(Some((7, 900.0, 900.0)), true, Some(0), None);
        assert_eq!(
            t.kill_lines(),
            "airkill un 1\nairkill - 0.5\ngroundkill 7\n"
        );
        t.enemy.pop();
        assert_eq!(
            t.score(&[(0, true), (2, true), (1, false)], false, false),
            100 + 100 + 150 - 300
        );
        assert_eq!(t.score(&[], true, false), 20 - 300);
    }
}
