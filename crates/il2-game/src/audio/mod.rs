//! Sound: the game's samples and presets (`docs/behavior/sound.md`), mixed in software and played
//! through ALSA. The native sound engine has not been studied; presets are interpreted by name.

mod alsa;

use il2_formats::sectfile::atof;
use il2_formats::SectFile;
use il2_vfs::Vfs;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Mono samples at their own rate.
#[derive(Clone)]
pub struct Clip {
    data: Arc<Vec<f32>>,
    rate: f32,
}

/// Decodes a PCM WAV file (8 or 16 bit, mono or stereo) to mono.
/// Decodes an MPEG audio stream to mono samples, with its sample rate.
fn decode_mp3(data: &[u8]) -> Option<(Vec<f32>, u32)> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let mss = MediaSourceStream::new(
        Box::new(std::io::Cursor::new(data.to_vec())),
        Default::default(),
    );
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;
    let mut format = probed.format;
    let track = format.default_track()?;
    let id = track.id;
    let mut dec = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;
    let (mut out, mut rate) = (Vec::new(), track.codec_params.sample_rate.unwrap_or(44_100));
    loop {
        let pkt = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if pkt.track_id() != id {
            continue;
        }
        match dec.decode(&pkt) {
            Ok(buf) => {
                let spec = *buf.spec();
                rate = spec.rate;
                let ch = spec.channels.count().max(1);
                let mut sb = SampleBuffer::<f32>::new(buf.capacity() as u64, spec);
                sb.copy_interleaved_ref(buf);
                out.extend(
                    sb.samples()
                        .chunks(ch)
                        .map(|f| f.iter().sum::<f32>() / ch as f32),
                );
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    (!out.is_empty()).then_some((out, rate))
}

pub fn decode_wav(d: &[u8]) -> Option<Clip> {
    if d.len() < 12 || &d[0..4] != b"RIFF" || &d[8..12] != b"WAVE" {
        return None;
    }
    let (mut p, mut fmt, mut data) = (12, None, None);
    while p + 8 <= d.len() {
        let id = &d[p..p + 4];
        let len = u32::from_le_bytes(d[p + 4..p + 8].try_into().ok()?) as usize;
        let body = d.get(p + 8..(p + 8 + len).min(d.len()))?;
        match id {
            b"fmt " if body.len() >= 16 => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        p += 8 + len + (len & 1);
    }
    let (fmt, data) = (fmt?, data?);
    let u16_at = |i: usize| u16::from_le_bytes([fmt[i], fmt[i + 1]]);
    let (tag, channels, rate, bits) = (
        u16_at(0),
        u16_at(2).max(1) as usize,
        u32::from_le_bytes(fmt[4..8].try_into().ok()?),
        u16_at(14),
    );
    // Most of the install's samples are MPEG layer 3 in a WAV (format tag 0x55).
    if tag == 0x55 {
        let (samples, rate) = decode_mp3(data)?;
        return Some(Clip {
            data: Arc::new(samples),
            rate: rate as f32,
        });
    }
    if tag != 1 {
        return None;
    }
    let samples: Vec<f32> = match bits {
        16 => data
            .chunks_exact(2 * channels)
            .map(|f| {
                f.chunks_exact(2)
                    .map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0)
                    .sum::<f32>()
                    / channels as f32
            })
            .collect(),
        8 => data
            .chunks_exact(channels)
            .map(|f| f.iter().map(|&s| (s as f32 - 128.0) / 128.0).sum::<f32>() / channels as f32)
            .collect(),
        _ => return None,
    };
    Some(Clip {
        data: Arc::new(samples),
        rate: rate as f32,
    })
}

struct Voice {
    key: u64,
    clip: Clip,
    pos: f64,
    pitch: f32,
    gain: f32,
    looping: bool,
}

#[derive(Default)]
struct Mixer {
    voices: Vec<Voice>,
    rate: f32,
    /// The Setup's playback channels: only this many of the loudest sounds are heard (0: no
    /// limit).
    max_voices: usize,
}

impl Mixer {
    fn render(&mut self, out: &mut [i16]) {
        let frames = out.len() / 2;
        let mut acc = vec![0f32; frames];
        // Over the channel limit the quietest sounds go on silently.
        let mut floor = 0.0;
        if self.max_voices > 0 && self.voices.len() > self.max_voices {
            let mut g: Vec<f32> = self.voices.iter().map(|v| v.gain).collect();
            g.sort_by(|a, b| b.total_cmp(a));
            floor = g[self.max_voices - 1];
        }
        let limit = if self.max_voices > 0 {
            self.max_voices
        } else {
            usize::MAX
        };
        let mut heard = 0;
        for v in &mut self.voices {
            let audible = v.gain >= floor && heard < limit;
            if audible {
                heard += 1;
            }
            let gain = if audible { v.gain } else { 0.0 };
            let step = (v.clip.rate / self.rate * v.pitch) as f64;
            let n = v.clip.data.len();
            if n == 0 {
                continue;
            }
            for a in acc.iter_mut() {
                if v.pos >= n as f64 {
                    if v.looping {
                        v.pos %= n as f64;
                    } else {
                        break;
                    }
                }
                let i = v.pos as usize;
                let f = (v.pos - i as f64) as f32;
                let s0 = v.clip.data[i];
                let s1 = v.clip.data[if i + 1 < n {
                    i + 1
                } else if v.looping {
                    0
                } else {
                    i
                }];
                *a += (s0 + (s1 - s0) * f) * gain;
                v.pos += step;
            }
        }
        self.voices
            .retain(|v| v.looping || v.pos < v.clip.data.len() as f64);
        for (i, a) in acc.iter().enumerate() {
            // Soft limiter.
            let s = (a.tanh() * 32000.0) as i16;
            out[2 * i] = s;
            out[2 * i + 1] = s;
        }
    }
}

/// A sample's control curve over a value (`minlo..minhi` fade in, `maxlo..maxhi` fade out).
#[derive(Clone, Copy, Debug)]
struct Bounds {
    minlo: f32,
    minhi: f32,
    maxlo: f32,
    maxhi: f32,
    value: f32,
    pmin: f32,
    pmax: f32,
}

impl Bounds {
    fn gain(&self, x: f32) -> f32 {
        let up = if self.minhi > self.minlo {
            ((x - self.minlo) / (self.minhi - self.minlo)).clamp(0.0, 1.0)
        } else if x >= self.minlo {
            1.0
        } else {
            0.0
        };
        let down = if self.maxhi > self.maxlo {
            1.0 - ((x - self.maxlo) / (self.maxhi - self.maxlo)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        up * down
    }

    fn pitch(&self, x: f32) -> f32 {
        let span = (self.maxhi - self.minlo).max(1e-3);
        let t = ((x - self.minlo) / span).clamp(0.0, 1.0);
        let p = self.pmin + (self.pmax - self.pmin) * t;
        if p > 0.0 {
            p
        } else {
            1.0
        }
    }
}

#[derive(Clone, Debug)]
struct PresetSample {
    file: String,
    looping: bool,
    /// Listening environments the sample belongs to (`env`); empty: all.
    env: Vec<i32>,
    controls: Vec<(String, Bounds)>,
}

#[derive(Clone, Debug, Default)]
pub struct Preset {
    samples: Vec<PresetSample>,
    /// Sound pressure level (`[spl]`), dB.
    spl: f32,
}

impl Preset {
    fn parse(d: &[u8]) -> Self {
        let f = SectFile::parse(d);
        let spl = f
            .section_ci("spl")
            .and_then(|s| s.entries.first())
            .and_then(|(k, _)| atof(k))
            .unwrap_or(100.0);
        let names: Vec<String> = f
            .section_ci("samples")
            .map(|s| s.entries.iter().map(|(k, _)| k.clone()).collect())
            .unwrap_or_default();
        let samples = names
            .into_iter()
            .map(|file| {
                let sect = f.section_ci(&format!("sample.{file}"));
                let get = |k: &str| sect.and_then(|s| s.get_ci(k)).map(str::trim);
                let controls = get("controls")
                    .map(|c| {
                        c.split_whitespace()
                            .filter_map(|name| {
                                let b = f.section_ci(&format!("sample.{file}.{name}"))?;
                                let n = |k: &str| b.get_ci(k).and_then(atof).unwrap_or(0.0);
                                Some((
                                    name.to_owned(),
                                    Bounds {
                                        minlo: n("minlo"),
                                        minhi: n("minhi"),
                                        maxlo: n("maxlo"),
                                        maxhi: n("maxhi"),
                                        value: n("value"),
                                        pmin: n("pmin"),
                                        pmax: n("pmax"),
                                    },
                                ))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                PresetSample {
                    looping: get("infinite").and_then(atof).unwrap_or(0.0) != 0.0,
                    env: get("env")
                        .map(|e| {
                            e.split_whitespace()
                                .filter_map(|v| v.parse().ok())
                                .collect()
                        })
                        .unwrap_or_default(),
                    controls,
                    file,
                }
            })
            .collect();
        Preset { samples, spl }
    }
}

/// The listener position class: 0 inside the cockpit, 2 outside nearby (the chase view).
pub const ENV_OUTSIDE: i32 = 2;

pub struct Audio {
    mixer: Option<Arc<Mutex<Mixer>>>,
    clips: HashMap<String, Option<Clip>>,
    presets: HashMap<String, Option<Arc<Preset>>>,
    rng: u64,
    /// The Setup's master × objects volume (0–1).
    pub volume: f32,
    /// The Setup's master × voice volume, for the radio's speech.
    pub voice: f32,
    /// The music (`CmdMusic`): which request is current, whether its decoding is still under
    /// way, its gain, and the fading-out previous piece's gain.
    music_gen: Arc<std::sync::atomic::AtomicU64>,
    music_pending: Arc<std::sync::atomic::AtomicBool>,
    music_gain: Arc<std::sync::atomic::AtomicU32>,
    music_fade: f32,
}

/// The mixer keys of the music playing and the one fading out.
const MUSIC_KEY: u64 = u64::MAX - 1;
const MUSIC_PREV_KEY: u64 = u64::MAX - 2;

impl Audio {
    /// Starts the output thread; without a sound device the game runs silently.
    pub fn start() -> Self {
        let mixer = match alsa::Pcm::open(44_100, 60) {
            Ok(mut pcm) => {
                let m = Arc::new(Mutex::new(Mixer {
                    voices: Vec::new(),
                    rate: pcm.rate as f32,
                    max_voices: 0,
                }));
                let mm = m.clone();
                std::thread::spawn(move || {
                    let mut buf = vec![0i16; 2 * 512];
                    loop {
                        mm.lock().unwrap().render(&mut buf);
                        pcm.write(&buf);
                    }
                });
                Some(m)
            }
            Err(e) => {
                eprintln!("sound: {e}; running silent");
                None
            }
        };
        Self::with_mixer(mixer)
    }

    /// A mixer nothing plays (tests).
    #[cfg(test)]
    pub fn offline() -> Self {
        Self::with_mixer(Some(Arc::new(Mutex::new(Mixer {
            voices: Vec::new(),
            rate: 44_100.0,
            max_voices: 0,
        }))))
    }

    /// The Setup's playback channels (`Setup::max_voices`).
    pub fn set_max_voices(&mut self, n: usize) {
        if let Some(m) = &self.mixer {
            m.lock().unwrap().max_voices = n;
        }
    }

    /// The music voices: key (the playing piece or the one fading out), gain, looping, frames
    /// (tests).
    #[cfg(test)]
    pub fn music_voices(&self) -> Vec<(bool, f32, bool, usize)> {
        self.mixer.as_ref().map_or(Vec::new(), |m| {
            m.lock()
                .unwrap()
                .voices
                .iter()
                .filter(|v| v.key == MUSIC_KEY || v.key == MUSIC_PREV_KEY)
                .map(|v| (v.key == MUSIC_KEY, v.gain, v.looping, v.clip.data.len()))
                .collect()
        })
    }

    fn with_mixer(mixer: Option<Arc<Mutex<Mixer>>>) -> Self {
        Audio {
            mixer,
            clips: HashMap::new(),
            presets: HashMap::new(),
            rng: 0x50D,
            volume: 1.0,
            voice: 1.0,
            music_gen: Default::default(),
            music_pending: Default::default(),
            music_gain: Default::default(),
            music_fade: 0.0,
        }
    }

    fn clip(&mut self, vfs: &Vfs, file: &str) -> Option<Clip> {
        self.clips
            .entry(file.to_ascii_lowercase())
            .or_insert_with(|| {
                vfs.read(&format!("samples/{file}"))
                    .ok()
                    .and_then(|d| decode_wav(&d))
            })
            .clone()
    }

    pub fn preset(&mut self, vfs: &Vfs, name: &str) -> Option<Arc<Preset>> {
        self.presets
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| {
                vfs.read(&format!("presets/sounds/{name}.prs"))
                    .ok()
                    .map(|d| Arc::new(Preset::parse(&d)))
            })
            .clone()
    }

    /// Updates (or starts) the looping voices of a preset under key `key`, from the control values.
    /// `level` scales the loudness (distance, volume).
    pub fn drive(
        &mut self,
        vfs: &Vfs,
        key: u64,
        preset: &Preset,
        controls: &[(&str, f32)],
        env: i32,
        level: f32,
    ) {
        let level = level * self.volume;
        let Some(m) = self.mixer.clone() else { return };
        let mut wanted = Vec::new();
        for (i, s) in preset.samples.iter().enumerate() {
            if !s.looping || (!s.env.is_empty() && !s.env.contains(&env)) {
                continue;
            }
            let mut gain = 1.0;
            let mut pitch = 1.0;
            for (name, b) in &s.controls {
                let x = controls
                    .iter()
                    .find(|(n, _)| n == name)
                    .map_or(0.0, |(_, v)| *v);
                gain *= b.gain(x) * if b.value > 0.0 { b.value / 10.0 } else { 1.0 };
                pitch *= b.pitch(x);
            }
            let Some(clip) = self.clip(vfs, &s.file) else {
                continue;
            };
            wanted.push((key * 64 + i as u64, clip, gain * level, pitch));
        }
        let mut mx = m.lock().unwrap();
        for (k, clip, gain, pitch) in wanted {
            match mx.voices.iter_mut().find(|v| v.key == k) {
                Some(v) => {
                    v.gain = gain;
                    v.pitch = pitch;
                }
                None if gain > 0.0 => mx.voices.push(Voice {
                    key: k,
                    clip,
                    pos: 0.0,
                    pitch,
                    gain,
                    looping: true,
                }),
                None => {}
            }
        }
    }

    /// Stops the looping voices started under `key`.
    pub fn stop(&mut self, key: u64) {
        if let Some(m) = &self.mixer {
            m.lock()
                .unwrap()
                .voices
                .retain(|v| !v.looping || v.key / 64 != key);
        }
    }

    /// Speaks a radio phrase (`VoiceFX.playVoice`): the words' samples of `samples/<dir>/`, one
    /// after the other, as one voice. Returns how long it lasts (s), 0 when nothing played.
    pub fn speak(&mut self, vfs: &Vfs, dir: &str, words: &[&str], level: f32) -> f64 {
        let clips: Vec<Clip> = words
            .iter()
            .filter_map(|w| self.clip(vfs, &format!("{dir}/{w}.wav")))
            .collect();
        let Some(first) = clips.first() else {
            return 0.0;
        };
        let rate = first.rate;
        let mut data: Vec<f32> = Vec::new();
        for c in &clips {
            // Words recorded at another rate are stretched to the first one's.
            let k = c.rate / rate;
            let n = (c.data.len() as f32 / k) as usize;
            data.extend((0..n).map(|i| c.data[((i as f32 * k) as usize).min(c.data.len() - 1)]));
        }
        let secs = data.len() as f64 / rate as f64;
        if let Some(m) = self.mixer.clone() {
            m.lock().unwrap().voices.push(Voice {
                key: u64::MAX,
                clip: Clip {
                    data: Arc::new(data),
                    rate,
                },
                pos: 0.0,
                pitch: 1.0,
                gain: level * self.voice,
                looping: false,
            });
        }
        secs
    }

    /// Keeps the looping sample `file` playing under `key` at `gain` (started when needed,
    /// stopped at 0).
    pub fn loop_sample(&mut self, vfs: &Vfs, key: u64, file: &str, gain: f32) {
        let gain = gain.max(0.0) * self.volume;
        let Some(m) = self.mixer.clone() else { return };
        let clip = if gain > 0.0 {
            self.clip(vfs, file)
        } else {
            None
        };
        let mut mx = m.lock().unwrap();
        match mx.voices.iter_mut().position(|v| v.key == key) {
            Some(i) if gain <= 0.0 => {
                mx.voices.remove(i);
            }
            Some(i) => mx.voices[i].gain = gain,
            None => {
                if let Some(clip) = clip {
                    mx.voices.push(Voice {
                        key,
                        clip,
                        pos: 0.0,
                        pitch: 1.0,
                        gain,
                        looping: true,
                    });
                }
            }
        }
    }

    /// Plays the sample `file` once at `gain`; returns its length (s), 0 when it can't play.
    pub fn once_sample(&mut self, vfs: &Vfs, file: &str, gain: f32) -> f64 {
        let Some(clip) = self.clip(vfs, file) else {
            return 0.0;
        };
        let secs = clip.data.len() as f64 / clip.rate as f64;
        if let Some(m) = self.mixer.clone() {
            m.lock().unwrap().voices.push(Voice {
                key: u64::MAX,
                clip,
                pos: 0.0,
                pitch: 1.0,
                gain: gain.max(0.0) * self.volume,
                looping: false,
            });
        }
        secs
    }

    /// Starts the music sample `file` (under `samples/`), looping or once, decoded in the
    /// background; the piece playing fades out (`CmdMusic.setFile`). `None` stops the music.
    pub fn music_start(&mut self, vfs: &Vfs, file: Option<&str>, looping: bool) {
        use std::sync::atomic::Ordering;
        let gen = self.music_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(m) = self.mixer.clone() else { return };
        {
            let mut mx = m.lock().unwrap();
            mx.voices.retain(|v| v.key != MUSIC_PREV_KEY);
            for v in mx.voices.iter_mut().filter(|v| v.key == MUSIC_KEY) {
                v.key = MUSIC_PREV_KEY;
            }
            if file.is_none() {
                mx.voices.retain(|v| v.key != MUSIC_PREV_KEY);
            }
        }
        self.music_fade = 1.0;
        let Some(file) = file else {
            self.music_pending.store(false, Ordering::SeqCst);
            return;
        };
        let Ok(data) = vfs.read(&format!("samples/{file}")) else {
            self.music_pending.store(false, Ordering::SeqCst);
            return;
        };
        self.music_pending.store(true, Ordering::SeqCst);
        let (current, pending) = (self.music_gen.clone(), self.music_pending.clone());
        let shared = self.music_gain.clone();
        std::thread::spawn(move || {
            let clip = decode_wav(&data);
            let mut mx = m.lock().unwrap();
            if current.load(Ordering::SeqCst) != gen {
                return;
            }
            // The loudness as it is now, which `music_volume` may have changed meanwhile.
            let gain = f32::from_bits(shared.load(Ordering::SeqCst));
            pending.store(false, Ordering::SeqCst);
            if let Some(clip) = clip {
                mx.voices.push(Voice {
                    key: MUSIC_KEY,
                    clip,
                    pos: 0.0,
                    pitch: 1.0,
                    gain,
                    looping,
                });
            }
        });
    }

    /// The music's loudness (music volume and `setCurrentVolume`; 0 mutes it).
    pub fn music_volume(&mut self, gain: f32) {
        let g = gain.max(0.0);
        let store = |shared: &std::sync::atomic::AtomicU32| {
            shared.store(g.to_bits(), std::sync::atomic::Ordering::SeqCst)
        };
        match &self.mixer {
            // Under the mixer's lock, so a piece being decoded starts at this loudness.
            Some(m) => {
                let mut mx = m.lock().unwrap();
                store(&self.music_gain);
                for v in mx.voices.iter_mut().filter(|v| v.key == MUSIC_KEY) {
                    v.gain = g;
                }
            }
            None => store(&self.music_gain),
        }
    }

    /// Whether a previous piece is still fading out.
    pub fn music_fading(&self) -> bool {
        self.music_fade > 0.0
    }

    /// Whether the music piece is still playing (or still being decoded).
    pub fn music_playing(&self) -> bool {
        if self.music_pending.load(std::sync::atomic::Ordering::SeqCst) {
            return true;
        }
        self.mixer
            .as_ref()
            .is_some_and(|m| m.lock().unwrap().voices.iter().any(|v| v.key == MUSIC_KEY))
    }

    /// `CmdMusic.tick`: the previous piece fades out by 0.02 a step (`dt` in s, 30 steps a
    /// second).
    pub fn music_tick(&mut self, dt: f64) {
        if self.music_fade <= 0.0 {
            return;
        }
        self.music_fade = (self.music_fade - 0.6 * dt as f32).max(0.0);
        let g = self.music_fade
            * f32::from_bits(self.music_gain.load(std::sync::atomic::Ordering::SeqCst));
        if let Some(m) = &self.mixer {
            let mut mx = m.lock().unwrap();
            if self.music_fade <= 0.0 {
                mx.voices.retain(|v| v.key != MUSIC_PREV_KEY);
            } else {
                for v in mx.voices.iter_mut().filter(|v| v.key == MUSIC_PREV_KEY) {
                    v.gain = g;
                }
            }
        }
    }

    /// Plays one random sample of a preset once.
    pub fn play(&mut self, vfs: &Vfs, preset: &Preset, level: f32) {
        let level = level * self.volume;
        let Some(m) = self.mixer.clone() else { return };
        if preset.samples.is_empty() {
            return;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        let s = &preset.samples[(self.rng % preset.samples.len() as u64) as usize];
        let Some(clip) = self.clip(vfs, &s.file) else {
            return;
        };
        let gain = level * 10f32.powf((preset.spl - 130.0) / 40.0);
        m.lock().unwrap().voices.push(Voice {
            key: u64::MAX,
            clip,
            pos: 0.0,
            pitch: 1.0,
            gain,
            looping: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_curve() {
        let b = Bounds {
            minlo: 400.0,
            minhi: 1000.0,
            maxlo: 1500.0,
            maxhi: 1900.0,
            value: 5.0,
            pmin: 0.5,
            pmax: 1.5,
        };
        assert_eq!(b.gain(300.0), 0.0);
        assert_eq!(b.gain(1200.0), 1.0);
        assert!((b.gain(1700.0) - 0.5).abs() < 1e-6);
        assert_eq!(b.gain(2000.0), 0.0);
        assert!((b.pitch(400.0) - 0.5).abs() < 1e-6 && (b.pitch(1900.0) - 1.5).abs() < 1e-6);
    }

    #[test]
    fn decodes_pcm16() {
        let mut d = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        d.extend(16u32.to_le_bytes());
        d.extend([1, 0, 1, 0]);
        d.extend(44100u32.to_le_bytes());
        d.extend(88200u32.to_le_bytes());
        d.extend([2, 0, 16, 0]);
        d.extend(b"data");
        d.extend(4u32.to_le_bytes());
        d.extend(16384i16.to_le_bytes());
        d.extend((-16384i16).to_le_bytes());
        let c = decode_wav(&d).unwrap();
        assert_eq!(c.data.as_slice(), &[0.5, -0.5]);
    }
}

#[cfg(test)]
mod install_tests {
    /// The install's samples are nearly all MPEG layer 3 in WAV: every 40th of them decodes, as
    /// long as its byte rate says.
    #[test]
    fn install_samples_decode() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let mut files = Vec::new();
        let mut stack = vec![std::path::Path::new(&root).join("samples")];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
                    files.push(p);
                }
            }
        }
        files.sort();
        let (mut ok, mut n) = (0, 0);
        for p in files.iter().step_by(40) {
            let d = std::fs::read(p).unwrap();
            n += 1;
            let Some(c) = super::decode_wav(&d) else {
                eprintln!("no decode: {}", p.display());
                continue;
            };
            // The length the stream's byte rate gives (the `fact` counts are unreliable).
            let at = |tag: &[u8]| d.windows(4).position(|w| w == tag);
            if let (Some(f), Some(dt)) = (at(b"fmt "), at(b"data")) {
                let u32_at = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap()) as f64;
                let (rate, bytes_per_s, len) = (u32_at(f + 12), u32_at(f + 16), u32_at(dt + 4));
                let want = len / bytes_per_s * rate;
                let got = c.data.len() as f64;
                assert!(
                    (got - want).abs() <= want * 0.1 + 2304.0,
                    "{}: {got} samples, {want} by the byte rate",
                    p.display()
                );
            }
            ok += 1;
        }
        assert!(n > 100 && ok * 100 >= n * 99, "{ok} of {n} decode");
    }
}
