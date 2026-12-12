//! The pilot roster (`GUIPlayerSelect`, `UserCfg`; docs/behavior/menus.md "Pilots"): pilots by
//! name, callsign and surname, each with its own folder of settings, in
//! `<data>/users/all.ini`.

use std::path::{Path, PathBuf};

/// The files a pilot keeps in its folder (the original's `users/<id>/settings.ini` and
/// campaigns). When the roster is first made, the default pilot takes over any that sit in the
/// data folder from before pilots existed.
const OWN: &[&str] = &[
    "difficulty.ini",
    "controls.ini",
    "arming.ini",
    "armed.mis",
    "career.ini",
    "careers",
    "dynamic.ini",
    "assist.txt",
    "dgen",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Pilot {
    /// The folder name; `None` until the roster is saved.
    pub id: Option<String>,
    pub name: String,
    pub callsign: String,
    pub surname: String,
}

impl Pilot {
    /// `UserCfg.defName` etc.
    pub fn default_new() -> Self {
        Pilot {
            id: None,
            name: "John".into(),
            callsign: "Mad".into(),
            surname: "Doe".into(),
        }
    }

    /// How the main menu shows the pilot: `Name 'Callsign' Surname`.
    pub fn title(&self) -> String {
        format!("{} '{}' {}", self.name, self.callsign, self.surname)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Roster {
    pub pilots: Vec<Pilot>,
    pub current: usize,
}

fn users(data: &Path) -> PathBuf {
    data.join("users")
}

/// `UnicodeTo8bit.save(s, true)`: spaces, control characters, backslashes and anything outside
/// printable ASCII as escapes, so a name stays one token.
fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\t' => o.push_str("\\t"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\x0c' => o.push_str("\\f"),
            ' ' => o.push_str("\\u0020"),
            '\\' => o.push_str("\\\\"),
            ' '..='~' => o.push(c),
            _ => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    o.push_str(&format!("\\u{:04x}", u));
                }
            }
        }
    }
    o
}

