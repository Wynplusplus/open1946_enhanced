//! Training tracks (`GUITrainingSelect`, `GUITrainingPlay`, docs/behavior/menus.md
//! "Training"): the install's `Training/all.ini` lists recorded flights (`.ntrk` containers
//! without an extension); each has a `.msg` file of instructor lines, `m:ss text` under
//! `[all]`, shown in turn while the track plays.

/// Reads a `.msg` file: (seconds from the start, text) in file order. A line's time is `m:ss`
/// or plain seconds; the text may hold `\uXXXX` escapes (`UnicodeTo8bit`, where `:`…`?` also
/// stand for the hex digits A–F).
pub fn parse_msg(data: &[u8]) -> Vec<(f64, String)> {
    let text: String = data.iter().map(|&b| b as char).collect();
    let mut out = Vec::new();
    let mut in_all = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            in_all = t.eq_ignore_ascii_case("[all]");
            continue;
        }
        if !in_all || t.is_empty() {
            continue;
        }
        let (time, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let secs = match time.split_once(':') {
            Some((m, s)) => match (m.parse::<u32>(), s.parse::<u32>()) {
                (Ok(m), Ok(s)) => m * 60 + s,
                _ => continue,
            },
            None => match time.parse::<u32>() {
                Ok(s) => s,
                Err(_) => continue,
            },
        };
        out.push((secs as f64, unescape(rest.trim())));
    }
    out
}

fn unescape(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && c.get(i + 1) == Some(&'u') {
            let mut v = 0u32;
            let mut ok = true;
            for k in 0..4 {
                let d = match c.get(i + 2 + k) {
                    Some(ch @ '0'..='9') => *ch as u32 - '0' as u32,
                    Some(ch @ 'a'..='f') => *ch as u32 - 'a' as u32 + 10,
                    Some(ch @ 'A'..='F') => *ch as u32 - 'A' as u32 + 10,
                    Some(ch @ ':'..='?') => *ch as u32 - '0' as u32,
                    _ => {
                        ok = false;
                        0
                    }
                };
                v = v * 16 + d;
            }
            if ok {
                if let Some(ch) = char::from_u32(v) {
                    out.push(ch);
                }
                i += 6;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The track names of `Training/all.ini` (`[all]`, one per line) with their titles from
/// `Training/all[_<lang>].properties` (the name itself when there is none).
pub fn list(root: &std::path::Path, lang: Option<&str>) -> Vec<(String, String)> {
    let Ok(data) = std::fs::read(root.join("Training/all.ini")) else {
        return Vec::new();
    };
    let ini = il2_formats::SectFile::parse(&data);
    let names: Vec<String> = ini
        .section_ci("all")
        .map(|s| s.entries.iter().map(|(k, _)| k.clone()).collect())
        .unwrap_or_default();
    let props = |suffix: &str| {
        std::fs::read(root.join(format!("Training/all{suffix}.properties")))
            .ok()
            .map(|d| il2_formats::properties::parse(&d))
    };
    let titles = lang
        .and_then(|l| props(&format!("_{l}")))
        .or_else(|| props(""))
        .unwrap_or_default();
    names
        .into_iter()
        .map(|n| {
            let t = titles
                .get(&n)
                .cloned()
                .unwrap_or_else(|| n.replace('_', " "));
            (n, t)
        })
        .collect()
}

/// The messages file of track `name`: `<name>_<lang>.msg`, else `<name>.msg`.
pub fn msg_path(
    root: &std::path::Path,
    name: &str,
    lang: Option<&str>,
) -> Option<std::path::PathBuf> {
    let dir = root.join("Training");
    lang.map(|l| dir.join(format!("{name}_{l}.msg")))
        .filter(|p| p.exists())
        .or_else(|| Some(dir.join(format!("{name}.msg"))).filter(|p| p.exists()))
}

/// Splits `text` into lines no wider than `max` (by `width`), at most `rows` of them
/// (`HUD._training`).
pub fn wrap(text: &str, max: f32, rows: usize, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let n = lines.len();
        match lines.last_mut() {
            Some(last) if width(&format!("{last} {word}")) < max => {
                last.push(' ');
                last.push_str(word);
            }
            Some(_) if n >= rows => break,
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_and_wrapping() {
        let m =
            parse_msg(b"[all]\n0:0   Today!\n0:05   We\\u00e9re\n1:10 x\n75 y\n[other]\n0:0 no\n");
        assert_eq!(
            m,
            vec![
                (0.0, "Today!".to_owned()),
                (5.0, "We\u{e9}re".to_owned()),
                (70.0, "x".to_owned()),
                (75.0, "y".to_owned()),
            ]
        );
        let w = wrap("aa bb cc dd", 6.0, 2, |s| s.len() as f32);
        assert_eq!(w, vec!["aa bb", "cc dd"]);
        let w = wrap("aa bb cc dd ee ff", 6.0, 2, |s| s.len() as f32);
        assert_eq!(w, vec!["aa bb", "cc dd"]);
    }
}
