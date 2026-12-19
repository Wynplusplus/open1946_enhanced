//! The pilot's arming settings (`UserCfg` `[cover]`, docs/behavior/arming.md): gun convergence,
//! rocket lifetime, bomb fuze delay and whether the aircraft carries its tactical number. The
//! Arming screen sets them; flights get them as `--arming`.

use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arming {
    /// Convergence of machine guns, cannons and rockets, metres (100–1000).
    pub mg: f32,
    pub cannon: f32,
    pub rocket: f32,
    /// Seconds a rocket flies before it bursts (1–60).
    pub rocket_delay: f32,
    /// Seconds from impact to explosion of the player's bombs (0–10 on the screen).
    pub bomb_delay: f32,
    /// The tactical number on the aircraft.
    pub number_on: bool,
    /// The bomb fuze type chosen with Bomb Fuzes on (`UserCfg.fuzeType`, `Fuze.type`).
    pub fuze_type: i32,
}

impl Default for Arming {
    fn default() -> Self {
        Arming {
            mg: 500.0,
            cannon: 500.0,
            rocket: 500.0,
            rocket_delay: 10.0,
            bomb_delay: 0.0,
            number_on: true,
            fuze_type: 0,
        }
    }
}

impl Arming {
    /// Reads `arming.ini`; values out of range are clamped, missing ones default.
    pub fn load(dir: &Path) -> Self {
        let mut a = Arming::default();
        let Ok(text) = std::fs::read_to_string(dir.join("arming.ini")) else {
            return a;
        };
        for l in text.lines() {
            let mut f = l.split_whitespace();
            let (Some(k), Some(v)) = (f.next(), f.next().and_then(|v| v.parse::<f32>().ok()))
            else {
                continue;
            };
            match k {
                "mashinegun" => a.mg = v.clamp(100.0, 1000.0),
                "cannon" => a.cannon = v.clamp(100.0, 1000.0),
                "rocket" => a.rocket = v.clamp(100.0, 1000.0),
                "rocketdelay" => a.rocket_delay = v.clamp(1.0, 60.0),
                "bombdelay" => a.bomb_delay = v.clamp(0.0, 128.0),
                "numberOn" => a.number_on = v != 0.0,
                "fuzeType" => a.fuze_type = v.clamp(0.0, 8.0) as i32,
                _ => {}
            }
        }
        a
    }

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(
            dir.join("arming.ini"),
            format!(
                "[cover]\nmashinegun {}\ncannon {}\nrocket {}\nrocketdelay {}\nbombdelay {}\nfuzeType {}\n[net]\nnumberOn {}\n",
                self.mg,
                self.cannon,
                self.rocket,
                self.rocket_delay,
                self.bomb_delay,
                self.fuze_type,
                self.number_on as u8
            ),
        );
    }

    /// The `--arming` value.
    pub fn arg(&self) -> String {
        format!(
            "{},{},{},{},{},{},{}",
            self.mg,
            self.cannon,
            self.rocket,
            self.rocket_delay,
            self.bomb_delay,
            self.number_on as u8,
            self.fuze_type
        )
    }

    pub fn parse(s: &str) -> Option<Self> {
        let v: Vec<f32> = s
            .split(',')
            .map(|x| x.trim().parse().ok())
            .collect::<Option<_>>()?;
        (v.len() == 6 || v.len() == 7).then(|| Arming {
            fuze_type: v.get(6).map_or(0, |t| t.clamp(0.0, 8.0) as i32),
            mg: v[0].clamp(100.0, 1000.0),
            cannon: v[1].clamp(100.0, 1000.0),
            rocket: v[2].clamp(100.0, 1000.0),
            rocket_delay: v[3].clamp(1.0, 60.0),
            bomb_delay: v[4].clamp(0.0, 128.0),
            number_on: v[5] != 0.0,
        })
    }
}

/// The fuel choices of the screen: 10 % to 100 %, and the entry a mission's `Fuel` falls in.
pub fn fuel_index(fuel: i32) -> usize {
    ((fuel.clamp(0, 100) + 9) / 10).clamp(1, 10) as usize - 1
}

