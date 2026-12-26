//! The Setup screens' settings (docs/behavior/menus.md "Setup"): full screen or a window of a
//! chosen size (`GUISetupVideo`), master and objects volume (`GUISetupSound`, 0–14 like the
//! original's dials). Kept in `setup.ini` of the user data directory; the menu and its flights
//! read it.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub full: bool,
    pub width: u32,
    pub height: u32,
    pub master: u8,
    pub objects: u8,
    /// Music and voice volume, 0…14 (`MusicVolume`, `VoiceVolume`).
    pub music: u8,
    pub voice: u8,
    /// Play music (`MusFlags.play`), and the take-off, in-flight and crash play lists
    /// (`MusState`).
    pub music_on: bool,
    pub music_states: [bool; 3],
    /// The Audio page (`GUISetupSound`): sound engine (0 none, 1 on), playback channels (0
    /// default, 8, 16, 32), sampling rate (0 default, 22050, 44100), speakers (0 default,
    /// headphones, desktop, quadraphonic, surround), hardware mixing and reverse stereo.
    pub audio: [u8; 4],
    pub audio_hardware: bool,
    pub reverse_stereo: bool,
    /// Mouse sensitivity (`GUISetupInput`, `[rts_mouse]`) in tenths, 1–100 (0.1–10).
    pub mouse_sens: u8,
    /// Video Options (`GUISetup3D1`): visibility 0–3, object lighting 0–2, object detail 0–3,
    /// land lighting 0–3, land detail 0–5, sky 0–2.
    pub video: [u8; 6],
    /// The simple page's common level 0–4, or `None` when set one by one (Custom).
    pub common: Option<u8>,
    /// Misc Settings (`GUISetupMisc`), by `MISC` order.
    pub misc: [bool; 9],
    /// Network (`GUISetupNet`): the connection's speed in bytes per second, and skin download.
    pub net_speed: u32,
    pub net_skins: bool,
    /// What the aircraft icons show, 0–3 (`[game] iconTypes`, the `iconTypes` key).
    pub icon_types: u8,
    /// Screenshots' format (`[game] ScreenshotType`): 0 TGA, 1 JPEG, 2 both.
    pub screenshot_type: u8,
    /// `autopilotAuto` (`viewSet` bit 4 clear): changing between the pilot's seat and a gun
    /// hands the controls to the AI and back.
    pub auto_autopilot: bool,
}

/// The connection speeds offered (`speed`), and their names (`setupNet.*`).
pub const NET_SPEEDS: [(u32, &str, &str); 7] = [
    (900, "setupNet.Modem(9.6K)", "Modem (9.6K)"),
    (1500, "setupNet.Modem(14.4K)", "Modem (14.4K)"),
    (3000, "setupNet.Modem(28.8K)", "Modem (28.8K)"),
    (5000, "setupNet.Modem(56K)", "Modem (56K)"),
    (10000, "setupNet.ISDN", "ISDN"),
    (25000, "setupNet.Cable,xDSL", "Cable, xDSL"),
    (100000, "setupNet.LAN", "LAN"),
];

/// The Misc Settings switches: their `misc.*` label, file key, default, and page (0 General,
/// 1 HUD).
pub const MISC: [(&str, &str, bool, u8); 9] = [
    ("misc.Chatter", "chatter", true, 0),
    ("misc.SmallMapWPLabels", "map_wp_labels", true, 0),
    ("misc.SaveTrk", "save_tracks", true, 0),
    ("misc.SubTitles", "subtitles", true, 1),
    ("misc.HudLog", "hud_log", true, 1),
    ("misc.MissionInfoHud", "mission_info", true, 1),
    ("misc.KillInfoHud", "kill_info", true, 1),
    ("misc.LowInfoHud", "low_info", false, 1),
    ("misc.ShowMorseAsText", "show_morse", false, 1),
];

/// Indices into `Setup::misc`.
pub const MAP_WP_LABELS: usize = 1;
pub const SAVE_TRACKS: usize = 2;
pub const SUBTITLES: usize = 3;
pub const HUD_LOG: usize = 4;
pub const MISSION_INFO: usize = 5;
pub const KILL_INFO: usize = 6;
pub const LOW_INFO: usize = 7;
/// `World.showMorseAsText`: the beacons' morse also as the training line.
pub const SHOW_MORSE: usize = 8;

