//! Sending the mission to a client, written from `docs/network/mission.md`.

use crate::channel::{Channel, Msg};
use crate::control::{class_id, Spawn};

/// Class name of the mission object.
pub const MISSION: &str = "com.maddox.il2.game.Mission";

/// The runtime's 64-bit string fingerprint, with its two tables (read from the install,
/// `il2_data::Classes::finger_tables`).
#[derive(Debug, Clone)]
pub struct FingerTables {
    pub a: Vec<u32>,
    pub b: Vec<u32>,
}

impl FingerTables {
    /// Folds the UTF-16 code units of `s` (low byte, then high byte) into `seed`.
    pub fn inc_long(&self, seed: i64, s: &str) -> i64 {
        let mut lo = seed as u32;
        let mut hi = (seed as u64 >> 32) as u32;
        for c in s.encode_utf16() {
            for byte in [c as u32 & 0xFF, (c as u32 >> 8) & 0xFF] {
                let i = (lo >> 24) as usize;
                lo = (lo << 8 | byte) ^ self.a[i];
                let i = (hi >> 24) as usize;
                hi = (hi << 8 | byte) ^ self.b[i];
            }
        }
        ((hi as u64) << 32 | lo as u64) as i64
    }
}

/// A section file as the runtime reads it: named sections of (key, value) lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SectFile {
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

impl SectFile {
    /// Parses text with the runtime's rules: leading/trailing blanks dropped, comments from
    /// `#`, `;` or `//`, `[name]` starts a section, otherwise the first word is the key and the
    /// rest the value. Lines before the first section are ignored.
    pub fn parse(text: &str) -> Self {
        let mut f = SectFile::default();
        for raw in text.lines() {
            let mut line: String = raw.replace('\t', " ");
            let trimmed_start = line.trim_start_matches(|c: char| c <= ' ').to_string();
            line = trimmed_start;
            let mut end = line.len();
            let b = line.as_bytes();
            for i in 0..b.len() {
                let c = b[i];
                if c < b' ' || c == b'#' || c == b';' {
                    end = i;
                    break;
                }
                if c == b'/' && i > 0 && b[i - 1] == b'/' {
                    end = i - 1;
                    break;
                }
            }
            let line = line[..end].trim_end_matches(|c: char| c <= ' ');
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                if line.len() > 2 {
                    f.sections
                        .push((line[1..line.len() - 1].to_string(), Vec::new()));
                }
            } else if let Some((_, lines)) = f.sections.last_mut() {
                let key_end = line.find(|c: char| c <= ' ').unwrap_or(line.len());
                let value = line[key_end..].trim_start_matches(|c: char| c <= ' ');
                lines.push((line[..key_end].to_string(), value.to_string()));
            }
        }
        f
    }

    /// The fingerprint the runtime compares missions by: per section (skipping those whose name
    /// starts with `$$$`) its name, then all keys, then all values; empty strings are skipped.
    pub fn finger(&self, t: &FingerTables) -> i64 {
        let mut v = 0i64;
        for (name, lines) in self.sent_sections() {
            v = t.inc_long(v, name);
            for (k, _) in lines {
                if !k.is_empty() {
                    v = t.inc_long(v, k);
                }
            }
            for (_, val) in lines {
                if !val.is_empty() {
                    v = t.inc_long(v, val);
                }
            }
        }
        v
    }

    fn sent_sections(&self) -> impl Iterator<Item = &(String, Vec<(String, String)>)> {
        self.sections.iter().filter(|(n, _)| !n.starts_with("$$$"))
    }

    pub fn section(&self, name: &str) -> Option<&[(String, String)]> {
        self.sections
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, l)| l.as_slice())
    }

    /// Removes sections (case-insensitive names).
    pub fn without(&self, names: &[&str]) -> Self {
        SectFile {
            sections: self
                .sections
                .iter()
                .filter(|(n, _)| !names.iter().any(|x| x.eq_ignore_ascii_case(n)))
                .cloned()
                .collect(),
        }
    }

    /// The mission as streamed records: message bodies starting with `cmd`, then a body with
    /// `cmd + 1` alone. Records are `-1, name` (new section) or `section index, key, value`.
    pub fn stream(&self, cmd: u8) -> Vec<Vec<u8>> {
        fn put255(v: &mut Vec<u8>, s: &str) {
            let b = &s.as_bytes()[..s.len().min(255)];
            v.push(b.len() as u8);
            v.extend_from_slice(b);
        }
        let mut out = Vec::new();
        let mut cur = vec![cmd];
        for (index, (name, lines)) in self.sent_sections().enumerate() {
            if cur.len() >= 128 {
                out.push(std::mem::replace(&mut cur, vec![cmd]));
            }
            cur.extend_from_slice(&(-1i32).to_be_bytes());
            put255(&mut cur, name);
            for (k, val) in lines {
                if cur.len() + k.len().min(255) + val.len().min(255) >= 250 {
                    out.push(std::mem::replace(&mut cur, vec![cmd]));
                }
                cur.extend_from_slice(&(index as i32).to_be_bytes());
                put255(&mut cur, k);
                put255(&mut cur, val);
            }
        }
        if cur.len() > 1 {
            out.push(cur);
        }
        out.push(vec![cmd + 1]);
        out
    }

    /// The file as text: `[section]` lines, each followed by its `key value` lines.
    pub fn to_text(&self) -> String {
        let mut t = String::new();
        for (name, lines) in &self.sections {
            t.push_str(&format!("[{name}]\n"));
            for (k, v) in lines {
                if v.is_empty() {
                    t.push_str(&format!("  {k}\n"));
                } else {
                    t.push_str(&format!("  {k} {v}\n"));
                }
            }
        }
        t
    }

    /// Rebuilds a file from streamed record bodies (each starting with its command byte).
    pub fn from_stream(bodies: &[Vec<u8>]) -> Option<Self> {
        let mut f = SectFile::default();
        for b in bodies {
            let mut p = 1;
            let s255 = |p: &mut usize| -> Option<String> {
                let n = *b.get(*p)? as usize;
                let s = String::from_utf8_lossy(b.get(*p + 1..*p + 1 + n)?).into_owned();
                *p += 1 + n;
                Some(s)
            };
            while p < b.len() {
                let i = i32::from_be_bytes(b.get(p..p + 4)?.try_into().ok()?);
                p += 4;
                if i < 0 {
                    let name = s255(&mut p)?;
                    f.sections.push((name, Vec::new()));
                } else {
                    let k = s255(&mut p)?;
                    let v = s255(&mut p)?;
                    f.sections.get_mut(i as usize)?.1.push((k, v));
                }
            }
        }
        Some(f)
    }
}

