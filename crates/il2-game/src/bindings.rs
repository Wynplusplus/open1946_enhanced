//! Key bindings (docs/behavior/controls.md, "Key bindings"): the flight's commands under the
//! original's command names (`HotKeyCmd`, labelled from the install's `i18n/controls`), up to
//! two keys each. The flight's code knows every command by its default key, its *canonical*
//! key; `Bindings::translate` turns the key pressed into the canonical key of the command it
//! is bound to. Saved as `controls.ini` in the original's `[HotKey env]` form (`G=Gear`), so
//! the hot keys of an original `settings.ini` can be read as well.

use std::collections::HashMap;
use std::path::Path;
use winit::keyboard::KeyCode;

/// A command: its key group (`HotKeyEnv`), name, canonical key and default keys.
pub struct Cmd {
    pub env: &'static str,
    pub name: &'static str,
    pub canon: KeyCode,
    pub defaults: &'static [KeyCode],
    /// English label for commands the install has no label for (OpenIL2's own).
    pub label: &'static str,
}

macro_rules! cmd {
    ($env:literal, $name:literal, $canon:ident) => {
        Cmd {
            env: $env,
            name: $name,
            canon: KeyCode::$canon,
            defaults: &[KeyCode::$canon],
            label: "",
        }
    };
    ($env:literal, $name:literal, $canon:ident, [$($d:ident),*]) => {
        Cmd {
            env: $env,
            name: $name,
            canon: KeyCode::$canon,
            defaults: &[$(KeyCode::$d),*],
            label: "",
        }
    };
    ($env:literal, $name:literal, $canon:ident, $label:literal) => {
        Cmd {
            env: $env,
            name: $name,
            canon: KeyCode::$canon,
            defaults: &[KeyCode::$canon],
            label: $label,
        }
    };
}

/// The key groups in screen order, with the section label keys of `i18n/controls`.
/// Groups whose commands go by name, not by a canonical key (their keys may be shared with
/// other groups').
pub fn is_named(env: &str) -> bool {
    env == "SnapView" || env == "HeadMove"
}

/// Pilot commands sent by name, not by a canonical key (no spare key codes are left).
pub const PILOT_NAMED: &[&str] = &[
    "RudderLeft",
    "RudderRight",
    "AIRCRAFT_RUDDER_CENTRE",
    "AIRCRAFT_DROP_TANKS",
    "AIRCRAFT_BRAKESHOE",
    "EngineExtinguisher",
    "CompressorPlus",
    "CompressorMinus",
    "EngineFeather",
    "AIRCRAFT_GEAR_UP_MANUAL",
    "AIRCRAFT_GEAR_DOWN_MANUAL",
    "BOMB_RELEASE_MODE",
    "ROCKET_RELEASE_MODE",
    "BOMB_RELEASE_TRAIN_AMOUNT",
    "BOMB_RELEASE_TRAIN_DELAY",
    "CourseAutopilot",
    "SIGHT_TURN_LEFT",
    "SIGHT_TURN_RIGHT",
    "SIGHT_TURN_CENTER",
    "SIGHT_TOGGLE_CLUTCH",
    "AUX1_PLUS",
    "AUX1_MINUS",
    "AUX_A",
    "AIRCRAFT_TRIM_V_0",
    "AIRCRAFT_TRIM_H_0",
    "AIRCRAFT_TRIM_R_0",
    "Step0",
    "Step10",
    "Step20",
    "Step30",
    "Step40",
    "Step50",
    "Step60",
    "Step70",
    "Step80",
    "Step90",
    "Step100",
    "Mix0",
    "Mix10",
    "Mix20",
    "Mix30",
    "Mix40",
    "Mix50",
    "Mix60",
    "Mix70",
    "Mix80",
    "Mix90",
    "Mix100",
    "MagnetoMinus",
    "EngineSelect5",
    "EngineSelect6",
    "EngineSelect7",
    "EngineSelect8",
    "EngineToggle5",
    "EngineToggle6",
    "EngineToggle7",
    "EngineToggle8",
];

/// Commands sent by name (their group's, the network statistics' and `PILOT_NAMED`).
pub fn named(c: &Cmd) -> bool {
    is_named(c.env)
        || c.name.starts_with("onlineRating")
        || (c.env == "pilot" && PILOT_NAMED.contains(&c.name))
}

pub const ENVS: [(&str, &str); 9] = [
    ("pilot", "pilot"),
    ("aircraftView", "aircraftView"),
    ("SnapView", "SnapView"),
    ("PanView", "PanView"),
    ("HeadMove", "HeadMove"),
    ("misc", "misc"),
    ("orders", "orders"),
    ("timeCompression", "timeCompression"),
    ("openil2", "OpenIL2"),
];

