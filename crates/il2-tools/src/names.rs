//! Recovers archive path names. Archives store only path hashes, so names are found by
//! scanning file contents for path-like tokens, resolving them against known directories, and
//! confirming candidates by hash.

use il2_sfs::path_hash;
use il2_vfs::Vfs;
use std::collections::{HashMap, HashSet};

/// Files larger than this are not scanned for tokens (terrain rasters, sounds).
const MAX_SCAN: u32 = 4 << 20;

/// Extensions tried for bare names (e.g. `Mesh CF_D0` refers to `CF_D0.msh`).
const EXTENSIONS: &[&str] = &[
    "msh",
    "mat",
    "tga",
    "tgb",
    "bmp",
    "him",
    "sim",
    "ini",
    "txt",
    "wav",
    "ogg",
    "prs",
    "eff",
    "properties",
];

/// Files every install has, where the crawl starts besides `.rc`.
const ROOTS: &[&str] = &[
    "maps/all.ini",
    "com/maddox/il2/objects/air.ini",
    "com/maddox/il2/objects/static.ini",
    "com/maddox/il2/objects/chief.ini",
    "com/maddox/il2/objects/ships.ini",
    "com/maddox/il2/objects/technics.ini",
    "i18n/gui.properties",
    "i18n/plane.properties",
    "i18n/regInfo.properties",
    "paintschemes/regiments.ini",
    "conf.ini",
    "users/all.ini",
    "gui/game/buttons.tga",
];

/// Regiment files (`docs/formats/vfs.md`, "Recovering names"): every regiment listed in a
/// side's section of `PaintSchemes/regiments.ini` (`None`, `Red`, `Blue`, with `[NoNe]` for
/// `None`) lives at `PaintSchemes/<side>/<name>`, with its emblem `<name>.tga` beside it.
pub fn regiment_seeds(vfs: &Vfs) -> Vec<String> {
    let Ok(d) = vfs.read("PaintSchemes/regiments.ini") else {
        return Vec::new();
    };
    let text: String = d.iter().map(|&b| b as char).collect();
    let mut side: Option<&str> = None;
    let mut out = Vec::new();
    for l in text.lines() {
        let l = l.trim();
        if let Some(sect) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            side = match sect {
                "NoNe" => Some("None"),
                "Red" => Some("Red"),
                "Blue" => Some("Blue"),
                _ => None,
            };
            continue;
        }
        let (Some(sd), Some(name)) = (side, l.split_whitespace().next()) else {
            continue;
        };
        if name.starts_with(';') || name.starts_with("//") {
            continue;
        }
        out.push(format!("PaintSchemes/{sd}/{name}"));
        out.push(format!("PaintSchemes/{sd}/{name}.tga"));
        out.push(format!("PaintSchemes/{name}.tga"));
    }
    out
}

