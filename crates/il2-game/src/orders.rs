//! The radio orders menu (`OrdersTree`, docs/behavior/controls.md "Radio orders"): its pages,
//! their numbering and keys, which entries the player's place greys out, and whom an order goes
//! to.

/// A page of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Main,
    /// `ToWingman` / `ToSection` (`Task`) and `ToParaZveno` (pairs, zvenos and the whole
    /// squadron: Task with Tactical and Navigation in place of Break and Rejoin).
    Task,
    TaskGroup,
    GroundTargets,
    Tactical,
    ChangeFormation,
    Navigation,
    Technical,
    GroundControl,
    Frequency,
}

/// Who an order goes to (`cset`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    /// The next aircraft of the player's flight (`Wingman()`: the player's place + 1, for
    /// places below 3).
    Wingman,
    /// Places 2 and 3 of the player's flight (`getSection`, flights of three or more).
    Section,
    /// Flight `k` of the player's squadron, all of it.
    Flight(usize),
    /// The player's squadron, all its flights.
    Squadron,
    /// The player's flight (`Start_Engines`).
    OwnFlight,
}

/// What an entry does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    CoverMe,
    TargetAll,
    AttackFighters,
    AttackBombers,
    AttackMyTarget,
    /// `OrderGT`: attack ground targets of a kind (0 all, 1 tanks, 2 flak, 3 vehicles, 4 trains,
    /// 5 bridges, 6 ships).
    GroundTarget(u8),
    DropWithMe,
    DropAtWill,
    DropTanks,
    Break,
    Rejoin,
    Tighten,
    Loosen,
    /// `OrderChange_Formation_To_n`: the formation type.
    Formation(u8),
    KeepOrdnance,
    OrdnanceAtWill,
    NextCheckpoint,
    PrevCheckpoint,
    ReturnToBase,
    HangOnHere,
    StartEngines,
    Aborting,
    AnyoneHelpMe,
    RequestAssistance,
    VectorHome,
    VectorTarget,
    RequestLanding,
    RequestTakeoff,
    RunwayLights,
    Weather,
    FrequencyFriendly,
    FrequencyEnemy,
    Bandits,
}

/// An entry: a page to open (with the command set it chooses), an order, or Back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Sub {
        name: &'static str,
        name_de: &'static str,
        page: Page,
        set: Option<Set>,
    },
    Act(&'static str, Act),
    Back,
}

impl Entry {
    /// Its `hud_order` key for the player's army (2: the German names).
    pub fn key(&self, army: u8) -> &'static str {
        match self {
            Entry::Sub { name, name_de, .. } => {
                if army == 2 {
                    name_de
                } else {
                    name
                }
            }
            Entry::Act(n, _) => n,
            Entry::Back => "back",
        }
    }
}

const fn sub(name: &'static str, page: Page) -> Option<Entry> {
    Some(Entry::Sub {
        name,
        name_de: name,
        page,
        set: None,
    })
}

const fn to(name: &'static str, name_de: &'static str, page: Page, set: Set) -> Option<Entry> {
    Some(Entry::Sub {
        name,
        name_de,
        page,
        set: Some(set),
    })
}

const fn act(name: &'static str, a: Act) -> Option<Entry> {
    Some(Entry::Act(name, a))
}

const BACK: Option<Entry> = Some(Entry::Back);

/// The player's place, for the main page's names and greyed entries (`missionLoaded`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Role {
    /// The player's place in its flight, and the flight's size.
    pub index: usize,
    pub planes: usize,
    /// The flight's place in the squadron (its name's last digit), and which of the squadron's
    /// four flights the mission has.
    pub flight: usize,
    pub flights: [bool; 4],
    /// A transport (`TypeTransport`): no wingman to order.
    pub transport: bool,
}

impl Role {
    /// Flights of two or fewer: a squadron leader's names (pairs and the group), else a group
    /// leader's (zvenos and the squadron).
    pub fn squad_leader(&self) -> bool {
        self.planes <= 2
    }