/// Every command the flight has. Commands without a default key use a spare key code
/// (F13–F24) as their canonical key.
pub const CMDS: &[Cmd] = &[
    cmd!("pilot", "ElevatorUp", ArrowUp),
    cmd!("pilot", "ElevatorDown", ArrowDown),
    cmd!("pilot", "AileronLeft", ArrowLeft),
    cmd!("pilot", "AileronRight", ArrowRight),
    cmd!("pilot", "AIRCRAFT_RUDDER_LEFT_1", KeyZ),
    cmd!("pilot", "AIRCRAFT_RUDDER_RIGHT_1", KeyX),
    cmd!("pilot", "AIRCRAFT_TRIM_V_MINUS", Comma),
    cmd!("pilot", "AIRCRAFT_TRIM_V_PLUS", Period),
    cmd!("pilot", "AIRCRAFT_TRIM_H_MINUS", BracketLeft),
    cmd!("pilot", "AIRCRAFT_TRIM_H_PLUS", BracketRight),
    cmd!("pilot", "AIRCRAFT_TRIM_R_MINUS", Semicolon),
    cmd!("pilot", "AIRCRAFT_TRIM_R_PLUS", Quote),
    cmd!("pilot", "AIRCRAFT_TOGGLE_ENGINE", KeyI),
    // Engine selection: no keys by default (`users/default.ini` binds none).
    cmd!("pilot", "EngineSelectAll", F15, []),
    cmd!("pilot", "EngineSelectNone", F16, []),
    cmd!("pilot", "EngineSelectLeft", F17, []),
    cmd!("pilot", "EngineSelectRight", F18, []),
    cmd!("pilot", "EngineSelect1", F19, []),
    cmd!("pilot", "EngineSelect2", F20, []),
    cmd!("pilot", "EngineSelect3", F21, []),
    cmd!("pilot", "EngineSelect4", F22, []),
    cmd!("pilot", "EngineToggleAll", F23, []),
    cmd!("pilot", "EngineToggleLeft", F24, []),
    cmd!("pilot", "EngineToggleRight", F25, []),
    cmd!("pilot", "EngineToggle1", F26, []),
    cmd!("pilot", "EngineToggle2", F27, []),
    cmd!("pilot", "EngineToggle3", F28, []),
    cmd!("pilot", "EngineToggle4", F29, []),
    cmd!("pilot", "AIRCRAFT_POWER_PLUS_5", PageUp, [PageUp, Equal]),
    cmd!(
        "pilot",
        "AIRCRAFT_POWER_MINUS_5",
        PageDown,
        [PageDown, Minus]
    ),
    cmd!("pilot", "Boost", KeyW),
    cmd!("pilot", "Power100", Digit0),
    cmd!("pilot", "Power90", Digit9),
    cmd!("pilot", "Power80", Digit8),
    cmd!("pilot", "Power70", Digit7),
    cmd!("pilot", "Power60", Digit6),
    cmd!("pilot", "Power50", Digit5),
    cmd!("pilot", "Power40", Digit4),
    cmd!("pilot", "Power30", Digit3),
    cmd!("pilot", "Power20", Digit2),
    cmd!("pilot", "Power10", F13, []),
    cmd!("pilot", "Power0", Digit1),
    cmd!("pilot", "StepAuto", KeyO),
    cmd!("pilot", "StepPlus5", KeyE),
    cmd!("pilot", "StepMinus5", KeyQ),
    cmd!("pilot", "MixPlus20", KeyH),
    cmd!("pilot", "MixMinus20", KeyJ),
    // Unbound in the original's defaults, where M opens the map pad.
    cmd!("pilot", "MagnetoPlus", F30, []),
    // Sent by name (`PILOT_NAMED`).
    cmd!("pilot", "RudderLeft", Meta, []),
    cmd!("pilot", "RudderRight", Meta, []),
    cmd!("pilot", "AIRCRAFT_RUDDER_CENTRE", Meta, []),
    cmd!("pilot", "AIRCRAFT_DROP_TANKS", Meta, []),
    cmd!("pilot", "AIRCRAFT_BRAKESHOE", Meta, []),
    cmd!("pilot", "EngineExtinguisher", Meta, []),
    cmd!("pilot", "CompressorPlus", Meta, []),
    cmd!("pilot", "CompressorMinus", Meta, []),
    cmd!("pilot", "EngineFeather", Meta, []),
    cmd!("pilot", "AIRCRAFT_GEAR_UP_MANUAL", Meta, []),
    cmd!("pilot", "AIRCRAFT_GEAR_DOWN_MANUAL", Meta, []),
    cmd!("pilot", "BOMB_RELEASE_MODE", Meta, []),
    cmd!("pilot", "ROCKET_RELEASE_MODE", Meta, []),
    cmd!("pilot", "BOMB_RELEASE_TRAIN_AMOUNT", Meta, []),
    cmd!("pilot", "BOMB_RELEASE_TRAIN_DELAY", Meta, []),
    cmd!("pilot", "CourseAutopilot", Meta, []),
    cmd!("pilot", "SIGHT_TURN_LEFT", Meta, []),
    cmd!("pilot", "SIGHT_TURN_RIGHT", Meta, []),
    cmd!("pilot", "SIGHT_TURN_CENTER", Meta, []),
    cmd!("pilot", "SIGHT_TOGGLE_CLUTCH", Meta, []),
    cmd!("pilot", "AUX1_PLUS", Meta, []),
    cmd!("pilot", "AUX1_MINUS", Meta, []),
    cmd!("pilot", "AUX_A", Meta, []),
    cmd!("pilot", "AIRCRAFT_TRIM_V_0", Meta, []),
    cmd!("pilot", "AIRCRAFT_TRIM_H_0", Meta, []),
    cmd!("pilot", "AIRCRAFT_TRIM_R_0", Meta, []),
    cmd!("pilot", "Step0", Meta, []),
    cmd!("pilot", "Step10", Meta, []),
    cmd!("pilot", "Step20", Meta, []),
    cmd!("pilot", "Step30", Meta, []),
    cmd!("pilot", "Step40", Meta, []),
    cmd!("pilot", "Step50", Meta, []),
    cmd!("pilot", "Step60", Meta, []),
    cmd!("pilot", "Step70", Meta, []),
    cmd!("pilot", "Step80", Meta, []),
    cmd!("pilot", "Step90", Meta, []),
    cmd!("pilot", "Step100", Meta, []),
    cmd!("pilot", "Mix0", Meta, []),
    cmd!("pilot", "Mix10", Meta, []),
    cmd!("pilot", "Mix20", Meta, []),
    cmd!("pilot", "Mix30", Meta, []),
    cmd!("pilot", "Mix40", Meta, []),
    cmd!("pilot", "Mix50", Meta, []),
    cmd!("pilot", "Mix60", Meta, []),
    cmd!("pilot", "Mix70", Meta, []),
    cmd!("pilot", "Mix80", Meta, []),
    cmd!("pilot", "Mix90", Meta, []),
    cmd!("pilot", "Mix100", Meta, []),
    cmd!("pilot", "MagnetoMinus", Meta, []),
    cmd!("pilot", "EngineSelect5", Meta, []),
    cmd!("pilot", "EngineSelect6", Meta, []),
    cmd!("pilot", "EngineSelect7", Meta, []),
    cmd!("pilot", "EngineSelect8", Meta, []),
    cmd!("pilot", "EngineToggle5", Meta, []),
    cmd!("pilot", "EngineToggle6", Meta, []),
    cmd!("pilot", "EngineToggle7", Meta, []),
    cmd!("pilot", "EngineToggle8", Meta, []),
    cmd!("pilot", "AIRCRAFT_FLAPS_NOTCH_UP", KeyV),
    cmd!("pilot", "AIRCRAFT_FLAPS_NOTCH_DOWN", KeyF),
    cmd!("pilot", "Gear", KeyG),
    cmd!("pilot", "Radiator", KeyR),
    cmd!("pilot", "AIRCRAFT_TOGGLE_AIRBRAKE", KeyN),
    cmd!("pilot", "Brake", KeyB),
    cmd!("pilot", "AIRCRAFT_TAILWHEELLOCK", KeyL),
    cmd!("pilot", "Weapon01", Space),
    cmd!("pilot", "Weapon0", F14, []),
    cmd!("pilot", "Weapon1", Enter),
    cmd!("pilot", "Weapon2", KeyU),
    cmd!("pilot", "Weapon3", KeyK),
    cmd!("pilot", "WINGFOLD", KeyT),
    cmd!("pilot", "AIRCRAFT_CARRIERHOOK", KeyY),
    cmd!("pilot", "COCKPITDOOR", KeyP),
    cmd!("pilot", "AUX_E", KeyD),
    // `AUX_B`: the electric fuzes' mode switch (unbound in the original's defaults).
    cmd!("pilot", "AUX_B", Abort, []),
    // Level stabilizer: the original's N is OpenIL2's air brake, so unbound.
    cmd!("pilot", "Stabilizer", LaunchMail, []),
    // Bomb sight (`5advanced`): unbound in the original's defaults; OpenIL2 binds the
    // automation and the distance to keys it leaves free.
    cmd!("pilot", "SIGHT_AUTO_ONOFF", Lang1, [Insert]),
    cmd!("pilot", "SIGHT_DIST_PLUS", Lang2, [Home]),
    cmd!("pilot", "SIGHT_DIST_MINUS", Lang3, [End]),
    cmd!("pilot", "SIGHT_SIDE_RIGHT", Lang4, []),
    cmd!("pilot", "SIGHT_SIDE_LEFT", Lang5, []),
    cmd!("pilot", "SIGHT_ALT_PLUS", Convert, []),
    cmd!("pilot", "SIGHT_ALT_MINUS", NonConvert, []),
    cmd!("pilot", "SIGHT_SPD_PLUS", KanaMode, []),
    cmd!("pilot", "SIGHT_SPD_MINUS", IntlRo, []),
    cmd!("aircraftView", "CockpitView", F1),
    cmd!("aircraftView", "OutsideView", F2),
    cmd!("aircraftView", "OutsideViewFollow", F3),
    cmd!("aircraftView", "NextView", F8),
    // Field of view (the original's defaults are combinations and keypad keys OpenIL2 uses).
    cmd!("aircraftView", "fov90", NumpadMemoryAdd, []),
    cmd!("aircraftView", "fov85", NumpadMemoryClear, []),
    cmd!("aircraftView", "fov80", NumpadMemoryRecall, []),
    cmd!("aircraftView", "fov75", NumpadMemoryStore, []),
    cmd!("aircraftView", "fov70", NumpadMemorySubtract, []),
    cmd!("aircraftView", "fov65", NumpadHash, []),
    cmd!("aircraftView", "fov60", NumpadStar, []),
    cmd!("aircraftView", "fov55", NumpadParenLeft, []),
    cmd!("aircraftView", "fov50", NumpadParenRight, []),
    cmd!("aircraftView", "fov45", NumpadBackspace, []),
    cmd!("aircraftView", "fov40", IntlYen, []),
    cmd!("aircraftView", "fov35", NumpadEqual, []),
    cmd!("aircraftView", "fov30", ContextMenu, []),
    // The pan views (`HookKeys` "PanView"): the numpad keys are their own canonical keys.
    cmd!("PanView", "PanReset", Numpad5),
    cmd!("PanView", "PanUp", Numpad8),
    cmd!("PanView", "PanDown", Numpad2),
    cmd!("PanView", "PanLeft2", Numpad4),
    cmd!("PanView", "PanRight2", Numpad6),
    cmd!("PanView", "PanLeft", Numpad7),
    cmd!("PanView", "PanRight", Numpad9),
    cmd!("PanView", "PanLeft3", Numpad1),
    cmd!("PanView", "PanRight3", Numpad3),
    // The snap views ("SnapView"): in their own table (`Bindings::snap_of`), used in snap
    // mode; their canonical key is never sent.
    // The head moves ("HeadMove"), also by name.
    cmd!("HeadMove", "Head_UP", Meta, []),
    cmd!("HeadMove", "Head_DOWN", Meta, []),
    cmd!("HeadMove", "Head_LEANF", Meta, []),
    cmd!("HeadMove", "Head_LEANB", Meta, []),
    cmd!("HeadMove", "Head_LEANR", Meta, []),
    cmd!("HeadMove", "Head_LEANL", Meta, []),
    cmd!("HeadMove", "Head_RET_TO_DEF", Meta, []),
    cmd!("SnapView", "SnapPanSwitch", Meta, []),
    cmd!("SnapView", "Snap_0_0", Meta, [Numpad8]),
    cmd!("SnapView", "Snap_0_1", Meta, []),
    cmd!("SnapView", "Snap_0_m1", Meta, []),
    cmd!("SnapView", "Snap_m1_0", Meta, [Numpad7]),
    cmd!("SnapView", "Snap_1_0", Meta, [Numpad9]),
    cmd!("SnapView", "Snap_m1_1", Meta, []),
    cmd!("SnapView", "Snap_1_1", Meta, []),
    cmd!("SnapView", "Snap_m1_m1", Meta, []),
    cmd!("SnapView", "Snap_1_m1", Meta, []),
    cmd!("SnapView", "Snap_m3_0", Meta, [Numpad1]),
    cmd!("SnapView", "Snap_3_0", Meta, [Numpad3]),
    cmd!("SnapView", "Snap_m3_1", Meta, []),
    cmd!("SnapView", "Snap_3_1", Meta, []),
    cmd!("SnapView", "Snap_m3_m1", Meta, []),
    cmd!("SnapView", "Snap_3_m1", Meta, []),
    cmd!("SnapView", "Snap_0_2", Meta, [Numpad5]),
    cmd!("SnapView", "Snap_m2_2", Meta, []),
    cmd!("SnapView", "Snap_2_2", Meta, []),
    cmd!("SnapView", "Snap_0_m2", Meta, [Numpad2]),
    cmd!("SnapView", "Snap_m2_m2", Meta, []),
    cmd!("SnapView", "Snap_2_m2", Meta, []),
    cmd!("SnapView", "Snap_m2_0", Meta, [Numpad4]),
    cmd!("SnapView", "Snap_2_0", Meta, [Numpad6]),
    cmd!("aircraftView", "fovSwitch", Eject, []),
    cmd!("aircraftView", "fovInc", Sleep, []),
    cmd!("aircraftView", "fovDec", WakeUp, []),
    // The other outside views: the original's are Ctrl and Shift combinations, so unbound.
    cmd!("aircraftView", "NextViewEnemy", Again, []),
    cmd!("aircraftView", "NextViewFollow", Copy, []),
    cmd!("aircraftView", "NextViewEnemyFollow", Cut, []),
    cmd!("aircraftView", "OutsideViewFly", Paste, []),
    cmd!("aircraftView", "OrdinanceView", Suspend, []),
    cmd!("aircraftView", "StationaryCameraView", Meta, []),
    cmd!("misc", "iconTypes", Power, []),
    cmd!("misc", "ScreenShot", PrintScreen),
    // The network statistics, by name: held S shows them in a network game (S otherwise
    // keeps OpenIL2's gunner seats).
    cmd!("misc", "onlineRating", Meta, [KeyS]),
    cmd!("misc", "onlineRatingPage", Meta, []),
    cmd!("misc", "showPositionHint", Fn, []),
    cmd!("misc", "showMirror", FnLock, []),
    cmd!("misc", "autopilotAuto", NumpadClear, []),
    cmd!("aircraftView", "ViewEnemyAir", Find, []),
    cmd!("aircraftView", "ViewFriendAir", Open, []),
    cmd!("aircraftView", "ViewEnemyDirectAir", Props, []),
    cmd!("aircraftView", "ViewEnemyGround", Select, []),
    cmd!("aircraftView", "ViewFriendGround", Undo, []),
    cmd!("aircraftView", "ViewEnemyDirectGround", Help, []),
    // Crew stations: the original's C runs OpenIL2's free look, so S by default.
    cmd!("aircraftView", "changeCockpit", LaunchApp2, [KeyS]),
    // Toggle Gunsight: the original's Shift F1; OpenIL2 binds no combinations, so F9.
    cmd!("aircraftView", "cockpitAim", F9),
    cmd!("aircraftView", "cockpitUp", NumpadClearEntry, []),
    cmd!("aircraftView", "cockpitView0", BrowserBack, []),
    cmd!("aircraftView", "cockpitView1", BrowserFavorites, []),
    cmd!("aircraftView", "cockpitView2", BrowserForward, []),
    cmd!("aircraftView", "cockpitView3", BrowserHome, []),
    cmd!("aircraftView", "cockpitView4", BrowserRefresh, []),
    cmd!("aircraftView", "cockpitView5", BrowserSearch, []),
    cmd!("aircraftView", "cockpitView6", BrowserStop, []),
    cmd!("aircraftView", "cockpitView7", MediaPlayPause, []),
    cmd!("aircraftView", "cockpitView8", MediaStop, []),
    cmd!("aircraftView", "cockpitView9", MediaTrackNext, []),
    // Padlock: F6 (the original's F4 runs OpenIL2's mouse aim); the next target unbound.
    cmd!("aircraftView", "PadlockView", F31, [F6]),
    cmd!("aircraftView", "PadlockViewNext", F32, []),
    cmd!("aircraftView", "PadlockViewFriend", F33, []),
    cmd!("aircraftView", "PadlockViewGround", F34, [F5]),
    cmd!("aircraftView", "PadlockViewFriendGround", F35, []),
    cmd!("aircraftView", "PadlockViewPrev", Hiragana, []),
    cmd!("aircraftView", "PadlockViewForward", Katakana, []),
    cmd!("aircraftView", "CockpitShow", Hyper, []),
    cmd!("misc", "pad", KeyM),
    // Autopilot: the AI pilot flies the aircraft (`autopilot`, A as in the original).
    cmd!("misc", "autopilot", KeyA),
    // Bail out: the original's Ctrl E; OpenIL2 binds no combinations, so F12.
    cmd!("misc", "ejectPilot", F12),
    // Lights and air-show smoke: the original's are Ctrl combinations, so unbound.
    cmd!("misc", "soundMuteKey", Turbo, []),
    cmd!("misc", "cockpitDim", AudioVolumeDown, []),
    cmd!("misc", "cockpitLight", AudioVolumeUp, []),
    cmd!("misc", "toggleNavLights", MediaSelect, []),
    cmd!("misc", "toggleLandingLight", MediaTrackPrevious, []),
    cmd!("misc", "toggleSmokes", AudioVolumeMute, []),
    cmd!("orders", "activate", LaunchApp1, [Tab]),
    // Time compression: the original's [ ] ' P are OpenIL2's trims and canopy, so the keypad.
    cmd!("timeCompression", "timeSpeedUp", NumpadAdd),
    cmd!("timeCompression", "timeSpeedNormal", NumpadMultiply),
    cmd!("timeCompression", "timeSpeedDown", NumpadSubtract),
    cmd!("timeCompression", "timeSpeedPause", Pause),
    // Time skip: unbound in the original's defaults.
    cmd!("timeCompression", "timeSkip", NumpadDivide),
    cmd!("misc", "chat", Backquote),
    cmd!("openil2", "MouseAim", F4, "Mouse aim on/off"),
    cmd!("openil2", "FlightAssist", F7, "Flight assist"),
    // Tab opens the radio orders, as the original; weapon groups move to Backslash.
    Cmd {
        env: "openil2",
        name: "WeaponCycle",
        canon: KeyCode::Tab,
        defaults: &[KeyCode::Backslash],
        label: "Next weapon group",
    },
    cmd!("openil2", "FreeLook", KeyC, "Free look (mouse aim)"),
    cmd!("openil2", "Refly", Backspace, "Fly again (after a crash)"),
];