/// Sets `key value` in section `sec` of a mission text, keeping everything else as it is (the
/// key is added at the section's end when missing).
pub fn set_key(text: &str, sec: &str, key: &str, value: &str) -> String {
    let mut out = Vec::new();
    let mut in_sec = false;
    let mut done = false;
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with('[') {
            in_sec = t
                .trim_start_matches('[')
                .trim_end_matches(']')
                .eq_ignore_ascii_case(sec);
        } else if in_sec && !done {
            let k = t.split_whitespace().next().unwrap_or("");
            if k.eq_ignore_ascii_case(key) {
                out.push(format!("  {key} {value}"));
                done = true;
                continue;
            }
        }
        out.push(l.to_string());
        // The section ends before the next header or at the end of the file.
        let next_header = lines.get(i + 1).is_none_or(|n| n.trim().starts_with('['));
        if in_sec && !done && next_header {
            out.push(format!("  {key} {value}"));
            done = true;
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_mission_keys() {
        let dir = std::env::temp_dir().join(format!("openil2_arming_{}", std::process::id()));
        let a = Arming {
            mg: 300.0,
            cannon: 250.0,
            rocket: 600.0,
            rocket_delay: 5.0,
            bomb_delay: 2.0,
            number_on: false,
            fuze_type: 5,
        };
        a.save(&dir);
        assert_eq!(Arming::load(&dir), a);
        assert_eq!(Arming::parse(&a.arg()), Some(a));
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(fuel_index(100), 9);
        assert_eq!(fuel_index(55), 5);
        assert_eq!(fuel_index(0), 0);

        let m = "[MAIN]\n  player r0100\n[r0100]\n  Planes 2\n  Fuel 100\n  weapons default\n[r0100_Way]\n";
        let m = set_key(m, "r0100", "Fuel", "50");
        let m = set_key(&m, "r0100", "weapons", "2xFAB100");
        let m = set_key(&m, "r0100", "numberOn0", "0");
        assert!(m.contains("  Fuel 50\n  weapons 2xFAB100\n  numberOn0 0\n[r0100_Way]"));
    }
}

/// The pilot's online choices (`UserCfg.getWeapon` per aircraft and `UserCfg.fuel`), kept in
/// `netarm.ini` of the pilot's folder: `fuel=<10…100>` and `<air.ini key>=<loadout>` lines.
pub mod net {
    use std::path::Path;

    const FILE: &str = "netarm.ini";

    fn lines(dir: &Path) -> Vec<(String, String)> {
        std::fs::read_to_string(dir.join(FILE))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                Some((k.trim().to_owned(), v.trim().to_owned()))
            })
            .collect()
    }

    fn set(dir: &Path, key: &str, value: &str) {
        let mut all: Vec<(String, String)> = lines(dir)
            .into_iter()
            .filter(|(k, _)| !k.eq_ignore_ascii_case(key))
            .collect();
        all.push((key.to_owned(), value.to_owned()));
        let text: String = all.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join(FILE), text);
    }

    /// The loadout chosen for aircraft `air` (its `air.ini` key), if any.
    pub fn loadout(dir: &Path, air: &str) -> Option<String> {
        lines(dir)
            .into_iter()
            .find(|(k, v)| k.eq_ignore_ascii_case(air) && !v.is_empty())
            .map(|(_, v)| v)
    }

    pub fn set_loadout(dir: &Path, air: &str, loadout: &str) {
        set(dir, air, loadout);
    }

    /// The fuel in percent (100 unless chosen).
    pub fn fuel(dir: &Path) -> u32 {
        lines(dir)
            .into_iter()
            .find(|(k, _)| k == "fuel")
            .and_then(|(_, v)| v.parse().ok())
            .map_or(100, |f: u32| f.clamp(10, 100))
    }

    pub fn set_fuel(dir: &Path, fuel: u32) {
        set(dir, "fuel", &fuel.to_string());
    }

    fn get(dir: &Path, key: &str) -> Option<String> {
        lines(dir)
            .into_iter()
            .find(|(k, v)| k == key && !v.is_empty())
            .map(|(_, v)| v)
    }

    /// The dogfight regiment chosen (`UserCfg.netRegiment`), if any.
    pub fn regiment(dir: &Path) -> Option<String> {
        get(dir, "regiment")
    }

    pub fn set_regiment(dir: &Path, name: &str) {
        set(dir, "regiment", name);
    }

    /// The squadron, 0 to 3 (`netSquadron`).
    pub fn squadron(dir: &Path) -> u32 {
        get(dir, "squadron")
            .and_then(|v| v.parse().ok())
            .map_or(0, |s: u32| s.min(3))
    }

    pub fn set_squadron(dir: &Path, squadron: u32) {
        set(dir, "squadron", &squadron.min(3).to_string());
    }

    /// The tactical number, 1 to 99 (`netTacticalNumber`).
    pub fn number(dir: &Path) -> u32 {
        get(dir, "number")
            .and_then(|v| v.parse().ok())
            .map_or(1, |n: u32| n.clamp(1, 99))
    }

    pub fn set_number(dir: &Path, number: u32) {
        set(dir, "number", &number.clamp(1, 99).to_string());
    }

    /// The dogfight aircraft's network name (`GUINetClientDBrief.fly`): the regiment, the
    /// squadron digit, `0` and the two-digit number. Without a regiment chosen, the side's
    /// generic one (`r01`, `g01`).
    pub fn aircraft_name(dir: &Path, army: u8) -> String {
        let reg = regiment(dir).unwrap_or_else(|| if army == 2 { "g01" } else { "r01" }.into());
        format!("{reg}{}0{:02}", squadron(dir), number(dir))
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn choices_are_kept_per_aircraft() {
            let dir = std::env::temp_dir().join(format!("netarm-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(super::fuel(&dir), 100);
            assert_eq!(super::loadout(&dir, "Bf-109G-6"), None);
            assert_eq!(super::aircraft_name(&dir, 2), "g010001");
            super::set_regiment(&dir, "I_JG52");
            super::set_squadron(&dir, 2);
            super::set_number(&dir, 7);
            assert_eq!(super::aircraft_name(&dir, 2), "I_JG522007");
            super::set_number(&dir, 123);
            assert_eq!(super::number(&dir), 99);
            super::set_loadout(&dir, "Bf-109G-6", "U4");
            super::set_loadout(&dir, "Yak-3", "default");
            super::set_loadout(&dir, "bf-109g-6", "R1");
            super::set_fuel(&dir, 50);
            assert_eq!(super::loadout(&dir, "Bf-109G-6").as_deref(), Some("R1"));
            assert_eq!(super::loadout(&dir, "Yak-3").as_deref(), Some("default"));
            assert_eq!(super::fuel(&dir), 50);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
