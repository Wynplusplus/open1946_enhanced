//! The dynamic campaign's squadron roster (`docs/behavior/campaign.md`, "Roster"): the
//! original's `squadron.dat` / `archive.dat` text format, pilots named from the DGen name lists,
//! DGen's sorties of the pilots who stay behind and its promotions.

use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pilot {
    pub first: String,
    pub last: String,
    pub born: String,
    pub place: String,
    pub rank: i32,
    pub sorties: u32,
    pub kills: f64,
    pub ground: u32,
    /// Awards (`MEDALS:`), the award numbers in the order received.
    pub medals: Vec<u32>,
    pub events: Vec<String>,
}

/// Pilots in a squadron (the runtime keeps 16).
pub const SIZE: usize = 16;

/// Reads a roster file (`squadron.dat`, `archive.dat`): one block of `KEY: value` lines per
/// pilot, ended by a line of dashes; blocks without both names are skipped.
pub fn parse(text: &str) -> Vec<Pilot> {
    let mut out = Vec::new();
    let mut p = Pilot::default();
    let flush = |p: &mut Pilot, out: &mut Vec<Pilot>| {
        let done = std::mem::take(p);
        if !done.first.is_empty() && !done.last.is_empty() {
            out.push(done);
        }
    };
    for line in text.lines() {
        if line.starts_with("--------") {
            flush(&mut p, &mut out);
            continue;
        }
        let Some((key, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim();
        match key {
            "FIRST NAME" => p.first = v.to_owned(),
            "LAST NAME" => p.last = v.to_owned(),
            "DATE OF BIRTH" => p.born = v.to_owned(),
            "PLACE OF BIRTH" => p.place = v.to_owned(),
            "RANK" => p.rank = v.parse().unwrap_or(0),
            "SORTIES" => p.sorties = v.parse().unwrap_or(0),
            "KILLS" => p.kills = v.parse().unwrap_or(0.0),
            "GROUND" => p.ground = v.parse().unwrap_or(0),
            "MEDALS" => {
                p.medals = v
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect()
            }
            "EVENT" => p.events.push(v.to_owned()),
            _ => {}
        }
    }
    flush(&mut p, &mut out);
    out
}

/// Writes pilots in the roster format.
pub fn write(pilots: &[Pilot]) -> String {
    let mut s = String::new();
    for p in pilots {
        s += &format!(
            "FIRST NAME: {}\nLAST NAME: {}\nDATE OF BIRTH: {}\nPLACE OF BIRTH: {}\nPHOTO: \n\
                          RANK: {}\nSORTIES: {}\nKILLS: {}\nGROUND: {}\nNMEDALS: {}\nMEDALS: {}\n",
            p.first,
            p.last,
            p.born,
            p.place,
            p.rank,
            p.sorties,
            p.kills,
            p.ground,
            p.medals.len(),
            p.medals
                .iter()
                .map(|m| m.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        );
        for e in &p.events {
            s += &format!("EVENT: {e}\n");
        }
        s += "--------------------------------\n";
    }
    s
}

/// The DGen name list (`<people>.dat`: weight, `Last,First`) and birthplace list
/// (`<country>.dat`: weight, [population,] place) of a campaign country (its `campaigns<Cc>…`
/// prefix: `Ru`, `De`, `GB`, …).
pub fn lists(country: &str) -> (&'static str, &'static str) {
    let c = country.to_ascii_lowercase();
    let pick = |p: &str| c.starts_with(p);
    if pick("ru") {
        ("Russians.dat", "USSR.dat")
    } else if pick("de") {
        ("Germans.dat", "Germany.dat")
    } else if pick("gb") || pick("ra") || pick("rz") || pick("rn") {
        ("British.dat", "England.dat")
    } else if pick("us") || pick("um") || pick("un") {
        ("Americans.dat", "USA.dat")
    } else if pick("fr") {
        ("French.dat", "France.dat")
    } else if pick("du") {
        ("Dutch.dat", "Holland.dat")
    } else if pick("pl") {
        ("PolesWP.dat", "PolandWP.dat")
    } else if pick("fi") {
        ("Finns.dat", "Finland.dat")
    } else if pick("hu") {
        ("Hungarians.dat", "Hungary.dat")
    } else if pick("ro") {
        ("Romanians.dat", "Romania.dat")
    } else if pick("sk") {
        ("slovaks.dat", "slovakia.dat")
    } else {
        ("Japanese.dat", "Japan.dat")
    }
}

/// A small deterministic generator (xorshift).
pub struct Rng(pub u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

/// Recruits from the name lists (`names`: `Last,First` per line after a weight; `places`:
/// the last field of each line). Birth years 1915–1922.
pub struct Recruiter {
    names: Vec<(String, String)>,
    places: Vec<String>,
}

fn latin1(d: &[u8]) -> String {
    d.iter().map(|&b| b as char).collect()
}

impl Recruiter {
    pub fn new(dgen: &Path, country: &str) -> Self {
        let (people, land) = lists(country);
        let read = |f: &str| {
            std::fs::read_dir(dgen)
                .ok()
                .and_then(|r| {
                    r.flatten()
                        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(f))
                })
                .and_then(|e| std::fs::read(e.path()).ok())
                .map(|d| latin1(&d))
                .unwrap_or_default()
        };
        let names = read(people)
            .lines()
            .filter_map(|l| {
                let (_, n) = l.split_once(char::is_whitespace)?;
                let (last, first) = n.trim().split_once(',')?;
                Some((first.trim().to_owned(), last.trim().to_owned()))
            })
            .collect();
        let places = read(land)
            .lines()
            .filter_map(|l| {
                let mut f: Vec<&str> = l.split_whitespace().collect();
                // Weight and population columns are numbers; the place may have spaces.
                while f.first().is_some_and(|w| w.parse::<f64>().is_ok()) {
                    f.remove(0);
                }
                (!f.is_empty()).then(|| f.join(" "))
            })
            .collect();
        Recruiter { names, places }
    }

    /// A new pilot of rank 0, not named like anyone in `taken`.
    pub fn recruit(&self, rng: &mut Rng, taken: &[Pilot]) -> Pilot {
        let mut name = ("Ivan".to_owned(), "Petrov".to_owned());
        for _ in 0..64 {
            if let Some(n) = self.names.get(rng.below(self.names.len())) {
                name = n.clone();
                if !taken.iter().any(|p| p.first == name.0 && p.last == name.1) {
                    break;
                }
            }
        }
        let place = self
            .places
            .get(rng.below(self.places.len()))
            .cloned()
            .unwrap_or_default();
        Pilot {
            first: name.0,
            last: name.1,
            born: format!(
                "{:02}.{:02}.19{}",
                1 + rng.below(28),
                1 + rng.below(12),
                15 + rng.below(8)
            ),
            place,
            ..Default::default()
        }
    }
}

/// One member's part in a flight: place in the flight, lost, pilot dead, bailed out, aircraft and
/// ground kills, and whether it is the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sortie {
    pub place: usize,
    pub lost: bool,
    pub dead: bool,
    pub bailed: bool,
    pub air: f64,
    pub ground: u32,
    pub player: bool,
    /// The pilot was wounded; the flight ended over enemy ground.
    pub wounded: bool,
    pub enemy: bool,
}

/// Reads the `flight …` lines of a flight report.
pub fn sorties(report: &str) -> Vec<Sortie> {
    report
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.strip_prefix("flight ")?.split_whitespace().collect();
            let num = |i: usize| f.get(i).and_then(|x| x.parse::<f64>().ok());
            Some(Sortie {
                place: num(0)? as usize,
                lost: num(1)? != 0.0,
                dead: num(2)? != 0.0,
                bailed: num(3)? != 0.0,
                air: num(4)?,
                ground: num(5)? as u32,
                player: f.contains(&"player"),
                wounded: num(6).is_some_and(|v| v != 0.0),
                enemy: num(7).is_some_and(|v| v != 0.0),
            })
        })
        .collect()
}

