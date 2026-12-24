//! The radio the player tunes to beacons, and what the cockpit's instruments hear from it
//! (docs/behavior/radio-navigation.md).

use crate::beacons::{Beacon, Kind};
use glam::{DVec2, DVec3};
use il2_formats::map::HeightField;

/// The installed classes' tables the receiver uses.
#[derive(Clone, Debug, Default)]
pub struct Tables {
    /// `BeaconGeneric.signalPropagationScale` (seven steps).
    pub propagation: Vec<f32>,
    /// `Cockpit.volumeLogScale` (ten steps).
    pub volume: Vec<f32>,
}

impl Tables {
    /// Reads both tables from the installed classes (empty when they can't be read).
    pub fn load(classes: &il2_data::Classes) -> Self {
        let table = |class: &str, field: &str| {
            let chain: Vec<_> = classes.load_class(class).into_iter().collect();
            il2_data::anim::static_float_arrays(&chain)
                .remove(field)
                .unwrap_or_default()
        };
        Tables {
            propagation: table(
                "com.maddox.il2.objects.vehicles.radios.BeaconGeneric",
                "signalPropagationScale",
            ),
            volume: table("com.maddox.il2.objects.air.Cockpit", "volumeLogScale"),
        }
    }
}

/// `cvt`: `x` clamped to `x0..x1` and mapped linearly onto `y0..y1`.
fn cvt(x: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> f64 {
    let v = x.clamp(x0.min(x1), x0.max(x1));
    y0 + (y1 - y0) * (v - x0) / (x1 - x0)
}

/// `floatindex`: the table read at fractional position `x`, held at its ends.
fn floatindex(x: f64, t: &[f32]) -> f64 {
    if t.is_empty() {
        return 0.0;
    }
    let i = x as i64;
    if i >= t.len() as i64 - 1 {
        t[t.len() - 1] as f64
    } else if i < 0 {
        t[0] as f64
    } else {
        let i = i as usize;
        t[i] as f64 + (x - i as f64) * (t[i + 1] - t[i]) as f64
    }
}

/// What the radio listens to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Listen {
    None,
    Beacon,
    Station,
    Yg,
    Lorenz,
}

/// `BlindLandingData`: what the Lorenz beam tells the aircraft.
#[derive(Clone, Copy, Debug, Default)]
pub struct Beam {
    pub inner: bool,
    pub outer: bool,
    /// The needle value (`blindLandingAzimuthPB`).
    pub needle: f64,
    /// The angle off the beam, degrees (`blindLandingAzimuthBP`).
    pub angle: f64,
    pub signal: f64,
}

/// What the cockpit asks of the world for the radio's instruments this frame.
pub struct Frame<'a> {
    pub pos: DVec3,
    /// Yaw counter-clockwise from east, degrees (`Or.getYaw`).
    pub yaw: f64,
    pub sun_z: f64,
    pub field: &'a HeightField,
    pub realistic: bool,
    pub heading_bug: f64,
    /// The waypoint flown to.
    pub waypoint: Option<DVec2>,
    /// The game clock, s (`Time.current()` / 1000).
    pub clock: f64,
}

/// The receiver's looping sounds (`SndAircraft.playMorseEffect`), by index: the samples of the
/// `aircraft.morse` and `aircraft.morse.extra` presets.
pub const LOOP_FILES: [&str; 10] = [
    "BeaconCarrier.wav",
    "BeaconStatic.wav",
    "Lorenz_Dash.wav",
    "Lorenz_Dot.wav",
    "Lorenz_Solid.wav",
    "Lorenz_Outer_Marker.wav",
    "Lorenz_Inner_Marker.wav",
    "Static.wav",
    "RadioStatic.wav",
    "RadioStatic2.wav",
];
const CARRIER: usize = 0;
const BEACON_STATIC: usize = 1;
const DASH: usize = 2;
const DOT: usize = 3;
const SOLID: usize = 4;
const OUTER: usize = 5;
const INNER: usize = 6;
const YG_CARRIER: usize = 7;
const STATIC1: usize = 8;
const STATIC2: usize = 9;

/// The music volume the receiver's loudness follows (`AudioDevice.vMusic`, 0…14): OpenIL2
/// keeps the original's default.
const MUSIC_VOLUME: f64 = 8.0;

/// The rotating YG beacon's sector letters, one per 30° (`Cockpit.updateBeacons`).
const YG_SECTORS: &[u8; 12] = b"DWRKANUGMLFS";

/// How `getSignalAttenuation` is asked.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Beacon,
    Station,
    Yg,
    /// Only the terrain ring advances.
    Sample,
}

/// The sample of a morse character (`SndAircraft.getCharArray`), if it has one.
pub fn morse_file(c: char) -> Option<String> {
    let name = match c {
        'A'..='Z' | '0'..='9' => c.to_string(),
        ',' => "comma".into(),
        '.' => "period".into(),
        '?' => "question".into(),
        '-' => "hyphen".into(),
        ' ' => "space".into(),
        _ => return None,
    };
    Some(format!("Morse_{name}.wav"))
}

/// `getMorseString`: "Morse: " with the character and its dots (·) and dashes (—); none for
/// the word space.
pub fn morse_text(c: char) -> Option<String> {
    const CODES: &[(char, &str)] = &[
        ('A', ".-"),
        ('B', "-..."),
        ('C', "-.-."),
        ('D', "-.."),
        ('E', "."),
        ('F', "..-."),
        ('G', "--."),
        ('H', "...."),
        ('I', ".."),
        ('J', ".---"),
        ('K', "-.-"),
        ('L', ".-.."),
        ('M', "--"),
        ('N', "-."),
        ('O', "---"),
        ('P', ".--."),
        ('Q', "--.-"),
        ('R', ".-."),
        ('S', "..."),
        ('T', "-"),
        ('U', "..-"),
        ('V', "...-"),
        ('W', ".--"),
        ('X', "-..-"),
        ('Y', "-.--"),
        ('Z', "--.."),
        ('1', ".----"),
        ('2', "..---"),
        ('3', "...--"),
        ('4', "....-"),
        ('5', "....."),
        ('6', "-...."),
        ('7', "--..."),
        ('8', "---.."),
        ('9', "----."),
        ('0', "-----"),
        (',', "--..--"),
        ('.', ".-.-.-"),
        ('?', "..--.."),
    ];
    if c == '-' {
        // The original's hyphen line names itself.
        return Some("Morse: <hyphen>   — · · · · —".into());
    }
    let code = CODES.iter().find(|(k, _)| *k == c)?.1;
    let signs: Vec<&str> = code
        .chars()
        .map(|s| if s == '.' { "·" } else { "—" })
        .collect();
    Some(format!("Morse: {c}  {}", signs.join(" ")))
}