/// Starting points from the game's classes: each class reachable from the object lists and
/// the game's main classes is named (`cod/<n>`), and its string constants are tried as paths.
pub fn class_seeds(vfs: &Vfs) -> Vec<String> {
    let Ok(fm) = il2_data::FlightModels::open(vfs) else {
        return Vec::new();
    };
    let classes = il2_data::Classes::new(vfs, &fm.keys);
    let mut queue: Vec<String> = [
        "com.maddox.il2.game.Main",
        "com.maddox.il2.game.Main3D",
        "com.maddox.il2.game.GameWin3D",
        "com.maddox.il2.gui.GUI",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // Class names in the object lists (`air.BF_109G6`, `vehicles.artillery.Artillery$Flak`).
    for ini in &ROOTS[1..6] {
        if let Ok(d) = vfs.read(ini) {
            for t in tokens(&d) {
                if class_like(&t) {
                    queue.push(format!("com.maddox.il2.objects.{t}"));
                }
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    // Identifiers seen in the classes, and the packages of the classes found: classes the game
    // names at run time (`"Cockpit" + name`) are tried in every package found, by archive hash
    // before decrypting.
    let mut idents: HashSet<String> = HashSet::new();
    let mut packages: HashSet<String> = HashSet::new();
    let mut tried_cross = 0usize;
    loop {
        while let Some(name) = queue.pop() {
            if !seen.insert(name.clone()) {
                continue;
            }
            let Some(c) = classes.load_class(&name) else {
                continue;
            };
            if let Some((pkg, _)) = name.rsplit_once('.') {
                packages.insert(pkg.to_owned());
            }
            out.push(il2_data::Classes::class_path(&name));
            queue.extend(c.referenced_classes());
            for st in c.strings() {
                if st.starts_with("com.maddox.") {
                    queue.push(st.to_owned());
                } else if class_like(st) {
                    queue.push(format!("com.maddox.il2.objects.{st}"));
                }
                if st.contains('/') || (has_extension(st) && !class_like(st)) {
                    out.extend(tokens(st.as_bytes()));
                }
                if st.len() > 1
                    && st.len() < 64
                    && st.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                    && st
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
                {
                    idents.insert(st.to_owned());
                }
            }
        }
        // Package × identifier, for the identifiers not tried yet.
        let list: Vec<String> = idents.iter().cloned().collect();
        let pk: Vec<String> = packages.iter().cloned().collect();
        if tried_cross == list.len() + pk.len() {
            break;
        }
        tried_cross = list.len() + pk.len();
        for p in &pk {
            for id in &list {
                let n = format!("{p}.{id}");
                if !seen.contains(&n)
                    && vfs
                        .lookup_hash(il2_sfs::path_hash(&il2_data::Classes::class_path(&n)))
                        .is_some()
                {
                    queue.push(n);
                }
            }
        }
        if queue.is_empty() {
            break;
        }
    }
    out
}

/// Suffixes of language, season and online variants (`_ru`, `_winter`, …).
/// The skin prefix of a camouflage folder in `path` (lower case): `…/fi_summer/…` → `fi_`.
fn skin_prefix(path: &str) -> Option<String> {
    let mut parts = path.split('/').rev();
    parts.next()?;
    let dir = parts.next()?;
    SEASONS.iter().find_map(|s| {
        dir.strip_suffix(s)
            .filter(|p| !p.is_empty() && p.ends_with('_'))
            .map(str::to_owned)
    })
}

const VARIANTS: &[&str] = &[
    "ru", "de", "fr", "cs", "pl", "hu", "ja", "jp", "it", "es", "en", "us", "uk", "fi", "ro", "sk",
    "online", "winter", "summer", "autumn", "desert", "w", "s", "a", "d",
];

pub struct Names {
    pub found: HashMap<u64, String>,
}

fn is_path_char(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'_' | b'-'
                | b'.'
                | b'/'
                | b'\\'
                | b'$'
                | b'+'
                | b'#'
                | b'!'
                | b'~'
                | b'('
                | b')'
                | b'&'
                | b'\''
        )
}

/// Path-like tokens in arbitrary (text or binary) data, with `/` separators.
fn tokens(data: &[u8]) -> impl Iterator<Item = String> + '_ {
    data.split(|&b| !is_path_char(b)).filter_map(|t| {
        if t.len() < 2 || t.len() > 200 {
            return None;
        }
        let s = String::from_utf8_lossy(t).replace('\\', "/");
        Some(s.trim_matches(['/']).trim_end_matches('.').to_owned()).filter(|s| s.len() >= 2)
    })
}

/// Joins `rel` onto directory `dir` (which ends in `/` or is empty), resolving `.` and `..`.
fn join(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn parent_dirs(path: &str) -> impl Iterator<Item = &str> {
    path.char_indices()
        .filter(|&(_, c)| c == '/')
        .map(move |(i, _)| &path[..=i])
}

/// A dotted class name relative to `com.maddox.il2.objects` (`air.BF_109G6`,
/// `vehicles.artillery.Artillery$Flak`): identifiers only, not ending in a file extension.
fn class_like(t: &str) -> bool {
    let parts: Vec<&str> = t.split('.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| {
            p.chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
        })
        && !EXTENSIONS
            .iter()
            .chain(&["class", "dat", "sfs", "exe", "dll", "him", "msh"])
            .any(|e| parts.last().is_some_and(|l| l.eq_ignore_ascii_case(e)))
}

fn has_extension(t: &str) -> bool {
    t.rsplit('/').next().is_some_and(|n| n.contains('.'))
}

struct Crawl<'a> {
    total: HashSet<u64>,
    found: HashMap<u64, String>,
    dirs: Vec<String>,
    dir_set: HashSet<String>,
    queue: Vec<String>,
    vfs: &'a Vfs,
    /// Model directories (holding a `hier.him`) and skin prefixes seen (`fi_`, `41_`, …).
    model_dirs: Vec<String>,
    skin_prefixes: Vec<String>,
}

/// The camouflage folders an aircraft model may hold (`<prefix><season>/skin1o.tga`).
const SEASONS: &[&str] = &["summer", "winter", "desert", "pacific", "eto", "mto", "cbi"];

impl Crawl<'_> {
    fn try_add(&mut self, cand: &str) -> bool {
        let h = path_hash(cand);
        if !self.total.contains(&h) || self.found.contains_key(&h) {
            return false;
        }
        for d in parent_dirs(cand) {
            if self.dir_set.insert(d.to_owned()) {
                self.dirs.push(d.to_owned());
            }
        }
        // Archive directory entries are hashed without the trailing separator.
        if let Some(loc) = self.vfs.lookup_hash(h) {
            if loc.entry.is_dir() {
                let d = format!("{cand}/");
                if self.dir_set.insert(d.clone()) {
                    self.dirs.push(d);
                }
            }
        }
        self.found.insert(h, cand.to_owned());
        self.queue.push(cand.to_owned());
        // Aircraft skins: `<model dir>/<prefix><season>/skin1o.tga` (`docs/formats/vfs.md`).
        let lower = cand.to_ascii_lowercase();
        if let Some(dir) = lower
            .ends_with("/hier.him")
            .then(|| cand[..cand.len() - "hier.him".len()].to_owned())
        {
            self.model_dirs.push(dir.clone());
            let prefixes: Vec<String> = std::iter::once(String::new())
                .chain(self.skin_prefixes.iter().cloned())
                .collect();
            for pre in prefixes {
                self.try_skins(&dir, &pre);
            }
        }
        if let Some(pre) = skin_prefix(&lower) {
            if !self.skin_prefixes.contains(&pre) {
                self.skin_prefixes.push(pre.clone());
                for dir in self.model_dirs.clone() {
                    self.try_skins(&dir, &pre);
                }
            }
        }
        // Language and season variants of a file found (`gui.properties` → `gui_ru.properties`).
        if let Some((stem, ext)) = cand.rsplit_once('.').filter(|(s, _)| !s.ends_with('/')) {
            for v in VARIANTS {
                self.try_add(&format!("{stem}_{v}.{ext}"));
            }
        }
        true
    }

    fn try_skins(&mut self, dir: &str, prefix: &str) {
        for season in SEASONS {
            for skin in ["skin1o", "skin1p", "skin1q"] {
                self.try_add(&format!("{dir}{prefix}{season}/{skin}.tga"));
            }
        }
    }

    fn try_with_extensions(&mut self, cand: &str) {
        if has_extension(cand) {
            self.try_add(cand);
        } else {
            for e in EXTENSIONS {
                self.try_add(&format!("{cand}.{e}"));
            }
            self.try_add(cand);
        }
    }
}