/// Mission object commands.
pub const M_HELLO: u8 = 0;
pub const M_SEND: u8 = 1;
pub const M_SENT: u8 = 2;
pub const M_ACTORS: u8 = 3;
pub const M_ACTORS_DONE: u8 = 4;
pub const M_BEGIN: u8 = 10;
pub const M_TIME_OF_DAY: u8 = 11;
pub const M_START: u8 = 12;

/// What happened while sending the mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MissionEvent {
    /// The client's mirror asked which mission; it was told name and fingerprint.
    Hello,
    /// The client lacked the file; it was streamed (number of messages).
    Streamed(usize),
    /// The client has the file; the actor ids were sent.
    HasFile,
    /// The client loaded the mission; begin, time of day and start were sent.
    Loaded,
    Other(Msg),
}

/// Server side of one client's mission transfer.
#[derive(Debug)]
pub struct MissionServer {
    /// Our mission object's id.
    pub id: u16,
    /// Path under `Missions/` the client is told.
    pub name: String,
    pub file: SectFile,
    pub finger: i64,
    /// Net ids of the mission's actors in load order (0 = the client creates it locally).
    pub actor_ids: Vec<u16>,
    pub time_of_day: f32,
}

impl MissionServer {
    /// The spawn that starts the transfer, sent once the client's user said "connect ready".
    pub fn spawn(&self) -> Spawn {
        Spawn {
            class: class_id(MISSION),
            id: self.id,
            data: vec![],
        }
    }

    fn post(&self, ch: &mut Channel, body: Vec<u8>) {
        ch.send_guaranteed(self.id | 0x8000, body);
    }

