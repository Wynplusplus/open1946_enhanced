//! Radio chatter (`Voice`, `VoiceFX`; docs/behavior/sound.md "Radio chatter"): the player's
//! flight speaks, one phrase at a time, from the install's `samples/Speech/<country>/Actor<n>/`
//! word recordings, with the words shown as a message.

use std::collections::{HashMap, VecDeque};

/// The speech folder of a regiment's country (`Regiment.speech`) by its branch code, else by
/// side (Allies Russian, Axis German).
pub fn speech_country(branch: &str, army: u8) -> &'static str {
    let b = branch.to_ascii_lowercase();
    let by = [
        ("usa", "US"),
        ("us", "US"),
        ("gb", "GB"),
        ("ja", "JA"),
        ("fi", "FI"),
        ("hu", "HU"),
        ("ro", "RO"),
        ("pl", "PL"),
        ("sk", "SK"),
        ("au", "AU"),
        ("du", "DU"),
        ("fr", "Fr"),
        ("it", "IT"),
        ("i0", "IT"),
        ("g0", "DE"),
        ("r0", "RU"),
    ];
    by.iter()
        .find(|(p, _)| b.starts_with(p))
        .map(|(_, c)| *c)
        .unwrap_or(if army == 2 { "DE" } else { "RU" })
}

/// The pilot voice (`pilotVoice`) of the aircraft at `slot` (0–3) of the wing `wing` (0–3) of
/// its squadron: actors 6–9 by a fixed pattern, so a flight's pilots sound different.
pub fn pilot_actor(wing: usize, slot: usize) -> usize {
    const V: [usize; 16] = [6, 9, 8, 7, 7, 9, 8, 6, 8, 9, 7, 6, 9, 8, 7, 6];
    V[(wing.min(3) * 4 + slot.min(3)) % 16]
}

/// A phrase waiting to be spoken: the speaker's folder and the words.
struct Phrase {
    dir: String,
    words: Vec<String>,
}

#[derive(Default)]
pub struct Radio {
    queue: VecDeque<Phrase>,
    /// When the radio is free again (flight time, s).
    busy_until: f64,
    /// Per kind of message, when it may be said again (`SpeakEnemyDetected` and the like).
    next_ok: HashMap<&'static str, f64>,
    rng: u64,
    /// Misc Settings' Chatter.
    pub on: bool,
    /// The orders menu's Frequency Enemy: only the other side is heard, and all that is said
    /// here is the player's side.
    pub enemy_freq: bool,
    /// The radio is tuned away from any voice frequency (a beacon or a station in a
    /// single-seater, docs/behavior/radio-navigation.md): nothing is heard.
    pub off: bool,
    /// When each aircraft may say each kind again.
    per_aircraft: std::collections::HashMap<(&'static str, usize), f64>,
}

impl Radio {
    pub fn new(on: bool) -> Self {
        Radio {
            on,
            enemy_freq: false,
            rng: 0x5EED_1234,
            ..Default::default()
        }
    }