/// The receiver: the tuned channel, the signal model's memory and this frame's readings.
pub struct Radio {
    /// 0 for none, else the position in the side's beacon list plus one.
    pub channel: usize,
    pub listen: Listen,
    /// The radio is off the friendly frequency (`ordersTree.frequency() == null`).
    pub off: bool,
    att: Vec<f64>,
    att_slot: usize,
    mnt: Vec<f64>,
    mnt_row: usize,
    mnt_col: usize,
    /// NE, SE, SW, NW.
    mnt_quad: [f64; 4],
    night_error: f64,
    ter_dir: f64,
    ngt_dir: f64,
    /// `Cockpit.terrainAndNightError`.
    pub error: f64,
    pub range: f64,
    pub needle: f64,
    pub beam: Beam,
    rng: u32,
    /// The looping sounds' levels, by `LOOP_FILES` index.
    pub loops: [f32; 10],
    /// Morse characters still to play, their level, and when the one playing ends (clock, s).
    pub morse: std::collections::VecDeque<char>,
    pub morse_level: f32,
    pub morse_until: f64,
    /// The station whose music the receiver asks for (`startListeningRadioStation`), and
    /// the music's loudness it sets (`CmdMusic.setCurrentVolume`).
    pub station_music: Option<String>,
    /// `showMorseAsText`: the training line to show (`Some(Some)`) or clear (`Some(None)`)
    /// this frame, and whether one is up.
    pub morse_text: Option<Option<String>>,
    morse_shown: bool,
    pub music_level: f32,
    statics: [f64; 2],
    yg_clear: bool,
    yg_chars: u32,
}

impl Default for Radio {
    fn default() -> Self {
        Radio {
            channel: 0,
            listen: Listen::None,
            off: false,
            att: vec![0.0; 500],
            att_slot: 1,
            mnt: vec![0.0; 2500],
            mnt_row: 0,
            mnt_col: 0,
            mnt_quad: [0.0; 4],
            night_error: 0.0,
            ter_dir: 1.0,
            ngt_dir: -1.0,
            error: 0.0,
            range: 1.0,
            needle: 0.0,
            beam: Beam::default(),
            rng: 0x2545_F491,
            loops: [0.0; 10],
            morse: Default::default(),
            morse_level: 0.0,
            morse_until: 0.0,
            station_music: None,
            morse_text: None,
            morse_shown: false,
            music_level: 1.0,
            statics: [0.0; 2],
            yg_clear: true,
            yg_chars: 0,
        }
    }
}

/// The ZB receiver's aircraft families (`Aircraft.planesWithZBReceiver`), by class name start.
const ZB_FAMILIES: [&str; 16] = [
    "A_20",
    "B_17",
    "B_24",
    "B_25",
    "F2A2",
    "F4F",
    "F4U",
    "F6F",
    "Fulmar",
    "MOSQUITO",
    "PBYX",
    "SBD",
    "SEAFIRE3",
    "SEAFIRE3F",
    "Swordfish",
    "TBF",
];

/// `hasPlaneZBReceiver`: one of the families, flown for Britain, the USA or New Zealand.
pub fn has_zb_receiver(lineage: &[String], country: &str) -> bool {
    let fam = lineage.iter().any(|c| {
        let c = c.rsplit('.').next().unwrap_or(c);
        ZB_FAMILIES.iter().any(|f| c.eq_ignore_ascii_case(f))
    });
    fam && matches!(country, "gb" | "us" | "rz")
}

