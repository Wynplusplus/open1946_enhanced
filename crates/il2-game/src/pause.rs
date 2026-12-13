//! The in-flight menu Esc brings up, after the original's `GUIMission`: Video Modes, Sound Setup
//! and Controls open the menu's pages over the flight, Video Options too (Misc Settings and Stop
//! Recording are shown dimmed). Single-player flights pause while it is open, multiplayer ones
//! run on, as in the original.

use crate::gui::{panel, PX_LINE};
use crate::hud::Hud;

/// What a click on the menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Resume,
    Quit,
    /// A settings page (Video Modes, Sound Setup, Controls).
    Page(crate::menu::embed::Page),
}

/// The menu's labels from the install's `i18n/gui` strings.
pub struct Labels {
    items: Vec<String>,
}

impl Labels {
    pub fn load(vfs: &il2_vfs::Vfs) -> Self {
        let gui = crate::menu::properties_vfs(vfs, "i18n/gui", &crate::menu::language());
        let s = |k: &str, f: &str| gui.get(k).cloned().unwrap_or_else(|| f.to_owned());
        Labels {
            items: vec![
                s("miss.VideoModes", "Video Modes"),
                s("miss.VideoOptions", "Video Options"),
                s("miss.SoundSetup", "Sound Setup"),
                s("miss.Controls", "Controls"),
                s("miss.MiscOptions", "Misc Settings"),
                s("miss.QuitMiss", "Quit Mission"),
                s("miss.Return2Miss", "Return to mission"),
                s("miss.StopRecording", "Stop Recording"),
            ],
        }
    }
}

/// Draws the menu over the frame (`w`×`h` pixels) and returns what the click (if `clicked`) at
/// `cursor` chose. Layout: the dialog at 350,80 352×656 on the 1024×768 grid; lamp buttons at
/// x 56 and y 56, 120, 184, 248, 312 (settings), 424 (Quit Mission, `buttons2` row 96), 536
/// (Return to mission, row 192), 600 (recording); labels at x 96; separators at y 367 and 480.
pub fn draw(
    hud: &mut Hud,
    labels: &Labels,
    w: f32,
    h: f32,
    cursor: (f32, f32),
    clicked: bool,
) -> Action {
    let x1024 = |v: f32| v * w / 1024.0;
    let y1024 = |v: f32| v * h / 768.0;
    let (px, py, pw, ph) = (x1024(350.0), y1024(80.0), x1024(352.0), y1024(656.0));
    let gray = [207.0 / 255.0, 208.0 / 255.0, 208.0 / 255.0, 1.0];
    let dim = [0.6, 0.6, 0.6, 1.0];
    if !hud.has_image("basic") {
        // Without the original's art: a plain dark box.
        hud.rect(px, py, px + pw, py + ph, [0.1, 0.12, 0.15, 0.85]);
    } else {
        panel(hud, px, py, pw, ph);
        for y in [367.0, 480.0] {
            let (x0, y0) = (px + x1024(32.0), py + y1024(y));
            hud.image(
                "basic",
                [0.0, 0.0, 1.0, 1.0],
                x0,
                y0,
                x0 + x1024(288.0),
                y0 + 2.0,
                gray,
            );
        }
    }
    let size = 48.0 * h / 768.0;
    let scale = (h / 768.0).max(0.75) * 0.62;
    // (y, picture row, label, action)
    let rows = [
        (
            56.0,
            48.0,
            0,
            Some(Action::Page(crate::menu::embed::Page::Video)),
        ),
        (
            120.0,
            48.0,
            1,
            Some(Action::Page(crate::menu::embed::Page::VideoOptions)),
        ),
        (
            184.0,
            48.0,
            2,
            Some(Action::Page(crate::menu::embed::Page::Sound)),
        ),
        (
            248.0,
            48.0,
            3,
            Some(Action::Page(crate::menu::embed::Page::Controls)),
        ),
        (
            312.0,
            48.0,
            4,
            Some(Action::Page(crate::menu::embed::Page::Misc)),
        ),
        (424.0, 96.0, 5, Some(Action::Quit)),
        (536.0, 192.0, 6, Some(Action::Resume)),
        (600.0, 48.0, 7, None),
    ];
    let mut chosen = Action::None;
    for (y, row, label, act) in rows {
        let (bx, by) = (px + x1024(56.0) - size / 2.0, py + y1024(y) - size / 2.0);
        let hover = act.is_some()
            && cursor.0 >= bx
            && cursor.0 <= bx + x1024(300.0)
            && cursor.1 >= by
            && cursor.1 <= by + size;
        let tint = if act.is_some() {
            [1.0; 4]
        } else {
            [0.55, 0.55, 0.55, 1.0]
        };
        hud.image(
            "buttons2",
            [if hover { 48.0 } else { 0.0 }, row, 48.0, 48.0],
            bx,
            by,
            bx + size,
            by + size,
            tint,
        );
        hud.text_sized(
            px + x1024(96.0),
            py + y1024(y) - 0.5 * PX_LINE * scale,
            &labels.items[label],
            scale,
            if act.is_some() { gray } else { dim },
        );
        if hover && clicked {
            chosen = act.unwrap_or(Action::None);
        }
    }
    chosen
}