/// The original's names of keys (`VK.getKeyText`), as `settings.ini` writes them.
const KEY_NAMES: &[(KeyCode, &str)] = &[
    (KeyCode::Enter, "Enter"),
    (KeyCode::Backspace, "Backspace"),
    (KeyCode::Tab, "Tab"),
    (KeyCode::Pause, "Pause"),
    (KeyCode::PrintScreen, "PrintScreen"),
    (KeyCode::CapsLock, "CapsLock"),
    (KeyCode::Space, "Space"),
    (KeyCode::PageUp, "PageUp"),
    (KeyCode::PageDown, "PageDown"),
    (KeyCode::End, "End"),
    (KeyCode::Home, "Home"),
    (KeyCode::ArrowLeft, "Left"),
    (KeyCode::ArrowUp, "Up"),
    (KeyCode::ArrowRight, "Right"),
    (KeyCode::ArrowDown, "Down"),
    (KeyCode::Comma, "Comma"),
    (KeyCode::Period, "Period"),
    (KeyCode::Slash, "Slash"),
    (KeyCode::Semicolon, "Semicolon"),
    (KeyCode::Equal, "Equals"),
    (KeyCode::Minus, "Minus"),
    (KeyCode::BracketLeft, "OpenBracket"),
    (KeyCode::Backslash, "BackSlash"),
    (KeyCode::BracketRight, "CloseBracket"),
    (KeyCode::NumpadMultiply, "NumPad*"),
    (KeyCode::NumpadAdd, "NumPad+"),
    (KeyCode::NumpadComma, "NumPad,"),
    (KeyCode::NumpadSubtract, "NumPad-"),
    (KeyCode::NumpadDecimal, "NumPad."),
    (KeyCode::NumpadDivide, "NumPad/"),
    (KeyCode::NumpadEnter, "NumPadEnter"),
    (KeyCode::Delete, "Delete"),
    (KeyCode::ScrollLock, "ScrollLock"),
    (KeyCode::Insert, "Insert"),
    (KeyCode::Backquote, "BackQuote"),
    (KeyCode::Quote, "Quote"),
    (KeyCode::F1, "F1"),
    (KeyCode::F2, "F2"),
    (KeyCode::F3, "F3"),
    (KeyCode::F4, "F4"),
    (KeyCode::F5, "F5"),
    (KeyCode::F6, "F6"),
    (KeyCode::F7, "F7"),
    (KeyCode::F8, "F8"),
    (KeyCode::F9, "F9"),
    (KeyCode::F10, "F10"),
    (KeyCode::F11, "F11"),
    (KeyCode::F12, "F12"),
    (KeyCode::Numpad0, "NumPad-0"),
    (KeyCode::Numpad1, "NumPad-1"),
    (KeyCode::Numpad2, "NumPad-2"),
    (KeyCode::Numpad3, "NumPad-3"),
    (KeyCode::Numpad4, "NumPad-4"),
    (KeyCode::Numpad5, "NumPad-5"),
    (KeyCode::Numpad6, "NumPad-6"),
    (KeyCode::Numpad7, "NumPad-7"),
    (KeyCode::Numpad8, "NumPad-8"),
    (KeyCode::Numpad9, "NumPad-9"),
];