    /// The main page's entries greyed out (`attrib` 1), by index.
    pub fn greyed_main(&self) -> [bool; 17] {
        let mut g = [false; 17];
        if self.squad_leader() {
            // `setAsSquadLeader`: no section in a pair.
            g[2] = true;
        }
        let first = self.flights.iter().position(|&f| f);
        let n = self.flights.iter().filter(|&&f| f).count();
        let wingman = |g: &mut [bool; 17], i: usize| {
            // `setAsWingman` after `setAsWingLeader(-1)`.
            *g = [false; 17];
            for e in g.iter_mut().take(8).skip(3) {
                *e = true;
            }
            if i & 1 == 1 {
                g[1] = true;
                g[2] = true;
            }
        };
        if first == Some(self.flight) && n >= 2 {
            if self.index != 0 {
                wingman(&mut g, self.index);
            } else {
                for k in 0..4 {
                    if !self.flights[k] {
                        g[3 + k] = true;
                    }
                }
            }
        } else if self.index == 0 && self.planes > 1 {
            // `setAsWingLeader`: its own pair or zveno only.
            g = [false; 17];
            for e in g.iter_mut().take(8).skip(3) {
                *e = true;
            }
            if self.flight < 4 {
                g[3 + self.flight] = false;
            }
        } else {
            wingman(&mut g, self.index);
            if self.transport {
                g[1] = true;
            }
        }
        g
    }

    /// The Technical page's Start Engines is greyed for a wingman.
    pub fn start_engines_greyed(&self) -> bool {
        let first = self.flights.iter().position(|&f| f);
        let n = self.flights.iter().filter(|&&f| f).count();
        let wingman = if first == Some(self.flight) && n >= 2 {
            self.index != 0
        } else {
            !(self.index == 0 && self.planes > 1)
        };
        wingman && self.index != 0
    }
}

/// A page's entries (index 0 is the title, the entry that opened it).
pub fn entries(page: Page, role: &Role) -> Vec<Option<Entry>> {
    use Act::*;
    let task_head = [
        act("Cover_Me", CoverMe),
        act("Target_All", TargetAll),
        act("Attack_Fighters", AttackFighters),
        act("Attack_Bombers", AttackBombers),
        act("Attack_My_Target", AttackMyTarget),
        sub("Ground_Targets", Page::GroundTargets),
        act("Drop_Tanks", DropTanks),
    ];
    let mut v: Vec<Option<Entry>> = vec![None];
    match page {
        Page::Main => {
            let sq = role.squad_leader();
            let (pairs, pairs_de, all, all_de): ([&str; 4], [&str; 4], &str, &str) = if sq {
                (
                    ["Para_1", "Para_2", "Para_3", "Para_4"],
                    ["dePara_1", "dePara_2", "dePara_3", "dePara_4"],
                    "Group",
                    "deGroup",
                )
            } else {
                (
                    ["Zveno_1", "Zveno_2", "Zveno_3", "Zveno_4"],
                    ["deZveno_1", "deZveno_2", "deZveno_3", "deZveno_4"],
                    "Squadron",
                    "deSquadron",
                )
            };
            v.push(to("Wingman", "deWingman", Page::Task, Set::Wingman));
            v.push(to("Section", "deSection", Page::Task, Set::Section));
            for k in 0..4 {
                v.push(to(pairs[k], pairs_de[k], Page::TaskGroup, Set::Flight(k)));
            }
            v.push(to(all, all_de, Page::TaskGroup, Set::Squadron));
            v.push(act("Anyone_Help_Me", AnyoneHelpMe));
            v.push(sub("Ground_Control", Page::GroundControl));
            v.push(sub("Frequency", Page::Frequency));
            v.push(act("Bandits", Bandits));
            v.push(sub("Technical_Submenu", Page::Technical));
            v.push(None);
            v.push(BACK);
        }
        Page::Task => {
            v.extend(task_head);
            v.push(act("Break", Break));
            v.push(act("Rejoin", Rejoin));
            v.push(None);
            v.push(BACK);
        }
        Page::TaskGroup => {
            v.extend(task_head);
            v.push(sub("Tactical_Submenu", Page::Tactical));
            v.push(sub("Navigation_Submenu", Page::Navigation));
            v.push(None);
            v.push(BACK);
        }
        Page::GroundTargets => {
            for (k, n) in [
                "Attack_All",
                "Attack_Tanks",
                "Attack_Flak",
                "Attack_Vehicles",
                "Attack_Train",
                "Attack_Bridge",
                "Attack_Ships",
            ]
            .into_iter()
            .enumerate()
            {
                v.push(act(n, GroundTarget(k as u8)));
            }
            v.push(act("Drop_With_Me", DropWithMe));
            v.push(act("Drop_At_Will", DropAtWill));
            v.push(None);
            v.push(BACK);
        }
        Page::Tactical => {
            v.push(act("Break", Break));
            v.push(act("Rejoin", Rejoin));
            v.push(act("Tighten_Formation", Tighten));
            v.push(act("Loosen_Formation", Loosen));
            v.push(sub("Change_Formation_Submenu", Page::ChangeFormation));
            v.push(act("Keep_Ordnance", KeepOrdnance));
            v.push(act("Ordnance_At_Will", OrdnanceAtWill));
            v.push(None);
            v.push(BACK);
        }
        Page::ChangeFormation => {
            // `OrderChange_Formation_To_1…8`: formation types 2, 3, 6, 7, 8, 4, 5, 9.
            for (n, f) in [
                ("C_F_ECHELONRIGHT", 2),
                ("C_F_ECHELONLEFT", 3),
                ("C_F_VIC", 6),
                ("C_F_FINGERFOUR", 7),
                ("C_F_DIAMOND", 8),
                ("C_F_LINEABREAST", 4),
                ("C_F_LINEASTERN", 5),
                ("C_F_JAVELIN", 9),
            ] {
                v.push(act(n, Formation(f)));
            }
            v.push(BACK);
        }
        Page::Navigation => {
            v.push(act("Next_Checkpoint", NextCheckpoint));
            v.push(act("Prev_Checkpoint", PrevCheckpoint));
            v.push(act("Return_To_Base", ReturnToBase));
            v.push(act("Hang_On_Here", HangOnHere));
            v.push(None);
            v.push(BACK);
        }
        Page::Technical => {
            v.push(act("Start_Engines", StartEngines));
            v.push(act("Aborting_Mission", Aborting));
            v.push(None);
            v.push(BACK);
        }
        Page::GroundControl => {
            v.push(act("Request_Assistance", RequestAssistance));
            v.push(act("Vector_To_Home_Base", VectorHome));
            v.push(act("Vector_To_Target", VectorTarget));
            v.push(act("Request_For_Landing", RequestLanding));
            v.push(act("Request_For_Takeoff", RequestTakeoff));
            v.push(act("Request_Runway_Lights", RunwayLights));
            v.push(act("Request_For_Weather", Weather));
            v.push(None);
            v.push(BACK);
        }
        Page::Frequency => {
            v.push(act("Friendly", FrequencyFriendly));
            v.push(act("Enemy", FrequencyEnemy));
            v.push(None);
            v.push(BACK);
        }
    }
    v
}