/// DGen's merit: ground kills / 3 (whole) + 3 per aircraft kill + sorties.
pub fn merit(p: &Pilot) -> i64 {
    p.ground as i64 / 3 + 3 * p.kills as i64 + p.sorties as i64
}

/// How many awards DGen gives for a record. `country`: the campaign's (`de` has its own
/// table for fighter pilots by year, `pl` gives one award at most); `fighter`: a fighter
/// pilot; `year`: the year (1941 → 1); `ladder8`: up to 8 awards (the Soviet and German
/// ladders), else 7.
pub fn awards_due(p: &Pilot, country: &str, fighter: bool, year: i32, ladder8: bool) -> u32 {
    let most = if ladder8 { 8 } else { 7 };
    let k = p.kills as i64;
    let g = p.ground as i64;
    let passed = |v: i64, t: &[i64]| t.iter().filter(|&&x| v >= x).count() as u32;
    if country == "pl" {
        let v = if fighter {
            g / 10 + k
        } else {
            g / 2 + k + p.sorties as i64
        };
        return (v > 4) as u32;
    }
    if !fighter {
        let v = g / 2 + k + p.sorties as i64;
        return passed(v, &[5, 10, 15, 45, 90, 120, 150, 200]).min(most);
    }
    let v = g / 10 + k;
    if country == "de" {
        if v < 15 {
            return passed(v, &[2, 5]);
        }
        // Past 15: three to seven, by the year's limits (`> limit` moves up one).
        let limits: [i64; 4] = match year {
            1 => [30, 60, 100, 150],
            2 => [60, 90, 150, 200],
            3 => [90, 120, 180, 250],
            4 => [120, 150, 200, 300],
            _ => [120, 150, 200, 360],
        };
        return 3 + limits.iter().filter(|&&l| v > l).count() as u32;
    }
    passed(v, &[2, 5, 15, 30, 40, 50, 60, 75]).min(most)
}

