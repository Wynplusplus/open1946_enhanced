//! Co-op over the original protocol (`docs/network/coop.md`): the lobby's places, numbered as
//! every machine numbers them, and the server's start sync.

use il2_data::CockpitKind;

/// A place of the lobby: an aircraft of a wing and one of its cockpits.
#[derive(Clone, Debug, PartialEq)]
pub struct CoopPlace {
    pub wing: String,
    /// The aircraft's number in the wing (0–3).
    pub plane: usize,
    /// The cockpit (0: the pilot's).
    pub cockpit: usize,
    /// The aircraft class (`air.A_20C`).
    pub class: String,
    pub army: u8,
}

impl CoopPlace {
    /// The aircraft's name (`r0100` + `0`).
    pub fn aircraft(&self) -> String {
        format!("{}{}", self.wing, self.plane)
    }
}

/// The lobby's places of a mission (`GUINetAircraft.createListItems`): army 1's wings, then
/// army 2's, in `[Wing]` order; per aircraft each cockpit that is the pilot's or not a
/// pilot's, less a gunner sharing the crew place of the cockpit before it.
pub fn places(vfs: &il2_vfs::Vfs, fms: &il2_data::FlightModels, text: &str) -> Vec<CoopPlace> {
    let file = il2_formats::SectFile::parse(text.as_bytes());
    let m = il2_formats::mission::Mission::parse(text.as_bytes());
    let classes = il2_data::Classes::new(vfs, &fms.keys);
    let armies = crate::traffic::armies(vfs);
    let num = |w: &str, k: &str, d: f64| {
        file.section_ci(w)
            .and_then(|s| s.get_ci(k))
            .and_then(|v| v.trim().parse::<f64>().ok())
            .unwrap_or(d)
    };
    let mut out = Vec::new();
    for army in [1u8, 2] {
        for w in &m.wings {
            if w.name.len() < 3
                || file.section_ci(&w.name).is_none()
                || crate::traffic::wing_army(&armies, &w.name) != army
                || num(&w.name, "StartTime", 0.0) > 0.0
                || num(&w.name, "OnlyAI", 0.0) == 1.0
            {
                continue;
            }
            let Some(seats) = classes.seats(&w.class) else {
                continue;
            };
            let crew = classes
                .aircraft(&w.class)
                .and_then(|a| fms.sect_file(&a.flight_model).ok())
                .and_then(|f| {
                    f.get("Aircraft", "Crew")
                        .and_then(|v| v.trim().parse().ok())
                })
                .unwrap_or(1i32)
                .clamp(1, 20);
            let planes = (num(&w.name, "Planes", 1.0) as usize).clamp(1, 4);
            for plane in 0..planes {
                for cockpit in seat_places(&seats, crew) {
                    out.push(CoopPlace {
                        wing: w.name.clone(),
                        plane,
                        cockpit,
                        class: w.class.clone(),
                        army,
                    });
                }
            }
        }
    }
    out
}

/// Which cockpits of an aircraft are places: the first, and those not a pilot's; a gunner's
/// whose crew place (below `crew`) repeats the one before it is the bombardier's or pilot's
/// gun and left out.
pub fn seat_places(seats: &[(CockpitKind, i32)], crew: i32) -> Vec<usize> {
    let mut out = Vec::new();
    let mut last = -1;
    for (k, &(kind, index)) in seats.iter().enumerate() {
        if k > 0 && kind == CockpitKind::Pilot {
            continue;
        }
        if seats.len() > 1 && index < crew {
            if kind == CockpitKind::Bombardier {
                last = index;
            } else {
                if index == last {
                    continue;
                }
                last = index;
            }
        }
        out.push(k);
    }
    out
}

/// The server's start (`NetServerParams.doMissionCoopEnter` to `startCoopGame`), in ms of the
/// server's clock.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// The lobby: places are chosen.
    Lobby,
    /// `1` sent: waiting for every user's `2` until `until`.
    Check {
        until: u64,
    },
    /// `3` going out: the start at `start`, `delta` the time it was set ahead by.
    Sync {
        start: u64,
        delta: u64,
    },
    /// `5` sent: the mission starts at `at`.
    Starting {
        at: u64,
    },
    Running,
}

/// What the sync asks of the server after a step.
#[derive(Debug, Default, PartialEq)]
pub struct SyncOut {
    /// Users to drop (they never answered).
    pub drop: Vec<u32>,
    /// Send `5` to everyone.
    pub go: bool,
    /// Send `3` (stamp, ms left) to everyone.
    pub tell: Option<(u8, i32)>,
    /// The mission starts now.
    pub started: bool,
}

/// The start sync: the stamp and each user's last answered stamp.
#[derive(Clone, Debug)]
pub struct StartSync {
    pub phase: Phase,
    pub stamp: u8,
    pub answered: std::collections::HashMap<u32, u8>,
}

impl Default for StartSync {
    fn default() -> Self {
        StartSync {
            phase: Phase::Lobby,
            stamp: 0,
            answered: Default::default(),
        }
    }
}

impl StartSync {
    /// The server's pilot pressed Fly: `1` goes out with the stamp returned (`None`: no users,
    /// the mission starts at once).
    pub fn begin(&mut self, now: u64, users: &[u32]) -> Option<u8> {
        if self.phase != Phase::Lobby {
            return None;
        }
        self.answered.clear();
        if users.is_empty() {
            self.phase = Phase::Running;
            return None;
        }
        self.phase = Phase::Check {
            until: now + 32_000,
        };
        Some(self.stamp)
    }

