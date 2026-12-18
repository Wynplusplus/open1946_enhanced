//! Custom skins (docs/behavior/arming.md "Skin"): BMP pictures in the install's
//! `PaintSchemes/Skins/<aircraft>/`, chosen per aircraft type on the Arming screen and kept per
//! pilot; the player's aircraft wears the chosen one.

use il2_render::render::Image;
use std::path::{Path, PathBuf};

/// The skin folder of an aircraft (its `air.ini` key, matched ignoring case; `\`, `/` and `?`
/// read as `_`, `GUIAirArming.validateFileName`).
fn folder(root: &Path, air: &str) -> Option<PathBuf> {
    let want: String = air
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | '?') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let base = root.join("PaintSchemes/Skins");
    std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&want))
        .map(|e| e.path())
}

/// The square side of a BMP file, when it is square.
fn bmp_side(d: &[u8]) -> Option<u32> {
    if d.len() < 26 || &d[0..2] != b"BM" {
        return None;
    }
    let w = u32::from_le_bytes(d[18..22].try_into().ok()?);
    let h = i32::from_le_bytes(d[22..26].try_into().ok()?).unsigned_abs();
    (w == h).then_some(w)
}

/// The skins offered for an aircraft: its folder's `.bmp` files 512 or 1024 pixels square
/// (`fillSkins`), sorted by name.
pub fn list(root: &Path, air: &str) -> Vec<String> {
    let Some(dir) = folder(root, air) else {
        return Vec::new();
    };
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.to_ascii_lowercase().ends_with(".bmp") {
                return None;
            }
            let mut head = [0u8; 26];
            use std::io::Read;
            std::fs::File::open(e.path())
                .ok()?
                .read_exact(&mut head)
                .ok()?;
            matches!(bmp_side(&head), Some(512 | 1024)).then_some(name)
        })
        .collect();
    out.sort_by_key(|s| s.to_ascii_lowercase());
    out
}

/// The pilot's chosen skin for an aircraft (`UserCfg.getSkin`), from `skins.ini`.
pub fn chosen(dir: &Path, air: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("skins.ini")).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(air) && !v.trim().is_empty()).then(|| v.trim().to_owned())
    })
}

/// Remembers the chosen skin (`None`: the default).
pub fn choose(dir: &Path, air: &str, skin: Option<&str>) {
    let text = std::fs::read_to_string(dir.join("skins.ini")).unwrap_or_default();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|l| {
            l.split_once('=')
                .is_none_or(|(k, _)| !k.trim().eq_ignore_ascii_case(air))
        })
        .map(str::to_owned)
        .collect();
    if let Some(s) = skin {
        lines.push(format!("{air}={s}"));
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join("skins.ini"), lines.join("\n") + "\n");
}

/// Loads a skin picture.
pub fn load(root: &Path, air: &str, file: &str) -> Option<Image> {
    let p = folder(root, air)?.join(file);
    let img = image::open(p).ok()?.to_rgba8();
    Some(Image {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}

/// The `air.ini` key of aircraft class `class` (`air.…`).
pub fn key_of(vfs: &il2_vfs::Vfs, class: &str) -> Option<String> {
    Some(
        vfs.read("com/maddox/il2/objects/air.ini")
            .map(|d| crate::quick::air_list(&il2_formats::sectfile::SectFile::parse(&d)))
            .ok()?
            .into_iter()
            .find(|a| a.class.eq_ignore_ascii_case(class))?
            .key,
    )
}

/// The player's skin for aircraft class `class` (`air.…`), when one is chosen and loads.
pub fn for_class(vfs: &il2_vfs::Vfs, class: &str) -> Option<Image> {
    let key = key_of(vfs, class)?;
    let dir = crate::pilots::pilot_dir();
    let file = chosen(&dir, &key);
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!("skin for {key} in {}: {file:?}", dir.display());
    }
    let file = file?;
    let img = load(vfs.root(), &key, &file);
    if img.is_none() {
        eprintln!("warning: skin {key}/{file} did not load");
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_choice() {
        let dir = std::env::temp_dir().join(format!("il2skins{}", std::process::id()));
        choose(&dir, "La-5", Some("a.bmp"));
        choose(&dir, "Bf-109G-6", Some("b.bmp"));
        choose(&dir, "la-5", Some("c.bmp"));
        assert_eq!(chosen(&dir, "La-5").as_deref(), Some("c.bmp"));
        choose(&dir, "La-5", None);
        assert_eq!(chosen(&dir, "La-5"), None);
        assert_eq!(chosen(&dir, "Bf-109G-6").as_deref(), Some("b.bmp"));
        let _ = std::fs::remove_dir_all(dir);
        let mut h = [0u8; 26];
        h[0..2].copy_from_slice(b"BM");
        h[18..22].copy_from_slice(&1024u32.to_le_bytes());
        h[22..26].copy_from_slice(&(-1024i32).to_le_bytes());
        assert_eq!(bmp_side(&h), Some(1024));
    }
}