/// The common levels' settings (`cCommon`).
pub const COMMON: [[u8; 6]; 5] = [
    [0, 0, 1, 0, 0, 1],
    [1, 1, 1, 1, 1, 1],
    [2, 2, 2, 2, 2, 1],
    [2, 2, 2, 2, 3, 2],
    [3, 2, 3, 3, 4, 2],
];

/// How many levels each Video Option has.
pub const VIDEO_LEVELS: [u8; 6] = [4, 3, 4, 4, 6, 3];

impl Default for Setup {
    fn default() -> Self {
        Setup {
            full: true,
            width: 1280,
            height: 960,
            master: 14,
            objects: 14,
            music: 8,
            voice: 12,
            music_on: true,
            music_states: [true; 3],
            audio: [1, 0, 1, 0],
            audio_hardware: false,
            reverse_stereo: true,
            mouse_sens: 10,
            video: COMMON[2],
            common: Some(2),
            misc: MISC.map(|m| m.2),
            net_speed: 25000,
            net_skins: true,
            icon_types: 3,
            screenshot_type: 1,
            auto_autopilot: true,
        }
    }
}

/// The window sizes offered (`setupVideo.Resolution` for a window).
pub const SIZES: [(u32, u32); 8] = [
    (640, 480),
    (800, 600),
    (1024, 768),
    (1280, 960),
    (1280, 1024),
    (1600, 1200),
    (1920, 1080),
    (2560, 1440),
];