/// Whether DGen promotes a pilot of rank `rank` with `merit`: past 15, 50, 100, 200, 300 and
/// 400 for ranks 0 to 5.
pub fn promotion_due(rank: i32, merit: i64) -> bool {
    [15, 50, 100, 200, 300, 400]
        .iter()
        .enumerate()
        .any(|(r, &m)| merit > m && rank < r as i32 + 1)
}

/// Whether the squadron has room above a pilot of rank `rank` (`counts`: active pilots per
/// rank). `pacific`: DGen's Pacific campaigns have their own limits.
pub fn rank_room(rank: i32, counts: &[u32; 7], pacific: bool) -> bool {
    if !pacific {
        rank < 2
            || (rank < 3 && counts[3] < 4)
            || (rank < 4 && counts[4] < 3)
            || (rank < 5 && counts[5] < 2)
            || (rank < 6 && counts[6] == 0)
    } else {
        rank < 1
            || (rank < 2 && counts[2] < 4)
            || (rank < 3 && counts[3] == 0)
            || (counts[4] == 0 && counts[5] == 0 && counts[6] == 0)
    }
}

/// What DGen's sortie of a pilot who stayed behind gives (`r` drawn from 500–999): an aircraft
/// kill (fighter campaigns) or a ground kill, and whether the pilot is killed or missing.
pub fn stay_behind(p: &Pilot, r: i64, fighter: bool) -> (bool, bool, bool, bool) {
    let exp = 5 * p.kills as i64 + 2 * p.ground as i64 + p.sorties as i64;
    // (fighter kill above, ground kill above, killed below, missing below)
    let (fk, gk, dead, miss) = if exp < 3 {
        (981, 800, 510, 525)
    } else if exp < 10 {
        (951, 750, 505, 510)
    } else if exp < 31 {
        (901, 0, 503, 505)
    } else {
        (801, 0, 501, 502)
    };
    let air = fighter && r >= fk;
    let ground = !fighter && r > gk;
    (air, ground, r < dead, r >= dead && r < miss)
}