impl Radio {
    fn rnd(&mut self) -> f64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x as f64 / u32::MAX as f64
    }

    fn rnd_in(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.rnd()
    }

    /// `beaconPlus` / `beaconMinus`, then `setBeacon`: the new channel and what the radio now
    /// listens to. Returns the control-log key and its argument, or `None` when nothing
    /// changed. `single`: one pilot or one engine.
    pub fn step(
        &mut self,
        up: bool,
        list: &[Beacon],
        zb: bool,
        single: bool,
    ) -> Option<(&'static str, String)> {
        let n = list.len();
        if n == 0 {
            return None;
        }
        let mut to = if up {
            if self.channel < n {
                self.channel + 1
            } else {
                0
            }
        } else if self.channel >= 1 {
            self.channel - 1
        } else {
            n
        };
        if to > 0 && !zb && list[to - 1].yg {
            // The nearest usable channel: downwards only when the step wrapped from 0 to n.
            let d: isize = if !up && self.channel == 0 { -1 } else { 1 };
            let mut k = to as isize;
            to = 0;
            while k >= 1 && k <= n as isize {
                if !list[k as usize - 1].yg {
                    to = k as usize;
                    break;
                }
                k += d;
            }
        }
        if to == self.channel {
            return None;
        }
        self.channel = to;
        self.beam = Beam::default();
        self.silence();
        // Every other choice turns the music down (`startListening…`, `stopListeningBeacons`).
        self.station_music = None;
        self.music_level = 0.001;
        if to == 0 {
            self.listen = Listen::None;
            self.off = false;
            return Some(("BeaconNONE", String::new()));
        }
        let b = &list[to - 1];
        let (listen, key, arg) = if b.yg {
            (Listen::Yg, "BeaconYG", b.id.clone())
        } else if b.kind == Kind::Lorenz {
            (Listen::Lorenz, "BeaconBA", b.id.clone())
        } else if b.kind == Kind::Station {
            self.station_music = Some(b.station.clone().unwrap_or_else(|| b.id.clone()));
            (
                Listen::Station,
                "BeaconRS",
                b.station.clone().unwrap_or_else(|| b.id.clone()),
            )
        } else {
            (Listen::Beacon, "BeaconND", b.id.clone())
        };
        self.listen = listen;
        self.off = match listen {
            Listen::Beacon | Listen::Station => single || self.off,
            _ => false,
        };
        Some((key, arg))
    }

    /// Back to channel 0 (opening the orders menu while the radio is off).
    pub fn reset(&mut self) -> bool {
        if self.channel == 0 {
            return false;
        }
        self.channel = 0;
        self.listen = Listen::None;
        self.off = false;
        self.station_music = None;
        self.music_level = 0.001;
        self.beam = Beam::default();
        self.silence();
        true
    }

    /// `stopMorseSounds`.
    fn silence(&mut self) {
        self.loops = [0.0; 10];
        self.morse.clear();
    }

    /// `isMorseSequencePlaying`.
    fn morse_playing(&self, clock: f64) -> bool {
        !self.morse.is_empty() || clock < self.morse_until
    }

    /// `morseSequenceStart`: the text's characters, one after the other, at `level`.
    fn morse_start(&mut self, text: &str, level: f64) {
        self.morse = text
            .to_uppercase()
            .chars()
            .filter(|&c| morse_file(c).is_some())
            .collect();
        self.morse_level = level as f32;
    }

    /// Plays this frame's receiver sounds: the loops at their levels and the next morse
    /// character when the last one has ended. `on`: the cockpit is in use.
    pub fn play(
        &mut self,
        audio: &mut crate::audio::Audio,
        vfs: &il2_vfs::Vfs,
        clock: f64,
        on: bool,
    ) {
        const KEY: u64 = 0xBEAC_0000_0000;
        for (i, file) in LOOP_FILES.iter().enumerate() {
            let gain = if on { self.loops[i] } else { 0.0 };
            audio.loop_sample(vfs, KEY + i as u64, file, gain);
        }
        if !on {
            self.morse.clear();
            return;
        }
        if clock >= self.morse_until {
            if let Some(c) = self.morse.pop_front() {
                let len =
                    morse_file(c).map_or(0.0, |f| audio.once_sample(vfs, &f, self.morse_level));
                self.morse_until = clock + len.max(0.05);
                // Each letter heard well enough (0.1) is shown with its dots and dashes.
                if self.morse_level >= 0.1 {
                    if let Some(t) = morse_text(c) {
                        self.morse_text = Some(Some(t));
                        self.morse_shown = true;
                    }
                }
            } else if self.morse_shown {
                // The sequence has ended.
                self.morse_shown = false;
                self.morse_text = Some(None);
            }
        }
    }

    /// The beacon followed (`Cockpit.getBeacon`): none for YG beacons; the other side's decoy at
    /// the same list position when it is closer.
    fn followed(
        &self,
        list: &[Beacon],
        decoys: &[DVec2],
        pos: DVec3,
        field: &HeightField,
    ) -> Option<DVec3> {
        let b = list.get(self.channel.checked_sub(1)?)?;
        if b.yg {
            return None;
        }
        let at = |p: DVec2| DVec3::new(p.x, p.y, field.height_at(p.x, p.y));
        let mut p = at(DVec2::new(b.x, b.y));
        if b.kind != Kind::Lorenz {
            if let Some(&d) = decoys.get(self.channel - 1) {
                let d = at(d);
                if d.distance(pos) < p.distance(pos) {
                    p = d;
                }
            }
        }
        Some(p)
    }

    /// `updateBeacons`, once a frame with the cockpit in use.
    pub fn update(&mut self, f: &Frame, list: &[Beacon], decoys: &[DVec2], t: &Tables) {
        let music = (MUSIC_VOLUME + 1.0) / 15.0;
        match self.listen {
            Listen::Lorenz => {
                self.beam = Beam::default();
                match (
                    self.followed(list, decoys, f.pos, f.field),
                    list.get(self.channel.wrapping_sub(1)),
                ) {
                    (Some(p), Some(b)) => {
                        self.beam = ride_beam(b, p, f);
                        self.lorenz_sound();
                    }
                    _ => self.silence(),
                }
                // `isOnBlindLandingMarker`, which the cockpits ask each frame.
                if self.beam.inner {
                    self.loops[INNER] = 1.0;
                } else if self.beam.outer {
                    self.loops[OUTER] = 1.0;
                } else {
                    self.loops[INNER] = 0.0;
                    self.loops[OUTER] = 0.0;
                }
            }
            Listen::Beacon | Listen::Station => {
                let station = self.listen == Listen::Station;
                if let Some(p) = self.followed(list, decoys, f.pos, f.field) {
                    let p = p + DVec3::Z * 20.0;
                    let d = f.pos - p;
                    let mut rel = d.y.atan2(d.x).to_degrees() - (f.yaw + 180.0);
                    rel = (rel + 180.0) % 360.0;
                    while rel < 0.0 {
                        rel += 360.0;
                    }
                    while rel >= 360.0 {
                        rel -= 360.0;
                    }
                    if rel > 270.0 {
                        rel -= 360.0;
                    }
                    if rel > 90.0 {
                        rel = -(rel - 180.0);
                    }
                    let mode = if station { Mode::Station } else { Mode::Beacon };
                    self.range = self.attenuation(p, f, mode, t);
                    if self.rnd() < 0.02 {
                        self.error = self.terrain_night_error(f);
                    }
                    rel += self.error;
                    let v = floatindex(cvt(1.0 - self.range, 0.0, 1.0, 0.0, 9.0), &t.volume);
                    if station {
                        self.music_level = v as f32;
                        self.radio_static((-0.5 + (1.0 - v * music)) * 2.0);
                    } else {
                        let noise = self.rnd() * self.range;
                        let ms = (f.clock * 1000.0) % 60_000.0;
                        if ms <= 500.0 && !self.morse_playing(f.clock) {
                            let id = list[self.channel - 1].id.clone();
                            self.morse_start(&id, v * music * 0.75);
                        } else {
                            let level = v * music * 0.75 - noise;
                            self.loops[CARRIER] = (level * 0.85) as f32;
                            self.loops[BEACON_STATIC] = ((-0.7 + (1.0 - level)) * 3.333) as f32;
                        }
                    }
                    self.needle = v * rel + (self.rnd() - 0.5) * self.range;
                    return;
                }
                self.range = 1.0;
                self.needle = 0.0;
                if station {
                    self.music_level = 0.001;
                }
                if !station {
                    self.loops[CARRIER] = 0.0;
                    self.loops[BEACON_STATIC] = 0.0;
                }
            }
            Listen::Yg => {
                self.range = 1.0;
                self.needle = 0.0;
                if let Some(b) = list.get(self.channel.wrapping_sub(1)) {
                    self.yg_sound(b, f, t);
                }
            }
            Listen::None => {
                self.range = 1.0;
                self.needle = 0.0;
            }
        }
    }

    /// The Lorenz receiver's tones (`listenLorenzBlindLanding`): a steady tone on the beam,
    /// dots to one side and dashes to the other, louder with the signal.
    fn lorenz_sound(&mut self) {
        let (angle, signal) = (self.beam.angle, self.beam.signal);
        let fade = self.rnd() * (0.5 - signal);
        let level = cvt(signal * 2.0, 0.0, 0.75, 0.0, 1.2) - fade;
        if angle.abs() < 0.3 {
            self.loops[DASH] = 0.0;
            self.loops[DOT] = 0.0;
            self.loops[SOLID] = level as f32;
        } else {
            let (dot, dash) = if angle > 12.0 {
                (1.0, 0.0)
            } else if angle < -12.0 {
                (0.0, 1.0)
            } else {
                (
                    cvt(angle, -6.0, 3.0, 0.0, 1.0),
                    cvt(angle, -3.0, 6.0, 1.0, 0.0),
                )
            };
            self.loops[SOLID] = 0.0;
            self.loops[DASH] = (dash * level) as f32;
            self.loops[DOT] = (dot * level) as f32;
        }
    }

    /// `playRadioStatic`: two static loops wandering in level, the louder one at `level`.
    fn radio_static(&mut self, level: f64) {
        for i in 0..2 {
            let r = self.rnd();
            let d = if r < 0.2 {
                -1.0
            } else if r > 0.8 {
                1.0
            } else {
                0.0
            };
            self.statics[i] = (self.statics[i] + d * 0.1).max(0.0);
        }
        if self.statics[0] > self.statics[1] {
            self.statics[0] = level;
        } else {
            self.statics[1] = level;
        }
        self.loops[STATIC1] = self.statics[0] as f32;
        self.loops[STATIC2] = self.statics[1] as f32;
    }

    /// `playYEYGMorseCode`: the rotating beacon sweeps a 30° beam round every 30 s, sending
    /// its sector's letter; for the first 30 s of every five minutes it sends its identifier's
    /// letters in turn instead.
    fn yg_sound(&mut self, b: &Beacon, f: &Frame, t: &Tables) {
        let ms = f.clock * 1000.0;
        let sweep = cvt(ms % 30_000.0, 0.0, 30_000.0, 0.0, 360.0);
        let ident = ms % 300_000.0 <= 30_000.0;
        let d = f.pos - DVec3::new(b.x, b.y, 0.0);
        let mut bearing = d.x.atan2(d.y).to_degrees() - 180.0;
        bearing = (bearing + 180.0) % 360.0;
        while bearing < 0.0 {
            bearing += 360.0;
        }
        while bearing >= 360.0 {
            bearing -= 360.0;
        }
        let off = (sweep - bearing).abs();
        let p = DVec3::new(b.x, b.y, f.field.height_at(b.x, b.y) + 40.0);
        let width = 15.0;
        if off > width {
            self.attenuation(p, f, Mode::Sample, t);
            self.loops[YG_CARRIER] = 0.0;
            self.yg_clear = true;
            return;
        }
        let a = self.attenuation(p, f, Mode::Yg, t);
        if a == 1.0 {
            return;
        }
        let level = (1.0 - a) * ((width - off) / width);
        self.loops[YG_CARRIER] = (level * 0.5) as f32;
        let deg = sweep as i32;
        if deg % 15 == 0 {
            self.yg_clear = true;
        }
        if deg % 13 == 0 && (!self.morse_playing(f.clock) || self.yg_clear) {
            let c = if ident {
                let id: Vec<char> = b.id.chars().collect();
                let c = id.get((self.yg_chars % 2) as usize).copied().unwrap_or(' ');
                self.yg_chars += 1;
                c
            } else {
                self.yg_chars = 0;
                let mut i = (sweep / 30.0) as usize;
                if i >= YG_SECTORS.len() {
                    i = 0;
                }
                YG_SECTORS[i] as char
            };
            self.morse_start(&c.to_string(), level);
            self.yg_clear = false;
        }
    }

    /// `getSignalAttenuation` for an emitting point `p`.
    fn attenuation(&mut self, p: DVec3, f: &Frame, mode: Mode, t: &Tables) -> f64 {
        let station = mode == Mode::Station;
        let v = f.pos - p;
        let dist = v.length().max(1e-3);
        let step = dist / 500.0;
        let dir = v / dist;
        let alt = f.pos.z;
        for _ in 0..20 {
            let s = step * self.att_slot as f64;
            let q = p + dir * s;
            let ground = f.field.height_at(q.x, q.y).max(0.0);
            let line = curved_height(s / dist, dist, p.z, alt);
            let rise = line - ground;
            self.att[self.att_slot - 1] = if rise < 0.0 { -rise } else { 0.0 };
            self.att_slot += 1;
            if self.att_slot > 500 {
                self.att_slot = 1;
            }
        }
        let mut shadow = 0.0;
        let mut prev = 0.0;
        for &a in &self.att {
            if a > prev && prev > 0.0 {
                shadow += a * step + step * (a - prev);
            }
            prev = a;
        }
        shadow *= 0.166666;
        if mode == Mode::Sample {
            return 0.0;
        }
        let horizon = line_of_sight_delta(p.z, alt, dist);
        if mode == Mode::Yg {
            let r = cvt(shadow, 0.0, 500_000.0, 0.0, 1.0)
                + cvt(horizon, -10_000.0, 0.0, 1.0, 0.0)
                + floatindex(cvt(dist, 0.0, 190_000.0, 0.0, 6.0), &t.propagation);
            return r.min(1.0);
        }
        self.sample_mountains(f);
        let dh = alt - p.z;
        let cone = 1.0 - cvt((dist - dh).atan2(dh).to_degrees(), 20.0, 40.0, 0.0, 1.0);
        let (k, lo, hi, extra, span, reach) = if station {
            (3.0, 0.4, 0.2, 0.3, 6_000_000.0, 300_000.0)
        } else {
            (2.0, 0.75, 0.1, 0.2, 7_000_000.0, 270_000.0)
        };
        let block = if horizon < 0.0 { -k * horizon } else { 0.0 };
        let mut night = cvt(f.sun_z, -0.2, hi, lo, 1.0);
        let chance = if station { 0.2 } else { 0.1 };
        if f.sun_z > -0.1 && f.sun_z < 0.1 && self.rnd() < chance {
            night += self.rnd() * extra;
        }
        let mut r = cvt((shadow + block) * night, 0.0, span, 0.0, 1.0)
            + cone
            + floatindex(cvt(dist * night, 0.0, reach, 0.0, 6.0), &t.propagation);
        self.night_error = if night < 1.0 {
            cvt(r, 0.65, 1.0, 0.0, 1.0)
        } else {
            0.0
        };
        if r > 1.0 {
            r = 1.0;
        }
        r
    }

    /// `sampleMountains`: ten more points of the 50 × 50 grid around the aircraft, and each
    /// quadrant's fading mean.
    fn sample_mountains(&mut self, f: &Frame) {
        let mut col_off = (self.mnt_col as f64 - 25.0).abs();
        for _ in 0..10 {
            let dx = -20_000.0 + self.mnt_row as f64 * 800.0;
            let dy = -20_000.0 + self.mnt_col as f64 * 800.0;
            let h = f.field.height_at(f.pos.x + dx, f.pos.y + dy).max(0.0);
            let row_off = (self.mnt_row as f64 - 25.0).abs();
            let w = cvt(row_off.max(col_off), 0.0, 25.0, 1.0, 0.5);
            self.mnt[self.mnt_row * 50 + self.mnt_col] = h * w;
            self.mnt_row += 1;
            if self.mnt_row == 50 {
                self.mnt_row = 0;
                self.mnt_col += 1;
                col_off = (self.mnt_col as f64 - 25.0).abs();
                if self.mnt_col == 50 {
                    self.mnt_col = 0;
                }
            }
        }
        let sum = |m: &[f64], rows: std::ops::Range<usize>, cols: std::ops::Range<usize>| {
            rows.flat_map(|r| cols.clone().map(move |c| m[r * 50 + c]))
                .sum::<f64>()
        };
        let [ne, se, sw, nw] = &mut self.mnt_quad;
        *sw = (*sw + sum(&self.mnt, 0..25, 0..25)) / 625.0;
        *nw = (*nw + sum(&self.mnt, 0..25, 25..50)) / 625.0;
        *ne = (*ne + sum(&self.mnt, 25..50, 25..50)) / 625.0;
        *se = (*se + sum(&self.mnt, 25..50, 0..25)) / 625.0;
    }

    /// `getTerrainAndNightError`.
    fn terrain_night_error(&mut self, f: &Frame) -> f64 {
        let [ne, se, sw, nw] = self.mnt_quad;
        let (mut dir, mut top) = (-45.0, ne);
        if se > top {
            (dir, top) = (45.0, se);
        }
        if sw > top {
            (dir, top) = (135.0, sw);
        }
        if nw > top {
            (dir, top) = (-135.0, nw);
        }
        let strength = cvt(top, 15.0, 1400.0, 0.0, 1.0) * cvt(f.pos.z, 3000.0, 15000.0, 1.0, 0.0);
        let r = self.rnd();
        self.ter_dir = if f.yaw - dir > 0.0 { -1.0 } else { 1.0 };
        if r < 0.01 {
            self.ter_dir = 0.0;
        }
        if r < 0.007 {
            self.ngt_dir = -self.ngt_dir;
        } else if r < 0.13 {
            self.ngt_dir = 1.0;
        } else if r > 0.97 {
            self.ngt_dir = 0.0;
        }
        let ne = self.night_error;
        let a = self.ter_dir * (strength * 30.0 + self.rnd_in(-strength * 8.0, strength * 8.0));
        let b = self.ngt_dir * (ne * 30.0 + self.rnd_in(-ne * 5.0, ne * 5.0));
        a + b
    }

    /// The `#nav.` world values the cockpit's helpers read (`anim::Machine::nav_helper`), and the
    /// flight model fields some cockpits read directly.
    pub fn table(
        &mut self,
        f: &Frame,
        list: &[Beacon],
        decoys: &[DVec2],
    ) -> Vec<(&'static str, f64)> {
        let lorenz = self.listen == Listen::Lorenz;
        let has = !list.is_empty();
        let azimut = (360.0 - f.yaw).rem_euclid(360.0);
        let dir = if lorenz {
            self.beam.needle
        } else if f.realistic && has {
            self.needle
        } else {
            0.0
        };
        let range = if lorenz {
            7.0422 * (1.0 - self.beam.signal)
        } else if f.realistic {
            self.range + self.rnd() * 0.2 * self.range
        } else {
            1.0
        };
        let glide = if lorenz { self.glide(f, list) } else { 0.0 };
        let mut t = vec![
            ("#nav.real", f.realistic as u8 as f64),
            ("#nav.bug", f.heading_bug),
            ("#nav.azimut", azimut),
            ("#nav.beacons", has as u8 as f64),
            ("#nav.dir", dir),
            ("#nav.range", range),
            ("#nav.range_raw", self.range),
            ("#nav.err", self.error),
            ("#nav.glide", glide),
            (
                "#nav.marker",
                (self.beam.inner || self.beam.outer) as u8 as f64,
            ),
            ("fm.AS.listenLorenzBlindLanding", lorenz as u8 as f64),
            (
                "fm.AS.isAAFIAS",
                (lorenz
                    && list
                        .get(self.channel.wrapping_sub(1))
                        .is_some_and(|b| b.aafias)) as u8 as f64,
            ),
            ("fm.AS.getBeacon()", self.channel as f64),
            ("fm.actor.headingBug", f.heading_bug),
        ];
        if let Some(w) = f.waypoint {
            t.push(("#nav.wp", 1.0));
            t.push(("#nav.wp.dx", w.x - f.pos.x));
            t.push(("#nav.wp.dy", w.y - f.pos.y));
        }
        if let Some(p) = self.followed(list, decoys, f.pos, f.field) {
            t.push(("#nav.rc", 1.0));
            t.push(("#nav.rc.dx", p.x - f.pos.x));
            t.push(("#nav.rc.dy", p.y - f.pos.y));
        }
        t
    }

    /// `getGlidePath`.
    fn glide(&mut self, f: &Frame, list: &[Beacon]) -> f64 {
        let Some(b) = list.get(self.channel.wrapping_sub(1)) else {
            return 0.0;
        };
        let bz = f.field.height_at(b.x, b.y) + 10.0;
        let e = (1.0 - self.beam.signal) * 100.0;
        let r = (f.pos.x - b.x).hypot(f.pos.y - b.y);
        let d = r - (1700.0 + self.rnd_in(-e, e));
        let dz = f.pos.z - bz;
        let a = (dz / d).clamp(-1.0, 1.0).asin();
        let v = (3f64.to_radians() - a).to_degrees() * self.beam.signal;
        v.clamp(-1.0, 1.0)
    }
}

