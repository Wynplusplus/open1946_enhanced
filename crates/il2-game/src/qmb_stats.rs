//! The Quick Mission Builder's statistics (`GUIQuickStats`, docs/behavior/menus.md): the last
//! mission's, this session's and the career's shooting, kills and fates, the career kept in the
//! pilot's `QMB.ini`.

use std::path::Path;

/// One column of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub fired: u64,
    pub hit_air: u64,
    pub hit_ground: u64,
    pub bombs: u64,
    pub bomb_hits: u64,
    pub rockets: u64,
    pub rocket_hits: u64,
    pub air: f64,
    pub ground: u64,
    /// Ground units by score type 1…8 (`ScoreItem`: tank, car, artillery, AAA, bridge, train,
    /// ship, parked aircraft).
    pub kinds: [u64; 8],
    pub para: u64,
    pub dead: u64,
    pub score: i64,
}

/// The table's row labels: key and fallback.
pub const ROWS: [(&str, &str); 24] = [
    ("q.BFire", "Bullets Fired"),
    ("q.AHit", "Air Hits"),
    ("q.Air%", "Air Hit %"),
    ("q.GHit", "Ground Hits"),
    ("q.Ground%", "Ground Hit %"),
    ("q.BombFire", "Bombs Dropped"),
    ("q.BombHit", "Bomb Hits"),
    ("q.BombPct", "Bomb Hit %"),
    ("q.RockFire", "Rockets Fired"),
    ("q.RockHit", "Rocket Hits"),
    ("q.RockPct", "Rocket Hit %"),
    ("q.AirKill", "Air Kills"),
    ("q.GroundKill", "Ground Kills"),
    ("q.TankKill", "Tanks"),
    ("q.CarKill", "Vehicles"),
    ("q.ArtKill", "Artillery"),
    ("q.AAAKill", "AAA"),
    ("q.TrainKill", "Trains"),
    ("q.AirStaticKill", "Parked Aircraft"),
    ("q.ShipKill", "Ships"),
    ("q.BridgeKill", "Bridges"),
    ("q.Bailout", "Bailouts"),
    ("q.Dead", "Deaths"),
    ("q.Score", "Score"),
];

/// A float as the original prints it (`"" + f`): at least one decimal.
fn float(v: f64) -> String {
    let v = v as f32;
    if v.fract() == 0.0 {
        format!("{v:.1}")
    } else {
        format!("{v}")
    }
}

/// `part` of `whole` in per cent, cut to two decimals.
fn pct(part: u64, whole: u64) -> String {
    if whole == 0 {
        return float(0.0);
    }
    let p = part as f32 * 100.0 / whole as f32;
    float(((p * 100.0) as i32) as f64 / 100.0)
}