/// The `[HotKey orders]` command a key gives by default: `order1`–`order9` on 1–9, `order0`
/// (Back) on 0, `order10`–`order17` on Q W E R T Y U I.
pub fn key_command(code: winit::keyboard::KeyCode) -> Option<usize> {
    use winit::keyboard::KeyCode::*;
    Some(match code {
        Digit0 => 0,
        Digit1 => 1,
        Digit2 => 2,
        Digit3 => 3,
        Digit4 => 4,
        Digit5 => 5,
        Digit6 => 6,
        Digit7 => 7,
        Digit8 => 8,
        Digit9 => 9,
        KeyQ => 10,
        KeyW => 11,
        KeyE => 12,
        KeyR => 13,
        KeyT => 14,
        KeyY => 15,
        KeyU => 16,
        KeyI => 17,
        _ => return None,
    })
}

/// The key named for command `n` on the menu.
pub fn key_label(n: usize) -> &'static str {
    [
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "Q", "W", "E", "R", "T", "Y", "U", "I",
    ]
    .get(n)
    .copied()
    .unwrap_or("")
}

/// The entry command `n` picks (`execCmd`): 0 the page's last entry (Back), else entry `n`.
pub fn pick(entries: &[Option<Entry>], n: usize) -> Option<(usize, Entry)> {
    if n == 0 {
        return entries
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, e)| e.map(|e| (i, e)));
    }
    entries.get(n).copied().flatten().map(|e| (n, e))
}

