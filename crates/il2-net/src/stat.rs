//! A pilot's network statistics (`docs/network/relay.md`, "Statistics"): what a client reports
//! of its sorties and what the server tells everyone.

/// The record's size without team scores: 8 counts, 9 times and totals, 10 + 10 kill
/// counts, 7 shot counts and the player's state.
pub const STAT_LEN: usize = 8 * 4 + 9 * 4 + 20 * 4 + 7 * 4 + 1;

/// User message kinds: a client's sortie result (`5`) and running total (`7`); the server's
/// record of a user (`4`, after a sortie; `6`, running).
pub const STAT_INC: u8 = 5;
pub const STAT_CUR_INC: u8 = 7;
pub const STAT: u8 = 4;
pub const STAT_CUR: u8 = 6;

/// `NetUserStat`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserStat {
    /// Missions, sorties, take-offs, landings, ditchings, bail-outs, deaths, captures.
    pub counts: [i32; 8],
    /// Flying times (total, single, multiplayer, gunner, night, instruments, cross-country),
    /// then the rating and the score.
    pub totals: [f32; 9],
    /// Kills by score item kind: enemies, then friends.
    pub enemy: [i32; 10],
    pub friend: [i32; 10],
    /// Bullets fired, hit, hit in the air; rockets fired, hit; bombs dropped, hit.
    pub shots: [i32; 7],
    /// The player's state (`curPlayerState`).
    pub state: u8,
}

impl UserStat {
    pub fn score(&self) -> f32 {
        self.totals[8]
    }

    pub fn set_score(&mut self, s: f32) {
        self.totals[8] = s;
    }

    /// Reads a record (big-endian, as the protocol's numbers are).
    pub fn parse(b: &[u8]) -> Option<UserStat> {
        if b.len() < STAT_LEN {
            return None;
        }
        let mut at = 0;
        let mut int = || {
            let v = i32::from_be_bytes(b[at..at + 4].try_into().unwrap());
            at += 4;
            v
        };
        let mut s = UserStat::default();
        for c in &mut s.counts {
            *c = int();
        }
        for t in &mut s.totals {
            *t = f32::from_bits(int() as u32);
        }
        for k in s.enemy.iter_mut().chain(s.friend.iter_mut()) {
            *k = int();
        }
        for k in &mut s.shots {
            *k = int();
        }
        s.state = b[STAT_LEN - 1];
        Some(s)
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        for c in &self.counts {
            out.extend_from_slice(&c.to_be_bytes());
        }
        for t in &self.totals {
            out.extend_from_slice(&t.to_be_bytes());
        }
        for k in self.enemy.iter().chain(&self.friend).chain(&self.shots) {
            out.extend_from_slice(&k.to_be_bytes());
        }
        out.push(self.state);
    }

    /// Adds `o` (`NetUserStat.inc`): every number summed, the state taken from `o`.
    pub fn inc(&mut self, o: &UserStat) {
        for (a, b) in self.counts.iter_mut().zip(&o.counts) {
            *a += b;
        }
        for (a, b) in self.totals.iter_mut().zip(&o.totals) {
            *a += b;
        }
        for (a, b) in self.enemy.iter_mut().zip(&o.enemy) {
            *a += b;
        }
        for (a, b) in self.friend.iter_mut().zip(&o.friend) {
            *a += b;
        }
        for (a, b) in self.shots.iter_mut().zip(&o.shots) {
            *a += b;
        }
        self.state = o.state;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_inc() {
        let mut s = UserStat::default();
        s.counts[1] = 2;
        s.set_score(12.5);
        s.enemy[3] = 1;
        s.state = 4;
        let mut b = Vec::new();
        s.encode(&mut b);
        assert_eq!(b.len(), STAT_LEN);
        let r = UserStat::parse(&b).unwrap();
        assert_eq!(r, s);
        let mut t = r.clone();
        t.inc(&s);
        assert_eq!(
            (t.counts[1], t.score(), t.enemy[3], t.state),
            (4, 25.0, 2, 4)
        );
    }
}