/// `getCurvatureCorrectedHeight`: the height of the straight line from a point at height `h0`
/// to one `dist` away at height `h1`, a fraction `frac` of the way, over the curved earth.
fn curved_height(frac: f64, dist: f64, h0: f64, h1: f64) -> f64 {
    const R: f64 = 6_371_000.0;
    let x = frac * (dist / R).sin() * (R + h1);
    let y = h0 + R + frac * ((dist / R).cos() * (R + h1) - h0 - R);
    let h = (x * x + y * y).sqrt() - R;
    h.max(0.0)
}

/// `lineOfSightDelta`: how much farther than `dist` the radio horizon reaches.
pub fn line_of_sight_delta(h0: f64, h1: f64, dist: f64) -> f64 {
    ((12.476 * h0).max(0.0).sqrt() + (12.476 * h1).max(0.0).sqrt()) * 1000.0 - dist
}

/// The first point from `a` towards `b` under the ground (sampled every 100 m at most).
fn first_hit(field: &HeightField, a: DVec3, b: DVec3) -> Option<DVec3> {
    let n = ((b - a).length() / 100.0).ceil().clamp(1.0, 400.0) as usize;
    (1..n)
        .map(|i| a.lerp(b, i as f64 / n as f64))
        .find(|p| p.z < field.height_at(p.x, p.y))
}

