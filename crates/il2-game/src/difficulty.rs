//! Difficulty settings (`DifficultySettings`, docs/behavior/difficulty.md): one bit per flag in
//! the original's order, so a value is the same number the original keeps in a pilot's
//! `settings.ini` (`[difficulty] single` / `net`) and sends in its server parameters.

use std::path::Path;

/// The flags, by bit number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Flag {
    WindTurbulence = 0,
    Flutter = 1,
    StallsSpins = 2,
    Blackouts = 3,
    EngineOverheat = 4,
    TorqueGyro = 5,
    RealisticLandings = 6,
    TakeoffLanding = 7,
    CockpitAlwaysOn = 8,
    NoOutsideViews = 9,
    HeadShake = 10,
    NoIcons = 11,
    RealisticGunnery = 12,
    LimitedAmmo = 13,
    LimitedFuel = 14,
    Vulnerability = 15,
    NoPadlock = 16,
    Clouds = 17,
    NoMapIcons = 18,
    SeparateEStart = 19,
    NoInstantSuccess = 20,
    NoMinimapPath = 21,
    NoSpeedBar = 22,
    ComplexEManagement = 23,
    NewCloudsRender = 24,
    Reliability = 25,
    GLimits = 26,
    RealisticPilotVulnerability = 27,
    RealisticNavInstruments = 28,
    NoPlayerIcon = 29,
    NoFogOfWarIcons = 30,
    BombFuzes = 31,
    FragileTorps = 32,
    NoEnemyViews = 33,
    NoFriendlyViews = 34,
    NoSeaUnitViews = 35,
    NoAircraftViews = 36,
    NoOwnPlayerViews = 37,
    RealisticRocketSpread = 38,
    SharedKills = 39,
    SharedKillsHistorical = 40,
    NoGroundPadlock = 41,
    RealisticBombsights = 42,
    Use24bitSkins = 43,
}

use Flag::*;

/// The original's `DifficultySettings` field names, in bit order (`set(long)`), for class code
/// that reads `World.cur().diffCur.<field>`.
const JAVA_NAMES: [&str; 44] = [
    "Wind_N_Turbulence",
    "Flutter_Effect",
    "Stalls_N_Spins",
    "Blackouts_N_Redouts",
    "Engine_Overheat",
    "Torque_N_Gyro_Effects",
    "Realistic_Landings",
    "Takeoff_N_Landing",
    "Cockpit_Always_On",
    "No_Outside_Views",
    "Head_Shake",
    "No_Icons",
    "Realistic_Gunnery",
    "Limited_Ammo",
    "Limited_Fuel",
    "Vulnerability",
    "No_Padlock",
    "Clouds",
    "No_Map_Icons",
    "SeparateEStart",
    "NoInstantSuccess",
    "NoMinimapPath",
    "NoSpeedBar",
    "ComplexEManagement",
    "NewCloudsRender",
    "Reliability",
    "G_Limits",
    "RealisticPilotVulnerability",
    "RealisticNavigationInstruments",
    "No_Player_Icon",
    "No_Fog_Of_War_Icons",
    "BombFuzes",
    "FragileTorps",
    "NoEnemyViews",
    "NoFriendlyViews",
    "NoSeaUnitViews",
    "NoAircraftViews",
    "NoOwnPlayerViews",
    "RealisticRocketSpread",
    "SharedKills",
    "SharedKillsHistorical",
    "No_GroundPadlock",
    "RealisticBombSights",
    "Use24bitSkins",
];

/// The flight's difficulty (`World.cur().diffCur`), set when the flight starts.
pub static WORLD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A `diffCur` field of the flight's difficulty by its Java name; `None` for other names.
pub fn world_field(name: &str) -> Option<bool> {
    let bit = JAVA_NAMES.iter().position(|n| *n == name)?;
    Some(WORLD.load(std::sync::atomic::Ordering::Relaxed) >> bit & 1 != 0)
}

const EASY: &[Flag] = &[Vulnerability, Clouds, NewCloudsRender, NoFogOfWarIcons];

const NORMAL: &[Flag] = &[
    WindTurbulence,
    Flutter,
    StallsSpins,
    Blackouts,
    EngineOverheat,
    TorqueGyro,
    RealisticLandings,
    TakeoffLanding,
    HeadShake,
    NoIcons,
    RealisticGunnery,
    LimitedAmmo,
    LimitedFuel,
    Vulnerability,
    Clouds,
    NoMapIcons,
    NoInstantSuccess,
    ComplexEManagement,
    NewCloudsRender,
    Reliability,
    GLimits,
    RealisticPilotVulnerability,
    BombFuzes,
    FragileTorps,
    RealisticBombsights,
];