const LETTERS: [KeyCode; 26] = [
    KeyCode::KeyA,
    KeyCode::KeyB,
    KeyCode::KeyC,
    KeyCode::KeyD,
    KeyCode::KeyE,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyH,
    KeyCode::KeyI,
    KeyCode::KeyJ,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::KeyM,
    KeyCode::KeyN,
    KeyCode::KeyO,
    KeyCode::KeyP,
    KeyCode::KeyQ,
    KeyCode::KeyR,
    KeyCode::KeyS,
    KeyCode::KeyT,
    KeyCode::KeyU,
    KeyCode::KeyV,
    KeyCode::KeyW,
    KeyCode::KeyX,
    KeyCode::KeyY,
    KeyCode::KeyZ,
];

const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit0,
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// The original's name of a key; `None` for keys it can't be bound to here (Escape stays the
/// pause menu's).
pub fn key_name(k: KeyCode) -> Option<String> {
    if let Some(i) = LETTERS.iter().position(|&l| l == k) {
        return Some(((b'A' + i as u8) as char).to_string());
    }
    if let Some(i) = DIGITS.iter().position(|&d| d == k) {
        return Some(i.to_string());
    }
    KEY_NAMES
        .iter()
        .find(|(c, _)| *c == k)
        .map(|(_, n)| (*n).to_owned())
}