/// `UnicodeTo8bit.load`: the reverse of [`escape`] (hex digits may also be `:`…`?`).
fn unescape(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut units: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            match c[i + 1] {
                'u' => {
                    let hex: Option<u32> = (0..4).try_fold(0u32, |v, k| {
                        let d = match c.get(i + 2 + k)? {
                            ch @ '0'..='?' => *ch as u32 - '0' as u32,
                            ch @ 'a'..='f' => *ch as u32 - 'a' as u32 + 10,
                            ch @ 'A'..='F' => *ch as u32 - 'A' as u32 + 10,
                            _ => return None,
                        };
                        Some(v * 16 + d)
                    });
                    if let Some(v) = hex {
                        units.push(v as u16);
                        i += 6;
                        continue;
                    }
                }
                't' | 'n' | 'r' | 'f' | '\\' => {
                    let ch = match c[i + 1] {
                        't' => '\t',
                        'n' => '\n',
                        'r' => '\r',
                        'f' => '\x0c',
                        _ => '\\',
                    };
                    units.push(ch as u16);
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        let mut b = [0u16; 2];
        units.extend_from_slice(c[i].encode_utf16(&mut b));
        i += 1;
    }
    String::from_utf16_lossy(&units)
}

/// `UserCfg.makeId`: the surname in lower case when it is all ASCII letters and digits (or
/// starts with a digit), else empty; then the first of it, it + 1, it + 2… with no folder yet.
fn make_id(surname: &str, taken: impl Fn(&str) -> bool) -> String {
    let low = surname.to_lowercase();
    let ok = !low.is_empty()
        && (low.starts_with(|c: char| c.is_ascii_digit())
            || low.chars().all(|c| c.is_alphanumeric()))
        && low.is_ascii()
        && !low.contains(['/', '\\', '.']);
    let base = if ok { low } else { String::new() };
    (0..)
        .map(|n| {
            if n == 0 && !base.is_empty() {
                base.clone()
            } else {
                format!("{base}{n}")
            }
        })
        .find(|id| !taken(id))
        .unwrap()
}

impl Roster {
    pub fn parse(text: &str) -> Option<Roster> {
        let mut pilots = Vec::new();
        let mut current = 0;
        let mut sect = String::new();
        for l in text.lines() {
            let t = l.trim();
            if t.starts_with('[') {
                sect = t.trim_matches(['[', ']']).to_ascii_lowercase();
                continue;
            }
            let mut it = t.split_whitespace();
            let Some(first) = it.next() else { continue };
            match sect.as_str() {
                "list" => {
                    let mut next = |d: &str| it.next().map(unescape).unwrap_or_else(|| d.into());
                    pilots.push(Pilot {
                        id: Some(first.to_owned()),
                        name: next("John"),
                        callsign: next("Mad"),
                        surname: next("Doe"),
                    });
                }
                "current" => current = first.parse().unwrap_or(0),
                _ => {}
            }
        }
        (!pilots.is_empty()).then(|| Roster {
            current: current.min(pilots.len() - 1),
            pilots,
        })
    }

    pub fn to_ini(&self) -> String {
        let mut s = String::from("[list]\n");
        for p in &self.pilots {
            s += &format!(
                "  {} {} {} {}\n",
                p.id.as_deref().unwrap_or(""),
                escape(&p.name),
                escape(&p.callsign),
                escape(&p.surname)
            );
        }
        s += &format!("[current]\n  {}\n", self.current);
        s
    }

    /// The roster in `data`, keeping only pilots whose folder exists. With none, it makes the
    /// default pilot, which takes over the settings of the data folder itself.
    pub fn load(data: &Path) -> Roster {
        let read = std::fs::read_to_string(users(data).join("all.ini"))
            .ok()
            .and_then(|t| Roster::parse(&t));
        if let Some(mut r) = read {
            let cur = r.pilots[r.current].id.clone();
            r.pilots.retain(|p| {
                p.id.as_deref()
                    .is_some_and(|id| users(data).join(id).is_dir())
            });
            if !r.pilots.is_empty() {
                r.current = r.pilots.iter().position(|p| p.id == cur).unwrap_or(0);
                return r;
            }
        }
        let mut r = Roster {
            pilots: vec![Pilot::default_new()],
            current: 0,
        };
        r.save(data);
        if let Some(id) = &r.pilots[0].id {
            let dir = users(data).join(id);
            for f in OWN {
                let from = data.join(f);
                if from.exists() {
                    let _ = std::fs::rename(&from, dir.join(f));
                }
            }
        }
        r
    }

    /// Writes the roster, giving new pilots their folders first.
    pub fn save(&mut self, data: &Path) {
        let base = users(data);
        let _ = std::fs::create_dir_all(&base);
        for i in 0..self.pilots.len() {
            if self.pilots[i].id.is_none() {
                let others: Vec<String> = self.pilots.iter().filter_map(|p| p.id.clone()).collect();
                let id = make_id(&self.pilots[i].surname, |id| {
                    base.join(id).exists() || others.iter().any(|o| o.eq_ignore_ascii_case(id))
                });
                let _ = std::fs::create_dir_all(base.join(&id));
                self.pilots[i].id = Some(id);
            }
        }
        let _ = std::fs::write(base.join("all.ini"), self.to_ini());
    }

    /// Removes pilot `i` and its folder (never the last pilot).
    pub fn remove(&mut self, data: &Path, i: usize) {
        if self.pilots.len() <= 1 || i >= self.pilots.len() {
            return;
        }
        let p = self.pilots.remove(i);
        if let Some(id) =
            p.id.filter(|id| !id.is_empty() && !id.contains(['/', '\\', '.']))
        {
            let _ = std::fs::remove_dir_all(users(data).join(id));
        }
        self.current = self.current.min(self.pilots.len() - 1);
    }

    pub fn pilot(&self) -> &Pilot {
        &self.pilots[self.current]
    }
}

/// The current pilot's settings folder.
pub fn pilot_dir() -> PathBuf {
    let data = crate::menu::data_dir();
    let r = Roster::load(&data);
    users(&data).join(r.pilot().id.clone().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roster_round_trip_ids_and_takeover() {
        let p = Pilot {
            id: Some("doe".into()),
            name: "Hans Peter".into(),
            callsign: "Jäger".into(),
            surname: "Doe".into(),
        };
        let r = Roster {
            pilots: vec![p.clone()],
            current: 0,
        };
        let ini = r.to_ini();
        assert!(ini.contains("doe Hans\\u0020Peter J\\u00e4ger Doe"));
        assert_eq!(Roster::parse(&ini), Some(r));
        assert_eq!(make_id("Doe", |_| false), "doe");
        assert_eq!(make_id("Doe", |id| id == "doe"), "doe1");
        assert_eq!(make_id("Ivanov-2", |_| false), "0");
        assert_eq!(unescape("\\u00>9"), "\u{e9}");

        let dir = std::env::temp_dir().join(format!("openil2-pilots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("controls.ini"), "x").unwrap();
        let mut r = Roster::load(&dir);
        assert_eq!(r.pilot().id.as_deref(), Some("doe"));
        assert!(dir.join("users/doe/controls.ini").exists());
        assert!(!dir.join("controls.ini").exists());
        r.pilots.push(Pilot::default_new());
        r.current = 1;
        r.save(&dir);
        assert_eq!(r.pilots[1].id.as_deref(), Some("doe1"));
        assert_eq!(Roster::load(&dir), r);
        r.remove(&dir, 1);
        assert!(!dir.join("users/doe1").exists());
        assert_eq!(r.pilots.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