    /// Handles a message addressed to our mission object (object index `id`).
    pub fn on_message(&self, ch: &mut Channel, m: Msg) -> MissionEvent {
        match m.body.first().copied() {
            Some(M_HELLO) => {
                let mut b = vec![M_HELLO];
                let n = &self.name.as_bytes()[..self.name.len().min(255)];
                b.push(n.len() as u8);
                b.extend_from_slice(n);
                b.extend_from_slice(&self.finger.to_be_bytes());
                self.post(ch, b);
                MissionEvent::Hello
            }
            Some(M_SEND) => {
                let bodies = self.file.stream(M_SEND);
                let n = bodies.len();
                for b in bodies {
                    self.post(ch, b);
                }
                MissionEvent::Streamed(n)
            }
            Some(M_ACTORS) => {
                for chunk in self.actor_ids.chunks(64) {
                    let mut b = vec![M_ACTORS];
                    for id in chunk {
                        b.extend_from_slice(&id.to_be_bytes());
                    }
                    self.post(ch, b);
                }
                self.post(ch, vec![M_ACTORS_DONE]);
                MissionEvent::HasFile
            }
            Some(M_ACTORS_DONE) => {
                self.post(ch, vec![M_BEGIN]);
                let mut t = vec![M_TIME_OF_DAY];
                t.extend_from_slice(&self.time_of_day.to_be_bytes());
                self.post(ch, t);
                self.post(ch, vec![M_START]);
                MissionEvent::Loaded
            }
            _ => MissionEvent::Other(m),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_survives_streaming() {
        let f = SectFile::parse(
            "[MAIN]\n  MAP Net/load.ini\n  TIME 12.0\n[BornPlace]\n  1 1000 2 3\n[Empty]\n",
        );
        let g = SectFile::from_stream(&f.stream(1)).unwrap();
        assert_eq!(SectFile::parse(&g.to_text()).sections, f.sections);
    }

    use super::*;

    fn tables() -> FingerTables {
        // Any tables work for the codec tests; the real ones come from the install.
        let t: Vec<u32> = (0..256u32).map(|i| i.wrapping_mul(0x9E37_79B9)).collect();
        FingerTables {
            a: t.clone(),
            b: t.iter().map(|x| x.rotate_left(7)).collect(),
        }
    }

    #[test]
    fn parses_like_the_runtime() {
        let f = SectFile::parse(
            "junk\n[MAIN]\n  MAP Net1Summer/load.ini // comment\n\tTIME\t12.0\n; all comment\n  army 1 # x\n[]\n[BornPlace]\n  1 3000 12000 13000\n",
        );
        assert_eq!(
            f.sections,
            vec![
                (
                    "MAIN".to_string(),
                    vec![
                        ("MAP".into(), "Net1Summer/load.ini".into()),
                        ("TIME".into(), "12.0".into()),
                        ("army".into(), "1".into()),
                    ]
                ),
                (
                    "BornPlace".to_string(),
                    vec![("1".into(), "3000 12000 13000".into())]
                ),
            ]
        );
    }

    #[test]
    fn stream_round_trip_and_finger() {
        let mut text =
            String::from("[MAIN]\n MAP Netmountains/load.ini\n TIME 12.0\n[$$$Hidden]\n x y\n");
        for s in 0..20 {
            text += &format!("[BornPlace{s}]\n");
            for i in 0..15 {
                text += &format!(" air.SOME_LONG_AIRCRAFT_NAME_{i} with a value\n");
            }
        }
        let f = SectFile::parse(&text);
        let bodies = f.stream(M_SEND);
        assert!(bodies.len() > 3);
        assert!(bodies.iter().all(|b| b.len() <= 255));
        assert_eq!(bodies.last(), Some(&vec![M_SENT]));
        let back = SectFile::from_stream(&bodies[..bodies.len() - 1]).unwrap();
        assert_eq!(back, f.without(&["$$$Hidden"]));
        let t = tables();
        assert_eq!(back.finger(&t), f.finger(&t));
        assert_ne!(f.finger(&t), f.without(&["BornPlace3"]).finger(&t));
        assert_eq!(t.inc_long(0, ""), 0);
    }
}