pub fn key_from_name(n: &str) -> Option<KeyCode> {
    let n = n.trim();
    if n.len() == 1 {
        let c = n.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_uppercase() {
            return Some(LETTERS[(c as u8 - b'A') as usize]);
        }
        if let Some(d) = c.to_digit(10) {
            return Some(DIGITS[d as usize]);
        }
    }
    if n.eq_ignore_ascii_case("Underscore") {
        return Some(KeyCode::Minus);
    }
    KEY_NAMES
        .iter()
        .find(|(_, k)| k.eq_ignore_ascii_case(n))
        .map(|(c, _)| *c)
}

/// The keys of every command, by command index (at most two, the newest first).
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    pub keys: Vec<Vec<KeyCode>>,
    /// The joystick axes given to move commands (`[HotKey move]`).
    pub axes: Vec<crate::joystick::AxisBind>,
    map: HashMap<KeyCode, usize>,
    /// The snap view commands' keys, apart: they share keys with the pan views.
    snap: HashMap<KeyCode, usize>,
}

impl Default for Bindings {
    fn default() -> Self {
        let mut b = Bindings {
            keys: CMDS.iter().map(|c| c.defaults.to_vec()).collect(),
            axes: crate::joystick::default_axes(),
            map: HashMap::new(),
            snap: HashMap::new(),
        };
        b.rebuild();
        b
    }
}

