//! The music (`CmdMusic`, docs/behavior/sound.md "Music"): one piece at a time from the
//! install's `samples/Music/…` folders, a play list when a folder holds several, and a stack to
//! come back to what played before a flight.

use crate::audio::Audio;
use il2_vfs::Vfs;

/// What `push` saves.
#[derive(Clone, Debug)]
enum Saved {
    List(Vec<String>),
    Path(String),
    File(Option<String>),
}

/// The music settings (`MusFlags`, `MusState`, `MusicVolume`).
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Play music at all (`MusFlags.play`).
    pub on: bool,
    /// The take-off, in-flight and crash play lists (`MusState`).
    pub states: [bool; 3],
    /// Loudness, 0…1.
    pub volume: f32,
}

#[derive(Debug)]
pub struct Player {
    pub settings: Settings,
    file: Option<String>,
    path: Option<String>,
    list: Vec<String>,
    index: usize,
    from_list: bool,
    stack: Vec<Saved>,
    /// `bPlay`: playing is wanted.
    want: bool,
    /// `setCurrentVolume`: the radio's share of the loudness.
    current: f32,
}

impl Player {
    pub fn new(settings: Settings) -> Self {
        Player {
            settings,
            file: None,
            path: None,
            list: Vec::new(),
            index: 0,
            from_list: false,
            stack: Vec::new(),
            want: false,
            current: 1.0,
        }
    }

    /// `isPathEnabled`: the take-off, in-flight and crash folders follow their switches.
    fn path_enabled(&self) -> bool {
        let Some(p) = &self.path else {
            return true;
        };
        let i = match p.to_ascii_lowercase().as_str() {
            "music/takeoff" => 0,
            "music/inflight" => 1,
            "music/crash" => 2,
            _ => return true,
        };
        self.settings.states[i]
    }

    /// `playState`.
    fn play_state(&self) -> bool {
        self.path_enabled() && self.settings.on
    }

    /// `apply`: heard when wanted and allowed.
    pub fn apply(&mut self, audio: &mut Audio) {
        let g = if self.play_state() && self.want {
            self.settings.volume * self.current
        } else {
            0.0
        };
        audio.music_volume(g);
    }

    /// `setFile`: a new piece (the same one keeps playing); `once` plays it through once
    /// instead of looping.
    fn set_file(&mut self, audio: &mut Audio, vfs: &Vfs, file: Option<String>, once: bool) {
        if file.is_some()
            && self
                .file
                .as_deref()
                .zip(file.as_deref())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return;
        }
        self.file = file.clone();
        self.want = true;
        match file {
            None => audio.music_start(vfs, None, false),
            Some(f) => {
                if !vfs.exists(&format!("samples/{f}")) {
                    self.list.clear();
                    return;
                }
                audio.music_start(vfs, Some(&f), !once);
            }
        }
        self.apply(audio);
    }

    /// `music FILE <name>`: the sample `<name>.wav`, looping.
    pub fn file(&mut self, audio: &mut Audio, vfs: &Vfs, name: &str) {
        self.path = None;
        self.from_list = false;
        self.set_file(audio, vfs, Some(format!("{name}.wav")), false);
    }

    /// `setPath` (`music PATH`, `music RAND`): a folder's pieces; one loops, several play in
    /// turn. `same_ok`: asking again for the folder playing changes nothing.
    pub fn path(&mut self, audio: &mut Audio, vfs: &Vfs, path: &str, same_ok: bool) {
        if same_ok
            && self
                .path
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case(path))
        {
            return;
        }
        self.from_list = false;
        let files: Vec<String> = vfs
            .loose_files(&format!("samples/{path}"))
            .into_iter()
            .filter(|f| f.to_ascii_lowercase().ends_with(".wav"))
            .collect();
        match files.len() {
            0 => {
                self.path = None;
                self.list.clear();
                self.set_file(audio, vfs, None, true);
            }
            1 => {
                self.path = Some(path.to_owned());
                self.list.clear();
                self.set_file(audio, vfs, Some(format!("{path}/{}", files[0])), false);
            }
            _ => {
                self.path = Some(path.to_owned());
                self.list = files.iter().map(|f| format!("{path}/{f}")).collect();
                self.index = 0;
                let first = self.list[0].clone();
                self.set_file(audio, vfs, Some(first), true);
            }
        }
    }

    /// `music LIST <names…>`: the samples in turn, each once.
    pub fn list(&mut self, audio: &mut Audio, vfs: &Vfs, names: &[String]) {
        if names.is_empty() {
            return;
        }
        self.from_list = true;
        self.path = None;
        self.list = names.to_vec();
        self.index = 0;
        self.file = None;
        let first = self.list[0].clone();
        self.set_file(audio, vfs, Some(first), true);
    }

    /// `music PLAY`.
    pub fn play(&mut self, audio: &mut Audio) {
        self.want = true;
        self.apply(audio);
    }

    /// `music STOP`.
    pub fn stop(&mut self, audio: &mut Audio) {
        self.want = false;
        self.apply(audio);
    }

    /// `music PUSH`.
    pub fn push(&mut self) {
        self.stack.push(if self.from_list {
            Saved::List(self.list.clone())
        } else if let Some(p) = &self.path {
            Saved::Path(p.clone())
        } else {
            Saved::File(self.file.clone())
        });
    }

    /// `music POP`.
    pub fn pop(&mut self, audio: &mut Audio, vfs: &Vfs) {
        match self.stack.pop() {
            Some(Saved::List(l)) if !l.is_empty() => {
                self.from_list = true;
                self.list = l;
                self.index = 0;
                self.file = None;
                let first = self.list[0].clone();
                self.set_file(audio, vfs, Some(first), true);
            }
            Some(Saved::Path(p)) => {
                self.from_list = false;
                self.list.clear();
                self.path = None;
                self.path(audio, vfs, &p, true);
            }
            Some(Saved::File(f)) => {
                self.from_list = false;
                self.path = None;
                self.list.clear();
                self.file = None;
                self.set_file(audio, vfs, f, false);
            }
            _ => {}
        }
    }

    /// `setCurrentVolume`: the radio turns the music up and down.
    pub fn set_current(&mut self, audio: &mut Audio, v: f32) {
        self.current = v;
        self.apply(audio);
    }

    /// Whether `tick` has work: a fade, or a play list to move on.
    pub fn busy(&self, audio: &Audio) -> bool {
        audio.music_fading() || self.list.len() > 1
    }

    /// `CmdMusic.tick`, once a frame: the old piece fades, and a play list moves on when its
    /// piece has ended.
    pub fn tick(&mut self, audio: &mut Audio, vfs: &Vfs, dt: f64) {
        audio.music_tick(dt);
        if self.list.is_empty() || !self.play_state() || audio.music_playing() {
            return;
        }
        self.index = (self.index + 1) % self.list.len();
        self.file = None;
        let next = self.list[self.index].clone();
        self.set_file(audio, vfs, Some(next), true);
    }
}