/// `LorenzBlindLandingBeacon.rideBeam` and `BlindLandingData.addSignal`.
fn ride_beam(b: &Beacon, p: DVec3, f: &Frame) -> Beam {
    let d = p - f.pos;
    let r = d.x.hypot(d.y);
    let h = f.pos.z - p.z;
    let cone = cvt(r.atan2(h).to_degrees(), 20.0, 40.0, 0.0, 1.0);
    if r > 35_000.0 {
        return Beam::default();
    }
    let emit = p + DVec3::Z * 20.0;
    let mut signal = cone;
    if let Some(t1) = first_hit(f.field, emit, f.pos) {
        let t2 = first_hit(f.field, f.pos, emit).unwrap_or(t1);
        signal = cvt((t1 - t2).truncate().length(), 0.0, 5000.0, 1.0, 0.1);
    }
    signal *= cvt(r, 0.0, 35_000.0, 1.0, 0.0);
    let mut a = d.x.atan2(d.y).to_degrees();
    a += b.yaw;
    a = (a + 180.0) % 360.0;
    while a < 0.0 {
        a += 360.0;
    }
    while a >= 360.0 {
        a -= 360.0;
    }
    let mut angle = a - 90.0;
    let mut front = true;
    if angle > 90.0 {
        angle = -(angle - 180.0);
        front = false;
    }
    let needle = angle * if front { 18.0 } else { -18.0 } * cone;
    let mut beam = Beam {
        needle,
        angle,
        signal,
        ..Default::default()
    };
    if front {
        let runway = if b.inner > 500.0 { 2300.0 } else { 1700.0 };
        let on = |m: f64| angle.abs() < 10.0 && r > m - 85.0 + runway && r < m + 85.0 + runway;
        beam.inner = on(b.inner);
        beam.outer = on(b.outer);
    }
    beam
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beacon(kind: Kind, yg: bool) -> Beacon {
        Beacon {
            x: 0.0,
            y: 0.0,
            heading: 0.0,
            yaw: 90.0,
            icon: String::new(),
            id: "AA".into(),
            kind,
            yg,
            aafias: false,
            station: None,
            inner: 300.0,
            outer: 3000.0,
        }
    }

    #[test]
    fn tuning_wraps_and_skips_yg_without_receiver() {
        let list = vec![
            beacon(Kind::Beacon, false),
            beacon(Kind::Beacon, true),
            beacon(Kind::Lorenz, false),
        ];
        let mut r = Radio::default();
        assert_eq!(r.step(true, &list, false, true).unwrap().0, "BeaconND");
        assert!(r.off, "a single-seater's radio is off while on a beacon");
        // The YG beacon at 2 is skipped upwards to the Lorenz beacon at 3.
        assert_eq!(r.step(true, &list, false, true).unwrap().0, "BeaconBA");
        assert_eq!(r.channel, 3);
        assert!(!r.off);
        assert_eq!(r.step(true, &list, false, true).unwrap().0, "BeaconNONE");
        // Minus from 0 wraps to 3; with a receiver the YG beacon is usable.
        r.step(false, &list, true, false);
        assert_eq!(r.channel, 3);
        assert_eq!(r.step(false, &list, true, false).unwrap().0, "BeaconYG");
    }

    /// The tables, station names and a cockpit's radio needles, from the install.
    #[test]
    fn install_tables_and_needles() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(&root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let classes = il2_data::Classes::new(&vfs, &fms.keys);
        let t = Tables::load(&classes);
        assert_eq!(t.propagation.len(), 7, "{t:?}");
        assert_eq!(t.volume.len(), 10, "{t:?}");
        assert_eq!(t.volume[9], 1.0);
        assert_eq!(
            crate::beacons::station_name(&classes, "Radio_Moscow").as_deref(),
            Some("Radio Moscow")
        );
        // The Bf 109 G-6's AFN 2: the left/right needle follows the beacon direction, the range
        // needle the range, and the red lamp the markers.
        let (cockpit, _) = classes.cockpit("air.BF_109G6").unwrap();
        let mut ins = il2_data::anim::Instruments::new(classes.cockpit_pool(&cockpit)).unwrap();
        let world = |dir: f64, range: f64, marker: f64| {
            [
                ("#nav.real", 1.0),
                ("#nav.beacons", 1.0),
                ("#nav.dir", dir),
                ("#nav.range", range),
                ("#nav.marker", marker),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect::<std::collections::HashMap<_, _>>()
        };
        let n = ins.update(world(45.0, 0.0, 1.0), 60).clone();
        let afn22 = n["Z_AFN22"].angles[0];
        let afn21 = n["Z_AFN21"].angles[0];
        assert!(afn22 > 18.0, "beacon needle {afn22}");
        assert!(afn21 > 18.0, "range needle {afn21}");
        assert_eq!(n["AFN2_RED"].visible, Some(true));
        let n = ins.update(world(-45.0, 1.0, 0.0), 60).clone();
        assert!(n["Z_AFN22"].angles[0] < -18.0);
        assert!(n["Z_AFN21"].angles[0] < -18.0);
        assert_eq!(n["AFN2_RED"].visible, Some(false));
    }

    /// The shipped blind-landing mission: flying its last leg down the 3° slope, the Lorenz
    /// beam reads centred, in front, with the glide needle near zero, and the outer marker
    /// lights at its distance.
    #[test]
    fn shipped_blind_landing_approach() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(&root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let classes = il2_data::Classes::new(&vfs, &fms.keys);
        let m = il2_formats::mission::Mission::parse(
            &vfs.read("Missions/Single/US/B-25J/BlindLandingB25.mis")
                .unwrap(),
        );
        let technics =
            il2_formats::SectFile::parse(&vfs.read("com/maddox/il2/objects/technics.ini").unwrap());
        let ids = crate::beacons::ids(&classes);
        let list = crate::beacons::for_army(&m, &technics, &ids, 1, Some(&classes));
        let field = crate::world::load_heights(&vfs, &format!("maps/{}", m.map)).unwrap();
        let b = &list[0];
        assert_eq!(b.kind, Kind::Lorenz);
        assert!(b.aafias);
        assert!(b.outer > b.inner, "{} {}", b.inner, b.outer);
        // The approach comes in along the beacon's heading, towards the beacon.
        let back = DVec2::new(b.heading.to_radians().sin(), b.heading.to_radians().cos());
        let ground = field.height_at(b.x, b.y);
        let mut radio = Radio {
            channel: 1,
            listen: Listen::Lorenz,
            ..Default::default()
        };
        let mut fly = |dist: f64| {
            let xy = DVec2::new(b.x, b.y) + back * dist;
            let z = ground + 10.0 + (dist - 1700.0) * 3f64.to_radians().tan();
            let f = Frame {
                pos: DVec3::new(xy.x, xy.y, z),
                yaw: 0.0,
                sun_z: 1.0,
                field: &field,
                realistic: true,
                heading_bug: 0.0,
                waypoint: None,
                clock: 0.0,
            };
            radio.update(&f, &list, &[], &Tables::default());
            let t = radio.table(&f, &list, &[]);
            let get = |k: &str| t.iter().find(|e| e.0 == k).map_or(f64::NAN, |e| e.1);
            (radio.beam, get("#nav.glide"), get("#nav.dir"))
        };
        let (beam, glide, dir) = fly(8000.0);
        assert!(beam.angle.abs() < 0.5, "beam angle {beam:?}");
        assert!(beam.signal > 0.3, "{beam:?}");
        assert!(dir.abs() < 10.0, "needle {dir}");
        assert!(glide.abs() < 0.3, "glide {glide}");
        let runway = if b.inner > 500.0 { 2300.0 } else { 1700.0 };
        let (beam, _, _) = fly(b.outer + runway);
        assert!(
            beam.outer,
            "outer marker at {} m: {beam:?}",
            b.outer + runway
        );
        // Off to one side, the needle swings.
        let side = DVec2::new(back.y, -back.x);
        let xy = DVec2::new(b.x, b.y) + back * 8000.0 + side * 800.0;
        let f = Frame {
            pos: DVec3::new(xy.x, xy.y, ground + 400.0),
            yaw: 0.0,
            sun_z: 1.0,
            field: &field,
            realistic: true,
            heading_bug: 0.0,
            waypoint: None,
            clock: 0.0,
        };
        radio.update(&f, &list, &[], &Tables::default());
        assert!(radio.beam.needle.abs() > 20.0, "{:?}", radio.beam);
    }

    /// Every sound the receiver plays is in the install.
    #[test]
    fn receiver_samples_in_install() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(&root).unwrap();
        let mut files: Vec<String> = LOOP_FILES.iter().map(|f| f.to_string()).collect();
        files.extend(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789,.?- "
                .chars()
                .filter_map(morse_file),
        );
        for f in files {
            let d = vfs.read(&format!("samples/{f}"));
            assert!(d.is_ok(), "samples/{f}");
            assert!(
                crate::audio::decode_wav(&d.unwrap()).is_some(),
                "{f} decodes"
            );
        }
    }

    #[test]
    fn morse_lines() {
        assert_eq!(morse_text('A').unwrap(), "Morse: A  · —");
        assert_eq!(morse_text('0').unwrap(), "Morse: 0  — — — — —");
        assert_eq!(morse_text('?').unwrap(), "Morse: ?  · · — — · ·");
        assert_eq!(morse_text(' '), None);
    }

    #[test]
    fn receiver_sounds() {
        let field = HeightField {
            width: 100,
            height: 100,
            heights: vec![0.0; 100 * 100],
            water: Vec::new(),
            mask: None,
        };
        let t = Tables {
            propagation: vec![0.0, 0.4, 0.6, 0.77, 0.89, 0.97, 1.0],
            volume: (0..10).map(|i| i as f32 / 9.0).collect(),
        };
        let mut nd = beacon(Kind::Beacon, false);
        nd.x = 10_000.0;
        nd.y = 10_000.0;
        nd.id = "KX".into();
        let list = vec![nd];
        let mut r = Radio::default();
        r.step(true, &list, false, false);
        let frame = |clock: f64| Frame {
            pos: DVec3::new(10_000.0, 2_000.0, 1500.0),
            yaw: 90.0,
            sun_z: 1.0,
            field: &field,
            realistic: true,
            heading_bug: 0.0,
            waypoint: None,
            clock,
        };
        // At the top of a minute the identifier is keyed.
        r.update(&frame(60.2), &list, &[], &t);
        assert_eq!(r.morse.iter().collect::<String>(), "KX");
        // Each letter is shown as it starts, and the line is cleared at the end.
        let mut a = crate::audio::Audio::offline();
        let vfs = std::env::var("IL2_ROOT")
            .ok()
            .and_then(|r| il2_vfs::Vfs::open_install(r).ok());
        if let Some(vfs) = &vfs {
            let level = r.morse_level;
            r.morse_level = 0.5;
            let mut shown = Vec::new();
            for i in 0..40 {
                r.play(&mut a, vfs, 61.0 + i as f64 * 0.1, true);
                if let Some(t) = r.morse_text.take() {
                    shown.push(t);
                }
            }
            assert_eq!(
                shown,
                [
                    Some("Morse: K  — · —".to_owned()),
                    Some("Morse: X  — · · —".to_owned()),
                    None
                ]
            );
            r.morse_level = level;
        }
        r.morse = "KX".chars().collect();
        // Otherwise the carrier sounds.
        r.morse.clear();
        r.update(&frame(70.0), &list, &[], &t);
        assert!(r.loops[CARRIER] > 0.0, "{:?}", r.loops);
        // Tuning away silences everything.
        r.step(false, &list, false, false);
        assert_eq!(r.loops, [0.0; 10]);
        // The Lorenz tones: steady on the beam, dots or dashes off it.
        r.beam = Beam {
            angle: 0.1,
            signal: 0.6,
            ..Default::default()
        };
        r.lorenz_sound();
        assert!(r.loops[SOLID] > 0.0 && r.loops[DOT] == 0.0 && r.loops[DASH] == 0.0);
        r.beam.angle = 20.0;
        r.lorenz_sound();
        assert!(r.loops[DOT] > 0.0 && r.loops[DASH] == 0.0 && r.loops[SOLID] == 0.0);
        r.beam.angle = -20.0;
        r.lorenz_sound();
        assert!(r.loops[DASH] > 0.0 && r.loops[DOT] == 0.0);
    }

    #[test]
    fn curvature_and_horizon() {
        assert!((curved_height(0.0, 10_000.0, 50.0, 1000.0) - 50.0).abs() < 1e-6);
        assert!((curved_height(1.0, 10_000.0, 50.0, 1000.0) - 1000.0).abs() < 1e-3);
        // From 1000 m the horizon to a ground beacon lies about 112 km away.
        assert!(line_of_sight_delta(0.0, 1000.0, 100_000.0) > 0.0);
        assert!(line_of_sight_delta(0.0, 1000.0, 120_000.0) < 0.0);
    }

    #[test]
    fn beam_centre_and_sides() {
        // A beacon at the origin facing east (course 90°, engine yaw 0): the approach comes from
        // the west… or the east, by the formula; the beam's centre gives angle 0.
        let field = HeightField {
            width: 100,
            height: 100,
            heights: vec![0.0; 100 * 100],
            water: Vec::new(),
            mask: None,
        };
        let mut b = beacon(Kind::Lorenz, false);
        b.yaw = 0.0;
        b.x = 5000.0;
        b.y = 5000.0;
        let p = DVec3::new(5000.0, 5000.0, 0.0);
        let at = |x: f64, y: f64| {
            let f = Frame {
                pos: DVec3::new(x, y, 300.0),
                yaw: 0.0,
                sun_z: 1.0,
                field: &field,
                realistic: true,
                heading_bug: 0.0,
                waypoint: None,
                clock: 0.0,
            };
            ride_beam(&b, p, &f)
        };
        let centre = [at(1000.0, 5000.0), at(9000.0, 5000.0)];
        let c = centre
            .iter()
            .find(|m| m.angle.abs() < 1e-6)
            .expect("a centre line");
        assert!(c.signal > 0.5);
        let side = at(1000.0, 5300.0);
        assert!(side.angle.abs() > 1.0);
    }
}

/// `startListeningRadioStation`: the station's music folder, a dated subfolder first
/// (`YYYYMMDD`, `YYYYMMXX`, `YYYYXXDD`, `YYYYXXXX`) when the install has one.
pub fn station_folder(vfs: &il2_vfs::Vfs, station: &str, date: (u32, u32, u32)) -> String {
    let base = format!("Music/Radio/{}", station.replace(' ', "_"));
    let (y, m, d) = date;
    for sub in [
        format!("{y}{m:02}{d:02}"),
        format!("{y}{m:02}XX"),
        format!("{y}XX{d:02}"),
        format!("{y}XXXX"),
    ] {
        let p = format!("{base}/{sub}");
        if !vfs.loose_files(&format!("samples/{p}")).is_empty() {
            return p;
        }
    }
    base
}