/// Applies a flight to the roster (`pilots[0]` is the player; the flight's other places are
/// flown by the next pilots in roster order), then DGen's sorties of the pilots who stayed
/// behind, its awards and promotions. `fighter`: a fighter campaign; `pacific`: DGen's Pacific
/// rank limits; `country`: the campaign's two-letter country; `historical`: DGen's
/// `HistoricalRanks` (the ranks of replacements); `archive`: `archive.dat`'s pilots, from which
/// one back from hospital may rejoin. Returns the pilots gone, for `archive.dat`, and the events
/// to show.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    pilots: &mut Vec<Pilot>,
    archive: &mut Vec<Pilot>,
    flight: &[Sortie],
    date: &str,
    recruiter: &Recruiter,
    rng: &mut Rng,
    fighter: bool,
    pacific: bool,
    country: &str,
    historical: bool,
) -> (Vec<Pilot>, Vec<String>, u32) {
    // The Soviet and German award ladders have eight steps.
    let ru_de = country.starts_with("ru") || country.starts_with("de");
    let mut gone = Vec::new();
    let mut hospital = false;
    let mut news = Vec::new();
    let mut order: Vec<Sortie> = flight.to_vec();
    order.sort_by_key(|s| (!s.player, s.place));
    let mut next = 1;
    let mut lost_idx = Vec::new();
    for s in order {
        let i = if s.player {
            0
        } else {
            let i = next;
            next += 1;
            i
        };
        let Some(p) = pilots.get_mut(i) else { continue };
        p.sorties += 1;
        p.kills += s.air;
        p.ground += s.ground;
        let name = format!("{} {}", p.first, p.last);
        if s.lost && !s.bailed || s.dead {
            p.events.push(format!("{date} killed in action"));
            news.push(format!("{name} killed in action"));
            if i != 0 {
                lost_idx.push(i);
            }
            continue;
        }
        if s.bailed {
            p.events.push(format!("{date} bailed out"));
            news.push(format!("{name} bailed out"));
        }
        // DGen: a survivor whose aircraft came down over enemy ground is missing; a wounded
        // pilot goes to hospital. Both leave the squadron (the player stays in it).
        let what = if s.lost && s.enemy {
            Some("missing in action")
        } else if s.wounded {
            Some("hospitalized")
        } else {
            None
        };
        if let Some(what) = what {
            p.events.push(format!("{date} {what}"));
            news.push(format!("{name} {what}"));
            if i != 0 {
                lost_idx.push(i);
            } else {
                hospital = s.wounded;
            }
        }
    }
    // The pilots who stayed behind fly DGen's own sorties; with the player in hospital the
    // squadron flies on without them, up to 30 missions, until more than two are lost.
    let mut skipped = 0;
    if hospital {
        let missions = 1 + rng.below(30) as u32;
        let mut losses = 0;
        while skipped < missions && losses <= 2 {
            skipped += 1;
            for i in 1..pilots.len() {
                let r = rng.below(1000) as i64;
                if r < 500 || lost_idx.contains(&i) {
                    continue;
                }
                losses += stay_behind_sortie(&mut pilots[i], r, fighter, date, &mut news) as u32;
                if pilots[i]
                    .events
                    .last()
                    .is_some_and(|e| e.ends_with("in action"))
                {
                    lost_idx.push(i);
                }
            }
        }
    } else {
        for i in next.max(1)..pilots.len() {
            if lost_idx.contains(&i) {
                continue;
            }
            let r = 500 + rng.below(500) as i64;
            if stay_behind_sortie(&mut pilots[i], r, fighter, date, &mut news) {
                lost_idx.push(i);
            }
        }
    }
    // Awards, one per flight, then promotions, one rank at a time; with no room above, a pilot
    // is transferred.
    let year = date
        .get(..4)
        .and_then(|y| y.parse::<i32>().ok())
        .map_or(0, |y| y - 1940);
    for (i, p) in pilots.iter_mut().enumerate() {
        if lost_idx.contains(&i) {
            continue;
        }
        if (p.medals.len() as u32) < awards_due(p, country, fighter, year, ru_de) {
            let next = p.medals.len() as u32 + 1;
            p.medals.push(next);
            p.events.push(format!("{date} awarded"));
            news.push(format!("{} {} awarded", p.first, p.last));
        }
    }
    for i in 0..pilots.len() {
        if lost_idx.contains(&i) || !promotion_due(pilots[i].rank, merit(&pilots[i])) {
            continue;
        }
        let mut counts = [0u32; 7];
        for (k, q) in pilots.iter().enumerate() {
            if !lost_idx.contains(&k) {
                counts[q.rank.clamp(0, 6) as usize] += 1;
            }
        }
        let p = &mut pilots[i];
        let name = format!("{} {}", p.first, p.last);
        if rank_room(p.rank, &counts, pacific) {
            p.rank += 1;
            p.events.push(format!("{date} promoted"));
            news.push(format!("{name} promoted"));
        } else if i != 0 {
            p.events.push(format!("{date} transferred"));
            news.push(format!("{name} transferred"));
            lost_idx.push(i);
        }
    }
    lost_idx.sort_unstable();
    for i in lost_idx.into_iter().rev() {
        gone.push(pilots.remove(i));
    }
    // Replacements: a commander when the squadron has no senior pilot, flight leaders while
    // it has fewer than three, then rank 0 (one at a time, counting again each time). The
    // first may be a pilot back from hospital; the rest are new.
    let mut commander = true;
    let mut reunited = false;
    while pilots.len() < SIZE {
        let rank = replacement_rank(pilots, commander, pacific, historical);
        commander = false;
        if !reunited {
            if let Some(k) = from_hospital(archive, pilots, rank) {
                reunited = true;
                let mut p = archive.remove(k);
                p.events.push(format!("{date} returned from hospital"));
                news.push(format!("{} {} returns from hospital", p.first, p.last));
                pilots.push(p);
                continue;
            }
        }
        let mut p = recruiter.recruit(rng, pilots);
        p.rank = rank;
        news.push(format!("{} {} joins the squadron", p.first, p.last));
        pilots.push(p);
    }
    (gone, news, skipped)
}