impl Counts {
    /// The mission's figures from a flight's report (`shots`, `fate`, `score`, `airkill`,
    /// `groundkill` lines).
    pub fn from_report(text: &str) -> Counts {
        let mut c = Counts::default();
        for l in text.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            let n = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            match f.first() {
                Some(&"shots") => {
                    c.fired = n(1);
                    c.hit_air = n(3);
                    c.hit_ground = n(2).saturating_sub(n(3));
                    c.bombs = n(4);
                    c.bomb_hits = n(5);
                    c.rockets = n(6);
                    c.rocket_hits = n(7);
                }
                Some(&"fate") => {
                    c.dead = n(1);
                    c.para = n(2);
                }
                Some(&"score") => c.score = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
                Some(&"airkill") => c.air += f.get(2).and_then(|v| v.parse().ok()).unwrap_or(1.0),
                Some(&"groundkill") => {
                    c.ground += 1;
                    if let Some(t) = f.get(1).and_then(|v| v.parse::<usize>().ok()) {
                        if (1..=8).contains(&t) {
                            c.kinds[t - 1] += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        c
    }

    pub fn add(&mut self, o: &Counts) {
        self.fired += o.fired;
        self.hit_air += o.hit_air;
        self.hit_ground += o.hit_ground;
        self.bombs += o.bombs;
        self.bomb_hits += o.bomb_hits;
        self.rockets += o.rockets;
        self.rocket_hits += o.rocket_hits;
        self.air += o.air;
        self.ground += o.ground;
        for (a, b) in self.kinds.iter_mut().zip(o.kinds) {
            *a += b;
        }
        self.para += o.para;
        self.dead += o.dead;
        self.score += o.score;
    }

    /// The column's 24 cells, in the order of `ROWS`.
    pub fn cells(&self) -> Vec<String> {
        let k = |t: usize| self.kinds[t - 1].to_string();
        vec![
            self.fired.to_string(),
            self.hit_air.to_string(),
            pct(self.hit_air, self.fired),
            self.hit_ground.to_string(),
            pct(self.hit_ground, self.fired),
            self.bombs.to_string(),
            self.bomb_hits.to_string(),
            pct(self.bomb_hits, self.bombs),
            self.rockets.to_string(),
            self.rocket_hits.to_string(),
            pct(self.rocket_hits, self.rockets),
            float(self.air),
            self.ground.to_string(),
            k(1),
            k(2),
            k(3),
            k(4),
            k(6),
            k(8),
            k(7),
            k(5),
            self.para.to_string(),
            self.dead.to_string(),
            self.score.to_string(),
        ]
    }

    /// The career from `QMB.ini` (`[MAIN]`, the original's keys).
    pub fn load(dir: &Path) -> Counts {
        let Ok(d) = std::fs::read(dir.join("QMB.ini")) else {
            return Counts::default();
        };
        let f = il2_formats::SectFile::parse(&d);
        let Some(s) = f.section_ci("MAIN") else {
            return Counts::default();
        };
        let g = |k: &str| -> f64 {
            s.get_ci(&format!("qmbTotal{k}"))
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0.0)
        };
        let u = |k: &str| g(k).max(0.0) as u64;
        Counts {
            fired: u("BulletsFired"),
            hit_air: u("BulletsHitAir"),
            hit_ground: u("BulletsFiredHitGround"),
            bombs: u("BombsFired"),
            bomb_hits: u("BombsHit"),
            rockets: u("RocketsFired"),
            rocket_hits: u("RocketsHit"),
            air: g("AirKill"),
            ground: u("GroundKill"),
            kinds: [
                u("TankKill"),
                u("CarKill"),
                u("ArtilleryKill"),
                u("AAAKill"),
                u("BridgeKill"),
                u("TrainKill"),
                u("ShipKill"),
                u("AirStaticKill"),
            ],
            para: u("Para"),
            dead: u("Dead"),
            score: g("Score") as i64,
        }
    }

    /// Writes the career to `QMB.ini` (`saveStat`).
    pub fn save(&self, dir: &Path) {
        let c = self.cells();
        let lines = [
            ("Score", self.score.to_string()),
            ("AirKill", float(self.air)),
            ("GroundKill", self.ground.to_string()),
            ("BulletsFired", self.fired.to_string()),
            ("BulletsHitAir", self.hit_air.to_string()),
            ("BulletsFiredHitGround", self.hit_ground.to_string()),
            ("PctAir", c[2].clone()),
            ("PctGround", c[4].clone()),
            ("TankKill", self.kinds[0].to_string()),
            ("CarKill", self.kinds[1].to_string()),
            ("ArtilleryKill", self.kinds[2].to_string()),
            ("AAAKill", self.kinds[3].to_string()),
            ("TrainKill", self.kinds[5].to_string()),
            ("ShipKill", self.kinds[6].to_string()),
            ("AirStaticKill", self.kinds[7].to_string()),
            ("BridgeKill", self.kinds[4].to_string()),
            ("Para", self.para.to_string()),
            ("Dead", self.dead.to_string()),
            ("BombsFired", self.bombs.to_string()),
            ("BombsHit", self.bomb_hits.to_string()),
            ("RocketsFired", self.rockets.to_string()),
            ("RocketsHit", self.rocket_hits.to_string()),
            ("PctBomb", c[7].clone()),
            ("PctRocket", c[10].clone()),
        ];
        let mut out = String::from("[MAIN]\n");
        for (k, v) in lines {
            out += &format!("  qmbTotal{k} {v}\n");
        }
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(dir.join("QMB.ini"), out);
    }
}

/// The three columns.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub mission: Counts,
    pub session: Counts,
    pub career: Counts,
}

impl Stats {
    /// A Quick Mission Builder flight ended (`qmbMissionComplete`): its figures go into all
    /// three columns and the career is saved.
    pub fn complete(&mut self, dir: &Path, report: &str) {
        self.career = Counts::load(dir);
        self.mission = Counts::from_report(report);
        self.session.add(&self.mission);
        self.career.add(&self.mission);
        self.career.save(dir);
    }

    /// Reset (`resetQMBStat`): all three columns to zero, saved.
    pub fn reset(&mut self, dir: &Path) {
        *self = Stats::default();
        self.career.save(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_and_career() {
        let r = "score 250\nairkill de 1\nairkill - 0.5\ngroundkill 1\ngroundkill 7\n\
                 shots 400 60 40 4 1 0 0\nfate 0 1\n";
        let c = Counts::from_report(r);
        assert_eq!((c.fired, c.hit_air, c.hit_ground), (400, 40, 20));
        assert_eq!(c.air, 1.5);
        assert_eq!((c.ground, c.kinds[0], c.kinds[6]), (2, 1, 1));
        assert_eq!((c.para, c.dead, c.score), (1, 0, 250));
        let cells = c.cells();
        assert_eq!(cells.len(), ROWS.len());
        assert_eq!(cells[2], "10.0");
        assert_eq!(cells[4], "5.0");
        assert_eq!(cells[7], "25.0");
        assert_eq!(cells[10], "0.0");
        assert_eq!(cells[11], "1.5");
        assert_eq!(cells[19], "1");
        let dir = std::env::temp_dir().join(format!("il2qmb{}", std::process::id()));
        let mut s = Stats::default();
        s.complete(&dir, r);
        s.complete(&dir, r);
        assert_eq!(s.session.fired, 800);
        assert_eq!(Counts::load(&dir), s.career);
        assert_eq!(s.career.air, 3.0);
        s.reset(&dir);
        assert_eq!(Counts::load(&dir), Counts::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn percent_cut_to_two_decimals() {
        assert_eq!(pct(1, 3), "33.33");
        assert_eq!(pct(2, 3), "66.66");
    }
}
