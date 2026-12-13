//! Settings pages opened from the flight's Esc menu (`GUIMission`: Video Modes, Sound Setup,
//! Controls): the menu's own screens, drawn by the flight in its window.

use super::{Menu, Screen};
use std::sync::Arc;
use winit::keyboard::KeyCode;

/// A settings page to open from the Esc menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Video,
    VideoOptions,
    Misc,
    Sound,
    Controls,
}

/// The flight's input for one frame.
#[derive(Default)]
pub struct Input {
    pub cursor: (f32, f32),
    pub clicked: bool,
    pub held: bool,
    pub wheel: f32,
    pub keys: Vec<KeyCode>,
    pub typed: String,
}

impl Menu {
    /// A menu for settings pages inside the flight's `window`.
    pub fn for_flight(
        root: std::path::PathBuf,
        vfs: il2_vfs::Vfs,
        window: Option<Arc<winit::window::Window>>,
    ) -> Menu {
        let mut m = Menu::new(root, vfs);
        m.window = window;
        m.in_flight = true;
        m
    }

    pub fn open_page(&mut self, page: Page) {
        self.combo_open = None;
        match page {
            Page::Video => {
                self.setup = crate::setup::Setup::load(&super::data_dir());
                self.setup_edit = self.setup;
                self.screen = Screen::SetupVideo;
            }
            Page::Sound => {
                self.setup = crate::setup::Setup::load(&super::data_dir());
                self.setup_edit = self.setup;
                self.screen = Screen::SetupSound;
            }
            Page::VideoOptions => self.open_video3d(),
            Page::Misc => self.open_misc(),
            Page::Controls => self.open_controls(),
        }
    }

    /// Draws the open page into the menu's overlay with this frame's input; false once the page
    /// was left (its Back or Apply), when the flight takes over again.
    pub fn page_frame(&mut self, w: f32, h: f32, input: Input) -> bool {
        self.cursor = input.cursor;
        self.clicked = input.clicked;
        self.held = input.held;
        self.wheel = input.wheel;
        self.keys = input.keys;
        self.typed = input.typed;
        self.draw(w, h);
        self.keys.clear();
        self.typed.clear();
        self.clicked = false;
        self.wheel = 0.0;
        !matches!(self.screen, Screen::Main | Screen::Setup)
    }

    /// The overlay built by `page_frame`, and the menu's atlas.
    pub fn overlay(&self) -> (&[il2_render::OverlayVertex], Option<&il2_render::Image>) {
        (self.hud.finish(), self.hud.atlas.as_ref())
    }
}
