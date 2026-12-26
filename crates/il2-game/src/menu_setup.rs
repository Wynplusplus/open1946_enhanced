//! The Setup screens (docs/behavior/menus.md "Setup"): `GUISetup`'s list of pages, Video Modes
//! (`GUISetupVideo`: full screen or a window and its size) and Sound (`GUISetupSound`'s
//! General page: master and objects volume). Video Options, Input, Network and Misc are not
//! ported yet.

use super::{data_dir, Menu, Screen};
use crate::setup::{Setup, SIZES};
use winit::keyboard::KeyCode;

impl Menu {
    /// A `GUISwitch16` dial centred at `cx`,`cy`: `frames` are the `switches3` pictures of its
    /// states (64-px squares, four to a row) at 135° + 18° × frame, clockwise from the right
    /// on screen. A click picks the state whose direction it falls in, else the next state.
    /// `face` is a dial face of `staticelements` drawn under it.
    #[allow(clippy::too_many_arguments)]
    fn dial(
        &mut self,
        cx: f32,
        cy: f32,
        size: f32,
        frames: &[usize],
        state: usize,
        face: Option<[f32; 2]>,
        enabled: bool,
    ) -> usize {
        let (x0, y0) = (cx - size / 2.0, cy - size / 2.0);
        let tint = if enabled {
            [1.0; 4]
        } else {
            [0.55, 0.55, 0.55, 1.0]
        };
        if let Some([fx, fy]) = face {
            self.hud.image(
                "static",
                [fx, fy, 64.0, 64.0],
                x0,
                y0,
                x0 + size,
                y0 + size,
                tint,
            );
        }
        let f = frames[state.min(frames.len() - 1)];
        let src = [(f % 4) as f32 * 64.0, (f / 4) as f32 * 64.0, 64.0, 64.0];
        self.hud
            .image("switches3", src, x0, y0, x0 + size, y0 + size, tint);
        let (mx, my) = self.cursor;
        let inside = mx >= x0 && mx <= x0 + size && my >= y0 && my <= y0 + size;
        if !(enabled && inside && self.clicked) {
            return state;
        }
        self.clicked = false;
        let mut a = (my - cy).atan2(mx - cx).to_degrees();
        if a < 0.0 {
            a += 360.0;
        }
        for (i, &fr) in frames.iter().enumerate() {
            let t = 135.0 + 18.0 * fr as f32;
            let (mut lo, mut hi) = (t - 9.0, t + 9.0);
            if hi > 360.0 {
                lo -= 360.0;
                hi -= 360.0;
            }
            if a >= lo && a <= hi {
                return i;
            }
        }
        (state + 1) % frames.len()
    }