/// A pilot of `archive` back from hospital to fill a place of `rank` (5: commander, 4: leader,
/// 0: pilot): among the first 16 whose last event is the hospital stay, the first of rank 6,
/// else 5, else 4 for a commander; 4, else 3 for a leader; under 3 for a pilot. None when the
/// squadron has a pilot of that name.
fn from_hospital(archive: &[Pilot], squadron: &[Pilot], rank: i32) -> Option<usize> {
    let pool: Vec<usize> = archive
        .iter()
        .enumerate()
        .filter(|(_, p)| p.events.last().is_some_and(|e| e.ends_with("hospitalized")))
        .map(|(k, _)| k)
        .take(16)
        .collect();
    let first = |ok: &dyn Fn(i32) -> bool| pool.iter().copied().find(|&k| ok(archive[k].rank));
    let k = match rank {
        5 => first(&|r| r == 6)
            .or_else(|| first(&|r| r == 5))
            .or_else(|| first(&|r| r == 4)),
        4 => first(&|r| r == 4).or_else(|| first(&|r| r == 3)),
        _ => first(&|r| r < 3),
    }?;
    let p = &archive[k];
    (!squadron
        .iter()
        .any(|q| q.first == p.first && q.last == p.last))
    .then_some(k)
}

/// The rank of the next replacement (`docs/behavior/campaign.md`, "Roster"): 5 when
/// `commander` may still come and the squadron lacks a senior pilot, 4 while it has fewer than
/// three leaders, else 0. `pilots[0]` is the player.
pub fn replacement_rank(pilots: &[Pilot], commander: bool, pacific: bool, historical: bool) -> i32 {
    let mut c = [0u32; 7];
    for p in pilots {
        c[p.rank.clamp(0, 6) as usize] += 1;
    }
    let player = pilots.first().map_or(0, |p| p.rank);
    let lacks_commander = if pacific || historical {
        c[3] + c[4] + c[5] + c[6] == 0
    } else {
        let (top, senior) = (c[5] + c[6], c[4] + c[5] + c[6]);
        senior == 0 || (player == 5 && top == 1) || (player == 4 && senior == 1)
    };
    let lacks_leaders = if pacific || historical {
        c[2] + c[3] + c[4] + c[5] + c[6] < 3
    } else {
        c[3] + c[4] + c[5] + c[6] < 3
    };
    if commander && lacks_commander {
        5
    } else if lacks_leaders {
        4
    } else {
        0
    }
}