impl Names {
    pub fn recover(vfs: &Vfs, seeds: &[String]) -> Self {
        let mut c = Crawl {
            total: vfs.entries().map(|(h, _)| h).collect(),
            found: HashMap::new(),
            dirs: Vec::new(),
            dir_set: HashSet::new(),
            queue: Vec::new(),
            vfs,
            model_dirs: Vec::new(),
            skin_prefixes: Vec::new(),
        };
        for s in std::iter::once(".rc".to_owned())
            .chain(ROOTS.iter().map(|s| s.to_string()))
            .chain(seeds.iter().cloned())
        {
            let s = s.replace('\\', "/");
            c.try_add(&s);
        }
        // File-name tokens (with extension) seen anywhere, for the global pass.
        let mut names: Vec<String> = Vec::new();
        let mut name_set: HashSet<String> = HashSet::new();
        let (mut dirs_done, mut names_done) = (0usize, 0usize);
        let mut scanned_unnamed = false;
        loop {
            while let Some(path) = c.queue.pop() {
                let Some(loc) = vfs.lookup_hash(path_hash(&path)).copied() else {
                    continue;
                };
                if loc.entry.is_dir() || loc.entry.size > MAX_SCAN {
                    continue;
                }
                let Ok(data) = vfs.read_location(&loc) else {
                    continue;
                };
                // Map files name their textures relative to the maps' shared `_Tex` folder, sound
                // presets their samples relative to `samples/`.
                let lower = path.to_ascii_lowercase();
                let shared = if lower.starts_with("maps/") {
                    Some("maps/_Tex/".to_owned())
                } else if lower.starts_with("presets/") {
                    Some("samples/".to_owned())
                } else {
                    None
                };
                let local: Vec<String> = std::iter::once(String::new())
                    .chain(shared)
                    .chain(parent_dirs(&path).map(str::to_owned))
                    .collect();
                let toks: HashSet<String> = tokens(&data).collect();
                for t in toks {
                    // Bare words are only tried next to the referencing file.
                    let dirs = if has_extension(&t) || t.contains('/') {
                        &local[..]
                    } else {
                        &local[local.len() - 1..]
                    };
                    for d in dirs {
                        if let Some(cand) = join(d, &t) {
                            c.try_with_extensions(&cand);
                        }
                    }
                    if let Some(n) = t.rsplit('/').next().filter(|n| n.contains('.')) {
                        if name_set.insert(n.to_owned()) {
                            names.push(n.to_owned());
                        }
                    }
                }
            }
            // Global pass, incremental: new dirs x all names, then old dirs x new names.
            let before = c.found.len();
            let (nd, nn) = (c.dirs.len(), names.len());
            for di in 0..nd {
                let from = if di < dirs_done { names_done } else { 0 };
                for name in &names[from..nn] {
                    let cand = format!("{}{}", c.dirs[di], name);
                    c.try_add(&cand);
                }
            }
            dirs_done = nd;
            names_done = nn;
            eprintln!(
                "names: {} of {} entries named, {} dirs, {} file names",
                c.found.len(),
                c.total.len(),
                c.dirs.len(),
                names.len()
            );
            if c.found.len() == before && c.queue.is_empty() && c.dirs.len() == dirs_done {
                // Last resort, once: unnamed text files name their neighbours as `../X/f`. The
                // file's own folder is unknown, but its parent is likely a folder already found.
                if scanned_unnamed {
                    break;
                }
                scanned_unnamed = true;
                let mut rel: HashSet<String> = HashSet::new();
                for (h, loc) in vfs.entries() {
                    if c.found.contains_key(&h) || loc.entry.is_dir() || loc.entry.size > MAX_SCAN {
                        continue;
                    }
                    let Ok(data) = vfs.read_location(loc) else {
                        continue;
                    };
                    let text = data
                        .iter()
                        .take(64)
                        .all(|&b| matches!(b, b'\n' | b'\r' | b'\t') || (32..127).contains(&b));
                    if !text {
                        continue;
                    }
                    for t in tokens(&data) {
                        let t = t.replace('\\', "/");
                        if let Some(r) = t.strip_prefix("../").filter(|r| r.len() > 1) {
                            rel.insert(r.to_owned());
                        }
                    }
                }
                let dirs = c.dirs.clone();
                for d in &dirs {
                    for r in &rel {
                        c.try_add(&format!("{d}{r}"));
                    }
                }
            }
        }
        // Per archive: entries named of all.
        let mut per: Vec<(usize, usize)> = vec![(0, 0); vfs.archives().len()];
        for (h, loc) in vfs.entries() {
            if let Some(p) = per.get_mut(loc.archive) {
                p.1 += 1;
                p.0 += c.found.contains_key(&h) as usize;
            }
        }
        for (i, (n, t)) in per.iter().enumerate() {
            if n < t {
                let a = &vfs.archives()[i];
                eprintln!("  {}: {n} of {t} named", a.path().display());
            }
        }
        Names { found: c.found }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_names() {
        assert!(class_like("air.BF_109G6"));
        assert!(class_like("vehicles.artillery.Artillery$Flak"));
        assert!(!class_like("hier.him"));
        assert!(!class_like("3DO/Plane/x.msh"));
        assert!(!class_like("1.5"));
    }

    #[test]
    fn joins_relative_paths() {
        assert_eq!(
            join("3do/plane/A/", "../B/hier.him").as_deref(),
            Some("3do/plane/B/hier.him")
        );
        assert_eq!(join("", "../x"), None);
    }

    #[test]
    fn finds_tokens() {
        let t: Vec<_> = tokens(b"Mesh = 3do\\plane\\A(B)\\x.msh\r\nfoo bar.mat\0\x01abc").collect();
        assert_eq!(t, ["Mesh", "3do/plane/A(B)/x.msh", "foo", "bar.mat", "abc"]);
    }
}
