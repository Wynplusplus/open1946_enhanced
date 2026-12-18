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
    pub icon: String,
    pub id: String,
    pub kind: Kind,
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
pub fn for_army(m: &Mission, technics: &SectFile, ids: &[String], army: u8) -> Vec<Beacon> {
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
        out.push(Beacon {
            x: s.x,
            y: s.y,
            heading: (90.0 + s.yaw).rem_euclid(360.0),
            icon,
            id,
            kind,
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
