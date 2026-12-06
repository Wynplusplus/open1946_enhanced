//! The dynamic campaign's squadron roster (`docs/behavior/campaign.md`, "Roster"): the
//! original's `squadron.dat` / `archive.dat` text format, pilots named from the DGen name lists,
//! and OpenIL2's own rules for losses and promotions.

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
             RANK: {}\nSORTIES: {}\nKILLS: {}\nGROUND: {}\nNMEDALS: 0\n",
            p.first, p.last, p.born, p.place, p.rank, p.sorties, p.kills, p.ground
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
                player: f.get(6) == Some(&"player"),
            })
        })
        .collect()
}

/// Sorties a pilot needs per rank before the next promotion (OpenIL2's rule; an aircraft kill
/// counts as two sorties).
const PROMOTION_SORTIES: f64 = 8.0;

/// Applies a flight to the roster (`pilots[0]` is the player; the flight's other places are
/// flown by the next pilots in roster order). Returns the pilots lost, for `archive.dat`, and
/// the events to show.
pub fn apply(
    pilots: &mut Vec<Pilot>,
    flight: &[Sortie],
    date: &str,
    recruiter: &Recruiter,
    rng: &mut Rng,
) -> (Vec<Pilot>, Vec<String>) {
    let mut gone = Vec::new();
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
        let merit = p.sorties as f64 + 2.0 * p.kills;
        if p.rank < 6 && merit >= PROMOTION_SORTIES * (p.rank + 1) as f64 {
            p.rank += 1;
            p.events.push(format!("{date} promoted"));
            news.push(format!("{name} promoted"));
        }
    }
    lost_idx.sort_unstable();
    for i in lost_idx.into_iter().rev() {
        gone.push(pilots.remove(i));
    }
    while pilots.len() < SIZE {
        let p = recruiter.recruit(rng, pilots);
        news.push(format!("{} {} joins the squadron", p.first, p.last));
        pilots.push(p);
    }
    (gone, news)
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
        let report = "flight 0 0 0 0 1 0 player\nflight 1 1 1 0 0 0\nflight 2 1 0 1 0.5 2\n";
        let f = sorties(report);
        assert_eq!(f.len(), 3);
        let second = pilots[2].clone();
        let (gone, _) = apply(&mut pilots, &f, "1941-07-01", &r, &mut rng);
        assert_eq!(gone.len(), 1);
        assert_eq!(pilots.len(), SIZE);
        assert_eq!(pilots[0].kills, 1.0);
        // The pilot who bailed out moved up into the dead one's place.
        assert_eq!(pilots[1].first, second.first);
        assert_eq!((pilots[1].kills, pilots[1].ground), (0.5, 2));
    }
}
