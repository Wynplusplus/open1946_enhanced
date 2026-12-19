//! Joystick input through the Linux joystick interface (`/dev/input/js*`), without extra libraries.
//! Events are 8 bytes: `u32` time (ms), `i16` value, `u8` type (1 button, 2 axis; 0x80 marks the initial
//! state), `u8` number.

use std::fs::File;
use std::io::Read;

/// Which joystick axis drives which control; `None` leaves it to the keyboard.
#[derive(Clone, Debug)]
pub struct AxisMap {
    pub aileron: Option<(u8, bool)>,
    pub elevator: Option<(u8, bool)>,
    pub rudder: Option<(u8, bool)>,
    pub throttle: Option<(u8, bool)>,
}

impl Default for AxisMap {
    /// Typical flight stick: X, Y, throttle slider on axis 2 (inverted: forward is full), twist on 3.
    fn default() -> Self {
        AxisMap {
            aileron: Some((0, false)),
            elevator: Some((1, false)),
            throttle: Some((2, true)),
            rudder: Some((3, false)),
        }
    }
}

impl AxisMap {
    /// Parses `aileron=0,elevator=1,rudder=-3,throttle=2` (a minus sign inverts the axis).
    pub fn parse(s: &str) -> Result<Self, String> {
        let mut m = AxisMap {
            aileron: None,
            elevator: None,
            rudder: None,
            throttle: None,
        };
        for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| format!("bad axis mapping '{part}'"))?;
            let inv = v.starts_with('-');
            let n: u8 = v
                .trim_start_matches('-')
                .parse()
                .map_err(|_| format!("bad axis number in '{part}'"))?;
            let slot = match k {
                "aileron" => &mut m.aileron,
                "elevator" => &mut m.elevator,
                "rudder" => &mut m.rudder,
                "throttle" => &mut m.throttle,
                _ => return Err(format!("unknown control '{k}'")),
            };
            *slot = Some((n, inv));
        }
        Ok(m)
    }
}

/// What kind of controller a device is, from its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Has the gamepad buttons (`BTN_SOUTH` …): two sticks, triggers, face buttons, d-pad.
    Gamepad,
    /// Anything else with axes: flight stick, throttle, wheel.
    Stick,
}

/// A device's name and the input-event codes behind its axis and button numbers.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub name: String,
    pub kind: Kind,
    /// `ABS_*` code per axis number.
    pub axes: Vec<u8>,
    /// `BTN_*` code per button number.
    pub buttons: Vec<u16>,
}

// Linux input-event codes (`linux/input-event-codes.h`).
pub const ABS_X: u8 = 0x00;
pub const ABS_Y: u8 = 0x01;
pub const ABS_Z: u8 = 0x02;
pub const ABS_RX: u8 = 0x03;
pub const ABS_RY: u8 = 0x04;
pub const ABS_RZ: u8 = 0x05;
pub const ABS_GAS: u8 = 0x09;
pub const ABS_BRAKE: u8 = 0x0a;
pub const ABS_HAT0X: u8 = 0x10;
pub const ABS_HAT0Y: u8 = 0x11;
// Face buttons by their letter (`BTN_A`…): generic HID pads number them in this order, which is
// not always the position the kernel's `BTN_NORTH`/`BTN_WEST` aliases suggest.
pub const BTN_SOUTH: u16 = 0x130;
pub const BTN_A: u16 = 0x130;
pub const BTN_B: u16 = 0x131;
pub const BTN_X: u16 = 0x133;
pub const BTN_Y: u16 = 0x134;
pub const BTN_TL: u16 = 0x136;
pub const BTN_TR: u16 = 0x137;
pub const BTN_TL2: u16 = 0x138;
pub const BTN_TR2: u16 = 0x139;
pub const BTN_SELECT: u16 = 0x13a;
pub const BTN_START: u16 = 0x13b;
pub const BTN_MODE: u16 = 0x13c;
pub const BTN_THUMBL: u16 = 0x13d;
pub const BTN_THUMBR: u16 = 0x13e;

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