/// What the menus' flights fly with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difficulty(pub u64);

impl Default for Difficulty {
    /// OpenIL2: Normal (the original starts a new pilot at 0, every flag off).
    fn default() -> Self {
        Self::normal()
    }
}

impl Difficulty {
    fn of(flags: &[Flag]) -> Self {
        Difficulty(flags.iter().fold(0, |m, &f| m | 1 << f as u8))
    }

    pub fn easy() -> Self {
        Self::of(EASY)
    }

    pub fn normal() -> Self {
        Self::of(NORMAL)
    }

    /// Every flag but the 24-bit skins.
    pub fn realistic() -> Self {
        Difficulty((1 << Use24bitSkins as u8) - 1)
    }

    pub fn has(self, f: Flag) -> bool {
        self.0 >> f as u8 & 1 != 0
    }

    pub fn set(&mut self, f: Flag, on: bool) {
        if on {
            self.0 |= 1 << f as u8;
        } else {
            self.0 &= !(1 << f as u8);
        }
        // "No outside views" takes every outside view away; shared kills keep their
        // historical variant only while they are on (`GUIDifficulty`).
        if self.has(NoOutsideViews) {
            for v in [
                NoOwnPlayerViews,
                NoEnemyViews,
                NoFriendlyViews,
                NoSeaUnitViews,
                NoAircraftViews,
            ] {
                self.0 |= 1 << v as u8;
            }
        }
        if !self.has(SharedKills) {
            self.0 &= !(1 << SharedKillsHistorical as u8);
        }
    }

    /// Whether a flag can be changed: the view flags only while outside views are allowed,
    /// the historical shared kills only with shared kills on.
    pub fn editable(self, f: Flag) -> bool {
        match f {
            NoOwnPlayerViews | NoEnemyViews | NoFriendlyViews | NoSeaUnitViews
            | NoAircraftViews => !self.has(NoOutsideViews),
            SharedKillsHistorical => self.has(SharedKills),
            _ => true,
        }
    }

    /// The single-player value kept in the data directory (`difficulty.ini`, `[difficulty]
    /// single`), or the default.
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join("difficulty.ini"))
            .ok()
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.trim().strip_prefix("single"))
                    .and_then(|v| v.trim().trim_start_matches('=').trim().parse().ok())
            })
            .map(Difficulty)
            .unwrap_or_default()
    }

    pub fn save(self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join("difficulty.ini"),
            format!("[difficulty]\nsingle {}\n", self.0),
        );
    }
}

/// "Takeoff & Landing" off (`Mission.prepareWingTakeoff`): the player's flight starts in the
/// air where its take-off waypoint was, at the next waypoint's height and speed (1000 m and
/// 300 km/h when that is a landing or there is none); its other take-off waypoints are dropped.
pub fn air_start(m: &mut il2_formats::mission::Mission) {
    let Some(player) = m.player_wing.clone() else {
        return;
    };
    let Some(w) = m.wings.iter_mut().find(|w| w.name == player) else {
        return;
    };
    let Some(first) = w.waypoints.first().cloned() else {
        return;
    };
    if first.kind != "TAKEOFF" {
        return;
    }
    let rest: Vec<_> = w.waypoints[1..]
        .iter()
        .filter(|p| p.kind != "TAKEOFF")
        .cloned()
        .collect();
    let (z, speed) = match rest.first() {
        Some(n) if n.kind != "LANDING" => (n.z, n.speed),
        _ => (1000.0, 300.0),
    };
    let mut start = first;
    start.kind = "NORMFLY".into();
    start.z = z;
    start.speed = speed;
    w.waypoints = std::iter::once(start).chain(rest).collect();
}