impl Bindings {
    fn rebuild(&mut self) {
        self.map.clear();
        self.snap.clear();
        for (i, ks) in self.keys.iter().enumerate() {
            let m = if named(&CMDS[i]) {
                &mut self.snap
            } else {
                &mut self.map
            };
            for k in ks {
                m.insert(*k, i);
            }
        }
    }

    /// The command sent by name that `k` is bound to (snap views, head moves): its group and
    /// name.
    pub fn named_of(&self, k: KeyCode) -> Option<(&'static str, &'static str)> {
        self.snap.get(&k).map(|&i| (CMDS[i].env, CMDS[i].name))
    }

    /// The snap view command `k` is bound to (`SnapPanSwitch` and `Snap_…`).
    pub fn snap_of(&self, k: KeyCode) -> Option<&'static str> {
        self.named_of(k)
            .filter(|(e, _)| *e == "SnapView")
            .map(|(_, n)| n)
    }

    /// The canonical key of the command `k` is bound to; Escape is always itself.
    pub fn translate(&self, k: KeyCode) -> Option<KeyCode> {
        if k == KeyCode::Escape {
            return Some(k);
        }
        self.map.get(&k).map(|&i| CMDS[i].canon)
    }

    /// The command `k` is bound to.
    pub fn command_of(&self, k: KeyCode) -> Option<usize> {
        self.map.get(&k).copied()
    }

    /// Binds `k` to command `i` (`GUIControls`): pressing a key the command already has keeps
    /// only that one; a key of another command is taken from it; else the new key comes first
    /// and the old first key second.
    pub fn bind(&mut self, i: usize, k: KeyCode) {
        if self.keys[i].contains(&k) {
            self.keys[i] = vec![k];
        } else {
            let other = if named(&CMDS[i]) {
                self.snap.get(&k).copied()
            } else {
                self.command_of(k)
            };
            if let Some(j) = other {
                self.keys[j].retain(|&x| x != k);
            }
            let ks = &mut self.keys[i];
            ks.insert(0, k);
            ks.truncate(2);
        }
        self.rebuild();
    }

    /// Reads `[HotKey env]` sections (`Key=Command`); combinations with modifiers and joystick
    /// buttons are skipped. Commands that appear get only the keys given; the rest keep their
    /// defaults, except in OpenIL2's own file (marked `[OpenIL2 controls]`), which lists all
    /// keys: there a command it doesn't name has none.
    pub fn parse(text: &str) -> Self {
        let mut b = Bindings::default();
        if text.lines().any(|l| l.trim() == "[OpenIL2 controls]") {
            for ks in &mut b.keys {
                ks.clear();
            }
        }
        let mut env: Option<String> = None;
        let mut seen = vec![false; CMDS.len()];
        let mut axes: Option<Vec<crate::joystick::AxisBind>> = None;
        for l in text.lines() {
            let l = l.trim();
            if let Some(s) = l.strip_prefix("[HotKey ").and_then(|s| s.strip_suffix(']')) {
                env = Some(s.trim().to_owned());
                // A move section replaces the default axes, even empty.
                if s.trim() == "move" {
                    axes.get_or_insert_with(Vec::new);
                }
                continue;
            }
            if let (Some("move"), Some((k, c))) = (env.as_deref(), l.split_once('=')) {
                if let (Some(a), Some(list)) =
                    (crate::joystick::AxisBind::parse(k, c), axes.as_mut())
                {
                    // One command per axis.
                    list.retain(|x| x.device != a.device || x.axis != a.axis);
                    list.push(a);
                }
                continue;
            }
            if l.starts_with('[') {
                env = None;
                continue;
            }
            let (Some(e), Some((k, c))) = (env.as_deref(), l.split_once('=')) else {
                continue;
            };
            // OpenIL2 once named the level stabilizer `AIRCRAFT_STABILIZER`.
            let c = match c.trim() {
                "AIRCRAFT_STABILIZER" => "Stabilizer",
                c => c,
            };
            let Some(i) = CMDS.iter().position(|cm| cm.env == e && cm.name == c) else {
                continue;
            };
            let Some(key) = key_from_name(k) else {
                continue;
            };
            if !seen[i] {
                seen[i] = true;
                b.keys[i].clear();
            }
            if !b.keys[i].contains(&key) && b.keys[i].len() < 2 {
                b.keys[i].push(key);
            }
        }
        // A key given to a command leaves the default that had it.
        let given: Vec<(usize, KeyCode)> = seen
            .iter()
            .enumerate()
            .filter(|(_, s)| **s)
            .flat_map(|(i, _)| b.keys[i].iter().map(move |&k| (i, k)).collect::<Vec<_>>())
            .collect();
        for (i, k) in given {
            for (j, ks) in b.keys.iter_mut().enumerate() {
                if j != i && !seen[j] {
                    ks.retain(|&x| x != k);
                }
            }
        }
        if let Some(a) = axes {
            b.axes = a;
        }
        b.rebuild();
        b
    }

    /// Gives an axis to a move command (`GUIControls` with the stick): the axis leaves the
    /// command it had, and the command its old axis.
    pub fn bind_axis(&mut self, a: crate::joystick::AxisBind) {
        self.axes
            .retain(|x| x.cmd != a.cmd && (x.device != a.device || x.axis != a.axis));
        self.axes.push(a);
    }

    pub fn to_ini(&self) -> String {
        let mut out = String::from("[OpenIL2 controls]\n");
        for (env, _) in ENVS {
            out.push_str(&format!("[HotKey {env}]\n"));
            for (i, c) in CMDS.iter().enumerate().filter(|(_, c)| c.env == env) {
                for k in &self.keys[i] {
                    if let Some(n) = key_name(*k) {
                        out.push_str(&format!("{n}={}\n", c.name));
                    }
                }
            }
        }
        out.push_str("[HotKey move]\n");
        for a in &self.axes {
            out.push_str(&a.line());
            out.push('\n');
        }
        out
    }

    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join("controls.ini"))
            .map(|t| Bindings::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("controls.ini"), self.to_ini());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_rebinding_and_round_trip() {
        let mut b = Bindings::default();
        // Every canonical key is unique, and the defaults translate to themselves.
        for (i, c) in CMDS.iter().enumerate() {
            if named(c) {
                for k in c.defaults {
                    assert_eq!(b.named_of(*k).map(|n| n.1), Some(c.name));
                }
                continue;
            }
            assert!(
                CMDS[..i].iter().all(|d| named(d) || d.canon != c.canon),
                "{}",
                c.name
            );
            for k in c.defaults {
                assert_eq!(b.translate(*k), Some(c.canon));
            }
        }
        assert_eq!(b.translate(KeyCode::Equal), Some(KeyCode::PageUp));
        assert_eq!(b.translate(KeyCode::Escape), Some(KeyCode::Escape));
        assert_eq!(b.translate(KeyCode::KeyX), Some(KeyCode::KeyX));
        assert_eq!(b.translate(KeyCode::Numpad5), Some(KeyCode::Numpad5));
        assert_eq!(b.snap_of(KeyCode::Numpad5), Some("Snap_0_2"));
        // Gear onto H: H leaves the mixture, G stays with the gear as its second key.
        let gear = CMDS.iter().position(|c| c.name == "Gear").unwrap();
        let mix = CMDS.iter().position(|c| c.name == "MixPlus20").unwrap();
        b.bind(gear, KeyCode::KeyH);
        assert_eq!(b.keys[gear], vec![KeyCode::KeyH, KeyCode::KeyG]);
        assert!(b.keys[mix].is_empty());
        assert_eq!(b.translate(KeyCode::KeyH), Some(KeyCode::KeyG));
        // Pressing a key it has keeps only that one.
        b.bind(gear, KeyCode::KeyG);
        assert_eq!(b.keys[gear], vec![KeyCode::KeyG]);
        assert_eq!(Bindings::parse(&b.to_ini()), b);

        // An original settings.ini: combinations and joystick buttons are skipped.
        let orig = "[HotKey pilot]\nB=Gear\nShift Z=AIRCRAFT_TRIM_R_0\nJoystick0 JoystickDevice0=Weapon0\nEnter=Weapon0\n[HotKey misc]\nBackQuote=chat\n";
        let o = Bindings::parse(orig);
        assert_eq!(o.translate(KeyCode::KeyB), Some(KeyCode::KeyG));
        assert_eq!(o.translate(KeyCode::KeyG), None);
        assert_eq!(o.translate(KeyCode::Enter), Some(KeyCode::F14));
        assert_eq!(key_from_name("Underscore"), Some(KeyCode::Minus));
        // Without a move section the default axes stay; the original's section replaces them.
        assert_eq!(o.axes, crate::joystick::default_axes());
        let m = Bindings::parse(
            "[HotKey move]\nJoystickDevice0 AXE_Z=-power\nJoystickDevice0 AXE_X=aileron\n",
        );
        assert_eq!(m.axes.len(), 2);
        assert_eq!(m.axes[0].line(), "JoystickDevice0 AXE_Z=-power");
        let mut m2 = m.clone();
        m2.bind_axis(crate::joystick::AxisBind::parse("JoystickDevice0 AXE_Z", "pitch").unwrap());
        assert_eq!(m2.axes.len(), 2);
        assert!(m2.axes.iter().all(|a| a.cmd != "power"));
        assert_eq!(Bindings::parse(&m2.to_ini()), m2);
    }
}