impl Setup {
    pub fn load(dir: &Path) -> Self {
        let mut s = Setup::default();
        let Ok(t) = std::fs::read_to_string(dir.join("setup.ini")) else {
            return s;
        };
        for l in t.lines() {
            let mut f = l.split_whitespace();
            let (Some(k), Some(v)) = (f.next(), f.next().and_then(|v| v.parse::<u32>().ok()))
            else {
                continue;
            };
            match k {
                "full" => s.full = v != 0,
                "width" => s.width = v.clamp(320, 16384),
                "height" => s.height = v.clamp(240, 16384),
                "master" => s.master = v.min(14) as u8,
                "objects" => s.objects = v.min(14) as u8,
                "music" => s.music = v.min(14) as u8,
                "voice" => s.voice = v.min(14) as u8,
                "music_play" => s.music_on = v != 0,
                "music_takeoff" => s.music_states[0] = v != 0,
                "music_inflight" => s.music_states[1] = v != 0,
                "music_crash" => s.music_states[2] = v != 0,
                "sound_engine" => s.audio[0] = v.min(1) as u8,
                "channels" => s.audio[1] = v.min(3) as u8,
                "sampling_rate" => s.audio[2] = v.min(2) as u8,
                "speakers" => s.audio[3] = v.min(4) as u8,
                "hardware" => s.audio_hardware = v != 0,
                "reverse_stereo" => s.reverse_stereo = v != 0,
                "mouse_sens" => s.mouse_sens = v.clamp(1, 100) as u8,
                "common" => s.common = (v < 5).then_some(v as u8),
                "net_speed" => s.net_speed = v.clamp(900, 200_000),
                "net_skins" => s.net_skins = v != 0,
                "iconTypes" => s.icon_types = v.min(3) as u8,
                "ScreenshotType" => s.screenshot_type = v.min(2) as u8,
                "autoAutopilot" => s.auto_autopilot = v != 0,
                _ if MISC.iter().any(|m| m.1 == k) => {
                    let i = MISC.iter().position(|m| m.1 == k).unwrap_or(0);
                    s.misc[i] = v != 0;
                }
                _ if k.starts_with("video") => {
                    if let Ok(i) = k[5..].parse::<usize>() {
                        if i < 6 {
                            s.video[i] = (v as u8).min(VIDEO_LEVELS[i] - 1);
                        }
                    }
                }
                _ => {}
            }
        }
        s
    }

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join("setup.ini"),
            format!(
                "[window]\nfull {}\nwidth {}\nheight {}\n[sound]\nmaster {}\nobjects {}\nmusic {}\nvoice {}\nmusic_play {}\nmusic_takeoff {}\nmusic_inflight {}\nmusic_crash {}\nsound_engine {}\nchannels {}\nsampling_rate {}\nspeakers {}\nhardware {}\nreverse_stereo {}\nmouse_sens {}\n[render]\ncommon {}\n{}",
                self.full as u8,
                self.width,
                self.height,
                self.master,
                self.objects,
                self.music,
                self.voice,
                self.music_on as u8,
                self.music_states[0] as u8,
                self.music_states[1] as u8,
                self.music_states[2] as u8,
                self.audio[0],
                self.audio[1],
                self.audio[2],
                self.audio[3],
                self.audio_hardware as u8,
                self.reverse_stereo as u8,
                self.mouse_sens,
                self.common.map_or(9, u32::from),
                self.video
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("video{i} {v}\n"))
                    .collect::<String>()
                    + &format!(
                        "[net]\nnet_speed {}\nnet_skins {}\n[game]\niconTypes {}\nScreenshotType {}\nautoAutopilot {}\n",
                        self.net_speed,
                        self.net_skins as u8,
                        self.icon_types,
                        self.screenshot_type,
                        self.auto_autopilot as u8
                    )
                    + "[misc]\n"
                    + &MISC
                        .iter()
                        .zip(self.misc)
                        .map(|(m, v)| format!("{} {}\n", m.1, v as u8))
                        .collect::<String>()
            ),
        );
    }

    /// How far the air carries (Visibility, OpenIL2's mapping): the fog's density factor.
    pub fn fog_factor(&self) -> f32 {
        [2.0, 1.4, 1.0, 0.75][self.video[0] as usize]
    }

    /// The pick of `NET_SPEEDS` nearest the speed (`setComboSpeed`).
    pub fn net_speed_index(&self) -> usize {
        let mut i = 0;
        while i < NET_SPEEDS.len() - 1
            && self.net_speed >= (NET_SPEEDS[i].0 + NET_SPEEDS[i + 1].0) / 2
        {
            i += 1;
        }
        i
    }

    /// Seconds between state packets for this speed (OpenIL2: 20 a second from 5000 bytes/s,
    /// fewer on slower links).
    pub fn net_send_step(&self) -> f64 {
        0.05 * (5000.0 / self.net_speed as f64).max(1.0)
    }

    /// Whether forests are drawn (Land Detail's `Forest` above 0).
    pub fn forests(&self) -> bool {
        self.video[4] >= 2
    }

    /// The loudness factor of the flight's sounds.
    pub fn volume(&self) -> f32 {
        if self.audio[0] == 0 {
            return 0.0;
        }
        self.master as f32 / 14.0 * self.objects as f32 / 14.0
    }

    /// The radio voices' loudness.
    pub fn voice_volume(&self) -> f32 {
        if self.audio[0] == 0 {
            return 0.0;
        }
        self.master as f32 / 14.0 * self.voice as f32 / 14.0
    }

    /// The most sounds playing at once: the playback channels (32 by default).
    pub fn max_voices(&self) -> usize {
        [32, 8, 16, 32][self.audio[1] as usize % 4]
    }

    /// The mouse's sensitivity factor.
    pub fn mouse_factor(&self) -> f64 {
        self.mouse_sens as f64 / 10.0
    }

    /// The music settings.
    pub fn music_settings(&self) -> crate::music::Settings {
        crate::music::Settings {
            on: self.music_on && self.audio[0] != 0,
            states: self.music_states,
            volume: self.master as f32 / 14.0 * self.music as f32 / 14.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("openil2_setup_{}", std::process::id()));
        let s = Setup {
            full: false,
            width: 800,
            height: 600,
            master: 7,
            objects: 14,
            music: 3,
            voice: 9,
            music_on: false,
            music_states: [true, false, true],
            audio: [0, 2, 2, 3],
            audio_hardware: true,
            reverse_stereo: false,
            mouse_sens: 25,
            video: [3, 1, 0, 2, 5, 0],
            common: None,
            misc: [true, false, true, false, true, true, false, true, true],
            net_speed: 3000,
            net_skins: false,
            icon_types: 1,
            screenshot_type: 2,
            auto_autopilot: false,
        };
        s.save(&dir);
        assert_eq!(Setup::load(&dir), s);
        assert_eq!((s.volume(), s.max_voices()), (0.0, 16));
        let s = Setup {
            audio: [1, 0, 1, 0],
            ..s
        };
        assert!((s.volume() - 0.5).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