/// One DGen sortie of a pilot who stayed behind, with draw `r`; true when the pilot is lost.
fn stay_behind_sortie(
    p: &mut Pilot,
    r: i64,
    fighter: bool,
    date: &str,
    news: &mut Vec<String>,
) -> bool {
    let (air, ground, dead, missing) = stay_behind(p, r, fighter);
    p.kills += air as u8 as f64;
    p.ground += ground as u32;
    p.sorties += 1;
    if dead || missing {
        let what = if dead {
            "killed in action"
        } else {
            "missing in action"
        };
        p.events.push(format!("{date} {what}"));
        news.push(format!("{} {} {what}", p.first, p.last));
    }
    dead || missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let p = Pilot {
            first: "Ivan".into(),
            last: "Kozhedub".into(),
            born: "08.06.1920".into(),
            place: "Obrazhievka".into(),
            rank: 2,
            sorties: 12,
            kills: 3.5,
            ground: 4,
            medals: vec![1, 2],
            events: vec!["x".into()],
        };
        let q = parse(&write(&[p.clone(), p.clone()]));
        assert_eq!(q, vec![p.clone(), p]);
    }

    #[test]
    fn losses_and_replacements() {
        let r = Recruiter {
            names: vec![("A".into(), "B".into()), ("C".into(), "D".into())],
            places: vec!["Here".into()],
        };
        let mut rng = Rng(7);
        let mut pilots: Vec<Pilot> = (0..SIZE).map(|_| r.recruit(&mut rng, &[])).collect();
        let report = "flight 0 0 0 0 1 0 player\nflight 1 1 1 0 0 0\nflight 2 1 0 1 0.5 2 0 0\nflight 3 1 0 1 0 0 0 1\n";
        let f = sorties(report);
        assert_eq!(f.len(), 4);
        assert!(f[3].enemy && !f[3].wounded && !f[3].player);
        let second = pilots[2].clone();
        let dead = pilots[1].clone();
        let downed = pilots[3].clone();
        let (gone, _, skipped) = apply(
            &mut pilots,
            &mut Vec::new(),
            &f,
            "1941-07-01",
            &r,
            &mut rng,
            true,
            false,
            "ru",
            true,
        );
        // The flight's dead pilot is gone (pilots who stayed behind may be lost too).
        assert!(gone
            .iter()
            .any(|g| g.first == dead.first && g.last == dead.last));
        // The one who came down over enemy ground is missing.
        let lost = gone
            .iter()
            .find(|g| g.first == downed.first && g.last == downed.last && g.born == downed.born)
            .expect("missing pilot archived");
        assert!(lost
            .events
            .last()
            .is_some_and(|e| e.ends_with("missing in action")));
        assert_eq!(pilots.len(), SIZE);
        assert_eq!(skipped, 0);
        assert_eq!(pilots[0].kills, 1.0);
        // The pilot who bailed out moved up into the dead one's place.
        assert_eq!(pilots[1].first, second.first);
        assert_eq!((pilots[1].kills, pilots[1].ground), (0.5, 2));
    }

    #[test]
    fn dgen_rules() {
        let mut p = Pilot::default();
        // A green pilot: a kill only at 981 and above, killed below 510, missing to 524.
        assert_eq!(stay_behind(&p, 981, true), (true, false, false, false));
        assert_eq!(stay_behind(&p, 509, true), (false, false, true, false));
        assert_eq!(stay_behind(&p, 524, true), (false, false, false, true));
        assert_eq!(stay_behind(&p, 801, false), (false, true, false, false));
        p.sorties = 40;
        assert_eq!(stay_behind(&p, 801, true), (true, false, false, false));
        // Merit: 7 ground / 3 = 2, 2 kills = 6, 10 sorties.
        p = Pilot {
            ground: 7,
            kills: 2.0,
            sorties: 10,
            ..Default::default()
        };
        assert_eq!(merit(&p), 18);
        assert!(promotion_due(0, 18) && !promotion_due(1, 18));
        let mut c = [0u32; 7];
        assert!(rank_room(1, &c, false));
        c[3] = 4;
        c[4] = 3;
        c[5] = 2;
        c[6] = 1;
        assert!(!rank_room(2, &c, false));
        c[6] = 0;
        assert!(rank_room(2, &c, false));
    }

    #[test]
    fn awards() {
        let mut p = Pilot {
            kills: 16.0,
            ..Default::default()
        };
        assert_eq!(awards_due(&p, "ru", true, 2, true), 3);
        assert_eq!(awards_due(&p, "de", true, 2, true), 3);
        p.kills = 95.0;
        assert_eq!(awards_due(&p, "de", true, 2, true), 5);
        assert_eq!(awards_due(&p, "de", true, 4, true), 3);
        assert_eq!(awards_due(&p, "ru", true, 2, false), 7);
        assert_eq!(awards_due(&p, "pl", true, 2, false), 1);
        let q = Pilot {
            sorties: 12,
            ground: 6,
            ..Default::default()
        };
        // Not a fighter pilot: 6 / 2 + 12 = 15.
        assert_eq!(awards_due(&q, "ru", false, 2, true), 3);
    }

    #[test]
    fn back_from_hospital() {
        let pilot = |first: &str, rank: i32, last_event: &str| Pilot {
            first: first.into(),
            last: "X".into(),
            rank,
            events: vec![format!("1942-01-01 {last_event}")],
            ..Default::default()
        };
        let archive = vec![
            pilot("Dead", 5, "killed in action"),
            pilot("Low", 1, "hospitalized"),
            pilot("Lead", 3, "hospitalized"),
            pilot("Boss", 4, "hospitalized"),
        ];
        // A commander place takes rank 6, 5 or 4: the rank-4 pilot.
        assert_eq!(from_hospital(&archive, &[], 5), Some(3));
        // A leader place: rank 4 first, else 3.
        assert_eq!(from_hospital(&archive, &[], 4), Some(3));
        assert_eq!(from_hospital(&archive[..3], &[], 4), Some(2));
        // A pilot place: under rank 3.
        assert_eq!(from_hospital(&archive, &[], 0), Some(1));
        // Not when the squadron has a namesake.
        assert_eq!(from_hospital(&archive, &[pilot("Low", 0, "")], 0), None);
    }

    #[test]
    fn replacement_ranks() {
        let with = |ranks: &[i32]| -> Vec<Pilot> {
            ranks
                .iter()
                .map(|&rank| Pilot {
                    rank,
                    ..Default::default()
                })
                .collect()
        };
        // No senior pilot: a commander, then leaders up to three.
        let mut p = with(&[1, 0, 0, 2]);
        assert_eq!(replacement_rank(&p, true, false, false), 5);
        p.push(Pilot {
            rank: 5,
            ..Default::default()
        });
        assert_eq!(replacement_rank(&p, false, false, false), 4);
        p.extend(with(&[4]));
        assert_eq!(replacement_rank(&p, false, false, false), 4);
        p.extend(with(&[4]));
        assert_eq!(replacement_rank(&p, false, false, false), 0);
        // Historical ranks (and Pacific campaigns) count ranks 2 up as leaders, 3 up as senior.
        let p = with(&[2, 2, 2, 0]);
        assert_eq!(replacement_rank(&p, true, false, true), 5);
        assert_eq!(replacement_rank(&p, false, false, true), 0);
        assert_eq!(replacement_rank(&p, false, false, false), 4);
        // The player as the only rank-4 pilot does not count as the squadron's senior.
        let p = with(&[4, 3, 3, 3]);
        assert_eq!(replacement_rank(&p, true, false, false), 5);
        assert_eq!(replacement_rank(&p, true, false, true), 0);
    }

    #[test]
    fn hospital_stay() {
        let r = Recruiter {
            names: vec![("A".into(), "B".into())],
            places: vec!["Here".into()],
        };
        let mut rng = Rng(5);
        let mut pilots: Vec<Pilot> = (0..SIZE).map(|_| r.recruit(&mut rng, &[])).collect();
        let f = sorties("flight 0 0 0 0 0 0 1 0 player\n");
        let before: u32 = pilots.iter().map(|p| p.sorties).sum();
        let (_, _, skipped) = apply(
            &mut pilots,
            &mut Vec::new(),
            &f,
            "1942-01-01",
            &r,
            &mut rng,
            true,
            false,
            "ru",
            true,
        );
        assert!((1..=30).contains(&skipped));
        assert!(pilots[0]
            .events
            .last()
            .is_some_and(|e| e.ends_with("hospitalized")));
        // The player flew this one sortie; the others flew in the skipped missions.
        assert!(pilots.iter().map(|p| p.sorties).sum::<u32>() > before + 1 || skipped == 1);
    }
}