    fn rnd(&mut self, n: usize) -> usize {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rng >> 33) as usize) % n.max(1)
    }

    /// Queues one of `choices` (each a word list) for `actor` (1…9) of `country`, unless the same
    /// kind was said within `cooldown` seconds.
    pub fn say(
        &mut self,
        now: f64,
        kind: &'static str,
        cooldown: f64,
        country: &str,
        actor: usize,
        choices: &[&[&str]],
    ) {
        self.say_with(now, kind, cooldown, country, actor, &[], choices);
    }

    /// Whether `who` may say `kind` again (`cooldown` s since it last did, e.g. `SpeakNiceKill`
    /// per aircraft); marks it said.
    pub fn ready(&mut self, kind: &'static str, who: usize, now: f64, cooldown: f64) -> bool {
        let t = self.per_aircraft.entry((kind, who)).or_insert(f64::MIN);
        if now < *t {
            return false;
        }
        *t = now + cooldown;
        true
    }

    /// As `say`, with `prefix` words before the chosen phrase (a callsign, `speakThisIs`).
    #[allow(clippy::too_many_arguments)]
    pub fn say_with(
        &mut self,
        now: f64,
        kind: &'static str,
        cooldown: f64,
        country: &str,
        actor: usize,
        prefix: &[String],
        choices: &[&[&str]],
    ) {
        if !self.on
            || self.enemy_freq
            || self.off
            || choices.is_empty()
            || self.next_ok.get(kind).is_some_and(|&t| now < t)
        {
            return;
        }
        self.next_ok.insert(kind, now + cooldown);
        let pick = choices[self.rnd(choices.len())];
        if std::env::var_os("IL2_TRACE").is_some() {
            eprintln!("radio: {country}/Actor{actor} {prefix:?} {pick:?}");
        }
        self.queue.push_back(Phrase {
            dir: format!("Speech/{country}/Actor{}", actor.clamp(1, 9)),
            words: prefix
                .iter()
                .cloned()
                .chain(pick.iter().map(|w| w.to_string()))
                .collect(),
        });
    }

    /// Plays the next phrase once the radio is free (1.5–5 s between phrases, `VoiceFX`);
    /// returns its words for the HUD.
    pub fn update(
        &mut self,
        now: f64,
        audio: &mut crate::audio::Audio,
        vfs: &il2_vfs::Vfs,
    ) -> Option<String> {
        if now < self.busy_until {
            return None;
        }
        let p = self.queue.pop_front()?;
        let words: Vec<&str> = p.words.iter().map(|s| s.as_str()).collect();
        let secs = audio.speak(vfs, &p.dir, &words, 1.0);
        let gap = 1.5 + self.rnd(35) as f64 / 10.0;
        self.busy_until = now + secs + gap;
        Some(
            p.words
                .iter()
                .map(|w| {
                    w.replace("_s_", "'s ")
                        .replace("_m_", "'m ")
                        .replace("_ve_", "'ve ")
                        .replace("_re_", "'re ")
                        .replace("_ll_", "'ll ")
                        .replace('_', " ")
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }
}

const PLACES: [&str; 16] = [
    "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven",
    "Twelve", "Thirteen", "Fourteen", "Fifteen", "Sixteen",
];
const FLIGHTS: [&str; 4] = ["First", "Second", "Third", "Fourth"];

/// The height word (`altitudes`): hundreds of metres in 500 m steps ("05" for 500–999 m),
/// "01" below 500 m, "100" from 10 km.
pub fn height_word(z: f64) -> String {
    let k = (z.clamp(1.0, 10_000.0) as usize) / 500;
    match k {
        0 => "01".to_owned(),
        _ => format!("{:02}", k * 5),
    }
}

/// "This is <n>" for the aircraft at `place` in its squadron (4 × flight + place;
/// `speakThisIs`), none past 15.
pub fn this_is(place: usize) -> Option<String> {
    PLACES.get(place).map(|p| format!("This_is_{p}"))
}

/// "This is …" as a flight's leader says it (`speakIAm`): a leader of two names its pair
/// (Allies "Para", Axis "Rotte"), of more its flight ("Wing", "Swarm"), by the flight's place;
/// otherwise as `this_is`.
pub fn i_am(place: usize, army: u8, planes: usize) -> Option<String> {
    if place > 15 {
        return None;
    }
    let (flight, slot) = (place / 4, place % 4);
    let allies = army.wrapping_sub(1) & 1 == 0;
    let unit = match (slot, planes, allies) {
        (0, 2, true) => "Para",
        (0, 2, false) => "Rotte",
        (0, n, true) if n > 2 => "Wing",
        (0, n, false) if n > 2 => "Swarm",
        _ => return this_is(place),
    };
    Some(format!("This_is_{}_{unit}", FLIGHTS[flight]))
}

/// Where `to` lies from an aircraft at `from` turned `ori`, as a wingman warns it
/// (`target_O_Clock`, `your_o_clock`): in the aircraft's axes the hour is
/// ((⌊atan2(y, −x)⌋ + 180) mod 360 + 15) / 30, 0 read as 12, "high" or "low" when the height
/// difference over the distance passes ±0.4 (`your_3_o_clock_high`).
pub fn your_clock(ori: glam::DQuat, from: glam::DVec3, to: glam::DVec3) -> String {
    let d = to - from;
    let v = ori.inverse() * d;
    let a = v.y.atan2(-v.x).to_degrees().trunc() as i64;
    let mut hour = ((a + 180).rem_euclid(360) + 15) / 30;
    if hour == 0 {
        hour = 12;
    }
    let k = d.z / (d.length() + 0.1);
    let suffix = if k > 0.4 {
        "_high"
    } else if k < -0.4 {
        "_low"
    } else {
        ""
    };
    format!("your_{hour}_o_clock{suffix}")
}

/// The clock position of `to` seen from `from` heading `heading` (degrees), with high/low
/// (`speakTarget_O_Clock`): the word naming it, e.g. `3_o_clock_high`.
pub fn clock_word(from: glam::DVec3, heading: f64, to: glam::DVec3) -> String {
    let d = to - from;
    let bearing = 90.0 - d.y.atan2(d.x).to_degrees();
    let rel = (bearing - heading).rem_euclid(360.0);
    let hour = ((rel / 30.0).round() as i64).rem_euclid(12);
    let hour = if hour == 0 { 12 } else { hour };
    let level = d.z / d.truncate().length().max(1.0);
    let suffix = if level > 0.25 {
        "_high"
    } else if level < -0.25 {
        "_low"
    } else {
        ""
    };
    format!("{hour}_o_clock{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    #[test]
    fn clock_and_country() {
        let o = DVec3::ZERO;
        assert_eq!(
            clock_word(o, 0.0, DVec3::new(0.0, 1000.0, 0.0)),
            "12_o_clock"
        );
        assert_eq!(
            clock_word(o, 0.0, DVec3::new(1000.0, 0.0, 600.0)),
            "3_o_clock_high"
        );
        assert_eq!(
            clock_word(o, 90.0, DVec3::new(0.0, -1000.0, -600.0)),
            "3_o_clock_low"
        );
        assert_eq!(speech_country("gb01", 1), "GB");
        assert_eq!(this_is(5).as_deref(), Some("This_is_Six"));
        let q = glam::DQuat::IDENTITY;
        assert_eq!(
            your_clock(q, o, DVec3::new(-500.0, 0.0, 0.0)),
            "your_6_o_clock"
        );
        assert_eq!(
            your_clock(q, o, DVec3::new(500.0, 0.0, 0.0)),
            "your_12_o_clock"
        );
        assert_eq!(
            your_clock(q, o, DVec3::new(0.0, -500.0, 0.0)),
            "your_3_o_clock"
        );
        assert_eq!(
            your_clock(q, o, DVec3::new(0.0, 500.0, 400.0)),
            "your_9_o_clock_high"
        );
        assert_eq!(height_word(300.0), "01");
        assert_eq!(height_word(750.0), "05");
        assert_eq!(height_word(3200.0), "30");
        assert_eq!(height_word(12_000.0), "100");
        assert_eq!(this_is(16), None);
        assert_eq!(i_am(4, 1, 2).as_deref(), Some("This_is_Second_Para"));
        assert_eq!(i_am(8, 2, 4).as_deref(), Some("This_is_Third_Swarm"));
        assert_eq!(i_am(9, 2, 4).as_deref(), Some("This_is_Ten"));
        assert_eq!(i_am(0, 1, 1).as_deref(), Some("This_is_One"));
        assert_eq!(speech_country("", 2), "DE");
    }
}
