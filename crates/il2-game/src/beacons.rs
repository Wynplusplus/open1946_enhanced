//! Radio beacons on the map pad (docs/behavior/map-pad.md "Radio beacons"): the mission's
//! `vehicles.radios.Beacon$…` objects a side can tune to, with their identifiers.

use il2_formats::mission::Mission;
use il2_formats::SectFile;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A radio beacon (also the rotating YG beacon): icon and identifier.
    Beacon,
    /// A broadcasting station (`TypeHasRadioStation`): icon only; on both sides' lists.
    Station,
    /// A Lorenz blind-landing beacon: turned to its course, identifier, and course and height
    /// while zoomed in.
    Lorenz,
}

#[derive(Clone, Debug)]
pub struct Beacon {
    pub x: f64,
    pub y: f64,
    /// Compass heading the object faces, degrees.
    pub heading: f64,
    /// The same as the engine's yaw: counter-clockwise from east, degrees.
    pub yaw: f64,
    pub icon: String,
    pub id: String,
    pub kind: Kind,
    /// A rotating YG beacon (`TypeHasYGBeacon`).
    pub yg: bool,
    /// A Lorenz beacon with the AAF instrument approach system (`TypeHasAAFIAS`).
    pub aafias: bool,
    /// A station's name (`getStationID`).
    pub station: Option<String>,
    /// A Lorenz beacon's marker distances (`technics.ini` `InnerMarkerDist`, `OuterMarkerDist`), m.
    pub inner: f64,
    pub outer: f64,
}

/// A broadcasting station's name: the string its class's `getStationID` returns.
pub fn station_name(classes: &il2_data::Classes, name: &str) -> Option<String> {
    let c = classes.load_class(&format!(
        "com.maddox.il2.objects.vehicles.radios.Beacon${name}"
    ))?;
    let m = c.method("getStationID", "()Ljava/lang/String;")?;
    // The method is `ldc "<name>"; areturn`.
    let idx = match m.code.first()? {
        0x12 => *m.code.get(1)? as u16,
        0x13 => u16::from_be_bytes([*m.code.get(1)?, *m.code.get(2)?]),
        _ => return None,
    };
    match c.consts.get(idx as usize)? {
        il2_data::classfile::Const::Str(u) => c.utf8(*u).map(str::to_owned),
        _ => None,
    }
}

/// The other side's decoy beacons (`Mission.getMeacons`): the `Meacon`s of the side that is not
/// `army`, in mission order, at most 32.
pub fn decoys(m: &Mission, army: u8) -> Vec<glam::DVec2> {
    m.stationary
        .iter()
        .filter(|s| {
            s.class == "vehicles.radios.Beacon$Meacon" && s.flag != army as i32 && s.flag > 0
        })
        .take(32)
        .map(|s| glam::DVec2::new(s.x, s.y))
        .collect()
}

/// The beacons' identifiers by list position, read from the installed `Beacon` class's static
/// table (positions past its end read `XY`, `Beacon.getBeaconID`).
pub fn ids(classes: &il2_data::Classes) -> Vec<String> {
    classes
        .load_class("com.maddox.il2.objects.vehicles.radios.Beacon")
        .map(|c| c.static_string_arrays())
        .and_then(|a| {
            a.into_values()
                .filter(|v| v.len() > 1 && v.iter().all(|s| s.len() == 2))
                .max_by_key(|v| v.len())
        })
        .unwrap_or_default()
}

/// The kind of a radio class (`Beacon$<name>`), or `None` when it is no beacon (`Meacon`, a
/// decoy, and other objects).
fn kind_of(name: &str) -> Option<Kind> {
    match name {
        "RadioBeacon" | "RadioBeaconLowVis" | "YGBeacon" => Some(Kind::Beacon),
        n if n.starts_with("LorenzBLBeacon") => Some(Kind::Lorenz),
        n if n.starts_with("Radio_") || n.ends_with("_Rundfunk") || n == "Magyar_Radio" => {
            Some(Kind::Station)
        }
        _ => None,
    }
}

/// The beacons side `army` can use (`Mission.populateBeacons`): its own and every broadcasting
/// station, in mission order, at most 32; each named by its position in that list.
pub fn for_army(
    m: &Mission,
    technics: &SectFile,
    ids: &[String],
    army: u8,
    classes: Option<&il2_data::Classes>,
) -> Vec<Beacon> {
    let mut out = Vec::new();
    for s in &m.stationary {
        let Some(name) = s.class.strip_prefix("vehicles.radios.Beacon$") else {
            continue;
        };
        let Some(kind) = kind_of(name) else { continue };
        if !(kind == Kind::Station || s.flag == army as i32) || out.len() >= 32 {
            continue;
        }
        let icon = technics
            .section_ci(name)
            .and_then(|sec| {
                sec.entries
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("Icon"))
            })
            .map(|(_, v)| v.trim().to_owned())
            .unwrap_or_else(|| "beacon".into());
        let id = ids.get(out.len()).cloned().unwrap_or_else(|| "XY".into());
        let num = |k: &str, d: f64| {
            technics
                .section_ci(name)
                .and_then(|sec| sec.entries.iter().find(|(e, _)| e.eq_ignore_ascii_case(k)))
                .and_then(|(_, v)| v.trim().parse::<f64>().ok())
                .unwrap_or(d)
        };
        let heading = (90.0 + s.yaw).rem_euclid(360.0);
        out.push(Beacon {
            x: s.x,
            y: s.y,
            heading,
            yaw: (90.0 - heading).rem_euclid(360.0),
            icon,
            id,
            kind,
            yg: name == "YGBeacon",
            aafias: name == "LorenzBLBeacon_AAIAS",
            station: (kind == Kind::Station)
                .then(|| classes.and_then(|c| station_name(c, name)))
                .flatten(),
            inner: num("InnerMarkerDist", 0.0).clamp(1.0, 3000.0),
            outer: num("OuterMarkerDist", 0.0).clamp(3000.0, 30000.0),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_of("RadioBeacon"), Some(Kind::Beacon));
        assert_eq!(kind_of("LorenzBLBeacon_AAIAS"), Some(Kind::Lorenz));
        assert_eq!(kind_of("Radio_Moscow"), Some(Kind::Station));
        assert_eq!(kind_of("Grossdeutscher_Rundfunk"), Some(Kind::Station));
        assert_eq!(kind_of("Meacon"), None);
    }

    /// The identifiers come out of the installed class.
    #[test]
    fn ids_from_install() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let vfs = il2_vfs::Vfs::open_install(&root).unwrap();
        let fms = il2_data::FlightModels::open(&vfs).unwrap();
        let classes = il2_data::Classes::new(&vfs, &fms.keys);
        let ids = ids(&classes);
        assert_eq!(ids.len(), 32);
        assert!(ids
            .iter()
            .all(|s| s.chars().all(|c| c.is_ascii_uppercase())));
    }
}