impl DeviceInfo {
    /// Asks the joystick driver (`JSIOCGNAME`, `JSIOCGAXES`, `JSIOCGBUTTONS`, `JSIOCGAXMAP`,
    /// `JSIOCGBTNMAP`).
    fn query(file: &File) -> Self {
        use std::os::fd::AsRawFd;
        let fd = file.as_raw_fd();
        let (mut n_axes, mut n_buttons) = (0u8, 0u8);
        let mut name = [0u8; 128];
        let mut axmap = [0u8; 64];
        let mut btnmap = [0u16; 512];
        // SAFETY: each request writes at most the size encoded in it into the buffer passed.
        unsafe {
            ioctl(fd, 0x8001_6a11, &mut n_axes as *mut u8);
            ioctl(fd, 0x8001_6a12, &mut n_buttons as *mut u8);
            ioctl(
                fd,
                0x8000_6a13 | (name.len() as u64) << 16,
                name.as_mut_ptr(),
            );
            ioctl(fd, 0x8040_6a32, axmap.as_mut_ptr());
            ioctl(fd, 0x8400_6a34, btnmap.as_mut_ptr());
        }
        let name = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .to_string();
        Self::from_maps(
            name,
            &axmap[..(n_axes as usize).min(64)],
            &btnmap[..(n_buttons as usize).min(512)],
        )
    }

    pub fn from_maps(name: String, axes: &[u8], buttons: &[u16]) -> Self {
        let kind = if buttons.contains(&BTN_SOUTH) {
            Kind::Gamepad
        } else {
            Kind::Stick
        };
        DeviceInfo {
            name,
            kind,
            axes: axes.to_vec(),
            buttons: buttons.to_vec(),
        }
    }

    pub fn axis_of(&self, code: u8) -> Option<u8> {
        self.axes.iter().position(|&c| c == code).map(|i| i as u8)
    }

    pub fn button_of(&self, code: u16) -> Option<u8> {
        self.buttons
            .iter()
            .position(|&c| c == code)
            .map(|i| i as u8)
    }

    /// The gamepad's controls, if it is one. Pads with `ABS_RX`/`ABS_RY` (Xbox style) have the
    /// right stick there and the triggers on `ABS_Z`/`ABS_RZ`; others the right stick on
    /// `ABS_Z`/`ABS_RZ` and the triggers on `ABS_GAS`/`ABS_BRAKE`, or as buttons.
    pub fn pad(&self) -> Option<PadLayout> {
        if self.kind != Kind::Gamepad {
            return None;
        }
        let a = |c| self.axis_of(c);
        let xbox = a(ABS_RX).is_some() && a(ABS_RY).is_some();
        let (right, triggers) = if xbox {
            ((a(ABS_RX), a(ABS_RY)), (a(ABS_Z), a(ABS_RZ)))
        } else {
            ((a(ABS_Z), a(ABS_RZ)), (a(ABS_BRAKE), a(ABS_GAS)))
        };
        Some(PadLayout {
            left: (a(ABS_X), a(ABS_Y)),
            right,
            triggers,
            hat: (a(ABS_HAT0X), a(ABS_HAT0Y)),
        })
    }
}

/// Axis numbers of a gamepad's analog controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PadLayout {
    pub left: (Option<u8>, Option<u8>),
    pub right: (Option<u8>, Option<u8>),
    /// Left and right analog trigger.
    pub triggers: (Option<u8>, Option<u8>),
    pub hat: (Option<u8>, Option<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Axis(u8, f64),
    Button(u8, bool),
}

/// Decodes one 8-byte event (native endian); axis values scaled to −1..1.
pub fn decode(b: &[u8; 8]) -> Option<Event> {
    let value = i16::from_ne_bytes([b[4], b[5]]);
    let (kind, number) = (b[6] & !0x80, b[7]);
    match kind {
        1 => Some(Event::Button(number, value != 0)),
        2 => Some(Event::Axis(
            number,
            (value as f64 / 32767.0).clamp(-1.0, 1.0),
        )),
        _ => None,
    }
}