/// The open menu: the page, its title's key, and the pages above (`upOrders`).
#[derive(Clone, Debug)]
pub struct Menu {
    pub page: Page,
    pub title: &'static str,
    pub up: Vec<(Page, &'static str)>,
}

impl Menu {
    pub fn new() -> Menu {
        Menu {
            page: Page::Main,
            title: "MainMenu",
            up: Vec::new(),
        }
    }

    /// Opens `page`, titled `title`, below the current one.
    pub fn open(&mut self, page: Page, title: &'static str) {
        self.up.push((self.page, self.title));
        self.page = page;
        self.title = title;
    }

    /// Back: the page above, or `false` on the main page (the menu closes).
    pub fn back(&mut self) -> bool {
        match self.up.pop() {
            Some((p, t)) => {
                self.page = p;
                self.title = t;
                true
            }
            None => false,
        }
    }
}

impl Default for Menu {
    fn default() -> Self {
        Self::new()
    }
}

/// The heading word (`headings`) for a direction, degrees clockwise from north: 30° steps
/// rounded down.
pub fn heading_word(deg: f64) -> &'static str {
    const H: [&str; 12] = [
        "0", "030", "060", "090", "120", "150", "180", "210", "240", "270", "300", "330",
    ];
    H[((deg.rem_euclid(360.0)) as usize / 30).min(11)]
}

/// The flight's-place word ground control opens with (`speakNumber`: `aNumber`).
pub fn place_word(flight: usize, index: usize) -> Option<&'static str> {
    const N: [&str; 16] = [
        "First",
        "Second",
        "Third",
        "Fourth",
        "Fifth",
        "Sixth",
        "Seventh",
        "Eighth",
        "Ninth",
        "Tenth",
        "Eleventh",
        "Twelfth",
        "Thirteenth",
        "Fourteenth",
        "Fifteenth",
        "Sixteenth",
    ];
    N.get(flight * 4 + index).copied()
}

/// The radio horizon (`BeaconGeneric.lineOfSightDelta`): how much farther than `dist` (m) a
/// station at height `h2` is heard from height `h1`; negative beyond the horizon.
pub fn line_of_sight(h1: f64, h2: f64, dist: f64) -> f64 {
    ((12.476 * h1.max(0.0)).sqrt() + (12.476 * h2.max(0.0)).sqrt()) * 1000.0 - dist
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbering_and_back() {
        let role = Role {
            index: 0,
            planes: 4,
            flight: 0,
            flights: [true, true, false, false],
            transport: false,
        };
        let main = entries(Page::Main, &role);
        // Wingman 1 … Technical 12, a gap, Back last (key 0).
        assert_eq!(main.len(), 15);
        assert!(matches!(
            pick(&main, 1),
            Some((
                1,
                Entry::Sub {
                    set: Some(Set::Wingman),
                    ..
                }
            ))
        ));
        assert_eq!(pick(&main, 0), Some((14, Entry::Back)));
        assert_eq!(main[12].unwrap().key(1), "Technical_Submenu");
        assert_eq!(main[3].unwrap().key(1), "Zveno_1");
        assert_eq!(main[3].unwrap().key(2), "deZveno_1");
        // The leader of the squadron's first flight: its missing flights are greyed.
        let g = role.greyed_main();
        assert!(!g[3] && !g[4] && g[5] && g[6] && !g[7]);
        let task = entries(Page::Task, &role);
        assert_eq!(
            pick(&task, 9).map(|e| e.1),
            Some(Entry::Act("Rejoin", Act::Rejoin))
        );
        assert_eq!(pick(&task, 10), None);
    }

    #[test]
    fn roles() {
        // A wingman at place 1: no wingman, section or other flights to order.
        let w = Role {
            index: 1,
            planes: 4,
            flight: 0,
            flights: [true, true, false, false],
            transport: false,
        };
        let g = w.greyed_main();
        assert!(g[1] && g[2] && g[3] && g[7]);
        assert!(w.start_engines_greyed());
        // A pair's leader alone in its squadron: the pair names, no section.
        let p = Role {
            index: 0,
            planes: 2,
            flight: 0,
            flights: [true, false, false, false],
            transport: false,
        };
        assert!(p.squad_leader());
        let g = p.greyed_main();
        assert!(!g[1] && !g[3] && g[4]);
        assert_eq!(heading_word(359.0), "330");
        assert_eq!(heading_word(45.0), "030");
        assert_eq!(place_word(1, 2), Some("Seventh"));
    }
}