/// The screen's pages and their switches, top to bottom (`GUIDifficulty`), with the
/// `i18n/gui` keys of their labels.
pub const PAGES: [(&str, &str, &[(Flag, &str)]); 5] = [
    (
        "diff.FlightModels",
        "Flight Model",
        &[
            (SeparateEStart, "diff.SeparateEStart"),
            (ComplexEManagement, "diff.ComplexEManagement"),
            (EngineOverheat, "diff.Engine"),
            (TorqueGyro, "diff.Torque"),
            (Flutter, "diff.Flutter"),
            (StallsSpins, "diff.Stalls"),
            (Blackouts, "diff.Blackouts"),
            (GLimits, "diff.G_Limits"),
            (Reliability, "diff.Reliability"),
        ],
    ),
    (
        "diff.Weapons",
        "Weapons",
        &[
            (RealisticGunnery, "diff.RealisticGun"),
            (LimitedAmmo, "diff.LimitedAmmo"),
            (LimitedFuel, "diff.LimitedFuel"),
            (BombFuzes, "diff.BombFuzes"),
            (FragileTorps, "diff.FragileTorps"),
            (RealisticRocketSpread, "diff.RocketSpread"),
            (RealisticBombsights, "diff.RealisticBombsights"),
        ],
    ),
    (
        "diff.Views",
        "Views",
        &[
            (NoOutsideViews, "diff.NoOutside"),
            (NoOwnPlayerViews, "diff.NoOwnViews"),
            (NoEnemyViews, "diff.NoEnemyViews"),
            (NoFriendlyViews, "diff.NoFriendlyViews"),
            (NoAircraftViews, "diff.NoAircraftViews"),
            (NoSeaUnitViews, "diff.NoSeaUnitViews"),
            (CockpitAlwaysOn, "diff.Cockpit"),
            (NoSpeedBar, "diff.NoSpeedBar"),
            (NoPadlock, "diff.NoPadlock"),
            (NoGroundPadlock, "diff.NoGroundPadlock"),
        ],
    ),
    (
        "diff.Icons",
        "Icons",
        &[
            (NoMapIcons, "diff.NoMapIcons"),
            (NoPlayerIcon, "diff.NoPlayerIcon"),
            (NoFogOfWarIcons, "diff.NoFogOfWarIcons"),
            (NoMinimapPath, "diff.NoMinimapPath"),
            (NoIcons, "diff.NoIcons"),
        ],
    ),
    (
        "diff.Misc",
        "Misc",
        &[
            (Vulnerability, "diff.Vulnerability"),
            (
                RealisticPilotVulnerability,
                "diff.RealisticPilotVulnerability",
            ),
            (NoInstantSuccess, "diff.NoInstantSuccess"),
            (TakeoffLanding, "diff.Takeoff"),
            (RealisticLandings, "diff.RealisticLand"),
            (RealisticNavInstruments, "diff.RealisticNavInstr"),
            (SharedKills, "diff.SharedKills"),
            (SharedKillsHistorical, "diff.SharedKillsHistorical"),
            (HeadShake, "diff.Head"),
            (WindTurbulence, "diff.Wind"),
            (Clouds, "diff.Clouds"),
            // Drawn in the left column, under the page buttons.
            (Use24bitSkins, "diff.Use24bitSkins"),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_off_becomes_air_start() {
        let text = b"[MAIN]\n  MAP x/load.ini\n  player r0100\n[Wing]\n  r0100\n[r0100]\n  Planes 1\n  Class air.YAK_1\n[r0100_Way]\n  TAKEOFF 100.00 200.00 0 0 &0\n  NORMFLY 5000.00 200.00 1500.00 350.00 &0\n  LANDING 100.00 200.00 0 0 &0\n";
        let mut m = il2_formats::mission::Mission::parse(text);
        air_start(&mut m);
        let w = &m.wings[0].waypoints;
        assert_eq!(w.len(), 3);
        assert_eq!(
            (w[0].kind.as_str(), w[0].x, w[0].z, w[0].speed),
            ("NORMFLY", 100.0, 1500.0, 350.0)
        );
    }

    #[test]
    fn presets_and_rules() {
        assert_eq!(Difficulty::realistic().0, (1 << 43) - 1);
        assert!(Difficulty::easy().has(Vulnerability));
        assert!(!Difficulty::easy().has(LimitedAmmo));
        let n = Difficulty::normal();
        assert!(n.has(StallsSpins) && !n.has(NoOutsideViews) && !n.has(NoSpeedBar));
        let mut d = Difficulty(0);
        d.set(NoOutsideViews, true);
        assert!(d.has(NoEnemyViews) && !d.editable(NoEnemyViews));
        d.set(SharedKills, true);
        d.set(SharedKillsHistorical, true);
        d.set(SharedKills, false);
        assert!(!d.has(SharedKillsHistorical));
        // Every flag is on exactly one page.
        let mut seen = 0u64;
        for (_, _, flags) in PAGES {
            for (f, _) in flags {
                assert_eq!(seen >> *f as u8 & 1, 0);
                seen |= 1 << *f as u8;
            }
        }
        assert_eq!(seen | 1 << NewCloudsRender as u8, (1 << 44) - 1);
    }
}
