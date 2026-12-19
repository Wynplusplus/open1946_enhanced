//! National markings and unit numbers: regiments (`PaintSchemes/regiments.ini` and the
//! per-regiment files) and the aircraft classes' paint schemes, run from the install
//! (`docs/behavior/markings.md`).

use crate::anim::{self, Host, HostVal, ShotState};
use crate::Classes;
use il2_vfs::Vfs;

/// A regiment as the runtime's `Regiment` loads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Regiment {
    pub name: String,
    /// 1 red, 2 blue, 0 none.
    pub army: u8,
    /// Two-letter country (`us`, `ja`, `de`, …), after the branch map.
    pub country: String,
    /// The branch as written (`un` US Navy, `in` Japanese Navy, …; else the country).
    pub branch: String,
    pub id: String,
    pub gruppe: i32,
    /// `fileNameTga()`: the regiment emblem, relative to `PaintSchemes/Cache/`.
    pub file_tga: String,
}

/// Reads a `key = value` properties file.
fn properties(d: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(d)
        .lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.starts_with('#') || l.starts_with(';') {
                return None;
            }
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_owned(), v.trim().to_owned()))
        })
        .collect()
}

impl Regiment {
    /// Loads regiment `name` (looked up in the `[Red]`, `[Blue]` and `[NoNe]` lists).
    pub fn load(vfs: &Vfs, name: &str) -> Option<Regiment> {
        let ini = il2_formats::SectFile::parse(&vfs.read("PaintSchemes/regiments.ini").ok()?);
        Self::load_in(vfs, &ini, name)
    }

    /// The regiments of side `army` (1 red, 2 blue), in the list's order (`Regiment.getAll`).
    pub fn all(vfs: &Vfs, army: u8) -> Vec<Regiment> {
        let Some(ini) = vfs
            .read("PaintSchemes/regiments.ini")
            .ok()
            .map(|d| il2_formats::SectFile::parse(&d))
        else {
            return Vec::new();
        };
        let sect = if army == 1 { "Red" } else { "Blue" };
        let names: Vec<String> = ini
            .section_ci(sect)
            .map(|s| s.entries.iter().map(|(k, _)| k.trim().to_owned()).collect())
            .unwrap_or_default();
        names
            .iter()
            .filter(|n| !n.is_empty())
            .filter_map(|n| Self::load_in(vfs, &ini, n))
            .filter(|r| r.army == army)
            .collect()
    }

    fn load_in(vfs: &Vfs, ini: &il2_formats::SectFile, name: &str) -> Option<Regiment> {
        let branch_map: Vec<(String, String)> = ini
            .section_ci("branch")
            .map(|s| {
                s.entries
                    .iter()
                    .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_ascii_lowercase()))
                    .collect()
            })
            .unwrap_or_default();
        let (army, dir) =
            [(1u8, "Red"), (2, "Blue"), (0, "NoNe")]
                .into_iter()
                .find(|(_, sect)| {
                    ini.section_ci(sect).is_some_and(|s| {
                        s.entries
                            .iter()
                            .any(|(k, _)| k.trim().eq_ignore_ascii_case(name))
                    })
                })?;
        let short = if army == 0 {
            name.to_owned()
        } else {
            format!("{dir}/{name}")
        };
        let props = properties(&vfs.read(&format!("PaintSchemes/{short}")).ok()?);
        let get = |k: &str| {
            props
                .iter()
                .find(|(p, _)| p.eq_ignore_ascii_case(k))
                .map(|(_, v)| v.clone())
        };
        let branch = get("country")?.to_ascii_lowercase();
        let country = branch_map
            .iter()
            .find(|(b, _)| *b == branch)
            .map_or(branch.clone(), |(_, c)| c.clone());
        Some(Regiment {
            name: name.to_owned(),
            army,
            country,
            branch,
            id: get("id").unwrap_or_else(|| "__".into()),
            gruppe: get("gruppeNumber")
                .and_then(|g| g.parse().ok())
                .unwrap_or(1)
                .clamp(1, 5),
            file_tga: format!("../{short}.tga"),
        })
    }
}

/// One material the scheme replaces (`changeMat`): the mesh material (`Overlay6`, …), the
/// generated material's name, and its one or two decal textures relative to
/// `PaintSchemes/Decals/` (`null.tga` hides the material), with their colour scales.
#[derive(Clone, Debug, PartialEq)]
pub struct MatChange {
    pub material: String,
    pub name: String,
    pub textures: Vec<String>,
    pub colors: Vec<[f32; 3]>,
}

struct PaintHost<'r> {
    regiment: &'r Regiment,
    changes: Vec<MatChange>,
}