    /// `GUISetup`: a column of page lamps.
    pub(super) fn draw_setup(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(368.0), y1024(207.0));
        self.panel(px, py, x1024(368.0), y1024(464.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let dim = [0.6, 0.6, 0.6, 1.0];
        self.sep1024(px, py, w, h, [32.0, 368.0, 306.0, 2.0]);
        let size = 48.0 * h / 768.0;
        let pages = [
            (
                "setup.VideoModes",
                "Video Modes",
                64.0,
                Some(Screen::SetupVideo),
            ),
            (
                "setup.VideoOptions",
                "Video Options",
                112.0,
                Some(Screen::SetupVideo3d),
            ),
            (
                "setup.SoundSetup",
                "Sound Setup",
                160.0,
                Some(Screen::SetupSound),
            ),
            ("setup.Input", "Input", 208.0, Some(Screen::SetupInput)),
            ("setup.Network", "Network", 256.0, Some(Screen::SetupNet)),
            ("setup.Misc", "Misc", 304.0, Some(Screen::SetupMisc)),
        ];
        let mut go = None;
        for (k, d, y, target) in pages {
            let t = self.s(k, d);
            let c = if target.is_some() { gray } else { dim };
            self.label(
                px + x1024(112.0),
                py + y1024(y),
                x1024(208.0),
                y1024(48.0),
                0,
                &t,
                c,
            );
            if self.lamp(
                px + x1024(64.0),
                py + y1024(y + 24.0),
                size,
                48.0,
                target.is_some(),
            ) {
                go = target;
            }
        }
        let t = self.s("setup.Back", "Back");
        self.label(
            px + x1024(112.0),
            py + y1024(384.0),
            x1024(208.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        let back = self.lamp(px + x1024(64.0), py + y1024(408.0), size, 96.0, true);
        if let Some(s) = go {
            self.setup_edit = self.setup;
            self.screen = s;
            if s == Screen::SetupInput {
                self.open_input();
            }
            if s == Screen::SetupVideo3d {
                self.open_video3d();
            }
            if s == Screen::SetupMisc {
                self.open_misc();
            }
            if s == Screen::SetupNet {
                self.open_net_setup();
            }
        }
        if back || self.keys.contains(&KeyCode::Escape) {
            self.screen = Screen::Main;
        }
    }

    /// `GUISetupVideo`.
    pub(super) fn draw_setup_video(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(302.0), y1024(80.0));
        self.panel(px, py, x1024(448.0), y1024(624.0));
        self.fs = (h / 768.0) * 0.62;
        let lh = self.hud.line_height() * self.fs;
        let fh = 1.7 * lh;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let dim = [0.6, 0.6, 0.6, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        let mut s = self.setup_edit;
        self.sep1024(px, py, w, h, [32.0, 208.0, 384.0, 2.0]);
        self.sep1024(px, py, w, h, [32.0, 460.0, 384.0, 2.0]);
        // Driver (one: the renderer OpenIL2 runs on) and the window size.
        for (k, d, y) in [
            ("setupVideo.Driver", "Driver", 32.0),
            ("setupVideo.Resolution", "Resolution", 112.0),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(64.0),
                py + y1024(y),
                x1024(320.0),
                y1024(32.0),
                1,
                &t,
                gray,
            );
        }
        let (dx, dy) = (px + x1024(32.0), py + y1024(64.0));
        self.bevel("combo_down", dx, dy, x1024(384.0), fh);
        self.hud.text_sized(
            dx + 6.0,
            dy + (fh - lh) * 0.5,
            "Vulkan (wgpu)",
            self.fs,
            dim,
        );
        let sizes: Vec<String> = SIZES.iter().map(|(a, b)| format!("{a}x{b}")).collect();
        let cur = SIZES
            .iter()
            .position(|&(a, b)| a == s.width && b == s.height)
            .unwrap_or(3);
        let (rx, ry) = (px + x1024(32.0), py + y1024(144.0));
        if s.full {
            // Full screen takes the desktop's size.
            self.bevel("combo_down", rx, ry, x1024(384.0), fh);
            let t = self.s("setupVideo.Desktop", "Desktop");
            self.hud
                .text_sized(rx + 6.0, ry + (fh - lh) * 0.5, &t, self.fs, dim);
        } else {
            self.combo(0, rx, ry, x1024(384.0), fh, &sizes[cur]);
        }
        // Window or full screen: a two-way dial, frames 10 (window) and 15 (full screen).
        let size = 64.0 * h / 768.0;
        let state = self.dial(
            px + x1024(96.0),
            py + y1024(264.0),
            size,
            &[10, 15],
            s.full as usize,
            Some([192.0, 96.0]),
            true,
        );
        s.full = state == 1;
        for (k, d, y, hh) in [
            ("setupVideo.Windowed", "Windowed", 216.0, 32.0),
            ("setupVideo.FullScreen", "Full Screen", 280.0, 32.0),
            ("setupVideo.Stencil", "Stencil Buffer", 336.0, 48.0),
            ("setupVideo.WideFoV", "Wide FoV", 400.0, 48.0),
        ] {
            let t = self.s(k, d);
            let c = if y > 300.0 { dim } else { gray };
            self.label(
                px + x1024(192.0),
                py + y1024(y),
                x1024(224.0),
                y1024(hh),
                0,
                &t,
                c,
            );
        }
        // Stencil buffer and wide field of view: not settings here (off, greyed).
        let (sw, sh) = (x1024(112.0), y1024(54.0));
        for y in [360.0, 424.0] {
            let (bx, by) = (px + x1024(120.0) - sw / 2.0, py + y1024(y) - sh / 2.0);
            self.hud.image(
                "basic",
                [141.0, 82.0, 112.0, 54.0],
                bx,
                by,
                bx + sw,
                by + sh,
                [1.0; 4],
            );
        }
        let size48 = 48.0 * h / 768.0;
        for (k, d, y) in [
            ("setupVideo.Apply", "Apply", 480.0),
            ("setupVideo.Back", "Back", 544.0),
        ] {
            let t = self.s(k, d);
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(224.0),
                y1024(48.0),
                0,
                &t,
                gray,
            );
        }
        let apply = self.lamp(px + x1024(56.0), py + y1024(504.0), size48, 48.0, true);
        let back = self.lamp(px + x1024(56.0), py + y1024(568.0), size48, 96.0, true);
        if let Some(0) = open {
            match self.combo_list(rx, ry, fh, x1024(384.0), &sizes, &[], cur, click, 10, h) {
                Some(i) => {
                    (s.width, s.height) = SIZES[i];
                    self.combo_open = None;
                }
                None if click => self.combo_open = None,
                None => {}
            }
        }
        let _ = black;
        self.setup_edit = s;
        if apply {
            self.apply_setup(s);
        }
        if back || self.keys.contains(&KeyCode::Escape) {
            self.combo_open = None;
            self.screen = Screen::Setup;
        }
    }

    /// Saves the settings and puts the menu's own window in the chosen mode.
    fn apply_setup(&mut self, s: Setup) {
        self.setup = s;
        s.save(&data_dir());
        self.windowed = !s.full;
        if let Some(win) = &self.window {
            if s.full {
                let m = win.current_monitor();
                win.set_fullscreen(Some(winit::window::Fullscreen::Borderless(m)));
            } else {
                win.set_fullscreen(None);
                let _ = win.request_inner_size(winit::dpi::PhysicalSize::new(s.width, s.height));
            }
        }
    }

    /// `GUISetupSound`: its General page (the volumes and Play Music) and its Music page (the
    /// take-off, in-flight and crash play lists).
    pub(super) fn draw_setup_sound(&mut self, w: f32, h: f32) {
        let x1024 = |v: f32| v * w / 1024.0;
        let y1024 = |v: f32| v * h / 768.0;
        self.background(w, h);
        let (px, py) = (x1024(96.0), y1024(32.0));
        self.panel(px, py, x1024(832.0), y1024(736.0));
        self.fs = (h / 768.0) * 0.62;
        let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
        let dim = [0.6, 0.6, 0.6, 1.0];
        let black = [0.0, 0.0, 0.0, 1.0];
        self.sep1024(px, py, w, h, [32.0, 624.0, 768.0, 2.0]);
        self.sep1024(px, py, w, h, [272.0, 32.0, 2.0, 560.0]);
        let size48 = 48.0 * h / 768.0;
        // A click while a list is open belongs to that list only.
        let open = self.combo_open;
        let click = self.clicked;
        if open.is_some() {
            self.clicked = false;
        }
        // The pages; Radio (voice chat) is not ported.
        for (i, (k, d, y)) in [
            ("sound.General", "General", 80.0),
            ("sound.Audio", "Audio", 144.0),
            ("sound.Music", "Music", 208.0),
            ("sound.Radio", "Radio", 272.0),
        ]
        .into_iter()
        .enumerate()
        {
            let t = self.s(k, d);
            let ported = i != 3;
            let c = if ported { gray } else { dim };
            self.label(
                px + x1024(96.0),
                py + y1024(y),
                x1024(160.0),
                y1024(48.0),
                0,
                &t,
                c,
            );
            let row = if i == self.sound_page { 192.0 } else { 48.0 };
            if self.lamp(px + x1024(56.0), py + y1024(y + 24.0), size48, row, ported) && ported {
                self.sound_page = i;
            }
        }
        let mut s = self.setup;
        let lh = self.hud.line_height() * self.fs;
        let (mx, my) = self.cursor;
        // `GUISwitchBox2`: a box with a cross, its label to the right.
        let switch = |me: &mut Self,
                      x: f32,
                      y: f32,
                      lx: f32,
                      ly: f32,
                      lw: f32,
                      key: (&str, &str),
                      on: &mut bool| {
            let t = me.s(key.0, key.1);
            me.label(
                px + x1024(lx),
                py + y1024(ly),
                x1024(lw),
                y1024(48.0),
                0,
                &t,
                gray,
            );
            let (bx, by) = (px + x1024(x), py + y1024(y));
            let sz = y1024(28.0);
            me.bevel("combo_down", bx - sz / 2.0, by - sz / 2.0, sz, sz);
            if *on {
                me.hud
                    .text_sized(bx - lh * 0.3, by - lh / 2.0, "x", me.fs, black);
            }
            if me.clicked && (mx - bx).abs() < sz / 2.0 && (my - by).abs() < sz / 2.0 {
                *on = !*on;
            }
        };
        let mut list = None;
        if self.sound_page == 1 {
            self.sep1024(px, py, w, h, [304.0, 336.0, 496.0, 2.0]);
            let fh = 1.7 * lh;
            for (i, (k, d, ly, y)) in AUDIO_COMBOS.iter().enumerate() {
                let t = self.s(k, d);
                self.label(
                    px + x1024(384.0),
                    py + y1024(*ly),
                    x1024(336.0),
                    y1024(32.0),
                    1,
                    &t,
                    gray,
                );
                let items: Vec<String> = AUDIO_ITEMS[i]
                    .iter()
                    .map(|(k, d)| self.s(&format!("sound.{k}"), d))
                    .collect();
                let cur = (s.audio[i] as usize).min(items.len() - 1);
                let (cx, cy) = (px + x1024(416.0), py + y1024(*y));
                self.combo(30 + i, cx, cy, x1024(272.0), fh, &items[cur]);
                if open == Some(30 + i) {
                    list = Some((i, cx, cy, items, cur));
                }
            }
            let mut on = s.audio_hardware;
            switch(
                self,
                456.0,
                472.0,
                480.0,
                448.0,
                240.0,
                ("sound.Enable_hardware", "Enable hardware"),
                &mut on,
            );
            s.audio_hardware = on;
            let mut on = s.reverse_stereo;
            switch(
                self,
                456.0,
                552.0,
                480.0,
                528.0,
                240.0,
                ("sound.Reverse_stereo", "Reverse stereo"),
                &mut on,
            );
            s.reverse_stereo = on;
        } else if self.sound_page == 2 {
            for (i, (k, d, y)) in [
                ("sound.Play_take-off", "Play take-off playlist", 216.0),
                ("sound.Play_in-flight", "Play in-flight playlist", 328.0),
                ("sound.Play_crash", "Play crash playlist", 440.0),
            ]
            .into_iter()
            .enumerate()
            {
                let mut on = s.music_states[i];
                switch(self, 360.0, y, 400.0, y - 24.0, 352.0, (k, d), &mut on);
                s.music_states[i] = on;
            }
        } else {
            let size = 64.0 * h / 768.0;
            let frames: Vec<usize> = (0..15).collect();
            for (k, d, y, ly) in [
                ("sound.Master_volume", "Master Volume", 112.0, 144.0),
                ("sound.Objects_volume", "Objects Volume", 240.0, 272.0),
                ("sound.Music_volume", "Music Volume", 336.0, 368.0),
                ("sound.Voice_volume", "Voice Volume", 432.0, 464.0),
            ] {
                let cur = match y as u32 {
                    112 => s.master,
                    240 => s.objects,
                    336 => s.music,
                    _ => s.voice,
                } as usize;
                let v = self.dial(
                    px + x1024(552.0),
                    py + y1024(y),
                    size,
                    &frames,
                    cur,
                    Some([192.0, 160.0]),
                    true,
                ) as u8;
                match y as u32 {
                    112 => s.master = v,
                    240 => s.objects = v,
                    336 => s.music = v,
                    _ => s.voice = v,
                }
                let t = self.s(k, d);
                self.label(
                    px + x1024(368.0),
                    py + y1024(ly),
                    x1024(368.0),
                    y1024(32.0),
                    1,
                    &t,
                    gray,
                );
            }
            let mut on = s.music_on;
            switch(
                self,
                344.0,
                552.0,
                384.0,
                528.0,
                336.0,
                ("sound.Play_music", "Play music"),
                &mut on,
            );
            s.music_on = on;
        }
        if let Some((i, cx, cy, items, cur)) = list {
            let fh = 1.7 * lh;
            let enabled = vec![true; items.len()];
            if let Some(k) =
                self.combo_list(cx, cy, fh, x1024(272.0), &items, &enabled, cur, click, 8, h)
            {
                s.audio[i] = k as u8;
                self.combo_open = None;
            } else if click {
                self.combo_open = None;
            }
        }
        if s != self.setup {
            self.setup = s;
            s.save(&data_dir());
        }
        let t = self.s("sound.Apply_Back", "Apply & Back");
        self.label(
            px + x1024(96.0),
            py + y1024(656.0),
            x1024(288.0),
            y1024(48.0),
            0,
            &t,
            gray,
        );
        if self.lamp(px + x1024(56.0), py + y1024(680.0), size48, 96.0, true)
            || self.keys.contains(&KeyCode::Escape)
        {
            self.screen = Screen::Setup;
        }
    }
}

/// The Audio page's drop-downs (`GUIComboCfgInt`): label key, fallback, label y, field y.
const AUDIO_COMBOS: [(&str, &str, f32, f32); 4] = [
    ("sound.Sound_engine", "Sound engine", 80.0, 112.0),
    ("sound.Playback_channels", "Playback channels", 160.0, 192.0),
    ("sound.Audio_quality", "Audio quality", 240.0, 272.0),
    ("sound.Speakers_type", "Speakers type", 352.0, 384.0),
];

/// Their states (`sound.<name>`, fallback), in `Setup::audio` order.
const AUDIO_ITEMS: [&[(&str, &str)]; 4] = [
    &[("disable_sound", "No sound"), ("directx", "On")],
    &[
        ("default", "Default"),
        ("8", "8"),
        ("16", "16"),
        ("32", "32"),
    ],
    &[
        ("default", "Default"),
        ("22050", "22050"),
        ("44100", "44100"),
    ],
    &[
        ("default", "Default"),
        ("headphones", "Headphones"),
        ("desktop_speakers", "Desktop speakers"),
        ("quadraphonic", "Quadraphonic"),
        ("surround", "Surround"),
    ],
];