pub struct Joystick {
    file: File,
    buf: Vec<u8>,
    pub axes: [f64; 16],
    pub buttons: [bool; 32],
    /// Axes that have reported at least once.
    seen: [bool; 16],
    pub info: DeviceInfo,
}

impl Joystick {
    /// Opens the most suitable `/dev/input/js<N>`, non-blocking: a gamepad or stick before
    /// anything else, never a device without axes (gaming mice register as joysticks too).
    pub fn open() -> Option<(Self, String)> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut best: Option<(u8, Joystick, String)> = None;
        for n in 0..16 {
            let path = format!("/dev/input/js{n}");
            let Ok(file) = std::fs::OpenOptions::new()
                .read(true)
                .custom_flags(0o4000 /* O_NONBLOCK */)
                .open(&path)
            else {
                continue;
            };
            let info = DeviceInfo::query(&file);
            let rank = match (&info.kind, info.axes.len()) {
                (_, 0..=1) => continue,
                (Kind::Gamepad, _) => 3,
                (Kind::Stick, _) => 2,
            };
            if best.as_ref().is_some_and(|b| b.0 >= rank) {
                continue;
            }
            let label = format!("{path} ({}, {:?})", info.name, info.kind);
            best = Some((
                rank,
                Joystick {
                    file,
                    buf: Vec::new(),
                    axes: [0.0; 16],
                    buttons: [false; 32],
                    seen: [false; 16],
                    info,
                },
                label,
            ));
        }
        best.map(|(_, j, l)| (j, l))
    }

    /// Reads all pending events.
    pub fn poll(&mut self) {
        let mut chunk = [0u8; 256];
        while let Ok(n) = self.file.read(&mut chunk) {
            if n == 0 {
                break;
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
        let whole = self.buf.len() / 8 * 8;
        for e in self.buf[..whole].chunks_exact(8) {
            match decode(e.try_into().unwrap()) {
                Some(Event::Axis(i, v)) if (i as usize) < 16 => {
                    self.axes[i as usize] = v;
                    self.seen[i as usize] = true;
                }
                Some(Event::Button(i, v)) if (i as usize) < 32 => self.buttons[i as usize] = v,
                _ => {}
            }
        }
        self.buf.drain(..whole);
    }

    /// Raw value of axis number `i`, if it has reported.
    pub fn raw(&self, i: Option<u8>) -> Option<f64> {
        let i = i? as usize;
        (i < 16 && self.seen[i]).then(|| self.axes[i])
    }

    /// Whether the button with event code `code` is held.
    pub fn held(&self, code: u16) -> bool {
        self.info
            .button_of(code)
            .is_some_and(|i| self.buttons.get(i as usize).copied().unwrap_or(false))
    }

    /// The mapped axis value, if that axis exists.
    pub fn axis(&self, a: Option<(u8, bool)>) -> Option<f64> {
        let (i, inv) = a?;
        let i = i as usize;
        (i < 16 && self.seen[i]).then(|| if inv { -self.axes[i] } else { self.axes[i] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_gamepad_layouts() {
        // A generic pad (Easy SMX S10 style): right stick on Z/RZ, triggers on GAS/BRAKE.
        let axes = [
            ABS_X, ABS_Y, ABS_Z, ABS_RZ, ABS_GAS, ABS_BRAKE, ABS_HAT0X, ABS_HAT0Y,
        ];
        let buttons: Vec<u16> = (BTN_SOUTH..=BTN_THUMBR).collect();
        let d = DeviceInfo::from_maps("pad".into(), &axes, &buttons);
        assert_eq!(d.kind, Kind::Gamepad);
        let p = d.pad().unwrap();
        assert_eq!(p.right, (Some(2), Some(3)));
        assert_eq!(p.triggers, (Some(5), Some(4)));
        assert_eq!(p.hat, (Some(6), Some(7)));
        assert_eq!(d.button_of(BTN_START), Some(11));
        // Xbox style: right stick on RX/RY, triggers on Z/RZ.
        let axes = [
            ABS_X, ABS_Y, ABS_Z, ABS_RX, ABS_RY, ABS_RZ, ABS_HAT0X, ABS_HAT0Y,
        ];
        let p = DeviceInfo::from_maps("xbox".into(), &axes, &buttons)
            .pad()
            .unwrap();
        assert_eq!(
            (p.right, p.triggers),
            ((Some(3), Some(4)), (Some(2), Some(5)))
        );
        // A stick has no gamepad buttons.
        let s = DeviceInfo::from_maps("stick".into(), &[ABS_X, ABS_Y], &[0x120, 0x121]);
        assert_eq!((s.kind, s.pad()), (Kind::Stick, None));
    }

    #[test]
    fn decodes_events() {
        let mut b = [0u8; 8];
        b[4..6].copy_from_slice(&(-32767i16).to_ne_bytes());
        b[6] = 2 | 0x80;
        b[7] = 3;
        assert_eq!(decode(&b), Some(Event::Axis(3, -1.0)));
        b[4..6].copy_from_slice(&1i16.to_ne_bytes());
        b[6] = 1;
        assert_eq!(decode(&b), Some(Event::Button(3, true)));
    }

    #[test]
    fn parses_axis_map() {
        let m = AxisMap::parse("aileron=0, elevator=-1,throttle=2").unwrap();
        assert_eq!(m.elevator, Some((1, true)));
        assert_eq!(m.rudder, None);
        assert!(AxisMap::parse("flaps=1").is_err());
    }
}

/// The original's axis commands (`[HotKey move]`, `AircraftHotKeys.createPilotHotMoves`).
pub const MOVES: [&str; 27] = [
    "power",
    "flaps",
    "aileron",
    "elevator",
    "rudder",
    "brakes",
    "brakes_left",
    "brakes_right",
    "pitch",
    "trimaileron",
    "trimelevator",
    "trimrudder",
    "zoom",
    "power1",
    "power2",
    "power3",
    "power4",
    "radiator",
    "prop1",
    "prop2",
    "prop3",
    "prop4",
    "mixture",
    "boost",
    "LeanF",
    "LeanS",
    "Raise",
];

/// An axis's name as the original saves it (`AXE_X` … `AXE_V`, DirectInput's axes), from its
/// input-event code: the sliders are the throttle and rudder codes. Other codes are OpenIL2's
/// own `A<code>`.
pub fn axis_name(code: u8) -> String {
    match code {
        ABS_X => "X".into(),
        ABS_Y => "Y".into(),
        ABS_Z => "Z".into(),
        ABS_RX => "RX".into(),
        ABS_RY => "RY".into(),
        ABS_RZ => "RZ".into(),
        0x06 => "U".into(),
        0x07 => "V".into(),
        c => format!("A{c}"),
    }
}

/// The input-event code of an axis name, or `None` for a raw axis number (`#n`).
pub fn axis_code(name: &str) -> Option<u8> {
    Some(match name {
        "X" => ABS_X,
        "Y" => ABS_Y,
        "Z" => ABS_Z,
        "RX" => ABS_RX,
        "RY" => ABS_RY,
        "RZ" => ABS_RZ,
        "U" => 0x06,
        "V" => 0x07,
        n => n.strip_prefix('A')?.parse().ok()?,
    })
}

/// One axis given to a move command (`JoystickDevice0 AXE_U=-power`: device, axis, inverted).
#[derive(Clone, Debug, PartialEq)]
pub struct AxisBind {
    pub device: u8,
    /// `X` … `V`, `A<code>`, or OpenIL2's raw axis number `#n`.
    pub axis: String,
    pub cmd: &'static str,
    pub invert: bool,
}

impl AxisBind {
    /// From a `[HotKey move]` line's key and command.
    pub fn parse(key: &str, cmd: &str) -> Option<AxisBind> {
        let (dev, axe) = key.trim().split_once(' ')?;
        let device = dev.strip_prefix("JoystickDevice")?.parse().ok()?;
        let axis = axe.trim();
        let axis = axis.strip_prefix("AXE_").unwrap_or(axis).to_owned();
        let cmd = cmd.trim();
        let (invert, name) = match cmd.strip_prefix('-') {
            Some(n) => (true, n),
            None => (false, cmd),
        };
        let cmd = MOVES.iter().find(|&&m| m == name)?;
        Some(AxisBind {
            device,
            axis,
            cmd,
            invert,
        })
    }

    /// The `[HotKey move]` line.
    pub fn line(&self) -> String {
        let axe = if self.axis.starts_with('#') {
            self.axis.clone()
        } else {
            format!("AXE_{}", self.axis)
        };
        let minus = if self.invert { "-" } else { "" };
        format!("JoystickDevice{} {axe}={minus}{}", self.device, self.cmd)
    }
}

/// The axes a stick drives unless set otherwise: X aileron, Y elevator, the twist (RZ)
/// rudder, the slider (U) throttle, reversed.
pub fn default_axes() -> Vec<AxisBind> {
    [
        ("X", "aileron", false),
        ("Y", "elevator", false),
        ("RZ", "rudder", false),
        ("U", "power", true),
    ]
    .into_iter()
    .map(|(a, c, invert)| AxisBind {
        device: 0,
        axis: a.into(),
        cmd: MOVES.iter().find(|&&m| m == c).unwrap(),
        invert,
    })
    .collect()
}

impl AxisMap {
    /// `--joy-map` as axis bindings (raw axis numbers).
    pub fn binds(&self) -> Vec<AxisBind> {
        [
            (self.aileron, "aileron"),
            (self.elevator, "elevator"),
            (self.rudder, "rudder"),
            (self.throttle, "power"),
        ]
        .into_iter()
        .filter_map(|(a, c)| {
            let (n, invert) = a?;
            Some(AxisBind {
                device: 0,
                axis: format!("#{n}"),
                cmd: MOVES.iter().find(|&&m| m == c).unwrap(),
                invert,
            })
        })
        .collect()
    }
}

impl Joystick {
    /// An axis by its name (`X`, `U`, `A40`, `#2`), −1…1, once it has reported.
    pub fn axis_named(&self, name: &str) -> Option<f64> {
        let n = match name.strip_prefix('#') {
            Some(n) => n.parse().ok()?,
            None => self.info.axis_of(axis_code(name)?)?,
        };
        self.axis(Some((n, false)))
    }

    /// The first hat's two axes (`ABS_HAT0X`, `ABS_HAT0Y`), or zero.
    pub fn hat(&self) -> (f64, f64) {
        let get = |code| {
            self.info
                .axis_of(code)
                .and_then(|n| self.axis(Some((n, false))))
                .unwrap_or(0.0)
        };
        (get(ABS_HAT0X), get(ABS_HAT0Y))
    }

    /// Every axis that has reported, by name, and its position; the hats are buttons.
    pub fn named_axes(&self) -> Vec<(String, f64)> {
        (0..self.info.axes.len().min(16))
            .filter(|&i| self.seen[i] && !(ABS_HAT0X..=0x17).contains(&self.info.axes[i]))
            .map(|i| (axis_name(self.info.axes[i]), self.axes[i]))
            .collect()
    }
}

#[cfg(test)]
mod axis_bind_tests {
    use super::*;

    #[test]
    fn move_lines_round_trip() {
        let b = AxisBind::parse("JoystickDevice0 AXE_U", "-power").unwrap();
        assert_eq!((b.axis.as_str(), b.cmd, b.invert), ("U", "power", true));
        assert_eq!(b.line(), "JoystickDevice0 AXE_U=-power");
        assert!(AxisBind::parse("JoystickDevice0 AXE_X", "warp").is_none());
        assert_eq!(axis_code("U"), Some(6));
        assert_eq!(axis_code("A40"), Some(40));
        assert_eq!(axis_name(ABS_RZ), "RZ");
        let raw = AxisMap::parse("throttle=-2").unwrap().binds();
        assert_eq!(raw[0].line(), "JoystickDevice0 #2=-power");
        assert_eq!(
            AxisBind::parse("JoystickDevice0 #2", "-power").unwrap(),
            raw[0]
        );
    }
}