impl Host for PaintHost<'_> {
    fn call(
        &mut self,
        recv: &str,
        name: &str,
        args: &[HostVal],
        _shot: &mut ShotState,
    ) -> Option<HostVal> {
        let r = self.regiment;
        match (recv, name) {
            ("this", "changeMat") => {
                // (Class, HierMesh, mat, name, tex, r, g, b)
                // (Class, HierMesh, mat, name, tex0, tex1, r0, g0, b0, r1, g1, b1)
                // (HierMesh, mat, name, tex0, tex1, r0, g0, b0, r1, g1, b1)
                let strs: Vec<&str> = args
                    .iter()
                    .filter_map(|a| match a {
                        HostVal::Str(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .collect();
                let nums: Vec<f32> = args
                    .iter()
                    .filter_map(|a| match a {
                        HostVal::Num(x) => Some(*x as f32),
                        _ => None,
                    })
                    .collect();
                // A leading class literal arrives as a string too: drop it.
                let strs = if strs.len() == 4 || strs.len() == 5 {
                    &strs[strs.len() - (if nums.len() == 3 { 3 } else { 4 })..]
                } else {
                    &strs[..]
                };
                let (material, name) = (strs.first()?, strs.get(1)?);
                let textures: Vec<String> = strs[2..].iter().map(|s| s.to_string()).collect();
                let colors = nums.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
                self.changes.push(MatChange {
                    material: material.to_string(),
                    name: name.to_string(),
                    textures,
                    colors,
                });
                Some(HostVal::Null)
            }
            ("regiment", "country") => Some(HostVal::Str(r.country.clone())),
            ("regiment", "branch") => Some(HostVal::Str(r.branch.clone())),
            ("regiment", "name") => Some(HostVal::Str(r.name.clone())),
            ("regiment", "id") => Some(HostVal::Str(r.id.clone())),
            ("regiment", "fileNameTga") => Some(HostVal::Str(r.file_tga.clone())),
            ("regiment", "gruppeNumber") => Some(HostVal::Num(r.gruppe as f64)),
            ("regiment", "getArmy") => Some(HostVal::Num(r.army as f64)),
            ("World", "cur") => Some(HostVal::Path("World.cur()".into())),
            // The swastika is shown as the runtime's substitute.
            ("World.cur()", "isHakenAllowed") => Some(HostVal::Num(0.0)),
            ("Mission", "cur") => Some(HostVal::Null),
            _ => None,
        }
    }

    fn get(&mut self, _path: &str) -> f64 {
        0.0
    }
}

impl Classes<'_> {
    /// The paint scheme class an aircraft class registers for a country (`PaintScheme_<c>`,
    /// else `PaintScheme`), searched from the class up through its superclasses.
    pub fn paint_scheme_class(&self, class: &str, country: &str) -> Option<String> {
        for short in self.lineage(class) {
            let props = self.class_properties(&format!("com.maddox.il2.objects.air.{short}"));
            for key in [format!("PaintScheme_{country}"), "PaintScheme".to_owned()] {
                if let Some(anim::Value::Obj(c, _)) = props.get(&key) {
                    return Some(c.replace('/', "."));
                }
            }
        }
        None
    }

    /// The aircraft's number as its paint scheme writes it (`typedName`) for plane `index`
    /// (from 0) of wing `wing` in squadron `squadron` of `regiment`.
    pub fn typed_name(
        &self,
        class: &str,
        regiment: &Regiment,
        squadron: i32,
        wing: i32,
        index: i32,
    ) -> Result<String, String> {
        let scheme = self
            .paint_scheme_class(class, &regiment.country)
            .ok_or_else(|| format!("{class}: no paint scheme"))?;
        let pool = self.pool(&scheme);
        let mut host = PaintHost {
            regiment,
            changes: Vec::new(),
        };
        let full = if class.starts_with("com.") {
            class.to_owned()
        } else {
            format!("com.maddox.il2.objects.{class}")
        };
        anim::run_typed_name(&pool, &mut host, &full, squadron, wing, index)
    }

    /// The materials an aircraft's paint scheme replaces for plane `number` (from 1) of wing
    /// `wing` in squadron `squadron` of `regiment`.
    pub fn markings(
        &self,
        class: &str,
        regiment: &Regiment,
        squadron: i32,
        wing: i32,
        number: i32,
    ) -> Result<Vec<MatChange>, String> {
        let scheme = self
            .paint_scheme_class(class, &regiment.country)
            .ok_or_else(|| format!("{class}: no paint scheme"))?;
        let pool = self.pool(&scheme);
        let mut host = PaintHost {
            regiment,
            changes: Vec::new(),
        };
        let full = if class.starts_with("com.") {
            class.to_owned()
        } else {
            format!("com.maddox.il2.objects.{class}")
        };
        anim::run_paint_scheme(&pool, &mut host, &full, squadron, wing, number)?;
        Ok(host.changes)
    }
}

#[cfg(test)]
mod tests {
    /// The install's paint schemes name aircraft as the original's lobby does.
    /// `IL2_ROOT=… cargo test -p il2-data -- --ignored typed_names`
    #[test]
    #[ignore]
    fn typed_names() {
        let vfs = il2_vfs::Vfs::open_install(std::env::var("IL2_ROOT").unwrap()).unwrap();
        let fms = crate::FlightModels::open(&vfs).unwrap();
        let classes = crate::Classes::new(&vfs, &fms.keys);
        let name = |class: &str, reg: &str, s, f, i| {
            let r = super::Regiment::load(&vfs, reg).unwrap();
            classes.typed_name(class, &r, s, f, i).unwrap()
        };
        // 2./JG: the second colour row, plane 10 of the third flight.
        assert_eq!(name("air.BF_109G6", "g01", 1, 2, 1), "Black 10 +  ");
        assert_eq!(name("air.P_51D20NA", "usa01", 0, 1, 2), "07*");
    }
}