/// A key by its winit name (`KeyG`, `F15`, `Digit1`), for test scripts.
pub fn key_from_debug(name: &str) -> Option<KeyCode> {
    CMDS.iter()
        .flat_map(|c| std::iter::once(c.canon).chain(c.defaults.iter().copied()))
        .find(|k| format!("{k:?}") == name)
}

/// The crew station commands, by their canonical key: `Some(None)` the next station
/// (`changeCockpit`), `Some(Some(n))` station n (`cockpitView<n>`, 0 the pilot's).
pub fn station_key(k: KeyCode) -> Option<Option<usize>> {
    use KeyCode::*;
    let jumps = [
        BrowserBack,
        BrowserFavorites,
        BrowserForward,
        BrowserHome,
        BrowserRefresh,
        BrowserSearch,
        BrowserStop,
        MediaPlayPause,
        MediaStop,
        MediaTrackNext,
    ];
    if k == LaunchApp2 {
        return Some(None);
    }
    jumps.iter().position(|&j| j == k).map(Some)
}

#[cfg(test)]
mod station_tests {
    use winit::keyboard::KeyCode;

    #[test]
    fn station_keys() {
        assert_eq!(super::station_key(KeyCode::LaunchApp2), Some(None));
        assert_eq!(super::station_key(KeyCode::BrowserBack), Some(Some(0)));
        assert_eq!(super::station_key(KeyCode::BrowserFavorites), Some(Some(1)));
        assert_eq!(super::station_key(KeyCode::KeyA), None);
        assert_eq!(super::fov_key(KeyCode::NumpadMemoryAdd), Some(90.0));
        assert_eq!(super::fov_key(KeyCode::ContextMenu), Some(30.0));
        assert_eq!(super::fov_key(KeyCode::KeyA), None);
    }
}

/// The fixed field of view commands (`fov90`…`fov30`) by their canonical key.
pub fn fov_key(k: KeyCode) -> Option<f32> {
    use KeyCode::*;
    const KEYS: [KeyCode; 13] = [
        NumpadMemoryAdd,
        NumpadMemoryClear,
        NumpadMemoryRecall,
        NumpadMemoryStore,
        NumpadMemorySubtract,
        NumpadHash,
        NumpadStar,
        NumpadParenLeft,
        NumpadParenRight,
        NumpadBackspace,
        IntlYen,
        NumpadEqual,
        ContextMenu,
    ];
    KEYS.iter()
        .position(|&j| j == k)
        .map(|i| 90.0 - 5.0 * i as f32)
}