    /// A user's answer: `2` (no stamp: it has entered) or `4` with the stamp.
    pub fn answer(&mut self, user: u32, stamp: Option<u8>, now: u64, users: &[u32]) -> SyncOut {
        let s = stamp.unwrap_or(self.stamp);
        let mut out = SyncOut::default();
        match (&self.phase, stamp) {
            (Phase::Check { .. }, None) => {
                self.answered.insert(user, s);
            }
            (Phase::Sync { start, .. }, Some(s)) if s == self.stamp => {
                let start = *start;
                self.answered.insert(user, s);
                if users
                    .iter()
                    .all(|u| self.answered.get(u) == Some(&self.stamp))
                {
                    self.phase = Phase::Starting { at: start };
                    out.go = true;
                }
            }
            _ => {}
        }
        let _ = now;
        out
    }

    /// A step of the server's clock (`netUpdate`), with the users present.
    pub fn step(&mut self, now: u64, users: &[u32]) -> SyncOut {
        let mut out = SyncOut::default();
        let missing = |a: &std::collections::HashMap<u32, u8>, st: u8| -> Vec<u32> {
            users
                .iter()
                .copied()
                .filter(|u| a.get(u) != Some(&st))
                .collect()
        };
        match self.phase.clone() {
            Phase::Lobby | Phase::Running => {}
            Phase::Check { until } => {
                if users.is_empty() {
                    self.phase = Phase::Running;
                    out.started = true;
                    return out;
                }
                let m = missing(&self.answered, self.stamp);
                if !m.is_empty() {
                    if now <= until {
                        return out;
                    }
                    out.drop = m;
                }
                self.stamp = self.stamp.wrapping_add(1);
                self.phase = Phase::Sync {
                    start: now + 4000,
                    delta: 4000,
                };
                out.tell = Some((self.stamp, 4000));
            }
            Phase::Sync { start, delta } => {
                if users.is_empty() {
                    self.phase = Phase::Starting { at: start };
                    out.go = true;
                    return out;
                }
                if now + delta / 2 > start {
                    if delta >= 32_000 {
                        out.drop = missing(&self.answered, self.stamp);
                        self.phase = Phase::Starting { at: start };
                        out.go = true;
                        return out;
                    }
                    self.stamp = self.stamp.wrapping_add(1);
                    let delta = delta * 2;
                    self.phase = Phase::Sync {
                        start: now + delta,
                        delta,
                    };
                }
                if let Phase::Sync { start, .. } = self.phase {
                    out.tell = Some((self.stamp, start.saturating_sub(now) as i32));
                }
            }
            Phase::Starting { at } => {
                if now >= at {
                    self.phase = Phase::Running;
                    out.started = true;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seats_numbered_like_the_lobby() {
        use CockpitKind::*;
        // A pilot, a bombardier on crew place 1, a gunner on place 1 (the bombardier's gun),
        // a gunner on place 2, and a second pilot's cockpit (not a place).
        let seats = [
            (Pilot, 0),
            (Bombardier, 1),
            (Gunner, 1),
            (Gunner, 2),
            (Pilot, 0),
        ];
        assert_eq!(seat_places(&seats, 3), vec![0, 1, 3]);
        // A single cockpit is the pilot's place.
        assert_eq!(seat_places(&[(Pilot, 0)], 1), vec![0]);
        // Crew places past the crew count are not compared.
        assert_eq!(
            seat_places(&[(Pilot, 0), (Gunner, 5), (Gunner, 5)], 2),
            vec![0, 1, 2]
        );
    }

    #[test]
    fn start_sync_waits_for_every_answer() {
        let users = [7, 9];
        let mut s = StartSync::default();
        assert_eq!(s.begin(0, &users), Some(0));
        s.answer(7, None, 10, &users);
        assert_eq!(s.step(20, &users), SyncOut::default());
        s.answer(9, None, 30, &users);
        // All entered: the stamp moves on and the start is set 4 s ahead.
        let o = s.step(40, &users);
        assert_eq!(o.tell, Some((1, 4000)));
        assert_eq!(
            s.phase,
            Phase::Sync {
                start: 4040,
                delta: 4000
            }
        );
        // Answers with the new stamp start it.
        assert!(!s.answer(7, Some(1), 50, &users).go);
        assert!(s.answer(9, Some(1), 60, &users).go);
        assert_eq!(s.phase, Phase::Starting { at: 4040 });
        assert!(!s.step(4000, &users).started);
        assert!(s.step(4040, &users).started);
    }

    #[test]
    fn start_sync_doubles_then_gives_up() {
        let users = [7];
        let mut s = StartSync::default();
        s.begin(0, &users);
        s.answer(7, None, 0, &users);
        s.step(0, &users);
        // No answer: past half the time the stamp moves on and the time doubles.
        let o = s.step(2001, &users);
        assert_eq!(s.stamp, 2);
        assert_eq!(o.tell, Some((2, 8000)));
        // 8 s, 16 s, 32 s; then the missing user is dropped and the mission starts.
        let mut t = 2001;
        let mut dropped = Vec::new();
        for _ in 0..10 {
            t += 20_000;
            let o = s.step(t, &users);
            if o.go {
                dropped = o.drop;
                break;
            }
        }
        assert_eq!(dropped, vec![7]);
    }

    #[test]
    fn no_users_start_at_once() {
        let mut s = StartSync::default();
        assert_eq!(s.begin(0, &[]), None);
        assert_eq!(s.phase, Phase::Running);
    }
}