/// `Regiment.getCountryFromBranch`: the country a regiment branch belongs to
/// (`PaintSchemes/regiments.ini` `[branch]`), else the branch itself.
pub fn country_of_branch(vfs: &Vfs, branch: &str) -> String {
    let b = branch.to_ascii_lowercase();
    vfs.read("PaintSchemes/regiments.ini")
        .ok()
        .map(|d| il2_formats::SectFile::parse(&d))
        .and_then(|f| {
            f.section_ci("branch").and_then(|s| {
                s.entries
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&b))
                    .map(|(_, v)| v.trim().to_ascii_lowercase())
            })
        })
        .unwrap_or(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            on: true,
            states: [true; 3],
            volume: 0.5,
        }
    }

    /// Waits for the background decoding.
    fn settle(a: &Audio) {
        for _ in 0..600 {
            if a.music_voices().iter().any(|v| v.0) {
                std::thread::sleep(std::time::Duration::from_millis(20));
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// The take-off, in-flight and crash folders follow their switches; other music doesn't.
    #[test]
    fn play_lists_follow_their_switches() {
        let mut p = Player::new(Settings {
            states: [true, false, true],
            ..settings()
        });
        p.path = Some("music/inflight".into());
        assert!(!p.play_state());
        p.path = Some("Music/TakeOff".into());
        assert!(p.play_state());
        p.path = Some("Music/Radio/BBC".into());
        assert!(p.play_state());
        p.settings.on = false;
        assert!(!p.play_state());
    }

    /// The menu music: a country's piece loops at the music volume, a new country's piece
    /// cross-fades it out, STOP and PLAY silence and restore it, and POP brings back what PUSH
    /// saved.
    #[test]
    fn menu_music() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = Vfs::open_install(&root).unwrap();
        assert_eq!(country_of_branch(&vfs, "RN"), "gb");
        assert_eq!(country_of_branch(&vfs, "un"), "us");
        assert_eq!(country_of_branch(&vfs, "DE"), "de");
        let mut a = Audio::offline();
        let mut p = Player::new(settings());
        p.file(&mut a, &vfs, "music/menu/ru");
        settle(&a);
        let v = a.music_voices();
        assert_eq!(v.len(), 1);
        let (cur, gain, looping, frames) = v[0];
        assert!(cur && looping && (gain - 0.5).abs() < 1e-6);
        // A long piece (over a minute).
        assert!(frames > 44_100 * 60, "{frames}");
        // The same piece again changes nothing.
        p.file(&mut a, &vfs, "music/menu/ru");
        assert_eq!(a.music_voices().len(), 1);
        p.push();
        p.file(&mut a, &vfs, "music/menu/de");
        settle(&a);
        let v = a.music_voices();
        assert_eq!(v.len(), 2);
        assert!(v.iter().any(|x| !x.0) && v.iter().any(|x| x.0));
        // The old piece is gone after the fade (0.02 a step, 30 steps a second).
        for _ in 0..20 {
            p.tick(&mut a, &vfs, 0.1);
        }
        let v = a.music_voices();
        assert_eq!(v.len(), 1);
        assert!(v[0].0);
        p.stop(&mut a);
        assert_eq!(a.music_voices()[0].1, 0.0);
        p.play(&mut a);
        assert!((a.music_voices()[0].1 - 0.5).abs() < 1e-6);
        // The radio turns it down.
        p.set_current(&mut a, 0.25);
        assert!((a.music_voices()[0].1 - 0.125).abs() < 1e-6);
        p.set_current(&mut a, 1.0);
        p.pop(&mut a, &vfs);
        assert_eq!(p.file.as_deref(), Some("music/menu/ru.wav"));
        // An empty folder (the install's take-off music) stops the music.
        p.path(&mut a, &vfs, "Music/TakeOff", true);
        for _ in 0..20 {
            p.tick(&mut a, &vfs, 0.1);
        }
        assert!(a.music_voices().is_empty());
        assert!(p.file.is_none());
        // The stations' folders hold no music in the install: the undated folder is asked for.
        assert_eq!(
            crate::radio_nav::station_folder(&vfs, "Radio Moscow", (1943, 7, 5)),
            "Music/Radio/Radio_Moscow"
        );
    }
}
