//! The runtime's AI maneuvers (`Maneuver`), flown on the AI flight model: the maneuver stack and
//! its flags, the steering helpers, speed control, ground avoidance and the air-combat
//! maneuvers (`docs/behavior/ai.md`, "Maneuvers"). Waypoint and formation flight (21, 24) stay
//! with the ported autopilot in `ai.rs`; `delegate()` says when that flies.

use glam::{DQuat, DVec3};
use il2_fm::{Inputs, Sim};

// Maneuver numbers (the runtime's constants).
pub const NONE: i32 = 0;
pub const PULL_UP: i32 = 2;
pub const LEVEL_PLANE: i32 = 3;
pub const STALL: i32 = 20;
pub const WAYPOINT: i32 = 21;
pub const SPEEDUP: i32 = 22;
pub const FOLLOW: i32 = 24;
pub const TAKEOFF: i32 = 26;
pub const ATTACK: i32 = 27;
pub const PILOT_DEAD: i32 = 44;
pub const GAIN: i32 = 57;
pub const ENERGY_ATTACK: i32 = 62;
pub const PULL_UP_EMERGENCY: i32 = 84;
pub const SMOOTH_LEVEL: i32 = 86;
pub const ATTACK_HARD: i32 = 101;

// Tasks.
pub const TASK_NONE: i32 = 0;
pub const TASK_WAIT: i32 = 1;
pub const TASK_STAY_FORMATION: i32 = 2;
pub const TASK_FLY_WAYPOINT: i32 = 3;
pub const TASK_DEFENCE: i32 = 4;
pub const TASK_DEFENDING: i32 = 5;
pub const TASK_ATTACK_AIR: i32 = 6;
pub const TASK_ATTACK_GROUND: i32 = 7;

/// A pilot's sub-skills (the runtime's native `nCreateSubSkills`, `ai.md`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SubSkills {
    pub gunnery: i32,
    pub sight: i32,
    pub courage: i32,
    pub flying: i32,
    pub sub_skill: i32,
    pub conv_ai: f64,
    pub wander_rate: f64,
    pub shooting_point: f64,
}

/// The pilots' random numbers (xorshift).
#[derive(Clone, Debug)]
pub struct Rnd(u64);

impl Rnd {
    pub fn new(seed: u64) -> Self {
        Rnd(seed | 1)
    }
    pub fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// `nextFloat(a, b)`.
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.uniform()
    }
    /// `nextInt(a, b)`, both inclusive.
    pub fn int(&mut self, a: i32, b: i32) -> i32 {
        a + ((self.uniform() * (b - a + 1) as f64) as i32).min(b - a)
    }
}

impl SubSkills {
    /// `nCreateSubSkills(skill)`: 0–3 points spread over gunnery, sight, courage and flying
    /// (a counter reaching 3 hands the point on to the next, flying's to gunnery's).
    pub fn create(skill: i32, rng: &mut Rnd) -> Self {
        let points = rng.int(0, 3);
        let mut c = [0i32; 4];
        for _ in 0..points {
            let i = rng.int(0, 3) as usize;
            c[i] += 1;
            if c[i] > 2 {
                c[(i + 1) % 4] += 1;
            }
        }
        let flying = c[3] + skill;
        let wander = rng.range(flying as f64, flying as f64 + 1.0);
        let gunnery = c[0] + skill;
        let sp = 5.2 - gunnery as f64;
        SubSkills {
            gunnery,
            sight: c[1] + skill,
            courage: c[2] + skill,
            flying,
            sub_skill: points + 4 * skill,
            conv_ai: (100.0 * c[0] as f64 + 300.0
                - 50.0 * c[3] as f64
                - 40.0 * rng.range(0.0, skill as f64 + 1.0))
            .max(200.0),
            wander_rate: 0.05 / (wander + 1.0) + 0.01,
            shooting_point: rng.range(-sp, sp),
        }
    }
}

/// `nShootingPoint(skill)`.
fn shooting_point(skill: i32, rng: &mut Rnd) -> f64 {
    rng.range(skill as f64 - 3.5, 3.5 - skill as f64)
}

/// `nSD(gunnery, flying, axis, t)`: the aim error, metres in the aiming plane.
pub fn aim_error(gunnery: i32, flying: i32, axis: i32, t_ms: u64) -> f64 {
    let k = (11 - (gunnery + flying)) as f64;
    let t = (t_ms & 0xffff) as f64 * 0.003;
    if axis != 0 {
        k * t.cos() * 0.3
    } else {
        k * t.sin()
    }
}

/// `nDanCoeff(dE, a, d)`: how much one look of an attacker adds to the danger felt.
pub fn danger_coeff(de: f64, a: f64, d: f64) -> f64 {
    let fa = (7.0e-5 * (a - 0.7)).max(0.0);
    let fd = (1500.0 - d).max(0.0);
    let fe = (1.0 + 0.00125 * de).clamp(0.8, 1.3);
    fd * fa * fe
}

/// Another aircraft as the pilot sees it this tick.
#[derive(Clone, Debug)]
pub struct Other {
    pub id: usize,
    pub pos: DVec3,
    pub vel: DVec3,
    pub ori: DQuat,
    /// Total rotation rate (`getW()`), body axes.
    pub w: DVec3,
    pub army: u8,
    /// Flying and not mortally damaged.
    pub ok: bool,
    pub fighter: bool,
    pub energy: f64,
    pub t_turn: f64,
    pub vmax_allowed: f64,
    /// Its flight (mission wing).
    pub wing: String,
    /// Busy with a maneuver of its own (not to be followed).
    pub busy: bool,
    /// Engine positions (body axes) and collision radius, for attacks on bombers; crew count.
    pub engines: Vec<DVec3>,
    pub radius: f64,
    pub crew: usize,
    pub stormovik: bool,
    pub bomber: bool,
    /// A transport (`TypeTransport`).
    pub transport: bool,
    /// Releasing bombs (wingmen follow the leader's release).
    pub bombs_out: bool,
    /// Who threatens it and how much (`danger`, `getDangerAggressiveness`).
    pub danger: Option<usize>,
    pub danger_aggr: f64,
    pub aoa: f64,
    pub half_span: f64,
    /// Smoking, burning or firing: easier to see; burning or firing (seen at night); firing
    /// its guns.
    pub conspicuous: bool,
    pub bright: bool,
    pub firing: bool,
    /// Load factor (g), and top speed at the best height (`VmaxH`, m/s).
    pub overload: f64,
    pub vmax_h: f64,
}

/// What the world offers a pilot this tick.
pub struct World<'a> {
    pub others: &'a [Other],
    /// Ground height (`HQ_Air`).
    pub height: &'a dyn Fn(f64, f64) -> f64,
    /// Current waypoint speed (m/s) and height, for speed mode 3.
    pub way_speed: f64,
    pub way_z: f64,
    /// Muzzle speed of the guns (m/s); `None` without ammunition.
    pub bullet_speed: Option<f64>,
    pub army: u8,
    pub my_id: usize,
    pub time_ms: u64,
    /// The ground target (`target_ground`).
    pub ground_target: Option<GroundTarget>,
    /// The torpedo on the racks, if that is what they hold.
    pub torpedo: Option<crate::weapons::TorpedoSpec>,
    /// Open water below us.
    pub over_water: bool,
    /// The cloud base (m), and the enemy the flight would give us (`setAAttackObject`).
    pub cloud_height: f64,
    pub attack_object: Option<usize>,
    /// Bombs left on the racks, and whether they are small (under 10 kg: cassette bombs).
    pub has_bombs: bool,
    pub small_bombs: bool,
    /// A guided bomb of ours is in flight (`typeGuidedBombCgetIsGuiding`).
    pub guiding: bool,
    /// Rockets left.
    pub has_rockets: bool,
    /// The current waypoint is a bombing point without a particular target, and the
    /// horizontal distance to it.
    pub bomb_point: Option<f64>,
    /// Open water at a point (`Landscape.isWater`), and the route's last waypoint.
    pub is_water: &'a dyn Fn(f64, f64) -> bool,
    pub last_way: Option<DVec3>,
    /// Aircraft fit to fly in our flight, whether we are its last, and the distance to the
    /// current waypoint (for `checkBlindSpots`).
    pub flight_size: usize,
    pub last_in_flight: bool,
    pub way_dist: f64,
    /// Sun, moon and the light's range (`vis`).
    pub light: &'a crate::vis::Light,
    /// The clouds, when drawn, for sight.
    pub sky: Option<&'a crate::clouds::Sky>,
    /// The flight's `outNum` (enemy fighters over our number, from `setEnemyFighters`) and
    /// where flight-mates last saw each enemy (`convPoint`: target → place, who, ms).
    pub out_num: i32,
    pub conv_points: Option<&'a std::collections::HashMap<usize, (DVec3, usize, u64)>>,
}

impl World<'_> {
    fn get(&self, id: usize) -> Option<&Other> {
        self.others.iter().find(|o| o.id == id)
    }
}

/// What a pilot's maneuver does to others, applied after the step.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// `incDangerAggressiveness(1, a, d, me)` on `target`.
    Danger {
        target: usize,
        a: f64,
        dist: f64,
        from: usize,
        de: f64,
    },
    /// `setAsDanger(me)` on `target` (being shot at).
    ShotAt { target: usize, from: usize },
    /// `Group.setEnemyConvPoint(target, me)`: where `target` was seen.
    ConvPoint {
        me: usize,
        target: usize,
        pos: DVec3,
    },
    /// The leader gave up the search: `target`'s flight is forgotten (`delAirGroup`) and the
    /// flight's `outNum` worked out again (`setEnemyFighters`).
    LostFlight { me: usize, target: usize },
}

pub struct Maneuver {
    pub skill: i32,
    pub sk: SubSkills,
    pub task: i32,
    maneuver: i32,
    pub mn_time: f64,
    program: [i32; 8],
    busy: bool,
    pub was_busy: bool,
    pub dont_switch: bool,
    first: bool,
    submaneuver: i32,
    sub_man_count: i32,
    subman_delay: i32,
    dont_change_subm: bool,
    speed_mode: i32,
    sm_const_speed: f64,
    sm_const_power: f64,
    tail_for_staying: Option<usize>,
    tail_offset: DVec3,
    max_g: f64,
    max_aoa: f64,
    check_ground: bool,
    /// `set_flags` asked for the controls to be centred (done at the next step).
    reset_controls: bool,
    frequent_control: bool,
    stallable: bool,
    corr_coeff: f64,
    corr_elev: f64,
    corr_aile: f64,
    pub danger_aggressiveness: f64,
    old_dan_coeff: f64,
    pub target: Option<usize>,
    pub danger: Option<usize>,
    bull_time: f64,
    follow_type: i32,
    bullet_delay: i32,
    sp: f64,
    shooting_point: f64,
    c_coeff: f64,
    /// The runtime's shared direction vector `Ve` (body axes) and its last value.
    ve: DVec3,
    old_ve: DVec3,
    vtarg: DVec3,
    da: f64,
    direction: f64,
    alt: f64,
    tick: u64,
    hash: u64,
    prev_vx: f64,
    forw_accel: f64,
    /// Guns held this step (trigger groups 0..3).
    pub triggers: [bool; 4],
    /// The pilot gave up and jumps (`hitDaSilk`); the caller bails the crew out.
    pub bail_out: bool,
    /// The aircraft this one keeps formation on, its slot (`followOffset`: back, right, down,
    /// metres) and the slow drift around it.
    pub leader: Option<usize>,
    pub follow_offset: DVec3,
    /// The attack on a bomber (`setBomberAttackType`): approach point and aim point in the
    /// target's frame, approach radius, firing window and its shrink per skill, aim wander.
    approach_v: DVec3,
    targ_v: DVec3,
    approach_r: f64,
    targ_y: f64,
    targ_z: f64,
    targ_ys: f64,
    targ_zs: f64,
    targ_dev: DVec3,
    targ_dev_new: DVec3,
    /// Where a covering wingman keeps relative to its leader (`spreadV3d`).
    pub spread: DVec3,
    /// The aircraft an escort stays near (`airClient` of `BE_NEAR`) and the circling phase.
    pub air_client: Option<usize>,
    /// Set when covering its leader it turns on the leader's attacker (`COVER`, `COVER_AGRESSIVE`:
    /// `speakCheckYour6`, `speakHelpFromAir`): the leader and the clock word placing the
    /// attacker from it. Taken by the caller.
    pub check_six: Option<(usize, String)>,
    /// An attack pass on the ground just ended (`speakEndGattack`'s call sites).
    pub end_gattack: bool,
    /// The player lags behind this leader: route speed at 0.7 throttle at most (`bSlowDown`).
    pub slow_down: bool,
    be_near_phase: i32,
    /// The class's kind (`TypeFighter`, `TypeStormovik`, `TypeDiveBomber`).
    pub fighter: bool,
    pub stormovik: bool,
    pub dive_bomber: bool,
    /// Bombs are going (`bombsOut`): trigger 3 is held for up to 128 control steps.
    pub bombs_out: bool,
    bombs_out_counter: i32,
    /// Ground attack state: passes flown, the run-in points, the strafing wander.
    pub gattack_counter: i32,
    random_val: f64,
    vxy: DVec3,
    const_vtarg: DVec3,
    const_vtarg1: DVec3,
    koeff: f64,
    man1_dist: f64,
    shooting_deviation: f64,
    wander: DVec3,
    wander_new: DVec3,
    /// Torpedo run: the side we come in from, and the aim's scatter.
    direc: bool,
    /// The torpedo gyro angle set for the next drop (`AS.torpedoGyroAngle`, degrees, + right).
    pub torpedo_gyro: f32,
    /// Control steps until the next rocket (`rocketsDelay`).
    rockets_delay: i32,
    /// Diving into the target (`kamikaze`).
    pub kamikaze: bool,
    /// Our place in the flight (`aircIndex`) and the side of a bracket attack (0 or 1).
    pub index: i32,
    pub bracket_side: i32,
    /// Approach points of the opening attacks (`scaledApproachV`, `tmpLoc`).
    scaled_approach: DVec3,
    tmp_loc: DVec3,
    gattack_target_hits: i32,
    /// Distance kept between steps (`dist`).
    dist: f64,
    /// The pilot is done with the waypoint (the caller moves on).
    pub next_waypoint: bool,
    follow_targ_shift: DVec3,
    follow_cur_shift: DVec3,
    sin_kren: f64,
    /// `setReadyToReturn` / `setReadyToDie`: damage or fuel sends the pilot home, or down.
    pub ready_to_return: bool,
    /// Its radiators work themselves (`isSelectionAllowsAutoRadiator`); else it sets them
    /// against overheating.
    pub auto_radiator: bool,
    /// Keep Ordnance (`bKeepOrdnance`): no jettisoning to fight.
    pub keep_ordnance: bool,
    /// Drop Bombs On My Command with bombs aboard (`CT.dropWithPlayer`): no bombing run of its
    /// own, formation instead.
    pub drop_with_player: bool,
    pub ready_to_die: bool,
    /// `EMERGENCY_LANDING` (49): glide ratio, reach, the search centre, spiral phase and
    /// radius, the chosen point and its quality.
    kmax: f64,
    rmax: f64,
    rmin: f64,
    el_vtarg: DVec3,
    el_phase: f64,
    el_radius: f64,
    el_point: DVec3,
    point_quality: i32,
    prev_wy: f64,
    aw_y: f64,
    /// Stopped on the ground after an emergency landing (`setStationedOnGround`).
    pub stationed: bool,
    /// `lookAroundTime` (ms): when a lone fighter next glances round (`checkBlindSpots`).
    look_around: Option<u64>,
    /// `RANDOM_EVASION` (67): the control offsets drawn each round.
    ra_ail: f64,
    ra_rud: f64,
    ra_elev: f64,
    bank_angle: f64,
    desired_alt: f64,
    /// `SEEK` (99): the target given up on, where we think it is and how it moves, and the
    /// time we give the search (s of the maneuver clock).
    old_target: Option<usize>,
    last_known: DVec3,
    seek_v: DVec3,
    time_to_search: f64,
    old_error: f64,
    tmpi: i32,
    pub rnd: Rnd,
}

impl Maneuver {
    pub fn new(skill: u8, seed: u64) -> Self {
        let skill = skill.min(3) as i32;
        let mut rnd = Rnd::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA11);
        let sk = SubSkills::create(skill, &mut rnd);
        let c_coeff = (0.01 * sk.courage as f64 + rnd.range(0.93, 0.98)).min(1.01);
        Maneuver {
            skill,
            sk,
            task: TASK_FLY_WAYPOINT,
            maneuver: WAYPOINT,
            mn_time: 0.0,
            program: [0; 8],
            busy: false,
            was_busy: false,
            dont_switch: false,
            first: true,
            submaneuver: 0,
            sub_man_count: 0,
            subman_delay: 0,
            dont_change_subm: false,
            speed_mode: 3,
            sm_const_speed: 90.0,
            sm_const_power: 0.7,
            tail_for_staying: None,
            tail_offset: DVec3::ZERO,
            max_g: 3.5,
            max_aoa: 15.0,
            check_ground: true,
            reset_controls: false,
            frequent_control: true,
            stallable: true,
            corr_coeff: 0.0,
            corr_elev: 0.0,
            corr_aile: 0.0,
            danger_aggressiveness: 0.0,
            old_dan_coeff: 0.0,
            target: None,
            danger: None,
            bull_time: 0.0015,
            follow_type: 0,
            bullet_delay: 0,
            sp: 0.0,
            shooting_point: 0.0,
            c_coeff,
            ve: DVec3::X,
            old_ve: DVec3::X,
            vtarg: DVec3::X,
            da: 0.0,
            direction: 0.0,
            alt: 1000.0,
            tick: 0,
            hash: seed,
            prev_vx: 0.0,
            forw_accel: 0.0,
            triggers: [false; 4],
            bail_out: false,
            leader: None,
            follow_offset: DVec3::new(25.0, 25.0, 0.0),
            approach_v: DVec3::ZERO,
            targ_v: DVec3::ZERO,
            approach_r: 150.0,
            targ_y: 10.0,
            targ_z: 10.0,
            targ_ys: 2.0,
            targ_zs: 2.0,
            targ_dev: DVec3::ZERO,
            targ_dev_new: DVec3::ZERO,
            spread: DVec3::ZERO,
            air_client: None,
            check_six: None,
            end_gattack: false,
            slow_down: false,
            be_near_phase: 0,
            fighter: false,
            stormovik: false,
            dive_bomber: false,
            bombs_out: false,
            bombs_out_counter: 0,
            gattack_counter: 0,
            random_val: 0.0,
            vxy: DVec3::ZERO,
            const_vtarg: DVec3::ZERO,
            const_vtarg1: DVec3::ZERO,
            koeff: 800.0,
            man1_dist: 50.0,
            shooting_deviation: 6.0,
            wander: DVec3::ZERO,
            wander_new: DVec3::ZERO,
            direc: false,
            torpedo_gyro: 0.0,
            rockets_delay: 0,
            kamikaze: false,
            index: 0,
            bracket_side: 0,
            scaled_approach: DVec3::ZERO,
            tmp_loc: DVec3::ZERO,
            gattack_target_hits: 0,
            dist: 0.0,
            next_waypoint: false,
            follow_targ_shift: DVec3::ZERO,
            follow_cur_shift: DVec3::ZERO,
            sin_kren: 0.0,
            ready_to_return: false,
            keep_ordnance: false,
            drop_with_player: false,
            auto_radiator: true,
            ready_to_die: false,
            kmax: 10.0,
            rmax: 0.0,
            rmin: 0.0,
            el_vtarg: DVec3::ZERO,
            el_phase: 0.0,
            el_radius: 50.0,
            el_point: DVec3::ZERO,
            point_quality: -1,
            prev_wy: 0.0,
            aw_y: 0.0,
            stationed: false,
            look_around: None,
            ra_ail: 0.0,
            ra_rud: 0.0,
            ra_elev: 0.0,
            bank_angle: 0.0,
            desired_alt: 0.0,
            old_target: None,
            last_known: DVec3::ZERO,
            seek_v: DVec3::ZERO,
            time_to_search: 0.0,
            old_error: 0.0,
            tmpi: 0,
            rnd,
        }
    }

    /// Height over the ground at the last step (`Alt`).
    pub fn alt(&self) -> f64 {
        self.alt
    }

    pub fn get_maneuver(&self) -> i32 {
        self.maneuver
    }
    pub fn is_busy(&self) -> bool {
        self.busy
    }
    pub fn set_busy(&mut self, b: bool) {
        self.busy = b;
    }
    pub fn first(&self) -> bool {
        self.first
    }

    /// Whether the ported autopilot flies this step (waypoint and formation flight).
    pub fn delegate(&self) -> bool {
        matches!(self.maneuver, NONE | WAYPOINT | TAKEOFF)
    }

    fn is_tick(&self, n: u64, k: u64) -> bool {
        (self.tick + self.hash) % n == k
    }

    pub fn set_maneuver(&mut self, m: i32) {
        if self.maneuver == PULL_UP_EMERGENCY || self.maneuver == PILOT_DEAD {
            return;
        }
        if m != PILOT_DEAD && self.maneuver == TAKEOFF {
            return;
        }
        // Holding the bombs for the player: its own run (43) becomes formation, which it keeps.
        let m = if self.drop_with_player && m == 43 {
            FOLLOW
        } else {
            m
        };
        if self.drop_with_player && m == NONE && self.maneuver == FOLLOW {
            return;
        }
        let old = self.maneuver;
        self.maneuver = m;
        if old != m {
            self.set_flags();
        }
    }

    pub fn pop(&mut self) {
        if self.maneuver == PILOT_DEAD {
            return;
        }
        // Landing, the ditch, parking and a kamikaze run cannot be popped out of.
        if self.program[0] != PILOT_DEAD && matches!(self.maneuver, 26 | 66 | 69 | 46) {
            return;
        }
        let old = self.maneuver;
        self.maneuver = self.program[0];
        self.program.copy_within(1.., 0);
        self.program[7] = 0;
        if old != self.maneuver {
            self.set_flags();
        }
    }

    fn safe_pop(&mut self) {
        self.dont_change_subm = true;
        self.pop();
        self.dont_change_subm = true;
    }

    /// The maneuvers queued after this one.
    pub fn stack(&self) -> &[i32] {
        let n = self.program.iter().position(|&m| m == 0).unwrap_or(8);
        &self.program[..n]
    }

    pub fn clear_stack(&mut self) {
        self.program = [0; 8];
    }

    pub fn push(&mut self, m: i32) {
        self.program.copy_within(0..7, 1);
        self.program[0] = m;
    }

    pub fn push_current(&mut self) {
        self.push(self.maneuver);
    }

    pub fn set_task(&mut self, t: i32) {
        self.task = t;
    }

    fn set_speed_mode(&mut self, m: i32) {
        self.speed_mode = m;
    }

    fn set_flags(&mut self) {
        let m = self.maneuver;
        self.mn_time = 0.0;
        self.sp = shooting_point(self.skill, &mut self.rnd);
        self.shooting_point = self.sp;
        if !self.dont_change_subm {
            self.speed_mode = 3;
            self.first = true;
            self.submaneuver = 0;
            self.sub_man_count = 0;
        }
        self.dont_change_subm = false;
        self.reset_controls = !matches!(m, 48 | 0 | 26 | 64 | 102 | 44);
        self.check_ground = !matches!(
            m,
            20 | 25 | 102 | 1 | 26 | 69 | 44 | 49 | 43 | 50 | 51 | 73 | 46 | 84 | 64 | 95 | 100
        );
        self.frequent_control = matches!(
            m,
            24 | 53
                | 68
                | 59
                | 82
                | 8
                | 55
                | 27
                | 62
                | 63
                | 25
                | 102
                | 43
                | 50
                | 65
                | 44
                | 21
                | 64
                | 69
                | 76
                | 74
                | 75
                | 80
                | 87
                | 77
                | 99
                | 83
                | 100
                | 101
                | 98
        );
        self.stallable = !matches!(
            m,
            44 | 1 | 48 | 0 | 26 | 69 | 64 | 43 | 50 | 51 | 52 | 47 | 71 | 72 | 102
        );
        if matches!(
            m,
            44 | 1
                | 26
                | 69
                | 64
                | 2
                | 84
                | 57
                | 60
                | 61
                | 43
                | 50
                | 51
                | 52
                | 47
                | 29
                | 71
                | 72
                | 88
                | 89
                | 90
                | 91
                | 86
                | 102
        ) {
            self.busy = true;
        }
    }

    /// `decDangerAggressiveness`, every tick.
    fn dec_danger(&mut self) {
        self.danger_aggressiveness = (self.danger_aggressiveness - 0.01).max(0.0);
        self.old_dan_coeff = (self.old_dan_coeff - 0.005).max(0.0);
    }

    /// Whether `incDangerAggressiveness` would take `from` as a new danger (the case where the
    /// runtime first asks `checkDefense`).
    pub fn new_danger(&self, a: f64, d: f64, from: usize, de: f64) -> bool {
        (self.danger.is_none() || danger_coeff(de, a, d) > self.old_dan_coeff)
            && self.danger != Some(from)
    }

    /// `incDangerAggressiveness(1, a, d, from)`: `de` is the attacker's energy lead (kgm/kg).
    pub fn inc_danger(&mut self, a: f64, d: f64, from: usize, de: f64) {
        let k = danger_coeff(de, a, d);
        if self.danger.is_none() || k > self.old_dan_coeff {
            self.danger = Some(from);
        }
        self.old_dan_coeff = k;
        self.danger_aggressiveness = (self.danger_aggressiveness + k).min(1.0);
    }
}

/// The flight model as the maneuvers see it (the runtime's `Or`, `W`, `Vwld`, `CT`).
struct Fm<'a> {
    s: &'a mut Sim,
    ct: &'a mut Inputs,
}

impl Fm<'_> {
    fn kren(&self) -> f64 {
        self.s.bank_deg()
    }
    fn tangage(&self) -> f64 {
        (self.s.ori * DVec3::X)
            .z
            .clamp(-1.0, 1.0)
            .asin()
            .to_degrees()
    }
    /// `Or.getYaw()`: degrees counter-clockwise from east, 0..360.
    fn yaw(&self) -> f64 {
        let f = self.s.ori * DVec3::X;
        f.y.atan2(f.x).to_degrees().rem_euclid(360.0)
    }
    /// `Or.getPitch()`: 360 + tangage (below 360 means nose down).
    fn get_pitch(&self) -> f64 {
        360.0 + self.tangage()
    }
    fn to_body(&self, v: DVec3) -> DVec3 {
        self.s.ori.inverse() * v
    }
    /// `getW()`: the total rate.
    fn get_w(&self) -> DVec3 {
        self.s.w + self.s.wtrue
    }
    fn speed(&self) -> f64 {
        self.s.vel.length()
    }
    fn aoa(&self) -> f64 {
        self.s.aoa
    }
    fn aoa_crit(&self) -> f64 {
        self.s.ac.wing.cfg[0].aoa_crit_h
    }
    fn aos(&self) -> f64 {
        let v = self.to_body(self.s.vel);
        v.y.atan2(v.x).to_degrees()
    }
    fn overload(&self) -> f64 {
        self.s.overload
    }
    fn energy(&self) -> f64 {
        9.81 * self.s.pos.z + 0.5 * self.s.vel.length_squared()
    }
    /// `Or.increment(y, p, r)`: `Rz(−y)·Ry(−p)·Rx(r)` in the body frame (degrees).
    fn or_increment(&mut self, y: f64, p: f64, r: f64) {
        let q = DQuat::from_rotation_z(-y.to_radians())
            * DQuat::from_rotation_y(-p.to_radians())
            * DQuat::from_rotation_x(r.to_radians());
        self.s.ori = (self.s.ori * q).normalize();
    }
    /// The heading-only frame (`tmpOr.setYPR(Or.getYaw(), 0, 0)`).
    fn level_frame(&self) -> DQuat {
        DQuat::from_rotation_z(self.yaw().to_radians())
    }
}

/// `rotCoord`: a vector turned by `a` radians about the vertical.
fn rot_z(v: DVec3, a: f64) -> DVec3 {
    DVec3::new(
        v.x * a.cos() - v.y * a.sin(),
        v.x * a.sin() + v.y * a.cos(),
        v.z,
    )
}

/// A ground target as the AI sees it: where it is and goes, its collision radius, whether it is
/// a ship, and whether it never moves (a stationary object).
#[derive(Clone, Copy, Debug)]
pub struct GroundTarget {
    pub pos: DVec3,
    pub vel: DVec3,
    /// Heading, radians anticlockwise from east.
    pub yaw: f64,
    pub radius: f64,
    pub ship: bool,
    pub fixed: bool,
}

fn kren_deg(fm: &Fm) -> f64 {
    fm.kren()
}

/// Wraps degrees into −180..180.
fn wrap180(a: f64) -> f64 {
    let a = a.rem_euclid(360.0);
    if a > 180.0 {
        a - 360.0
    } else {
        a
    }
}

impl Maneuver {
    /// One simulation step: the runtime's `Maneuver.update` for the maneuvers ported here.
    /// `ct` holds the controls (the caller flies with them unless `delegate()`).
    pub fn update(&mut self, s: &mut Sim, ct: &mut Inputs, world: &World, dt: f64) -> Vec<Message> {
        let mut out = Vec::new();
        self.tick += 1;
        self.dec_danger();
        // Forward acceleration in g (the runtime's `getForwAccel`).
        let vx = (s.ori.inverse() * s.vel).x;
        self.forw_accel = (vx - self.prev_vx) / dt.max(1e-3) / 9.81;
        self.prev_vx = vx;
        // Pitch acceleration (`getAW().y`), every tick.
        let wy = (s.w + s.wtrue).y;
        self.aw_y = (wy - self.prev_wy) / dt.max(1e-3);
        self.prev_wy = wy;
        // Height over the ground here and 3 s ahead.
        let h = (world.height)(s.pos.x, s.pos.y).max((world.height)(
            s.pos.x + 3.0 * s.vel.x,
            s.pos.y + 3.0 * s.vel.y,
        ));
        self.alt = s.pos.z - h;
        let mut fm = Fm { s, ct };
        if !fm.s.on_ground && self.alt > 8.0 {
            let crit = fm.aoa_crit();
            if fm.aoa() > crit - 2.0 {
                fm.or_increment(0.0, 0.05 * (crit - 2.0 - fm.aoa()), 0.0);
            }
            if fm.aoa() < -5.0 {
                fm.or_increment(0.0, 0.05 * (-5.0 - fm.aoa()), 0.0);
            }
        }
        if !(self.frequent_control || self.is_tick(4, 0)) {
            return out;
        }
        // The runtime advances its timers and control rates by one tick's time even when the
        // controls only run every fourth tick (`mn_time += dt`).
        let dt4 = dt;
        self.triggers = [false; 4];
        // `turnOffTheWeapon`: a release holds the bomb trigger until the stick is gone.
        if self.bombs_out {
            self.bombs_out_counter += 1;
            if self.bombs_out_counter > 128 || !world.has_bombs {
                self.bombs_out_counter = 0;
                self.bombs_out = false;
            }
            self.triggers[3] = world.has_bombs;
        }
        if self.reset_controls {
            self.reset_controls = false;
            fm.ct.aileron = 0.0;
            fm.ct.elevator = 0.0;
            fm.ct.rudder = 0.0;
            fm.ct.flaps = 0.0;
            fm.ct.brakes = 0.0;
            fm.ct.airbrake = 0.0;
        }
        self.max_g = 3.5 + self.skill as f64 * 0.5;
        if self.mn_time > 10.0 && fm.aoa() > fm.aoa_crit() + 5.0 && self.stallable && self.alt > 5.0
        {
            self.dont_change_subm = true;
            self.set_maneuver(STALL);
        }
        let vmax_allowed = fm.s.ac.vmax_allowed;
        if fm.speed() > vmax_allowed * 0.85 {
            self.set_speed_mode(7);
            self.sm_const_power = 0.78;
            if fm.speed() > vmax_allowed * self.c_coeff {
                self.set_speed_mode(8);
                if self.maneuver != SMOOTH_LEVEL {
                    self.push_current();
                    self.set_maneuver(SMOOTH_LEVEL);
                }
            }
        }
        self.step_maneuver(&mut fm, world, dt4, &mut out);
        if self.check_ground && !self.delegate() {
            self.check_ground_step(&mut fm, world, dt4);
        }
        if !self.delegate() {
            self.speed_control(&mut fm, world, dt4);
            fm.ct.aileron = fm.ct.aileron.clamp(-1.0, 1.0);
            fm.ct.elevator = fm.ct.elevator.clamp(-1.0, 1.0);
            fm.ct.rudder = fm.ct.rudder.clamp(-1.0, 1.0);
        }
        self.first = false;
        self.mn_time += dt4;
        self.was_busy = self.busy;
        out
    }
}

impl Maneuver {
    /// Points `ve` at a world direction (body axes, normalised).
    fn aim(&mut self, fm: &Fm, world_dir: DVec3) {
        self.ve = fm.to_body(world_dir).normalize_or(DVec3::X);
    }

    /// `turnToDirection`.
    fn turn_to_direction(&mut self, fm: &mut Fm, dt: f64) {
        let ve = self.ve;
        let kren = fm.kren();
        fm.ct.aileron = if ve.y.abs() > 0.1 {
            -ve.y.atan2(ve.z)
        } else {
            -ve.y.atan2(ve.x)
        } - 0.016 * kren;
        fm.ct.rudder = -10.0 * ve.y.atan2(ve.x);
        if fm.ct.rudder * fm.s.w.z > 0.0 {
            fm.s.w.z = 0.0;
        } else {
            fm.s.w.z *= 1.04;
        }
        let mut want = ve.z.atan2(ve.x);
        if ve.y.abs() < 0.002 && ve.z.abs() < 0.002 {
            want = 0.0;
        }
        if ve.x < 0.0 {
            want = 1.0;
        } else {
            if want * fm.s.w.y > 0.0 {
                fm.s.w.y = 0.0;
            }
            if want < 0.0 {
                if fm.overload() < 0.1 {
                    want = 0.0;
                }
                if fm.ct.elevator > 0.0 {
                    fm.ct.elevator = 0.0;
                }
            } else if fm.ct.elevator < 0.0 {
                fm.ct.elevator = 0.0;
            }
        }
        if !(fm.overload() > self.max_g) && !(fm.aoa() > self.max_aoa) && !(fm.ct.elevator > want) {
            fm.ct.elevator += 0.3 * dt;
        } else {
            fm.ct.elevator -= 0.3 * dt;
        }
    }

    /// `farTurnToDirection(k)`: banked turns towards far points, blending to direct pointing as the
    /// heading comes round.
    fn far_turn_to_direction(&mut self, fm: &mut Fm, k: f64) {
        let ve = self.ve;
        let side = fm.s.ori * DVec3::X.cross(ve);
        let w = fm.s.w;
        let gw = fm.get_w();
        let (kren, tang) = (fm.kren(), fm.tangage());
        fm.ct.rudder = -10.0 * ve.y.atan2(ve.x) + w.y;
        let bank = (fm.speed() / fm.s.ac.vmax.max(1.0) * 45.0).min(85.0);
        let fwd = ve.x.max(0.0);
        let bank_ail = if side.z >= 0.0 {
            -0.02 * (bank + kren) * (1.0 - fwd) - 0.05 * tang + w.x
        } else {
            -0.02 * (-bank + kren) * (1.0 - fwd) + 0.05 * tang + w.x
        };
        let mut point_ail = -ve.y.atan2(ve.x) - 0.016 * kren + w.x;
        let bank_elev = -0.1 * (fm.aoa() - 10.0) + 0.5 * gw.y;
        let point_elev = if ve.z > 0.0 {
            -0.1 * (fm.aoa() - k) + 0.5 * gw.y
        } else {
            ve.z + 0.5 * gw.y
        };
        if ve.y.abs() < 0.002 {
            point_ail = 0.0;
            fm.ct.rudder = 0.0;
        }
        let wd = fm.s.ori * ve;
        let hdg = wd.y.atan2(wd.x) * 180.0 / 3.1415;
        let mut blend = 1.0 - (hdg - fm.yaw()).abs() * 0.01;
        if blend < 0.0 || ve.x < 0.0 {
            blend = 0.0;
        }
        fm.ct.aileron = blend * point_ail + (1.0 - blend) * bank_ail;
        fm.ct.elevator = blend * point_elev + (1.0 - blend) * bank_elev;
    }

    /// `attackTurnToDirection` (`hard == false`) and `attackTurn` (`hard`): the gunnery turn.
    fn attack_turn(&mut self, fm: &mut Fm, dist: f64, dt: f64, rate: f64, hard: bool) {
        if self.ve.x < 0.01 {
            self.ve.x = 0.01;
        }
        if self.sub_man_count == 0 {
            self.old_ve = self.ve;
        }
        let (ve, old) = (self.ve, self.old_ve);
        let kren = fm.kren();
        let w = fm.s.w;
        if ve.x > 0.95 {
            let r_gain = if hard { -10.0 } else { -30.0 };
            fm.ct.rudder = r_gain * ve.y.atan2(ve.x) + 1.5 * (ve.y - old.y);
            let elev;
            if !(ve.z > 0.0) && !(fm.ct.rudder > 0.9) {
                elev = 5.0 * ve.z.atan2(ve.x) + 6.0 * (ve.z - old.z);
                fm.ct.aileron = -5.0 * ve.y.atan2(ve.x) - 0.02 * kren + 5.0 * w.x;
            } else {
                elev = 10.0 * ve.z.atan2(ve.x) + 6.0 * (ve.z - old.z);
                fm.ct.aileron = if hard {
                    -10.0 * ve.y.atan2(ve.x)
                } else {
                    -30.0 * ve.y.atan2(ve.x) - 0.02 * kren + 5.0 * w.x
                };
            }
            if ve.x > 1.0 - 0.005 * self.skill as f64 {
                // Nearly on target: the nose is eased onto it.
                let before = fm.s.ori;
                fm.or_increment(
                    ve.y.atan2(ve.x).to_degrees(),
                    ve.z.atan2(ve.x).to_degrees(),
                    0.0,
                );
                let toward = fm.s.ori;
                fm.s.ori = before.slerp(toward, 0.1).normalize();
            }
            let e = &mut fm.ct.elevator;
            if (*e - elev).abs() < rate * dt {
                *e = elev;
            } else if *e < elev {
                *e += rate * dt;
            } else {
                *e -= rate * dt;
            }
        } else {
            fm.ct.flaps = if self.skill >= 2 && ve.z > 0.5 && dist < 600.0 {
                0.1
            } else {
                0.0
            };
            let k = (0.6 - ve.z).max(0.0);
            fm.ct.rudder = -30.0 * ve.y.atan2(ve.x) * k + (ve.y - old.y) * ve.x + 0.5 * w.z;
            let mut elev = if ve.z > 0.0 {
                (10.0 * ve.z.atan2(ve.x) + 6.0 * (ve.z - old.z) + 0.5 * w.y).max(0.0)
            } else {
                -5.0 * ve.z.atan2(ve.x) + 6.0 * (ve.z - old.z) + 0.5 * w.y
            };
            fm.ct.aileron = -20.0 * ve.y.atan2(ve.z) - 0.05 * kren + 5.0 * w.x;
            if elev < 0.0 {
                elev = 0.0;
            }
            let e = &mut fm.ct.elevator;
            if (*e - elev).abs() < rate * dt {
                *e = elev;
            } else if *e < elev {
                *e += 0.3 * dt;
            } else {
                *e -= 0.3 * dt;
            }
        }
        let lim = (0.054 * (600.0 - dist)).max(4.0).min(fm.aoa_crit());
        if fm.aoa() > lim - 1.5 {
            fm.or_increment(0.0, 0.16 * (lim - 1.5 - fm.aoa()), 0.0);
        }
        if fm.aoa() < -5.0 {
            fm.or_increment(0.0, 0.12 * (-5.0 - fm.aoa()), 0.0);
        }
        self.old_ve = self.ve;
        self.sub_man_count += 1;
        fm.s.w.x *= 0.95;
    }

    /// `turnBaby`: the hard attack's turn.
    fn turn_baby(&mut self, fm: &mut Fm, dt: f64, rate: f64) {
        if self.ve.x < 0.01 {
            self.ve.x = 0.01;
        }
        if self.sub_man_count == 0 {
            self.old_ve = self.ve;
        }
        let (ve, old) = (self.ve, self.old_ve);
        fm.ct.rudder = -3.0 * ve.y.atan2(ve.x) + 0.05 * (ve.y - old.y);
        let want = 10.0 * ve.z.atan2(ve.x) + 6.0 * (ve.z - old.z);
        fm.ct.aileron = -3.0 * ve.y.atan2(ve.x) - 0.006 * fm.kren() + 0.3 * fm.s.w.x;
        let e = &mut fm.ct.elevator;
        if (*e - want).abs() < rate * dt {
            *e = want;
        } else if *e < want {
            *e += rate * dt;
        } else {
            *e -= 0.2 * rate * dt;
        }
        self.old_ve = self.ve;
    }

    /// `setTurn(x, y, z)`: full power towards a point in the heading frame.
    fn set_turn(&mut self, fm: &mut Fm, x: f64, y: f64, z: f64) {
        fm.ct.throttle = 1.1;
        self.set_speed_mode(11);
        let d = fm.level_frame() * DVec3::new(x, y, z);
        self.aim(fm, d);
        self.far_turn_to_direction(fm, 10.0);
    }

    /// Whether the segment from the aircraft to `to` meets the ground (sampled).
    fn ray_hits_ground(fm: &Fm, world: &World, to: DVec3) -> bool {
        let from = fm.s.pos;
        (1..=16).any(|i| {
            let p = from.lerp(to, i as f64 / 16.0);
            p.z < (world.height)(p.x, p.y)
        })
    }

    /// `doGroundCheckFront`: the ground ahead along the flight path; an emergency pull-up if it
    /// is there.
    fn ground_check_front(&mut self, fm: &mut Fm, world: &World, mass_k: f64) -> bool {
        if self.maneuver == PULL_UP && (fm.get_pitch() < 360.0 || fm.s.vel.z < 0.0) {
            return false;
        }
        let v = fm.s.vel;
        let vh = v.truncate().length();
        let side = (fm.get_w().z * 2000.0).clamp(-500.0, 500.0);
        let k = match self.task {
            3 => 1.5,
            _ => 1.0,
        };
        let mut reach = ((vh * 20.0 * mass_k - side.abs()) * k)
            .max(800.0)
            .min(2500.0);
        let mut down = (-10.0 - v.z.max(0.0)).max(-30.0);
        if let Some(t) = self.target.and_then(|t| world.get(t)) {
            let rel = fm.to_body(fm.s.pos - t.pos).normalize_or_zero();
            if rel.x < -0.97 {
                reach = 50.0;
                down = 0.0;
            }
        }
        let pitch = fm.tangage().max(0.0);
        let frame = fm.level_frame() * DQuat::from_rotation_y(-pitch.to_radians());
        let to = fm.s.pos + frame * DVec3::new(reach, side, down);
        if Self::ray_hits_ground(fm, world, to) {
            self.push_current();
            self.push(PULL_UP_EMERGENCY);
            self.pop();
            return true;
        }
        false
    }

    /// `doCheckGround`: blend the controls towards a climb as the ground comes close.
    fn check_ground_step(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        if fm.s.on_ground {
            self.check_ground = false;
            self.pop();
            return;
        }
        let mass_k = 3.0e-4 * fm.s.mass();
        let (mut sink_k, mut floor) = (10.0, 80.0);
        if self.maneuver == FOLLOW {
            sink_k = 15.0;
            floor = 120.0;
        }
        if self.alt < 2000.0 && self.is_tick(16, 0) && self.ground_check_front(fm, world, mass_k) {
            return;
        }
        if self.maneuver == GAIN || self.maneuver == PULL_UP {
            return;
        }
        let reach = -fm.s.vel.z * sink_k * mass_k;
        let vmax_allowed = fm.s.ac.vmax_allowed;
        let over = (1.0 + 7.0 * ((fm.s.ias - vmax_allowed) / vmax_allowed)).clamp(0.0, 1.0);
        let (mut k, mut el, mut ai) = (0.0, 0.0, 0.0);
        if reach > self.alt || self.alt < floor || over > 0.0 {
            self.alt = self.alt.max(0.001);
            k = ((reach - self.alt) / self.alt).clamp(0.0, 1.0).max(over);
            el = (-0.12 * (fm.tangage() - 5.0) + 3.0 * fm.s.w.y).clamp(-2.0, 2.0);
            ai = (-0.07 * fm.kren() + 3.0 * fm.s.w.x).clamp(-2.0, 2.0);
        }
        let decay = 1.0 - 0.2 * dt;
        if self.corr_coeff < k {
            self.corr_coeff = k;
        }
        if self.corr_coeff > k {
            self.corr_coeff *= decay;
        }
        let follow = |c: &mut f64, v: f64| {
            if (v < 0.0 && *c > v) || (v >= 0.0 && *c < v) {
                *c = v;
            } else {
                *c *= decay;
            }
        };
        follow(&mut self.corr_elev, el);
        follow(&mut self.corr_aile, ai);
        let c = self.corr_coeff;
        fm.ct.aileron = c * self.corr_aile + (1.0 - c) * fm.ct.aileron;
        fm.ct.elevator = c * self.corr_elev + (1.0 - c) * fm.ct.elevator;
        if self.alt < 15.0 && fm.s.vel.z < 0.0 {
            fm.s.vel.z *= 0.85;
        }
        if -fm.s.vel.z * 2.5 > self.alt || self.alt < 20.0 / (self.skill as f64 + 1.0) {
            if matches!(
                self.maneuver,
                27 | 43 | 21 | 24 | 68 | 53 | 65 | 76 | 74 | 75
            ) {
                self.push_current();
            }
            self.push(PULL_UP);
            self.pop();
            self.submaneuver = 0;
            self.sub_man_count = 0;
        }
        fm.s.w.x *= 0.95;
    }

    /// `setSpeedControl`: the throttle by speed mode.
    fn speed_control(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let ias = fm.s.ias;
        let mut wep = false;
        let p: f64 = match self.speed_mode {
            1 | 10 => match self.tail_for_staying.and_then(|t| world.get(t)) {
                None => 1.0,
                Some(t) => {
                    let off = t.ori * self.tail_offset;
                    let rel = t.pos + off - fm.s.pos;
                    let up = rel.z;
                    let body = fm.to_body(rel);
                    let ahead = body.x;
                    let mut k = (0.005 * (200.0 - rel.length()))
                        .max(body.normalize_or_zero().x)
                        .max(0.0);
                    k *=
                        fm.s.vel
                            .normalize_or_zero()
                            .dot(t.vel.normalize_or_zero())
                            .max(0.0);
                    if k > 0.0 && ahead < 1000.0 {
                        let ahead = ahead.min(300.0);
                        let base = 0.6;
                        let pos_term = if self.speed_mode == 1 {
                            if ahead > 0.0 {
                                0.007 * ahead + 0.005 * up
                            } else {
                                0.03 * ahead + 0.001 * up
                            }
                        } else if ahead > 0.0 {
                            0.01 * ahead + 0.07 * up
                        } else {
                            0.03 * ahead + 0.001 * up
                        };
                        let dv = fm.speed() - t.vel.length();
                        if dv > 27.0 {
                            if self.speed_mode == 1 {
                                fm.ct.flaps = 1.0;
                            } else {
                                fm.s.vel *= 0.98;
                            }
                            0.0
                        } else {
                            if self.speed_mode == 1 {
                                fm.ct.flaps = (0.02 * dv - 0.02 * ahead).clamp(0.0, 1.0);
                            } else {
                                let k = (1.0 - 0.02 * (0.02 * dv - 0.02 * ahead)).clamp(0.98, 1.0);
                                fm.s.vel *= k;
                            }
                            base + pos_term - 0.3 * dv
                        }
                    } else {
                        1.1
                    }
                }
            },
            2 => match self.tail_for_staying.and_then(|t| world.get(t)) {
                Some(t) => {
                    1.0 - 8.0e-5
                        * (0.5 * fm.s.vel.length_squared()
                            - 9.8 * self.ve.z
                            - 0.5 * t.vel.length_squared())
                }
                None => 1.0,
            },
            3 => {
                let ws = if world.way_speed < 10.0 {
                    1.7 * fm.s.ac.vmin
                } else {
                    world.way_speed
                };
                let mut p = 0.2 + 0.8 * (ws / fm.s.ac.vmax_h.max(1.0)).powf(1.5);
                p += 0.1 * (ws - ias) - 3.0 * self.forw_accel;
                if self.slow_down && p > 0.7 {
                    p = 0.7;
                }
                if fm.s.pos.z < world.way_z - 70.0 {
                    p += world.way_z - 70.0 - fm.s.pos.z;
                }
                p.min(0.9).max(0.35)
            }
            4 => (fm.ct.throttle
                + (0.02 * (self.sm_const_speed - ias) - 1.5 * self.forw_accel) * dt)
                .min(1.0),
            5 => {
                fm.ct.flaps = 1.0;
                fm.ct.throttle
                    + (0.02 * (1.3 * fm.s.ac.vmin_flaps - ias) - 1.5 * self.forw_accel) * dt
            }
            6 => 1.0,
            7 => self.sm_const_power,
            8 => 0.0,
            9 | 11 => {
                wep = true;
                1.1
            }
            _ => return,
        };
        fm.ct.wep = wep;
        // `getAIOverheatFactor`: the hottest engine's oil or water over its critical
        // temperature, as a fraction (-1 when cold). Past the speed mode's margin the pilot
        // throttles back by 15 × the excess and, without automatic radiators, opens them to
        // 0.1 + 75 × the excess (at once when opening, else every 1024 or 2048 ticks by skill);
        // below it, closes them again.
        let heat =
            fm.s.engines
                .iter()
                .zip(&fm.s.ac.engines)
                .map(|(e, q)| {
                    let oil = if q.t_oil_crit > 0.0 {
                        e.t_oil_out / q.t_oil_crit - 1.0
                    } else {
                        -1.0
                    };
                    let water = if q.t_water_crit > 0.0 {
                        e.t_water / q.t_water_crit - 1.0
                    } else {
                        -1.0
                    };
                    oil.max(water)
                })
                .fold(-1.0, f64::max);
        let margin = match self.speed_mode {
            3 => -0.1,
            6 => 0.0,
            9 => 0.03,
            11 => 0.04,
            _ => -0.05,
        };
        let mut p = p;
        let every = if self.skill >= 2 { 1024 } else { 2048 };
        let rad =
            fm.s.engines
                .first()
                .and_then(|e| e.radiator_manual)
                .unwrap_or(0.0);
        if heat > margin {
            if heat > 0.0 && self.speed_mode != 10 {
                p *= 1.0 - 15.0 * heat;
            }
            if !self.auto_radiator {
                let want = if heat > 0.0 { 0.1 + 75.0 * heat } else { 0.1 };
                let every = if want > rad { 16 } else { every };
                if self.is_tick(every, 0) {
                    fm.s.set_radiator(Some(want.min(1.0)));
                }
            }
        } else if !self.auto_radiator && rad > 0.0 && (wep || self.is_tick(every, 0)) {
            fm.s.set_radiator(Some(0.0));
        }
        let p = p.clamp(0.0, 1.1);
        let cur = fm.ct.throttle;
        fm.ct.throttle = if (cur - p).abs() < 0.5 * dt {
            p
        } else if cur < p {
            cur + 0.5 * dt
        } else {
            cur - 0.5 * dt
        };
        let vmax_allowed = fm.s.ac.vmax_allowed;
        if ias > 0.8 * vmax_allowed {
            let lim = (vmax_allowed - ias) / vmax_allowed;
            if lim < fm.ct.throttle {
                fm.ct.throttle = lim.max(0.0);
            }
        }
    }
}

impl Maneuver {
    /// `initTargPoint`: the search starts from the route's last point, or `rmax` towards it.
    fn init_targ_point(&mut self, fm: &Fm, world: &World) {
        let pos = fm.s.pos;
        let last = world.last_way.unwrap_or(pos);
        let mut v = DVec3::new(last.x - pos.x, last.y - pos.y, 0.0);
        if v.length() > self.rmax {
            v = v.normalize_or_zero() * self.rmax;
        }
        self.el_vtarg = pos + v;
        self.el_phase = 0.0;
        self.el_radius = 50.0;
        self.point_quality = -1;
    }

    /// `isConvenientPoint`: 50 less one for each water cell of the 3×3 around it at 500 m
    /// (OpenIL2 leaves out the forest and slope terms: −2 each in the runtime).
    fn convenient_point(&self, p: DVec3, world: &World) -> Option<i32> {
        let mut q = 50;
        for i in -1..=1 {
            for j in -1..=1 {
                if (world.is_water)(p.x + 500.0 * i as f64, p.y + 500.0 * j as f64) {
                    q -= 1;
                }
            }
        }
        let q = q.max(0);
        (q > self.point_quality).then_some(q)
    }

    /// `findPointForEmLanding`: 32 points along a widening spiral round the search centre;
    /// the first within reach, ahead enough and better than the last one found is taken.
    fn find_point_for_em_landing(&mut self, fm: &Fm, world: &World) {
        if self.el_radius > 2.0 * self.rmax {
            if self.submaneuver == 69 {
                return;
            }
            self.init_targ_point(fm, world);
        }
        for _ in 0..32 {
            let po = DVec3::new(
                self.el_vtarg.x + self.el_radius * self.el_phase.sin(),
                self.el_vtarg.y + self.el_radius * self.el_phase.cos(),
                fm.s.pos.z,
            );
            self.el_radius += 0.01 * self.rmax;
            self.el_phase += 0.3;
            let ve = po - fm.s.pos;
            let d = ve.length();
            let vb = fm.to_body(ve).normalize_or_zero();
            let ahead = (0.9 - 0.005 * self.alt).clamp(-1.0, 0.8);
            let near = (1.5 - 5e-4 * self.alt).clamp(1.0, 1.5);
            if self.rmax > d && d > self.rmin * near && vb.x > ahead {
                let ground = DVec3::new(po.x, po.y, (world.height)(po.x, po.y));
                if let Some(q) = self.convenient_point(ground, world) {
                    self.submaneuver = 69;
                    self.el_point = ground;
                    self.point_quality = q;
                    return;
                }
            }
        }
    }

    /// `EMERGENCY_LANDING` (49): glide at 1.25·VminFLAPS towards a field chosen within the
    /// glide's reach, flare from 40 m, stop and stay.
    fn emergency_landing(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let kren = fm.kren();
        let tang = fm.tangage();
        let vmin = fm.s.ac.vmin;
        let vminf = fm.s.ac.vmin_flaps;
        if self.first {
            let (cy, cx) = fm.s.polar_coeffs(5.0);
            self.kmax = (cy / cx.max(1e-6)).min(14.0) * 0.8;
            self.rmax = 1.2 * self.kmax * self.alt;
            self.rmin = 0.6 * self.kmax * self.alt;
            self.init_targ_point(fm, world);
            self.ready_to_die = true;
            self.dist = self.alt;
        }
        self.set_speed_mode(4);
        self.sm_const_speed = vminf * 1.25;
        let v = fm.speed();
        if self.alt < 10.0 {
            fm.ct.aileron = -0.04 * kren;
            self.sm_const_speed = vminf * 1.1;
            if self.alt < 5.0 {
                self.set_speed_mode(8);
            }
            fm.ct.brakes = 0.2;
            if fm.s.vel.length() < 0.3 && self.rnd.int(0, 99) < 4 {
                self.stationed = true;
                self.push(PILOT_DEAD);
                self.safe_pop();
            }
        }
        let mut da = 0.2 * (v - vmin * 1.3) - 0.8 * (fm.aoa() - 5.0);
        if self.alt < 40.0 {
            fm.ct.aileron = -0.04 * kren;
            fm.ct.rudder = 0.0;
            let gp = fm.s.ac.gear_pitch;
            let att = if gp < 10.0 {
                tang + 3.0
            } else {
                tang - gp + 10.0
            };
            let flare = (40.0 * (v - vminf * 1.15)
                - 60.0 * att
                - 240.0 * (fm.s.vel.z + 1.0)
                - 120.0 * (fm.overload() - 1.0))
                * 0.004;
            da = if self.alt > 0.0 {
                let k = 0.01666 * self.alt;
                da * k + flare * (1.0 - k)
            } else {
                flare
            };
            fm.ct.flaps = 0.33;
            if self.alt < 9.0 && kren.abs() < 5.0 && fm.s.vel.z < -0.7 {
                fm.s.vel.z *= 0.87;
            }
        } else {
            self.rmax = 1.2 * self.kmax * self.alt;
            self.rmin = 0.6 * self.kmax * self.alt;
            if self.point_quality < 50 && self.mn_time > 0.5 {
                self.find_point_for_em_landing(fm, world);
            }
            if self.submaneuver != 69 {
                fm.ct.aileron = -0.04 * kren;
            } else {
                let ve = self.el_point - fm.s.pos;
                let d = ve.length();
                let vb = fm.to_body(ve).normalize_or_zero();
                let ahead = (0.9 - 0.005 * self.alt).clamp(-1.0, 0.8);
                if self.rmax * 2.0 < d || d < self.rmin || vb.x < ahead {
                    self.submaneuver = 0;
                    self.init_targ_point(fm, world);
                }
                if d > 88.0 {
                    // `emergencyTurnToDirection`.
                    fm.ct.aileron = if vb.y.abs() > 0.1 {
                        -vb.y.atan2(vb.z)
                    } else {
                        -vb.y.atan2(vb.x)
                    } - 0.016 * kren;
                    fm.ct.rudder = -10.0 * vb.y.atan2(vb.x);
                    if fm.ct.rudder * fm.s.w.z > 0.0 {
                        fm.s.w.z = 0.0;
                    } else {
                        fm.s.w.z *= 1.04;
                    }
                    if self.alt > d {
                        self.submaneuver = 0;
                    }
                } else {
                    fm.ct.aileron = -0.04 * kren;
                }
            }
            if tang > -1.0 {
                da -= 0.1 * (tang + 1.0);
            }
            if tang < -10.0 {
                da -= 0.1 * (tang + 10.0);
            }
        }
        if self.alt < 2.0 || fm.s.on_ground {
            da = -2.0 * (tang - fm.s.ac.gear_pitch);
        }
        let k = (fm.s.vel.length() / vmin).min(1.0);
        let wy = fm.get_w().y;
        let awy = self.aw_y;
        fm.ct.elevator += (da - fm.ct.elevator) * 3.33 * dt + 1.5 * wy * k + 0.5 * awy * k;
        fm.ct.elevator = fm.ct.elevator.clamp(-1.0, 1.0);
        fm.ct.aileron = fm.ct.aileron.clamp(-1.0, 1.0);
        fm.ct.rudder = fm.ct.rudder.clamp(-1.0, 1.0);
    }

    /// `checkBlindSpots`: a lone fighter (one crew, not busy, healthy, a waypoint over 1 km
    /// off) now and then glances behind or below when flying level.
    fn check_blind_spots(&mut self, fm: &mut Fm, world: &World) {
        if !self.fighter
            || self.busy
            || fm.s.systems.crew.len() != 1
            || world.way_dist < 1000.0
            || fm.s.systems.crew[0] > 80
            || self.ready_to_die
        {
            return;
        }
        let now = world.time_ms;
        let skill = self.skill as i32;
        let next = *self
            .look_around
            .get_or_insert_with(|| now + self.rnd.int(5000, 100_000 - skill * 20_000) as u64);
        if next >= now {
            return;
        }
        if fm.kren().abs() < 10.0 && fm.tangage().abs() < 20.0 {
            let from = if self.alt < 700.0 { 4 } else { 1 };
            let m = match self.rnd.int(from, 7) {
                2 => Some(90),
                3 => Some(91),
                4 | 5 => Some(88),
                6 | 7 => Some(89),
                _ => None,
            };
            if let Some(m) = m {
                self.push_current();
                self.push(m);
                self.pop();
            }
        }
        // OpenIL2: no front markers, so the longer wait over own ground is not applied.
        let (a, b) = (60_000 - skill * 15_000, 200_000 - skill * 55_000);
        self.look_around = Some(now + self.rnd.int(a, b) as u64);
    }

    fn target_valid<'w>(&self, world: &'w World) -> Option<&'w Other> {
        let t = world.get(self.target?)?;
        (t.army != world.army && t.ok && world.bullet_speed.is_some()).then_some(t)
    }

    /// The maneuvers ported so far; any other number returns to the one below it.
    fn step_maneuver(&mut self, fm: &mut Fm, world: &World, dt: f64, out: &mut Vec<Message>) {
        let kren = fm.kren();
        let tang = fm.tangage();
        let vmin = fm.s.ac.vmin;
        let vmax = fm.s.ac.vmax;
        // Fighting someone the night has hidden (`isVisibilityBlockedByDarkness`): search.
        if matches!(self.maneuver, 27 | 6 | 63 | 62) && self.is_tick(32, 0) {
            if let Some(t) = self.target.and_then(|id| world.get(id)) {
                let l = world.light;
                if !l.day()
                    && l.range(fm.s.pos, t.pos, t.bright, self.skill as f64)
                        <= (t.pos - fm.s.pos).length()
                {
                    self.push_current();
                    self.set_maneuver(99);
                }
            }
        }
        match self.maneuver {
            NONE | WAYPOINT | TAKEOFF => {
                self.set_speed_mode(3);
                if self.maneuver == WAYPOINT && world.flight_size == 1 && self.is_tick(256, 0) {
                    self.check_blind_spots(fm, world);
                }
                // Bombers over a bombing waypoint without a particular target release when the
                // bombs' fall carries them there (`WAYPOINT`).
                if self.maneuver == WAYPOINT && !self.fighter && !self.stormovik && !self.bombs_out
                {
                    if let Some(d) = world.bomb_point {
                        let h = self.alt.max(0.0);
                        if d < fm.speed() * (h * 0.20387).sqrt() && world.has_bombs {
                            self.bombs_out = true;
                            self.next_waypoint = true;
                        }
                    }
                }
            }
            43 | 46 | 47 | 50 | 51 | 52 | 71 | 72 | 73 => {
                let Some(gt) = world.ground_target else {
                    self.next_waypoint = true;
                    self.task = TASK_FLY_WAYPOINT;
                    self.push(PULL_UP);
                    self.pop();
                    return;
                };
                let (tp, tv) = (gt.pos, gt.vel);
                if self.maneuver == 46 {
                    self.ground_attack_kamikaze(fm, world, gt, dt);
                } else if self.maneuver == 47 {
                    self.ground_attack_tiny_tim(fm, gt, dt);
                } else if self.maneuver == 52 {
                    self.ground_attack_cassette(fm, world, gt, dt);
                } else if self.maneuver == 51 {
                    self.ground_attack_torpedo(fm, world, gt, dt);
                } else if self.maneuver == 73 {
                    self.ground_attack_torpedo_tokg(fm, world, gt, dt);
                } else if self.maneuver == 71 || self.maneuver == 72 {
                    self.ground_attack_guided(fm, world, gt, dt);
                } else if self.maneuver == 50 {
                    self.ground_attack_dive_bomber(fm, world, tp, tv, dt);
                    if self.mn_time > 120.0 {
                        self.set_speed_mode(6);
                        fm.ct.airbrake = 0.0;
                        fm.ct.flaps = 0.0;
                        self.pop();
                        self.sub_man_count = 0;
                    }
                } else {
                    self.ground_attack(fm, world, tp, tv, dt);
                    if self.mn_time > 120.0 {
                        self.set_maneuver(NONE);
                    }
                }
            }
            55 => {
                // Climb away after an attack, turning the way the leader (or we) bank.
                self.set_speed_mode(6);
                let bank = self
                    .leader
                    .and_then(|l| world.get(l))
                    .filter(|_| self.mn_time < 2.5)
                    .map_or(kren, |l| {
                        let r = l.ori * DVec3::Y;
                        -r.z.asin().to_degrees()
                    });
                let y = if bank > 0.0 { -8.0 } else { 8.0 };
                let d = fm.level_frame() * DVec3::new(100.0, y, 10.0);
                self.aim(fm, d);
                self.far_turn_to_direction(fm, 4.0);
                if (self.alt > 250.0 && self.mn_time > 8.0) || self.mn_time > 120.0 {
                    self.pop();
                }
            }
            100 => {
                // Break away: roll 30° off and pull.
                if fm.speed() < vmax * 0.7 || fm.get_pitch() > 360.0 {
                    self.set_speed_mode(11);
                } else {
                    self.set_speed_mode(8);
                }
                let mut d = kren.abs();
                d = wrap180(if d > 0.0 { d - 30.0 } else { d - 330.0 });
                if d.abs() > 60.0 {
                    self.set_maneuver(PULL_UP);
                    return;
                }
                fm.ct.aileron = 0.03 * d;
                fm.ct.elevator = 1.0;
                if self.mn_time > 1.5 + self.rnd.range(0.0, 2.0) {
                    self.pop();
                }
            }
            FOLLOW => {
                self.follow(fm, world, dt);
                if self.maneuver == FOLLOW && world.last_in_flight && self.is_tick(256, 0) {
                    self.check_blind_spots(fm, world);
                }
            }
            65 | 74 | 76 => self.cover(fm, world, dt),
            59 => self.be_near(fm, world),
            63 => {
                let Some(t) = self.target_valid(world).cloned() else {
                    self.target = None;
                    self.clear_stack();
                    self.set_maneuver(LEVEL_PLANE);
                    return;
                };
                self.fighter_vs_bomber(fm, world, &t, dt, out);
                let crit = fm.aoa_crit();
                if fm.aoa() > crit - 2.0 && self.alt > 15.0 {
                    fm.or_increment(0.0, 0.01 * (crit - 2.0 - fm.aoa()), 0.0);
                }
            }
            45 => {
                // Hang on: circle gently at the waypoint's height.
                self.set_speed_mode(7);
                self.sm_const_power = 0.8;
                let d = wrap180(if kren > 0.0 {
                    kren - 25.0
                } else {
                    kren - 335.0
                });
                fm.ct.aileron = -0.01 * d;
                fm.ct.elevator = -0.04 * (tang - 1.0) + 0.002 * (world.way_z - fm.s.pos.z + 250.0);
                if self.mn_time > 60.0 {
                    self.mn_time = 0.0;
                    self.pop();
                }
            }
            48 => {
                let k = self
                    .rnd
                    .range(1.0, 1.0 + 2.0 / (1.0 + self.sk.sub_skill as f64));
                if self.mn_time >= k {
                    self.pop();
                }
            }
            53 => self.far_follow(fm, world),
            82 => {
                // Be near, low: stay with a slow or low leader.
                let Some(l) = self.leader.and_then(|l| world.get(l)).cloned() else {
                    self.set_maneuver(NONE);
                    return;
                };
                let frame = Self::flight_frame(l.vel, 4.0);
                let mut aim = l.pos - frame * (self.follow_offset - DVec3::new(300.0, 0.0, 0.0));
                aim.z -= self.follow_offset.z;
                let dist = (aim - fm.s.pos).length();
                self.aim(fm, aim - fm.s.pos);
                self.far_turn_to_direction(fm, 4.0);
                let slow = l.vel.length() < fm.s.ac.vmin * 1.5;
                self.set_speed_mode(if slow || dist > 200.0 { 10 } else { 1 });
                self.tail_for_staying = Some(l.id);
                self.tail_offset = -self.follow_offset;
                if l.vel.length() < fm.s.ac.vmin * 1.35 && fm.s.vel.z < 0.0 {
                    self.clear_stack();
                    self.push(10);
                    self.set_maneuver(PULL_UP);
                } else {
                    if fm.aoa() > 12.0 && self.alt > 15.0 {
                        let a = fm.aoa();
                        fm.or_increment(0.0, 12.0 - a, 0.0);
                    }
                    if (self.mn_time > 5.0 && (self.ve.x < 0.0 || dist > 3000.0))
                        || self.mn_time > 15.0
                    {
                        self.pop();
                    }
                }
            }
            PULL_UP => {
                if fm.speed() < vmax * 0.7 || tang > 8.0 {
                    self.set_speed_mode(11);
                } else {
                    self.set_speed_mode(8);
                }
                fm.ct.airbrake = 0.0;
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator = (1.0 + 0.3 * fm.get_w().y).max(0.0);
                if fm.aoa() > 15.0 {
                    fm.or_increment(0.0, (15.0 - fm.aoa()) * 0.5 * dt, 0.0);
                }
                if self.alt < 10.0 && fm.s.vel.z < 0.0 {
                    fm.s.vel.z *= 0.9;
                }
                if fm.s.vel.z > 1.0 {
                    if fm.speed() > vmin * 1.3 || self.alt > 50.0 {
                        self.push(GAIN);
                    } else {
                        self.push(PULL_UP);
                    }
                    self.pop();
                } else if self.mn_time > 25.0 {
                    self.pop();
                }
            }
            LEVEL_PLANE => {
                self.set_speed_mode(6);
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator =
                    (fm.speed() * 3.6 - 180.0 - tang * 10.0 - fm.s.vel.z * 5.0) * 0.004;
                if fm.speed() > vmin * 1.2 && fm.s.vel.z > 0.0 {
                    self.set_speed_mode(7);
                    self.sm_const_power = 0.7;
                    self.pop();
                }
            }
            4 => {
                fm.ct.aileron = if fm.get_w().x <= 0.0 { -1.0 } else { 1.0 };
                fm.ct.elevator = 0.1 * kren.to_radians().cos();
                fm.ct.rudder = 0.0;
                if fm.speed() * 3.6 < 220.0 {
                    self.push(LEVEL_PLANE);
                    self.pop();
                } else if self.mn_time > 7.0 {
                    self.pop();
                }
            }
            6 => {
                let d = wrap180(kren - 180.0);
                fm.ct.aileron = -0.04 * d - 0.5 * fm.get_w().x;
                if self.mn_time > 4.0 || kren.abs() > 178.0 {
                    fm.s.w.x = 0.0;
                    self.pop();
                }
            }
            7 => {
                // Spiral break: full roll into the turn with opposite rudder.
                self.set_speed_mode(9);
                if fm.get_w().x > 0.0 {
                    fm.ct.aileron = 1.0;
                    fm.ct.rudder = -1.0;
                } else {
                    fm.ct.aileron = -1.0;
                    fm.ct.rudder = 1.0;
                }
                fm.ct.elevator = if kren > -90.0 && kren < 90.0 {
                    -0.08 * (0.01111 * (90.0 - kren.abs())) * (tang - 3.0)
                } else {
                    0.08 * (0.01111 * (kren.abs() - 90.0)) * (tang - 3.0)
                };
                if fm.speed() < 1.7 * vmin || self.mn_time > 2.2 + self.sk.courage as f64 / 2.0 {
                    self.pop();
                }
            }
            8 => {
                self.set_speed_mode(6);
                let y = if kren > 0.0 { -8.0 } else { 8.0 };
                let d = fm.level_frame() * DVec3::new(100.0, y, 10.0);
                self.aim(fm, d);
                self.far_turn_to_direction(fm, 4.0);
                if (self.alt > 250.0 && self.mn_time > 8.0) || self.mn_time > 120.0 {
                    self.pop();
                }
            }
            10 => {
                self.set_speed_mode(6);
                fm.ct.aileron = -0.04 * kren;
                let mut e = fm.ct.elevator;
                if tang <= 15.0 {
                    e = (fm.speed() / fm.s.ac.vmin_flaps * 140.0 - 50.0 - tang * 20.0) * 0.004
                        + 0.5 * fm.get_w().y;
                } else {
                    e -= (tang - 15.0) * 0.1 * dt;
                }
                fm.ct.elevator = e;
                if (self.alt > 250.0 && self.mn_time > 6.0) || self.mn_time > 20.0 {
                    self.pop();
                }
            }
            12 => {
                self.set_speed_mode(4);
                self.sm_const_speed = 80.0;
                fm.ct.aileron = -0.04 * kren;
                if fm.speed() > fm.s.ac.vmin_flaps * 2.0 {
                    fm.s.vel *= 0.995;
                }
                let d = (-(fm.s.vel.z / (fm.speed() + 1.0) + 0.5)).max(-0.1);
                fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1 + 0.3 * fm.get_w().y;
                if self.mn_time > 5.0 || self.alt < 200.0 {
                    self.pop();
                }
            }
            13 => {
                if self.first {
                    self.submaneuver = if world.get(world.my_id).is_some_and(|o| o.fighter) {
                        0
                    } else {
                        2
                    };
                }
                match self.submaneuver {
                    0 => {
                        fm.ct.aileron = -0.04 * wrap180(kren - 180.0);
                        if self.mn_time > 3.0 || kren.abs() > 175.0 - 5.0 * self.skill as f64 {
                            self.submaneuver += 1;
                        }
                    }
                    1 => {
                        fm.ct.aileron = -0.04 * wrap180(kren - 180.0);
                        fm.ct.rudder = -0.1 * fm.aos();
                        self.set_speed_mode(8);
                        if tang > -45.0 && fm.overload() < self.max_g {
                            fm.ct.elevator += 1.5 * dt;
                        } else {
                            fm.ct.elevator -= 0.5 * dt;
                        }
                        if tang < -44.0 {
                            self.submaneuver += 1;
                        }
                        if self.alt < -5.0 * fm.s.vel.z || self.mn_time > 5.0 {
                            self.pop();
                        }
                    }
                    _ => {
                        self.set_speed_mode(8);
                        fm.ct.aileron = -0.04 * kren;
                        let d = (-(fm.s.vel.z / (fm.speed() + 1.0) + 0.707)).max(-0.75);
                        fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1 + 0.5 * fm.get_w().y;
                        if self.alt < -5.0 * fm.s.vel.z || self.mn_time > 5.0 {
                            self.pop();
                        }
                    }
                }
                if self.alt < 200.0 {
                    self.pop();
                }
            }
            14 => {
                // Level turn at 50° of bank, holding 1/cos(bank) g.
                self.set_speed_mode(6);
                if fm.overload() < 1.0 / kren.to_radians().cos().abs().max(0.05) {
                    fm.ct.elevator += dt;
                } else {
                    fm.ct.elevator -= dt;
                }
                let d = wrap180(if kren > 0.0 {
                    kren - 50.0
                } else {
                    kren - 310.0
                });
                fm.ct.aileron = -0.01 * d;
                if self.mn_time > 5.0 {
                    self.pop();
                }
            }
            15 => {
                if self.first && fm.speed() < 0.35 * (vmin + vmax) {
                    self.pop();
                } else {
                    let y = if kren > 0.0 { -80.0 } else { 80.0 };
                    self.set_turn(fm, 1000.0, y, 200.0);
                    if (self.alt > 500.0 && self.mn_time > 12.0) || self.danger_aggressiveness > 0.7
                    {
                        self.pop();
                    }
                }
            }
            16 | 18 => self.loop_maneuver(fm, dt),
            17 => {
                if !self.first || self.alt < 1000.0 {
                    self.pop();
                } else if fm.speed() >= vmin * 1.2 {
                    self.push(18);
                    self.push(19);
                    self.pop();
                } else {
                    self.push_current();
                    self.push(SPEEDUP);
                    self.pop();
                }
            }
            19 => self.half_loop_down(fm, dt),
            STALL => {
                self.set_speed_mode(6);
                fm.ct.rudder = if fm.get_w().z > 0.0 { 1.0 } else { -1.0 };
                let crit = fm.aoa_crit();
                if fm.aoa() > crit - 4.0 {
                    fm.or_increment(0.0, 0.01 * (crit - 4.0 - fm.aoa()), 0.0);
                }
                if fm.aoa() < -5.0 {
                    fm.or_increment(0.0, 0.01 * (-5.0 - fm.aoa()), 0.0);
                }
                if fm.aoa() < crit - 1.0
                    || self.mn_time > 14.0 - self.skill as f64 * 4.0
                    || self.alt < 50.0
                {
                    self.pop();
                }
            }
            SPEEDUP => {
                self.set_speed_mode(11);
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator = -0.04 * (tang + 5.0);
                fm.ct.rudder = 0.0;
                if fm.speed() > vmax || self.mn_time > 30.0 {
                    self.pop();
                }
            }
            23 => {
                if self.first && fm.speed() * 3.6 < vmin * 1.25 {
                    self.push_current();
                    self.push(SPEEDUP);
                    self.pop();
                    return;
                }
                self.set_speed_mode(6);
                fm.ct.aileron = -0.04 * kren;
                fm.ct.rudder = -0.1 * fm.aos();
                if tang < 70.0 && fm.overload() < self.max_g && fm.aoa() < 14.0 {
                    fm.ct.elevator += 0.5 * dt;
                } else {
                    fm.ct.elevator -= 0.5 * dt;
                }
                if fm.s.vel.z < 1.0 {
                    self.pop();
                }
            }
            ATTACK => {
                let Some(t) = self.target_valid(world).cloned() else {
                    self.target = None;
                    self.clear_stack();
                    self.set_maneuver(NONE);
                    return;
                };
                if self.is_tick(64, 0) {
                    let de = (t.energy - fm.energy()) * 0.1019;
                    let ve = fm.to_body(t.pos - fm.s.pos).normalize_or_zero();
                    if 470.0 + ve.x * 120.0 - de < 0.0 {
                        self.clear_stack();
                        self.set_maneuver(ENERGY_ATTACK);
                        return;
                    }
                }
                self.fighter_vs_fighter(fm, world, &t, dt, out);
                let crit = fm.aoa_crit();
                if fm.aoa() > crit - 1.0 && self.alt > 15.0 {
                    fm.or_increment(0.0, 0.01 * (crit - 1.0 - fm.aoa()), 0.0);
                }
                if self.mn_time > 100.0 {
                    self.target = None;
                    self.pop();
                }
            }
            GAIN => {
                self.set_speed_mode(9);
                fm.ct.throttle = 1.1;
                fm.ct.aileron = -0.04 * kren;
                let mut e = fm.ct.elevator;
                if tang <= 25.0 {
                    e = (fm.speed() / fm.s.ac.vmin_flaps * 140.0 - 50.0 - tang * 15.0) * 0.004;
                } else {
                    e -= (tang - 25.0) * 0.1 * dt;
                }
                fm.ct.elevator = e + 0.5 * fm.get_w().y;
                if self.alt > 150.0
                    || (self.alt > 100.0 && self.mn_time > 2.0)
                    || self.mn_time > 3.0
                {
                    self.pop();
                }
            }
            58 => {
                self.set_speed_mode(11);
                fm.ct.throttle = 1.1;
                if self.first {
                    self.submaneuver = self.rnd.int(0, 1);
                    self.direction = self.rnd.range(-5.0, -1.0);
                }
                fm.ct.aileron = -0.08 * (kren - self.direction);
                self.direction = if self.submaneuver == 0 {
                    self.rnd.range(-5.0, -1.0)
                } else {
                    self.rnd.range(1.0, 5.0)
                };
                if self.sub_man_count > 150 {
                    self.submaneuver = self.rnd.int(0, 1);
                    self.sub_man_count = 0;
                }
                if self.alt <= 50.0 {
                    fm.ct.elevator = -0.04 * (tang + 5.0);
                } else {
                    let d = (-(fm.s.vel.z / (fm.speed() + 1.0) + 0.37)).max(-0.075);
                    fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1 + 0.25 * fm.get_w().y;
                }
                fm.ct.rudder = 0.0;
                self.sub_man_count += 1;
                self.busy = true;
                if self.mn_time > 20.0 {
                    self.pop();
                }
            }
            60 => {
                self.set_speed_mode(11);
                fm.ct.rudder = 0.0;
                fm.ct.elevator = 1.0;
                if self.mn_time > 0.15 {
                    self.pop();
                }
            }
            61 => {
                fm.ct.rudder = 0.0;
                fm.ct.elevator = -0.4;
                if self.mn_time > 0.2 {
                    self.pop();
                }
            }
            78 => {
                // Into the clouds: climb or dive to the cloud base, then wander about in them.
                let ch = world.cloud_height;
                match self.submaneuver {
                    0 => {
                        self.submaneuver = if fm.s.pos.z > ch + 500.0 {
                            1
                        } else if fm.s.pos.z < ch - 500.0 {
                            2
                        } else {
                            3
                        };
                    }
                    1 => {
                        self.set_speed_mode(11);
                        fm.ct.aileron = -0.04 * kren;
                        let d = (-(fm.s.vel.z / (fm.speed().abs() + 1.0) + 0.37)).max(-0.075);
                        fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1 + 0.25 * fm.get_w().y;
                        if fm.s.pos.z <= ch + 400.0 {
                            self.push_current();
                            self.push(SMOOTH_LEVEL);
                            self.pop();
                        }
                    }
                    2 => {
                        self.set_speed_mode(9);
                        self.zoom_climb(fm, dt);
                        if fm.s.pos.z >= ch + 300.0 {
                            self.push_current();
                            self.push(SPEEDUP);
                            self.push(SPEEDUP);
                            self.pop();
                        }
                    }
                    3 => {
                        let v = DVec3::new(
                            self.rnd.int(3500, 4500) as f64,
                            self.rnd.int(-2500, 2500) as f64,
                            self.rnd.int(-250, 250) as f64,
                        );
                        self.tmp_loc = fm.to_body(v);
                        self.submaneuver += 1;
                    }
                    _ => {
                        if self.mn_time % 5.0 + self.rnd.int(0, 7) as f64 > 7.0 {
                            self.submaneuver -= 1;
                        }
                        let to = self.tmp_loc - fm.s.pos;
                        self.aim(fm, to);
                        self.far_turn_to_direction(fm, 4.0);
                    }
                }
                if self.alt < 120.0 || self.mn_time > 50.0 {
                    self.pop();
                }
            }
            79 => {
                // Run for it: full power to a point 8.5–10.5 km ahead and 4–8 km aside.
                self.set_speed_mode(11);
                fm.ct.throttle = 1.1;
                if self.first {
                    self.sub_man_count = 0;
                }
                if self.sub_man_count == 0 {
                    let side = 6000.0
                        - self.rnd.int(0, 1) as f64 * 12000.0
                        - self.rnd.int(-2000, 2000) as f64;
                    let mut v = fm.to_body(DVec3::new(self.rnd.int(8500, 10500) as f64, side, 0.0));
                    v.z = 0.0;
                    self.scaled_approach = v + fm.s.pos;
                    self.sub_man_count += 1;
                }
                let to = self.scaled_approach - fm.s.pos;
                self.aim(fm, to);
                self.far_turn_to_direction(fm, 4.0);
                let near = self
                    .danger
                    .and_then(|d| world.get(d))
                    .is_some_and(|d| (d.pos - fm.s.pos).length() < 850.0);
                if near || self.mn_time > 50.0 {
                    self.pop();
                }
            }
            80 => {
                // Bracket: swing out 1 km to one side of the target, above it, then attack.
                self.jettison(world);
                let Some(t) = self.target_valid(world).cloned() else {
                    self.target = None;
                    self.clear_stack();
                    self.set_maneuver(NONE);
                    return;
                };
                if self.submaneuver == 0 {
                    self.bracket_side = self.rnd.int(0, 1);
                    let v = DVec3::new(
                        self.rnd.range(800.0, 1500.0),
                        1000.0 - self.bracket_side as f64 * 2000.0 + self.rnd.range(-500.0, 250.0),
                        self.rnd.range(-100.0, 1250.0),
                    );
                    self.scaled_approach = t.ori.inverse() * v;
                    self.submaneuver += 1;
                }
                let to = t.pos + self.scaled_approach - fm.s.pos;
                let d = to.length();
                self.aim(fm, to);
                self.attack_turn(fm, d, dt, 4.0 + self.skill as f64 * 4.0, false);
                self.set_speed_mode(9);
                let crit = fm.aoa_crit();
                if fm.aoa() > crit - 1.0 && self.alt > 15.0 {
                    fm.or_increment(0.0, 0.01 * (crit - 1.0 - fm.aoa()), 0.0);
                }
                if self.mn_time > 20.0 || d < 1000.0 {
                    self.submaneuver = 0;
                    self.push(ATTACK);
                    self.pop();
                }
            }
            81 => {
                // Leave the leader and take the flight's target for us.
                self.target = world.attack_object;
                self.clear_stack();
                self.set_maneuver(ATTACK);
            }
            92 | 93 => {
                self.jettison(world);
                let Some(t) = self.target_valid(world).cloned() else {
                    self.target = None;
                    self.clear_stack();
                    self.set_maneuver(NONE);
                    return;
                };
                if self.maneuver == 92 {
                    // Line abreast: each waits its turn by place, then goes in just above and
                    // beside the target.
                    match self.submaneuver {
                        0 => {
                            fm.ct.aileron = -0.04 * kren;
                            fm.ct.rudder = -0.1 * fm.aos();
                            fm.ct.elevator =
                                (fm.speed() * 3.6 - 180.0 - tang * 10.0 - fm.s.vel.z * 5.0) * 0.004;
                            self.sub_man_count += 1;
                            if self.sub_man_count > self.index * self.rnd.int(40, 75) {
                                self.submaneuver += 1;
                            }
                        }
                        1 => {
                            let v = DVec3::new(
                                self.rnd.range(50.0, 250.0),
                                10.0 - self.bracket_side as f64 * 20.0
                                    + self.rnd.range(-50.0, 50.0),
                                self.rnd.range(50.0, 120.0),
                            );
                            self.scaled_approach = t.ori.inverse() * v;
                            self.tmp_loc = t.pos + self.scaled_approach;
                            self.submaneuver += 1;
                        }
                        _ => {}
                    }
                } else if self.submaneuver == 0 {
                    // Box: from above, each from its own side by place.
                    let r = &mut self.rnd;
                    let v = match self.index {
                        0 => DVec3::new(
                            r.range(800.0, 1200.0),
                            r.range(-200.0, 200.0),
                            r.range(800.0, 1200.0),
                        ),
                        1 => DVec3::new(
                            r.range(-100.0, 100.0),
                            r.range(-800.0, -1200.0),
                            r.range(800.0, 1200.0),
                        ),
                        2 => DVec3::new(
                            r.range(-100.0, 100.0),
                            r.range(800.0, 1200.0),
                            r.range(800.0, 1200.0),
                        ),
                        3 => DVec3::new(
                            r.range(-800.0, -1200.0),
                            r.range(-200.0, 200.0),
                            r.range(800.0, 1200.0),
                        ),
                        _ => DVec3::new(
                            r.range(-800.0, -1200.0),
                            r.range(-100.0, 100.0),
                            r.range(900.0, 1100.0),
                        ),
                    };
                    self.scaled_approach = t.ori.inverse() * v;
                    self.tmp_loc = t.pos + self.scaled_approach;
                    self.submaneuver += 2;
                }
                // The run-in (the runtime's case 94).
                let to = match self.submaneuver {
                    2 => {
                        let to = self.tmp_loc - fm.s.pos;
                        if self.dist < 500.0 {
                            self.submaneuver += 1;
                        }
                        Some(to)
                    }
                    3 => Some(t.pos + self.scaled_approach - fm.s.pos),
                    _ => None,
                };
                if let Some(to) = to {
                    self.dist = to.length();
                    self.aim(fm, to);
                    self.attack_turn(fm, self.dist, dt, 10.0 + self.skill as f64 * 8.0, false);
                }
                self.set_speed_mode(9);
                if self.mn_time > 20.0 || (self.submaneuver == 3 && self.dist < 1000.0) {
                    self.sub_man_count = 0;
                    self.submaneuver = 0;
                    self.push(ATTACK);
                    self.pop();
                }
            }
            97 => {
                // Zoom climb at full power until something comes close or 20 s pass.
                self.set_speed_mode(11);
                fm.ct.aileron = -0.04 * kren;
                self.zoom_climb(fm, dt);
                if self.mn_time > 20.0 || self.danger_aggressiveness > 0.65 {
                    self.pop();
                }
            }
            99 => self.seek(fm, world, dt, out),
            98 => {
                // A diving pass on the flight's target, then climb away and jink.
                if self.submaneuver == 0 {
                    self.target = world.attack_object;
                    self.gattack_counter = 0;
                    self.submaneuver += 1;
                } else {
                    let Some(t) = self.target_valid(world).cloned() else {
                        self.target = None;
                        self.clear_stack();
                        self.set_maneuver(NONE);
                        return;
                    };
                    self.boom_attack(fm, world, &t, dt, out);
                    self.set_speed_mode(11);
                }
                if self.gattack_counter > 51 || self.mn_time > 120.0 {
                    self.submaneuver = 0;
                    self.gattack_counter = 0;
                    self.push(97);
                    self.push(58);
                    self.pop();
                }
            }
            ENERGY_ATTACK => {
                let Some(t) = self.target_valid(world).cloned() else {
                    self.target = None;
                    self.clear_stack();
                    self.set_maneuver(NONE);
                    return;
                };
                self.good_fighter_vs_fighter(fm, world, &t, dt, out);
            }
            PULL_UP_EMERGENCY => {
                // OpenIL2: the runtime's terrain-avoidance pull-up (with the native
                // `nLandAvoidance`) is not ported; it climbs out like `PULL_UP`.
                if fm.speed() >= vmax * 0.7 && fm.get_pitch() <= 360.0 {
                    self.set_speed_mode(8);
                } else {
                    self.set_speed_mode(11);
                }
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator = (1.0 + 0.3 * fm.get_w().y).max(0.0);
                fm.ct.rudder = -0.1 * fm.aos();
                if fm.s.vel.z > 2.0 && self.alt > 100.0 || self.mn_time > 27.0 {
                    self.maneuver = NONE; // leaves the emergency (set_maneuver refuses to)
                    self.pop_after_emergency();
                }
            }
            SMOOTH_LEVEL => {
                self.set_speed_mode(8);
                fm.ct.aileron = -0.04 * kren;
                let d = (-(fm.s.vel.z / (fm.speed() + 1.0) + 0.07)).max(-0.0075);
                fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1 + 0.25 * fm.get_w().y;
                if fm.speed() < fm.s.ac.vmax_allowed * 0.93 {
                    self.set_speed_mode(7);
                    self.sm_const_power = 0.87;
                    self.pop();
                }
            }
            ATTACK_HARD => {
                let Some(t) = self.target_valid(world).cloned() else {
                    self.clear_stack();
                    self.pop();
                    return;
                };
                let rel = t.pos - fm.s.pos;
                let de = (t.energy - fm.energy()) * 0.1019;
                let dist = rel.length();
                self.aim(fm, rel);
                if self.ve.x <= 0.999 {
                    let rate = 2.0 * self.sk.sub_skill as f64 + 1.0;
                    self.turn_baby(fm, dt, rate);
                    if (fm.aoa() > fm.aoa_crit() * 0.85 && self.ve.x > 0.97) || dist < 300.0 {
                        if fm.ct.flaps < 0.18 {
                            fm.ct.flaps += 0.02;
                        }
                    } else {
                        fm.ct.flaps = 0.0;
                    }
                    if self.ve.x > 0.99 && dist <= self.sk.conv_ai {
                        self.set_speed_mode(2);
                        self.tail_for_staying = Some(t.id);
                        self.tail_offset = DVec3::new(-self.sk.conv_ai * 0.6, 0.0, 0.0);
                    } else {
                        self.set_speed_mode(11);
                    }
                    if (self.mn_time > 30.0 && self.ve.x < -0.5)
                        || self.mn_time > 60.0
                        || de > 150.0
                    {
                        self.mn_time = 0.0;
                        self.pop();
                    }
                } else {
                    self.fighter_vs_fighter(fm, world, &t, dt, out);
                    self.set_maneuver(ATTACK);
                }
            }
            103 | 104 => {
                let y = if self.maneuver == 103 { 130.0 } else { -130.0 };
                self.set_turn(fm, 1000.0, y, 200.0);
                if self.mn_time > 4.0 || self.danger_aggressiveness > 0.7 {
                    self.mn_time = 0.0;
                    self.pop();
                }
            }
            105 => {
                fm.ct.throttle = 1.1;
                self.set_turn(fm, 500.0, 0.0, 0.0);
                if self.mn_time > 715.0 / vmax.max(1.0) {
                    self.pop();
                }
            }
            9 => {
                self.set_speed_mode(4);
                self.sm_const_speed = 100.0;
                let d = wrap180(if kren > 0.0 {
                    kren - 50.0
                } else {
                    kren - 310.0
                });
                fm.ct.aileron = -0.01 * d;
                // The runtime tests the load against the elevator value it just set (as is).
                let e = (-10.0 - tang) * 0.05;
                fm.ct.elevator = e;
                if fm.overload() < 1.0 / e.to_radians().cos().abs().max(0.05) {
                    fm.ct.elevator += dt;
                } else {
                    fm.ct.elevator -= dt;
                }
                if self.alt < 100.0 {
                    self.push(LEVEL_PLANE);
                    self.pop();
                } else if self.mn_time > 5.0 {
                    self.pop();
                }
            }
            11 => {
                self.set_speed_mode(8);
                let fast_down = !(fm.s.vel.z > 0.0) && !(fm.speed() * 3.6 < 270.0);
                let d = if kren.abs() >= 90.0 {
                    fm.ct.aileron = 0.04 * (180.0 - kren.abs());
                    if tang <= -25.0 {
                        if fast_down {
                            -0.04
                        } else {
                            0.04
                        }
                    } else {
                        0.33
                    }
                } else {
                    fm.ct.aileron = -0.04 * kren;
                    if fast_down {
                        0.04
                    } else {
                        -0.04
                    }
                };
                fm.ct.elevator = fm.ct.elevator * 0.9 + d * 0.1;
                if self.alt < 120.0 || self.mn_time > 4.0 {
                    self.pop();
                }
            }
            28 => {
                // Wave-out: pull up hard, then push over into a dive.
                if self.first {
                    self.direction = self.rnd.range(-25.0, 25.0);
                    self.set_speed_mode(6);
                    fm.ct.rudder = self.rnd.range(-0.22, 0.22);
                    self.submaneuver = 0;
                    if fm.speed() < vmin * 1.5 {
                        self.pop();
                        return;
                    }
                }
                fm.ct.aileron = -0.04 * (kren - self.direction);
                let sk = self.skill as f64;
                if self.submaneuver == 0 {
                    self.max_aoa = 12.0 + sk;
                    if !(fm.aoa() > self.max_aoa) && !(fm.ct.elevator > 1.0) {
                        fm.ct.elevator += 3.3 * dt;
                    } else {
                        fm.ct.elevator -= 0.6 * dt;
                    }
                    if tang > 40.0 + 5.1 * sk {
                        self.submaneuver += 1;
                    }
                } else {
                    if self.submaneuver == 1 {
                        self.direction = self.rnd.range(-25.0, 25.0);
                        fm.ct.rudder = self.rnd.range(-0.75, 0.75);
                        self.submaneuver += 1;
                    }
                    self.max_aoa = 12.0 + 5.0 * sk;
                    if !(fm.aoa() < -self.max_aoa) && !(fm.ct.elevator < -1.0) {
                        fm.ct.elevator -= 3.3 * dt;
                    } else {
                        fm.ct.elevator += 0.6 * dt;
                    }
                    if tang < -45.0 {
                        self.pop();
                        return;
                    }
                }
                if self.mn_time > 3.0 {
                    self.pop();
                }
            }
            49 => self.emergency_landing(fm, world, dt),
            88 | 89 => {
                // Fishtail: a rudder kick to see behind, the nose held at 180 km/h.
                fm.ct.aileron = -0.04 * kren;
                if self.alt > 50.0 {
                    fm.ct.elevator =
                        (fm.speed() * 3.6 - 180.0 - tang * 10.0 - fm.s.vel.z * 5.0) * 0.004;
                }
                fm.ct.rudder = if self.maneuver == 88 {
                    (fm.ct.rudder - 0.1).max(-0.9)
                } else {
                    (fm.ct.rudder + 0.1).min(0.9)
                };
                if self.mn_time > 0.8 {
                    self.pop();
                }
                if let Some(l) = self.leader.and_then(|l| world.get(l)) {
                    fm.s.vel.z = l.vel.z;
                }
            }
            90 | 91 => {
                // Look down: rolled up to 60° against full rudder, nose held level.
                self.set_speed_mode(6);
                let left = self.maneuver == 90;
                fm.ct.rudder = if left { 1.0 } else { -1.0 };
                let roll = kren.abs();
                if roll > 90.0 {
                    fm.ct.aileron = 0.0;
                } else if roll > 60.0 {
                    fm.ct.aileron *= 0.8;
                } else if left {
                    fm.ct.aileron = (fm.ct.aileron - 0.03).max(-1.0);
                } else {
                    fm.ct.aileron = (fm.ct.aileron + 0.03).min(1.0);
                }
                fm.ct.elevator = roll * -0.002;
                if self.mn_time > 0.8 {
                    self.pop();
                }
                if let Some(l) = self.leader.and_then(|l| world.get(l)) {
                    fm.s.vel.z = l.vel.z;
                    fm.s.vel.y = l.vel.y;
                }
            }
            56 => {
                // Jinking: three hard pulls, banked the other way each time (10–20°), the rudder
                // kicking against the bank.
                if self.first {
                    self.submaneuver = self.rnd.int(0, 1);
                    self.direction = self.rnd.range(-20.0, -10.0);
                }
                if self.submaneuver == 1 || self.submaneuver == 3 {
                    self.direction = if self.submaneuver == 1 {
                        self.rnd.range(10.0, 20.0)
                    } else {
                        self.rnd.range(-20.0, -10.0)
                    };
                    self.submaneuver += 1;
                }
                fm.ct.aileron = -0.08 * (kren - self.direction);
                if self.submaneuver <= 4 {
                    self.max_aoa = 10.0 + 2.0 * self.skill as f64;
                    let g1 = 1.0 / kren.to_radians().cos().abs();
                    if !(fm.overload() > g1)
                        && !(fm.aoa() > self.max_aoa)
                        && !(fm.ct.elevator > 1.0)
                    {
                        fm.ct.elevator += 0.4 * dt;
                    } else {
                        fm.ct.elevator -= 0.2 * dt;
                    }
                    fm.ct.rudder = if self.submaneuver == 2 {
                        (kren - 55.0).to_radians().sin()
                    } else {
                        -(kren + 55.0).to_radians().sin()
                    };
                    let (until, next) = match self.submaneuver {
                        0 => (1.5, true),
                        2 => (4.5, true),
                        _ => (6.0, false),
                    };
                    if self.mn_time > until {
                        if next {
                            self.submaneuver += 1;
                        } else {
                            self.pop();
                        }
                    }
                }
            }
            67 => {
                // Random evasion at full power: the controls drift towards random offsets that
                // grow as the danger closes (within 700 m), redrawn every 80–120 ticks.
                let Some(d) = self.danger.and_then(|d| world.get(d)).cloned() else {
                    self.pop();
                    return;
                };
                if self.first {
                    self.sub_man_count = 0;
                    self.set_speed_mode(11);
                    fm.ct.throttle = 1.1;
                }
                let k = (700.0 - (d.pos - fm.s.pos).length()).max(0.0) * 0.00143;
                if self.sub_man_count == 0 || self.first {
                    self.ra_ail = if self.ra_ail >= 0.0 {
                        k * self.rnd.range(-1.0, -0.6)
                    } else {
                        k * self.rnd.range(0.6, 1.0)
                    };
                    self.ra_rud = k * self.rnd.range(-0.5, 0.5);
                    self.ra_elev = k * self.rnd.range(-0.8, 0.8);
                }
                fm.ct.aileron = 0.9 * fm.ct.aileron + 0.1 * self.ra_ail;
                fm.ct.rudder = 0.95 * fm.ct.rudder + 0.05 * self.ra_rud;
                fm.ct.elevator = if kren > -90.0 && kren < 90.0 {
                    -0.04 * (tang + 5.0)
                } else {
                    0.05 * (tang + 5.0)
                } + 0.1 * self.ra_elev;
                self.sub_man_count += 1;
                if self.sub_man_count as f64 >= 80.0 * (1.5 - k) && kren > -70.0 && kren < 70.0 {
                    self.sub_man_count = 0;
                }
                if self.mn_time > 30.0 {
                    self.pop();
                }
            }
            85 => {
                // Away down: fighters roll inverted and pull through towards the vertical,
                // others push into a 45° dive; at most 5 s, never below 200 m or into the ground.
                if self.first {
                    self.submaneuver = if self.fighter { 0 } else { 2 };
                }
                let roll_to_180 = |kren: f64| {
                    let mut a = kren - 180.0;
                    if a < -180.0 {
                        a += 360.0;
                    }
                    -0.04 * a
                };
                match self.submaneuver {
                    0 => {
                        fm.ct.aileron = roll_to_180(kren);
                        if self.mn_time > 3.0 || kren.abs() > 175.0 - 5.0 * self.skill as f64 {
                            self.submaneuver += 1;
                        }
                    }
                    1 => {
                        fm.ct.aileron = roll_to_180(kren);
                        fm.ct.rudder = -0.1 * fm.aos();
                        self.set_speed_mode(11);
                        if tang > -88.0 && fm.overload() < self.max_g {
                            fm.ct.elevator += 1.5 * dt;
                        } else {
                            fm.ct.elevator -= 0.5 * dt;
                        }
                        if tang < -87.0 {
                            self.submaneuver += 1;
                        }
                        if self.alt < -5.0 * fm.s.vel.z || self.mn_time > 5.0 {
                            self.pop();
                        }
                    }
                    2 => {
                        self.set_speed_mode(11);
                        fm.ct.aileron = -0.04 * kren;
                        let a = (-(fm.s.vel.z / (fm.speed().abs() + 1.0) + 0.707)).max(-0.75);
                        fm.ct.elevator = fm.ct.elevator * 0.9 + a * 0.1 + 0.5 * fm.get_w().y;
                        if self.alt < -5.0 * fm.s.vel.z || self.mn_time > 5.0 {
                            self.pop();
                        }
                    }
                    _ => {}
                }
                if self.alt < 200.0 {
                    self.pop();
                }
            }
            29 => {
                // Sinus: hard turns against the attacker's turn, power off when he is close.
                let Some(d) = self.danger.and_then(|d| world.get(d)).cloned() else {
                    self.pop();
                    return;
                };
                if self.first {
                    self.set_speed_mode(9);
                    self.sub_man_count = 0;
                }
                if self.sub_man_count == 0 {
                    let dw = d.ori * d.w;
                    let k = self.rnd.range(60.0, 90.0);
                    self.sin_kren = if dw.z > 0.0 { -k } else { k };
                }
                let de = (fm.energy() - d.energy) * 0.1019;
                if (fm.s.pos - d.pos).length_squared() < 5000.0 || de < -200.0 {
                    self.set_speed_mode(8);
                    fm.ct.throttle = 0.0;
                } else {
                    self.set_speed_mode(9);
                }
                fm.ct.flaps = if fm.speed() < 80.0 {
                    1.0
                } else if fm.speed() < 120.0 {
                    0.33
                } else {
                    0.2
                };
                fm.ct.aileron = -0.08 * (kren + self.sin_kren);
                fm.ct.elevator = 0.9;
                fm.ct.rudder = 0.0;
                self.sub_man_count += 1;
                if self.sub_man_count > 15 {
                    self.sub_man_count = 0;
                }
                if self.mn_time > 10.0 {
                    self.pop();
                }
            }
            30 => {
                self.push(14);
                self.push(18);
                self.pop();
            }
            31 => {
                self.push(14);
                self.push(19);
                self.pop();
            }
            32 => self.zigzag_spit(fm, world, dt),
            33 => self.half_loop_down_135(fm, dt),
            34 => {
                // Hartmann redout: bunt into a steep dive.
                if self.first {
                    if self.alt < 500.0 {
                        self.pop();
                        return;
                    }
                    self.direction = tang;
                    self.set_speed_mode(9);
                }
                let d = kren - if kren > 0.0 { 35.0 } else { -35.0 };
                fm.ct.aileron = -0.04 * d;
                fm.ct.rudder = if kren > 0.0 { 1.0 } else { -1.0 };
                fm.ct.elevator = -1.0;
                if self.direction > tang + 45.0 || tang < -60.0 || self.mn_time > 4.0 {
                    self.pop();
                }
            }
            35 => {
                // A full roll.
                if self.first {
                    self.direction = kren;
                    self.submaneuver = if kren > 0.0 { 1 } else { -1 };
                    self.tmpi = 0;
                    self.set_speed_mode(9);
                }
                fm.ct.aileron = self.submaneuver as f64;
                fm.ct.rudder = 0.0;
                let k = 0.01111 * (90.0 - kren.abs());
                fm.ct.elevator = if kren > -90.0 && kren < 90.0 {
                    -0.08 * k * (tang - 3.0)
                } else {
                    0.08 * k * (tang - 3.0)
                };
                if kren * self.direction < 0.0 {
                    self.tmpi = 1;
                }
                let past = if self.submaneuver <= 0 {
                    kren < self.direction
                } else {
                    kren > self.direction
                };
                if (self.tmpi == 1 && past) || self.mn_time > 17.5 {
                    self.pop();
                }
            }
            36 | 37 => {
                if self.first {
                    if fm.speed() < vmax * 0.5 {
                        self.pop();
                        return;
                    }
                    self.submaneuver = 0;
                    self.direction = self.rnd.range(-30.0, 80.0);
                    self.set_speed_mode(9);
                }
                self.max_aoa = if fm.s.vel.z > 0.0 { 14.0 } else { 24.0 };
                match self.submaneuver {
                    0 => {
                        fm.ct.aileron = -0.04 * kren;
                        fm.ct.rudder = -0.1 * fm.aos();
                        if kren.abs() < 45.0 {
                            self.submaneuver += 1;
                        }
                    }
                    1 => {
                        fm.ct.aileron = 0.0;
                        if !(fm.overload() > self.max_g)
                            && !(fm.aoa() > self.max_aoa)
                            && !(fm.ct.elevator > 1.0)
                        {
                            fm.ct.elevator += 0.8 * dt;
                        } else {
                            fm.ct.elevator -= 0.4 * dt;
                        }
                        if tang > self.direction {
                            self.submaneuver += 1;
                        }
                        if fm.speed() < vmin * 1.25 {
                            self.pop();
                        }
                    }
                    _ => {
                        let next = if self.maneuver != 36 { 35 } else { 7 };
                        self.push(next);
                        self.pop();
                    }
                }
            }
            38 => {
                if self.first {
                    fm.ct.rudder = if kren > 0.0 { 1.0 } else { -1.0 };
                }
                fm.ct.aileron = (fm.ct.aileron - 0.02 * kren).clamp(-0.1, 0.1);
                fm.ct.elevator =
                    (fm.speed() * 3.6 - 180.0 - tang * 10.0 - fm.s.vel.z * 5.0) * 0.004;
                if self.mn_time > 3.5 {
                    self.pop();
                }
            }
            39 => {
                self.set_speed_mode(6);
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator = -0.04 * (tang + 10.0);
                fm.ct.rudder = if fm.ct.rudder > 0.1 {
                    0.8
                } else if fm.ct.rudder < -0.1 {
                    -0.8
                } else if kren > 0.0 {
                    1.0
                } else {
                    -1.0
                };
                if fm.speed() > vmax || self.mn_time > 7.0 {
                    self.pop();
                }
            }
            40 => {
                self.push(39);
                self.push(GAIN);
                self.pop();
            }
            41 => {
                self.push(13);
                self.push(18);
                self.pop();
            }
            42 => {
                self.push(19);
                self.push(GAIN);
                self.pop();
            }
            77 => self.turn_hard(fm, world, dt),
            83 => {
                // Barrel roll with full rudder, power off unless the attacker is close.
                if self.first || self.sub_man_count == 0 {
                    self.sub_man_count += 1;
                    self.submaneuver = if kren > 0.0 { 1 } else { -1 };
                    self.direction = self.rnd.range(0.25, 4.7);
                    let close = self
                        .danger
                        .and_then(|d| world.get(d))
                        .is_some_and(|d| (d.pos - fm.s.pos).length() <= 150.0);
                    if close {
                        self.set_speed_mode(9);
                    } else {
                        self.set_speed_mode(8);
                        fm.ct.throttle = 0.0;
                    }
                    self.da = if kren < 0.0 { -1.0 } else { kren };
                }
                fm.ct.rudder = -(self.submaneuver as f64);
                if fm.aoa() < fm.aoa_crit() * 0.8 {
                    fm.ct.elevator = 1.0;
                } else {
                    fm.ct.elevator -= 0.1 * dt;
                }
                fm.ct.aileron = 0.5 + self.da / (2.0 + self.mn_time);
                if self.mn_time > self.direction || self.alt < 100.0 {
                    self.pop();
                }
            }
            87 => self.ivan(fm, world, dt),
            95 => {
                // Panic: a hard turn, then maybe freeze or jump.
                self.set_speed_mode(7);
                self.sm_const_power = 0.98;
                if fm.overload() < 1.0 / kren.to_radians().cos().abs().max(0.05) {
                    fm.ct.elevator += dt;
                }
                let d = wrap180(if kren > 0.0 {
                    kren - 70.0
                } else {
                    kren - 290.0
                });
                fm.ct.aileron = -0.015 * d;
                fm.ct.rudder = -0.1 * fm.aos();
                let ss = self.sk.sub_skill;
                if self.mn_time > (16.0 - ss as f64) * 0.125 {
                    if ss <= 7 && self.rnd.int(0, 1000) >= 50 - 3 * ss {
                        if self.rnd.int(0, 1000) < 30 - 4 * ss
                            || (self.rnd.int(0, 100) < 20 && self.alt < 200.0)
                        {
                            self.bail_out = true;
                            self.task = TASK_NONE;
                        } else if self.rnd.int(0, 1000) >= 50 - 3 * ss {
                            self.pop();
                        } else {
                            self.push(96);
                            self.pop();
                        }
                    } else {
                        self.pop();
                    }
                }
            }
            96 => {
                // Frozen: wings level, nose level.
                fm.ct.aileron = -0.04 * kren;
                fm.ct.elevator = -0.04 * tang;
                fm.ct.rudder = 0.0;
                let ss = self.sk.sub_skill;
                if self.mn_time > (10.0 - ss as f64) * 0.5 {
                    if self.rnd.int(0, 1000) < 20 - 4 * ss {
                        self.bail_out = true;
                        self.task = TASK_NONE;
                    }
                    self.pop();
                }
            }
            _ => {
                // Not ported yet: back to what was below it.
                self.pop();
            }
        }
    }

    /// `groundAttack` (43): level bombers line up and release when the fall time carries the
    /// bombs onto the target; fighters and attack aircraft dive-bomb shallowly or strafe.
    fn ground_attack(&mut self, fm: &mut Fm, world: &World, tp: DVec3, tv: DVec3, dt: f64) {
        self.set_speed_mode(4);
        self.sm_const_speed = 120.0;
        let aoa_lim = if fm.s.vel.z > 0.0 { 3.0 } else { 4.0 };
        let bombs = world.has_bombs;
        if !bombs && !self.stormovik && !self.fighter && !self.dive_bomber {
            self.set_maneuver(NONE);
            self.next_waypoint = true;
            return;
        }
        if !bombs {
            self.ground_attack_guns(fm, world, tp, tv, dt);
            return;
        }
        if self.fighter || self.stormovik {
            self.ground_attack_shallow_dive(fm, world, tp, tv, dt);
            return;
        }
        let h = (fm.s.pos.z - tp.z).max(0.0);
        let fall = (2.0 * h * 0.1019).sqrt() + 0.0017 * h;
        let lead = (fall + 5.0) * 0.33333;
        let mut ve = tp + tv * (lead * self.skill as f64) - fm.s.pos;
        ve.z += -0.5 + self.rnd.range(-2.0, 0.8);
        let flat = ve.truncate().length();
        if flat > fm.speed() * fall + 500.0 {
            ve.z += 200.0;
        } else {
            ve.z = 0.0;
        }
        let vt = ve.normalize_or_zero();
        let body = fm.to_body(ve).normalize_or_zero();
        let vel_dir = fm.s.vel.normalize_or_zero();
        if flat + 4.0 * fall < fm.speed() * fall && body.x > 0.0 && vel_dir.dot(vt) > 0.98 {
            self.bombs_out = true;
            self.push(NONE);
            self.push(55);
            self.push(48);
            self.pop();
            self.end_gattack = true;
        }
        if body.x < 0.0 {
            self.push(NONE);
            self.push(55);
            self.push(10);
            self.pop();
        }
        let kren = fm.kren();
        fm.ct.aileron = if body.y.abs() > 0.1 {
            -body.y.atan2(body.z)
        } else {
            -body.y.atan2(body.x)
        } - 0.016 * kren;
        fm.ct.rudder = if body.y.abs() > 0.001 {
            -98.0 * body.y.atan2(body.x)
        } else {
            0.0
        };
        if fm.ct.rudder * fm.s.w.z > 0.0 {
            fm.s.w.z = 0.0;
        } else {
            fm.s.w.z *= 1.04;
        }
        let mut want = body.z.atan2(body.x);
        if body.y.abs() < 0.002 && body.z.abs() < 0.002 {
            want = 0.0;
        }
        if body.x < 0.0 {
            want = 1.0;
        } else {
            if want * fm.s.w.y > 0.0 {
                fm.s.w.y = 0.0;
            }
            if want < 0.0 {
                if fm.overload() < 0.1 {
                    want = 0.0;
                }
                fm.ct.elevator = fm.ct.elevator.min(0.0);
            } else {
                fm.ct.elevator = fm.ct.elevator.max(0.0);
            }
        }
        if !(fm.overload() > self.max_g) && !(fm.aoa() > aoa_lim) && !(fm.ct.elevator > want) {
            fm.ct.elevator += 0.2 * dt;
        } else {
            fm.ct.elevator -= 0.2 * dt;
        }
    }

    /// `groundAttackCassette` (52): small bombs strewn in a low level pass along the target's
    /// line, from 3 km behind and 250 m up, down to 45 m over it.
    /// `VisCheck.seekCheck` without the own-airframe test: looking mostly ahead for `t`.
    fn seek_check(&mut self, fm: &Fm, world: &World, t: &Other) -> bool {
        let roll = self.rnd.range(0.0, 100.0);
        let seen = crate::vis::Seen {
            pos: t.pos,
            half_span: t.half_span,
            conspicuous: t.conspicuous,
            bright: t.bright,
        };
        let me = fm.s.pos;
        crate::vis::notices(
            me,
            fm.s.ori,
            self.maneuver,
            self.sk.sight,
            crate::vis::Look::SEEK,
            &seen,
            roll,
            world.light,
            world.sky,
        ) && !(1..16).any(|i| {
            let p = me.lerp(t.pos, i as f64 / 16.0);
            p.z < (world.height)(p.x, p.y)
        })
    }

    /// `SEEK` (99): the target lost in the dark (or cloud). Fly to where it should be by now;
    /// close to it (or after a while) look; failing that guess again, or circle and wait for a
    /// flight-mate's sighting. After `time_to_search` try another target; with none, the
    /// leader forgets that flight.
    fn seek(&mut self, fm: &mut Fm, world: &World, dt: f64, out: &mut Vec<Message>) {
        let me_id = world.my_id;
        let Some(t) = self
            .target
            .and_then(|id| world.get(id))
            .filter(|t| t.army != world.army && t.ok && world.bullet_speed.is_some())
            .cloned()
        else {
            self.target = None;
            self.clear_stack();
            self.set_maneuver(NONE);
            return;
        };
        let step = dt;
        let cloud = world.cloud_height;
        match self.submaneuver {
            0 => {
                self.old_target = self.target;
                out.push(Message::ConvPoint {
                    me: me_id,
                    target: t.id,
                    pos: t.pos,
                });
                self.submaneuver += 1;
            }
            1 => {
                self.last_known = t.pos;
                self.seek_v = t.vel;
                let r = |m: &mut Self, a: i32, b: i32| m.rnd.int(a.min(b), a.max(b)) as f64;
                let idx = self.index;
                match world.out_num {
                    n if n < 0 => {
                        let (v, high): (DVec3, bool) = match (n, idx) {
                            (-3, 0) | (-2, 2) => {
                                let base = if n == -3 {
                                    (20, 50, 20, 50, 10, 50)
                                } else {
                                    (20, 50, 20, 50, -20, 50)
                                };
                                (
                                    DVec3::new(
                                        r(self, base.0, base.1),
                                        r(self, base.2, base.3),
                                        r(self, base.4, base.5),
                                    ),
                                    true,
                                )
                            }
                            (-3, 1) | (-2, 1) => (
                                DVec3::new(r(self, -50, -120), r(self, -50, -120), r(self, 0, 50)),
                                n == -3,
                            ),
                            (-3, 2) => (
                                DVec3::new(r(self, 20, 50), r(self, 20, 50), r(self, -20, 50)),
                                false,
                            ),
                            (-3, 3) | (-2, 3) => (
                                DVec3::new(r(self, 50, 120), r(self, 50, 120), r(self, -50, 30)),
                                false,
                            ),
                            (-2, 0) => (
                                DVec3::new(r(self, -50, 50), r(self, -50, 50), r(self, 10, 50)),
                                true,
                            ),
                            (-1, _) => (
                                DVec3::new(r(self, -50, 50), r(self, -50, 50), r(self, -25, 25)),
                                true,
                            ),
                            _ => (DVec3::ZERO, true),
                        };
                        self.seek_v += v;
                        self.desired_alt = match (n, high) {
                            (-1, _) => cloud + 1000.0 + r(self, -200, 500),
                            (_, true) => cloud + 1500.0 + r(self, -200, 500),
                            _ => cloud - r(self, 200, 500),
                        };
                        self.time_to_search = match n {
                            -3 => 100.0 + r(self, 0, 200),
                            -2 => 50.0 + r(self, 0, -100 * n),
                            -1 if world.flight_size >= 3 => 5.0 + r(self, 0, 20),
                            -1 => 50.0 + r(self, 0, 100),
                            _ => 100.0 + r(self, 0, 200),
                        };
                    }
                    n if n > 0 => {
                        self.different_target(world);
                        self.pop();
                        return;
                    }
                    _ => {
                        let k = 200 / world.flight_size.max(1) as i32;
                        self.time_to_search = 100.0 + r(self, 0, k);
                        self.desired_alt = cloud + 1500.0 + r(self, -200, 500);
                    }
                }
                self.last_known += self.seek_v * step;
                self.submaneuver += 1;
            }
            2 => {
                self.last_known += self.seek_v * step;
                let ve = self.last_known - fm.s.pos;
                let dist = ve.length();
                if dist < 200.0 || self.sub_man_count > 100 {
                    self.sub_man_count = 0;
                    if self.seek_check(fm, world, &t) {
                        out.push(Message::ConvPoint {
                            me: me_id,
                            target: t.id,
                            pos: t.pos,
                        });
                        self.pop();
                        return;
                    }
                    let g = t.overload.abs();
                    let a = self.rnd.range(0.0, 70.0 + self.skill as f64 * 10.0);
                    if a > 10.0 + g * 5.0 + dist * 0.05 {
                        // Lost: guess again from where it really is.
                        self.submaneuver -= 1;
                    } else {
                        self.submaneuver += 1;
                    }
                }
                self.aim(fm, ve);
                self.attack_turn(fm, dist, dt, 2.0 + self.skill as f64 * 2.0, false);
            }
            3 => {
                if self.sub_man_count > 100 {
                    self.sub_man_count = 0;
                    if self.seek_check(fm, world, &t) {
                        self.pop();
                        return;
                    }
                    self.submaneuver -= 1;
                    // A flight-mate's sighting of the last minute.
                    let conv = world
                        .conv_points
                        .and_then(|m| m.get(&t.id))
                        .filter(|c| c.1 != me_id && world.time_ms.saturating_sub(c.2) <= 60_000);
                    if let Some(&(mut p, _, _)) = conv {
                        let d = (fm.s.pos - p).length();
                        if d > 700.0 {
                            p.z += self.rnd.int(-200, 200) as f64;
                            p.y += self.rnd.range(-d / 10.0, d / 10.0);
                            p.x -= d / 10.0;
                        }
                        self.last_known = p;
                        self.seek_v = t.vel;
                    }
                }
                if self.time_to_search < self.mn_time {
                    self.different_target(world);
                    if self.target == self.old_target {
                        if self.index == 0 {
                            out.push(Message::LostFlight {
                                me: me_id,
                                target: t.id,
                            });
                        }
                        self.clear_stack();
                        self.set_maneuver(NONE);
                        return;
                    }
                    self.pop();
                    return;
                }
                self.sub_man_count += 1;
                // Circle at ±35° of bank, holding the search height.
                self.set_speed_mode(7);
                self.sm_const_power = 0.9;
                let mut da = kren_deg(fm);
                da -= if da > 0.0 { 35.0 } else { 325.0 };
                if da < -180.0 {
                    da += 360.0;
                }
                fm.ct.aileron = -0.01 * da;
                let climb = (0.002 * (self.desired_alt - fm.s.pos.z + 250.0)).min(0.66);
                fm.ct.elevator = -0.04 * (fm.tangage() - 1.0) + climb;
            }
            _ => {}
        }
    }

    /// `getDifferentTarget`: the flight's choice of enemy (`setAAttackObject`), up to five
    /// tries for one other than the old; failing that the old one.
    fn different_target(&mut self, world: &World) {
        let pick = world
            .attack_object
            .filter(|&id| Some(id) != self.old_target);
        self.target = pick.or(world.attack_object).or(self.old_target);
    }

    /// `groundAttackTinyTim` (47): out to 3 km behind the target (along its course, or our
    /// line to it) and 500 m up, then in at 80 m over it at 120 m/s, the heavy rocket fired
    /// within 1.5 km once it sits within 40 m sideways and 30 m up or down.
    fn ground_attack_tiny_tim(&mut self, fm: &mut Fm, gt: GroundTarget, dt: f64) {
        self.max_g = 5.0;
        self.max_aoa = 8.0;
        self.set_speed_mode(4);
        self.sm_const_speed = 120.0;
        match self.submaneuver {
            0 => {
                if self.sub_man_count == 0 {
                    self.vtarg = gt.pos;
                    let mut d = gt.vel;
                    if d.length() < 0.5 {
                        d = self.vtarg - fm.s.pos;
                    }
                    let d = d.normalize_or_zero();
                    self.vtarg.x -= d.x * 3000.0;
                    self.vtarg.y -= d.y * 3000.0;
                    self.vtarg.z += 500.0;
                }
                let ve = self.vtarg - fm.s.pos;
                self.sub_man_count += 1;
                if ve.length() < 1000.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
                self.aim(fm, ve);
                self.far_turn_to_direction(fm, 4.0);
            }
            1 => {
                self.vtarg = gt.pos + DVec3::new(0.0, 0.0, 80.0);
                let ve = self.vtarg - fm.s.pos;
                let d = ve.length();
                let b = fm.to_body(ve);
                self.sub_man_count += 1;
                if d < 1500.0 {
                    if b.y.abs() < 40.0 && b.z.abs() < 30.0 {
                        self.triggers[2] = true;
                    }
                    self.push(NONE);
                    self.push(10);
                    self.push(48);
                    self.pop();
                    self.dont_switch = true;
                }
                if d < 500.0 && b.x < 0.0 {
                    self.push(NONE);
                    self.push(10);
                    self.pop();
                }
                self.aim(fm, ve);
                if self.ve.x < 0.8 {
                    self.turn_to_direction(fm, dt);
                } else {
                    self.attack_turn(fm, d, dt, 2.0 + self.skill as f64 * 1.5, false);
                }
            }
            _ => {
                self.submaneuver = 0;
                self.sub_man_count = 0;
            }
        }
    }

    fn ground_attack_cassette(&mut self, fm: &mut Fm, _world: &World, gt: GroundTarget, dt: f64) {
        self.max_g = 5.0;
        self.max_aoa = 8.0;
        self.set_speed_mode(4);
        self.sm_const_speed = 120.0;
        let rel = gt.pos - fm.s.pos;
        let flat = rel.truncate().length();
        if self.submaneuver == 3
            && self.sub_man_count > 0
            && self.sub_man_count < 45
            && flat > 200.0
        {
            // Slide sideways onto the line.
            let along = self.vxy * self.vxy.dot(rel);
            let off = rel - along;
            let l = off.length();
            let k = if l > 150.0 { 7.5 / l } else { 0.05 };
            fm.s.vel += DVec3::new(off.x * k, off.y * k, 0.0);
        }
        if flat <= 200.0 {
            self.sub_man_count = 50;
        }
        if self.first {
            self.vtarg = gt.pos;
            self.submaneuver = 0;
        }
        if self.sub_man_count == 0 {
            match self.submaneuver {
                1 => {
                    let mut d = gt.vel;
                    if d.length() < 0.5 {
                        d = rel;
                    }
                    let d = d.normalize_or_zero();
                    self.vxy = d;
                    self.vtarg.x -= d.x * 3000.0;
                    self.vtarg.y -= d.y * 3000.0;
                    self.vtarg.z += 250.0;
                }
                2 => {
                    self.vtarg = gt.pos - DVec3::new(self.vxy.x, self.vxy.y, 0.0) * 1000.0;
                    self.vtarg.z += 50.0;
                }
                3 => {
                    self.check_ground = false;
                    self.vtarg = gt.pos + DVec3::new(self.vxy.x, self.vxy.y, 0.0) * 1000.0;
                    self.vtarg.z += 50.0;
                }
                _ => {}
            }
        }
        let ve = self.vtarg - fm.s.pos;
        let dist = ve.length();
        self.aim(fm, ve);
        if self.alt < 10.0 {
            self.push(NONE);
            self.push(PULL_UP);
            self.pop();
        }
        match self.submaneuver {
            0 => {
                self.set_speed_mode(9);
                self.sub_man_count += 1;
                if self.sub_man_count > 60 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            1 => {
                self.set_speed_mode(9);
                self.sub_man_count += 1;
                if dist < 1000.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            2 => {
                self.set_speed_mode(6);
                self.sub_man_count += 1;
                if dist < 155.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
                if self.sub_man_count > 320 {
                    self.push(NONE);
                    self.push(10);
                    self.pop();
                }
            }
            _ => {
                self.set_speed_mode(6);
                self.sub_man_count += 1;
                // Settle at 45 m, wings level and without sideslip.
                fm.s.vel.z *= 0.8;
                let mut b = fm.s.ori.inverse() * fm.s.vel;
                b.y *= 0.9;
                fm.s.vel = fm.s.ori * b;
                let k = (self.sub_man_count as f64).max(100.0);
                let c = if self.alt > 45.0 { 0.002 } else { 0.005 };
                fm.s.vel.z -= c * (self.alt - 45.0) * k;
                let h = self.alt.max(0.0);
                if dist < 1080.0 + fm.speed() * (2.0 * h / 9.81).sqrt() {
                    self.bombs_out = true;
                }
                if self.ve.x < 0.0 || dist < 350.0 || self.sub_man_count > 160 {
                    self.next_waypoint = true;
                    self.push(NONE);
                    self.push(10);
                    self.push(10);
                    self.pop();
                }
            }
        }
        if self.submaneuver == 0 {
            self.ve = DVec3::X;
        }
        self.turn_to_direction(fm, dt);
    }

    /// `groundAttackKamikaze` (46): a wide run-in 1.5 km out and 500 m up, beside the target,
    /// then a dive into it with every trigger held inside 50 m.
    fn ground_attack_kamikaze(&mut self, fm: &mut Fm, world: &World, gt: GroundTarget, dt: f64) {
        self.kamikaze = true;
        if self.submaneuver == 0 && self.sub_man_count == 0 {
            self.set_bull_time(world, 0.0);
        }
        self.max_aoa = 15.0;
        let sk = self.skill as f64;
        match self.submaneuver {
            0 | 1 => {
                self.check_ground = true;
                if self.submaneuver == 0 && self.sub_man_count == 0 {
                    self.rockets_delay = 0;
                    self.vtarg = gt.pos;
                    let mut d = fm.s.vel;
                    d.x += self.rnd.range(-100.0, 100.0);
                    d.y += self.rnd.range(-100.0, 100.0);
                    d.z = 0.0;
                    if d.length() < 1.0e-4 {
                        d = gt.pos - fm.s.pos;
                        d.z = 0.0;
                    }
                    let d = d.normalize_or_zero();
                    self.vtarg.x -= d.x * 1500.0;
                    self.vtarg.y -= d.y * 1500.0;
                    self.vtarg.z += 400.0;
                    self.const_vtarg = self.vtarg;
                    let to = (self.const_vtarg - fm.s.pos).normalize_or_zero();
                    let c = to.cross(d);
                    let e = to - d;
                    self.vtarg.z += 100.0;
                    if c.z > 0.0 {
                        self.vtarg.x += e.y * 1000.0;
                        self.vtarg.y -= e.x * 1000.0;
                    } else {
                        self.vtarg.x -= e.y * 1000.0;
                        self.vtarg.y += e.x * 1000.0;
                    }
                    self.const_vtarg1 = self.vtarg;
                }
                let point = if self.submaneuver == 0 {
                    self.const_vtarg1
                } else {
                    self.const_vtarg
                };
                let rel = point - fm.s.pos;
                let d = rel.length();
                if self.submaneuver == 0 && fm.to_body(rel).x < 0.0 {
                    self.push(NONE);
                    self.push(8);
                    self.pop();
                    self.dont_switch = true;
                    return;
                }
                self.aim(fm, rel);
                self.set_speed_mode(6);
                self.far_turn_to_direction(fm, 4.0);
                self.sub_man_count += 1;
                if d < 300.0 {
                    self.submaneuver += 1;
                    self.gattack_counter += 1;
                    self.sub_man_count = 0;
                }
                if self.submaneuver == 1 && self.sub_man_count > 700 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
                if self.sub_man_count > 1000 {
                    self.sub_man_count = 0;
                }
            }
            _ => {
                self.check_ground = false;
                let mut ve = gt.pos - fm.s.pos;
                let d = ve.length();
                ve += (gt.vel - fm.s.vel) * (d * self.bull_time * 0.3333 * sk);
                let up = (0.3 * (d - 1000.0)).clamp(0.0, 300.0);
                ve.z += up + self.rnd.range(-3.0, 3.0) * (3 - self.skill) as f64;
                let body = fm.to_body(ve);
                if d < 50.0 && body.y.abs() < 40.0 && body.z.abs() < 30.0 {
                    self.triggers = [true; 4];
                }
                if body.x < -50.0 {
                    self.push(NONE);
                    self.push(55);
                    self.push(10);
                    self.pop();
                    self.dont_switch = true;
                    return;
                }
                self.aim(fm, ve);
                self.attack_turn(fm, d, dt, 4.0 + sk * 2.0, false);
                self.set_speed_mode(4);
                self.sm_const_speed = 130.0;
            }
        }
    }

    /// `groundAttackTorpedo` (51): swing out 3 km to the target's beam, come in at the drop
    /// height and speed, lead the ship by the torpedo's run and drop inside 800 m, then break
    /// away level.
    fn ground_attack_torpedo(&mut self, fm: &mut Fm, world: &World, gt: GroundTarget, dt: f64) {
        let Some(t) = world.torpedo.clone() else {
            self.next_waypoint = true;
            self.set_maneuver(NONE);
            return;
        };
        self.max_g = 5.0;
        self.max_aoa = 8.0;
        self.set_speed_mode(4);
        self.sm_const_speed = t.drop_speed / 3.7;
        let drop_alt = t.drop_altitude + 10.0;
        let mut size = 0.0;
        let mut high = 0.0;
        let rel = gt.pos - fm.s.pos;
        if self.first {
            self.vtarg = gt.pos;
            self.submaneuver = 0;
        }
        if self.submaneuver == 1 && self.sub_man_count == 0 {
            // Out to the beam: 3 km to the side of the target's course, on our side of it.
            let mut along = gt.pos - self.vtarg;
            if along.length() > 1.0e-4 {
                along = along.normalize();
            }
            let mut side = DVec3::new(along.y * 3000.0, -along.x * 3000.0, 0.0);
            self.direc = side.dot(rel) > 0.0;
            if self.direc {
                side = -side;
            }
            self.vtarg += side;
            self.vtarg.x += gt.vel.x * 80.0;
            self.vtarg.y += gt.vel.y * 80.0;
            self.vtarg.z = 80.0;
            let k = 3.5 - self.skill as f64;
            self.targ_dev = DVec3::new(
                self.rnd.range(-16.0, 16.0) * k,
                self.rnd.range(-16.0, 16.0) * k,
                0.0,
            );
        }
        if self.submaneuver == 2 {
            // Lead the ship by the torpedo's run to it.
            if gt.radius > 80.0 {
                size = 50.0;
            }
            if gt.radius > 130.0 {
                size = 100.0;
            }
            if gt.radius < 25.0 {
                size = -50.0;
            }
            let mut run = 950.0;
            if drop_alt > 110.0 {
                high = drop_alt;
                run += drop_alt * 0.4;
            }
            let throw = (0.204 * fm.s.pos.z.max(0.0)).sqrt() * fm.speed();
            let lead = (run + size - throw) / t.velocity.max(1.0);
            self.vtarg = gt.pos + DVec3::new(gt.vel.x * lead, gt.vel.y * lead, 0.0);
            self.vtarg.z = drop_alt;
            if fm.s.pos.z < 30.0 {
                self.vtarg.z += 3.0 * (30.0 - fm.s.pos.z);
            }
            self.vtarg += self.targ_dev;
        }
        let ve = self.vtarg - fm.s.pos;
        let dist = ve.length();
        if self.alt < drop_alt - 5.0 {
            if fm.s.vel.z < 0.0 {
                fm.s.vel.z += (drop_alt - self.alt) * 0.25;
            }
            if self.alt < 8.0 || (self.alt < 20.0 && dist < 75.0) {
                self.set_maneuver(PULL_UP);
            }
        } else if self.alt > drop_alt + 5.0 && self.submaneuver == 1 && fm.s.vel.z > 0.0 {
            fm.s.vel.z -= 1.0;
        }
        match self.submaneuver {
            0 => {
                self.sub_man_count += 1;
                if self.sub_man_count > 60 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            1 => {
                self.set_speed_mode(4);
                self.sub_man_count += 1;
                if dist < 1200.0 || (dist < 2000.0 && gt.fixed) {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            2 => {
                self.set_speed_mode(4);
                let reach = t.velocity * t.travel_time - 150.0;
                if dist < 800.0 + size + high || (gt.fixed && dist < reach && world.over_water) {
                    self.bombs_out = true;
                    self.set_speed_mode(6);
                    self.next_waypoint = true;
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            _ => {
                self.set_speed_mode(9);
                self.sub_man_count += 1;
                if self.sub_man_count > 150 {
                    self.task = TASK_FLY_WAYPOINT;
                    self.push(NONE);
                    self.push(8);
                    self.pop();
                    self.submaneuver = 0;
                    self.sub_man_count = 0;
                }
            }
        }
        let mut body = fm.to_body(ve);
        if self.submaneuver == 3 {
            body = DVec3::new(1.0, 0.09, if self.sub_man_count < 20 { 0.03 } else { 0.01 });
            if !self.direc {
                body.y = -body.y;
            }
        }
        self.ve = body.normalize_or_zero();
        self.turn_to_direction(fm, dt);
    }

    /// `groundAttackTorpedoToKG` (73): a torpedo attack with the gyro angled
    /// (`TypeHasToKG`). Out 3 km to the target's beam at 80 m, then in at the drop height. It
    /// drops from beyond 1.8 km, within the torpedo's reach (at most 2.7 km) shortened by 8 m a
    /// degree the attack is more than 90° off the target's bow (100 m more at skill 2), with the
    /// target within 0.2 rad of our flight path. The gyro is set so the torpedo meets the target
    /// (`ToKGUtils`). Closer than 1.5 km without dropping, it turns to the plain torpedo attack.
    fn ground_attack_torpedo_tokg(
        &mut self,
        fm: &mut Fm,
        world: &World,
        gt: GroundTarget,
        dt: f64,
    ) {
        let t = world.torpedo.clone();
        self.max_g = 5.0;
        self.max_aoa = 8.0;
        self.set_speed_mode(4);
        self.sm_const_speed = t.as_ref().map_or(100.0, |t| t.drop_speed / 3.7);
        let drop_alt = t.as_ref().map_or(50.0, |t| t.drop_altitude + 10.0);
        let rel = gt.pos - fm.s.pos;
        if self.first {
            self.vtarg = gt.pos;
            self.submaneuver = 0;
        }
        if self.submaneuver == 1 && self.sub_man_count == 0 {
            let mut along = gt.pos - self.vtarg;
            if along.length() > 1.0e-4 {
                along = along.normalize();
            }
            let mut side = DVec3::new(along.y * 3000.0, -along.x * 3000.0, 0.0);
            self.direc = side.dot(rel) > 0.0;
            if self.direc {
                side = -side;
            }
            self.vtarg += side;
            self.vtarg.z = 80.0;
        }
        if self.submaneuver == 2 {
            self.vtarg = gt.pos;
            self.vtarg.z = drop_alt;
            if fm.s.pos.z < 30.0 {
                self.vtarg.z += 3.0 * (30.0 - fm.s.pos.z);
            }
        }
        let ve = self.vtarg - fm.s.pos;
        let dist = ve.length();
        if self.alt < drop_alt - 5.0 {
            if fm.s.vel.z < 0.0 {
                fm.s.vel.z += (drop_alt - self.alt) * 0.25;
            }
            if self.alt < 8.0 || (self.alt < 20.0 && dist < 75.0) {
                self.set_maneuver(PULL_UP);
            }
        } else if self.alt > drop_alt + 5.0 && self.submaneuver == 1 && fm.s.vel.z > 0.0 {
            fm.s.vel.z -= 1.0;
        }
        match self.submaneuver {
            0 => {
                self.sub_man_count += 1;
                if self.sub_man_count > 60 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            1 => {
                self.set_speed_mode(4);
                self.sub_man_count += 1;
                if dist < 4000.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            2 => {
                self.set_speed_mode(4);
                let off = ve.angle_between(fm.s.vel);
                // The attack's angle off the target's bow: 180° less our heading off its.
                let ours = fm.s.vel.y.atan2(fm.s.vel.x).to_degrees();
                let mut aspect = 180.0 - (ours - gt.yaw.to_degrees());
                if aspect < -180.0 {
                    aspect += 360.0;
                } else if aspect > 180.0 {
                    aspect -= 360.0;
                }
                let (v, tt) = t
                    .as_ref()
                    .map_or((20.0, 100.0), |t| (t.velocity, t.travel_time));
                let reach = (v * tt - 10.0).min(2700.0);
                let mut short = ((aspect.abs() - 90.0) * 8.0).max(0.0);
                if self.skill == 2 {
                    short += 100.0;
                }
                if dist < reach - short && dist > 1800.0 && off < 0.2 {
                    let mut k = 1.0;
                    if self.skill == 2 {
                        k = self.rnd.range(0.8, 1.2);
                    } else if self.skill == 3 {
                        k = self.rnd.range(0.9, 1.1);
                    }
                    k += 0.1;
                    let knots = 1.95 * gt.vel.length() * k;
                    self.torpedo_gyro = tokg_gyro_angle(t.as_ref(), aspect, knots);
                    self.bombs_out = true;
                    self.set_speed_mode(6);
                    self.next_waypoint = true;
                    self.push(8);
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                } else if dist < 1500.0 {
                    self.torpedo_gyro = 0.0;
                    self.set_maneuver(51);
                }
            }
            _ => {
                // Away straight (8) at once.
                self.set_speed_mode(9);
                self.push(8);
                self.pop();
            }
        }
        let mut body = fm.to_body(ve);
        if self.submaneuver == 3 {
            body = DVec3::new(1.0, 0.09, if self.sub_man_count < 20 { 0.03 } else { 0.01 });
            if !self.direc {
                body.y = -body.y;
            }
        }
        self.ve = body.normalize_or_zero();
        self.turn_to_direction(fm, dt);
    }

    /// `groundAttackHS293` (71) and `groundAttackFritzX` (72): a run in from 3 km behind the
    /// target and 500 m above it, then the launch from the target's quarter while no earlier
    /// bomb is still being guided.
    fn ground_attack_guided(&mut self, fm: &mut Fm, world: &World, gt: GroundTarget, dt: f64) {
        let fritz = self.maneuver == 72;
        self.max_g = 5.0;
        self.max_aoa = 8.0;
        self.set_speed_mode(4);
        self.sm_const_speed = if fritz { 140.0 } else { 120.0 };
        match self.submaneuver {
            0 => {
                if self.sub_man_count == 0 {
                    let mut along = gt.vel;
                    if along.length() < 0.5 {
                        along = gt.pos - fm.s.pos;
                    }
                    let along = along.normalize_or_zero();
                    self.vtarg = gt.pos - DVec3::new(along.x, along.y, 0.0) * 3000.0
                        + DVec3::new(0.0, 0.0, 500.0);
                }
                let ve = self.vtarg - fm.s.pos;
                self.sub_man_count += 1;
                if ve.length() < if fritz { 15000.0 } else { 10000.0 } {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
                self.ve = fm.to_body(ve).normalize_or_zero();
                self.far_turn_to_direction(fm, 1.0);
            }
            1 => {
                self.vtarg = gt.pos + DVec3::new(0.0, 0.0, 2000.0);
                let mut ve = self.vtarg - fm.s.pos;
                let angle = ve.angle_between(fm.s.vel);
                ve.z = 0.0;
                let dist = ve.length();
                let body = fm.to_body(ve);
                self.sub_man_count += 1;
                // The Hs 293 goes from 2–6.5 km; the Fritz X inside 4 km, and beyond 2 km only
                // from more than 0.4 rad off the target's line.
                let launch = if fritz {
                    dist < 4000.0 && angle < 0.9 && (dist < 2000.0 || angle > 0.4)
                } else {
                    dist > 2000.0 && dist < 6500.0 && angle < 0.9
                };
                if launch && !world.guiding {
                    self.triggers[3] = true;
                    if fritz {
                        self.set_speed_mode(5);
                    }
                    self.push(NONE);
                    self.push(10);
                    self.pop();
                    self.dont_switch = true;
                }
                if dist < 500.0 && body.x < 0.0 {
                    self.push(NONE);
                    self.push(10);
                    self.pop();
                }
                self.ve = body.normalize_or_zero();
                self.turn_to_direction(fm, dt);
            }
            _ => {
                self.submaneuver = 0;
                self.sub_man_count = 0;
            }
        }
    }

    /// `groundAttackShallowDive`: a fighter-bomber's glide onto the target from 250 m above,
    /// releasing when the throw reaches it.
    fn ground_attack_shallow_dive(
        &mut self,
        fm: &mut Fm,
        world: &World,
        tp: DVec3,
        tv: DVec3,
        dt: f64,
    ) {
        self.max_aoa = 10.0;
        if !world.has_bombs {
            self.set_maneuver(NONE);
            return;
        }
        if self.first {
            self.random_val = 50.0 - self.rnd.range(0.0, 100.0);
        }
        self.set_speed_mode(4);
        self.sm_const_speed = 120.0;
        let mut ve = tp - fm.s.pos;
        let drop_h = (-ve.z).max(0.0);
        ve.z += 250.0;
        let reach = ve.truncate().length() + self.random_val * (3 - self.skill) as f64;
        if ve.z < -0.1 * reach {
            ve.z = -0.1 * reach;
        }
        if self.alt + ve.z < 250.0 {
            ve.z = 250.0 - self.alt;
        }
        if self.alt < 50.0 {
            self.push(10);
            self.pop();
        }
        let mut fall = fm.s.vel.z * 0.1019;
        fall += (fall * fall + 2.0 * drop_h * 0.1019).sqrt();
        let throw = fm.s.vel.truncate().length() * fall + 10.0;
        ve += tv * (fall * 0.35 * self.skill as f64);
        if throw >= reach {
            self.bombs_out = true;
            self.set_speed_mode(6);
            self.push(NONE);
            self.push(55);
            self.push(48);
            self.pop();
            self.sub_man_count = 0;
        }
        self.aim(fm, ve);
        self.turn_to_direction(fm, dt);
    }

    /// `groundAttackDiveBomber` (50): from overhead, roll inverted and pull into a steep dive
    /// with dive brakes out, release below 1000 m when on target (or at 600 m), pull out.
    fn ground_attack_dive_bomber(
        &mut self,
        fm: &mut Fm,
        world: &World,
        tp: DVec3,
        tv: DVec3,
        dt: f64,
    ) {
        self.max_g = 5.0;
        self.set_speed_mode(6);
        self.max_aoa = 4.0;
        if !world.has_bombs {
            self.next_waypoint = true;
            self.set_maneuver(NONE);
            return;
        }
        if self.alt < 350.0 {
            self.bombs_out = true;
            fm.ct.airbrake = 0.0;
            self.next_waypoint = true;
            self.push(NONE);
            self.push(8);
            self.push(PULL_UP);
            self.pop();
            self.sub_man_count = 0;
        }
        let rel = tp - fm.s.pos;
        let mut h = -rel.z;
        let flat = rel.truncate().length();
        if flat > 1000.0 || (self.submaneuver == 3 && self.sub_man_count > 100) {
            let k = self.alt / 120.0 * 0.33333;
            self.vtarg = tp + tv * (k * self.skill as f64);
        }
        let mut ve = self.vtarg - fm.s.pos;
        let drop_h = (-ve.z).max(0.0);
        ve += self.vxy;
        h = h.max(-ve.z);
        let flat = ve.truncate().length();
        if self.submaneuver < 2 {
            ve.z = 0.0;
        }
        let dir = ve.normalize_or_zero();
        let vel_dir = fm.s.vel.normalize_or_zero();
        match self.submaneuver {
            0 => {
                let alt = -ve.z.min(0.0) + h * 0.0 + self.alt;
                let _ = alt;
                let hh = self.alt;
                self.man1_dist = if hh < 1200.0 {
                    400.0
                } else if hh > 4500.0 {
                    50.0
                } else {
                    50.0 + 350.0 * (4500.0 - hh) / 3300.0
                };
                let k = (0.01 * hh).max(10.0);
                self.vxy = DVec3::new(
                    self.rnd.range(-10.0, 10.0),
                    self.rnd.range(-10.0, 10.0),
                    self.rnd.range(5.0, k),
                ) * (4 - self.skill) as f64;
                self.vxy.z += (2.0e-5 * hh * hh).clamp(60.0, 350.0);
                self.vtarg = tp;
                self.submaneuver += 1;
            }
            1 => {
                self.set_speed_mode(4);
                self.sm_const_speed = 110.0;
                if flat < self.man1_dist {
                    fm.ct.airbrake = 1.0;
                    if self.fighter {
                        fm.ct.flaps = 1.0;
                    }
                    self.push_current();
                    self.push(6);
                    self.safe_pop();
                    self.submaneuver += 1;
                }
            }
            2 => {
                self.set_speed_mode(4);
                self.sm_const_speed = 110.0;
                self.sub_man_count += 1;
                fm.ct.airbrake = 1.0;
                if self.fighter {
                    fm.ct.flaps = 1.0;
                }
                let mut k = fm.kren();
                if fm.tangage() > -90.0 {
                    k = wrap180(k - 180.0);
                }
                fm.ct.aileron = -0.04 * k - 0.5 * fm.get_w().x;
                if fm.overload() < 4.0 {
                    fm.ct.elevator += 0.3 * dt;
                } else {
                    fm.ct.elevator -= 0.3 * dt;
                }
                if (self.sub_man_count > 30 && fm.tangage() < -90.0) || self.sub_man_count > 150 {
                    self.sub_man_count = 0;
                    self.submaneuver += 1;
                }
            }
            _ => {
                fm.ct.airbrake = 1.0;
                if self.fighter {
                    fm.ct.flaps = 1.0;
                }
                self.set_speed_mode(4);
                self.sm_const_speed = 110.0;
                self.sub_man_count += 1;
                if self.sub_man_count > 80 {
                    let mut fall = fm.s.vel.z * 0.1019;
                    fall += (fall * fall + 2.0 * drop_h * 0.1019).sqrt() + 3.5e-4 * drop_h;
                    let throw = fm.s.vel.truncate().length() * fall;
                    self.vxy.z = (self.vxy.z + 0.2 * (flat - throw)).min(0.7 * drop_h);
                }
                if (self.sub_man_count > 100 && self.alt < 1000.0 && vel_dir.dot(dir) > 0.99)
                    || self.alt < 600.0
                {
                    self.bombs_out = true;
                    fm.ct.airbrake = 0.0;
                    self.next_waypoint = true;
                    self.push(NONE);
                    self.push(8);
                    self.push(PULL_UP);
                    self.pop();
                }
            }
        }
        self.aim(fm, ve);
        if self.submaneuver == 3 {
            self.attack_turn(fm, 1000.0, dt, 30.0, false);
        } else if self.submaneuver != 2 {
            self.turn_to_direction(fm, dt);
        }
    }

    /// `groundAttackGuns`: strafing passes. Set up an approach point off the target's line
    /// (`koeff`, from the wing loading), turn in from there, fire inside 650 m (cannon 550 m)
    /// with a wandering aim, and break away.
    fn ground_attack_guns(&mut self, fm: &mut Fm, world: &World, tp: DVec3, tv: DVec3, dt: f64) {
        if self.submaneuver == 0 && self.sub_man_count == 0 {
            self.set_bull_time(world, fm.speed());
        }
        self.max_aoa = 15.0;
        let sk = self.skill as f64;
        match self.submaneuver {
            0 => {
                self.check_ground = true;
                if self.sub_man_count == 0 {
                    let wing = fm.s.ac.wing_area.max(1.0);
                    let cy = fm.s.ac.wing.cfg[0].cy_crit_h.max(0.1);
                    self.koeff =
                        ((12 - self.sk.flying) as f64 * fm.s.mass() / (wing * cy)).max(800.0);
                    let k = 0.26666668;
                    let rel = tp - fm.s.pos;
                    let d = rel.length();
                    let mut extra = d - self.koeff * 1.75;
                    let mut dir = DVec3::new(tv.x, tv.y, 0.0);
                    let speed = dir.length();
                    let mut ang = 0.0;
                    if speed < 1.0e-4 {
                        let mut t = rel;
                        t.z = 0.0;
                        let t = t.normalize_or_zero();
                        let bearing = t.y.atan2(t.x).to_degrees();
                        let a = wrap180(fm.yaw() - bearing);
                        ang = -0.33 * a.to_radians();
                        extra = if extra < 0.0 { self.koeff * 0.7 } else { 0.0 };
                        dir = rot_z(t, ang);
                    }
                    let dir = dir.normalize_or_zero();
                    let mut vt = tp - dir * self.koeff;
                    vt.z = tp.z + self.koeff * k;
                    self.const_vtarg = vt;
                    if speed < 1.0e-4 {
                        let d2 = rot_z(dir, -0.7 * ang).normalize_or_zero();
                        vt.x -= d2.x * self.koeff * ang.abs() + extra;
                        vt.y -= d2.y * self.koeff * ang.abs() + extra;
                    } else {
                        let to = (self.const_vtarg - fm.s.pos).normalize_or_zero();
                        let c = to.cross(dir);
                        let e = to - dir;
                        if c.z > 0.0 {
                            vt.x += e.y * 0.75 * self.koeff;
                            vt.y -= e.x * 0.75 * self.koeff;
                        } else {
                            vt.x -= e.y * 0.75 * self.koeff;
                            vt.y += e.x * 0.75 * self.koeff;
                        }
                    }
                    vt.z += self.koeff * k * 0.2;
                    self.const_vtarg1 = vt;
                    if (self.const_vtarg1 - self.const_vtarg).length() < 500.0 {
                        self.const_vtarg = (self.const_vtarg1 + self.const_vtarg) * 0.5;
                    }
                }
                let rel = self.const_vtarg1 - fm.s.pos;
                let d = rel.length();
                if fm.to_body(rel).x < 0.0 && d < self.koeff {
                    self.push(NONE);
                    self.push(8);
                    self.pop();
                    self.dont_switch = true;
                    return;
                }
                self.aim(fm, rel);
                self.run_in_speed(fm, self.const_vtarg1.z);
                if d > 1000.0 {
                    self.far_turn_to_direction(fm, 8.0);
                } else {
                    self.attack_turn(fm, d, dt, 4.0 + sk * 2.0, false);
                }
                self.sub_man_count += 1;
                if d < 300.0 {
                    self.submaneuver += 1;
                    self.gattack_counter += 1;
                    self.sub_man_count = 0;
                }
            }
            1 => {
                let rel = self.const_vtarg - fm.s.pos;
                let d = rel.length();
                self.aim(fm, rel);
                self.run_in_speed(fm, self.const_vtarg.z);
                if d > 1000.0 {
                    self.far_turn_to_direction(fm, 8.0);
                } else {
                    self.attack_turn(fm, d, dt, 4.0 + sk * 2.0, false);
                }
                self.sub_man_count += 1;
                if d < 300.0 {
                    self.submaneuver += 1;
                    self.gattack_counter += 1;
                    self.sub_man_count = 0;
                }
            }
            _ => {
                if self.rockets_delay > 0 {
                    self.rockets_delay -= 1;
                }
                if self.sub_man_count > 100 {
                    self.check_ground = false;
                }
                // Terrain between us and the target: break off and come again.
                let blocked = (1..16).any(|i| {
                    let p =
                        fm.s.pos
                            .lerp(tp + DVec3::new(0.0, 0.0, 4.0), i as f64 / 16.0);
                    p.z < (world.height)(p.x, p.y)
                });
                if blocked {
                    self.push(NONE);
                    self.push(38);
                    self.pop();
                    self.gattack_counter = (self.gattack_counter - 1).max(0);
                }
                let mut ve = tp - fm.s.pos;
                let d = ve.length();
                // `setRSDgrd`: the aim wanders by gunnery and flying.
                if self.is_tick(16, 0) {
                    let r = 0.65
                        * self.shooting_deviation
                        * (10.0 - (self.sk.gunnery + self.sk.flying) as f64 * 0.5);
                    self.wander_new =
                        DVec3::new(0.0, self.rnd.range(-1.0, 1.0), self.rnd.range(-1.0, 1.0))
                            .normalize_or_zero()
                            * (r * d * self.bull_time);
                }
                self.wander = self.wander.lerp(self.wander_new, self.sk.wander_rate * 1.2);
                ve += self.wander;
                ve += (tv - fm.s.vel) * (d * self.bull_time * 0.3333 * sk);
                let mut up = (0.3 * (d - 1000.0)).clamp(0.0, 300.0);
                up += d * fm.aoa() * 0.005;
                ve.z += up;
                let body = fm.to_body(ve);
                if d < 800.0 {
                    self.shooting_deviation =
                        (self.shooting_deviation - dt).max((6 - self.sk.gunnery) as f64);
                    if body.y.abs() < 15.0 && body.z.abs() < 10.0 {
                        if d < 650.0 {
                            self.triggers[0] = true;
                        }
                        if d < 550.0 {
                            self.triggers[1] = true;
                        }
                        if world.has_rockets && self.rockets_delay < 1 && d < 570.0 {
                            self.triggers[2] = true;
                            self.rockets_delay += 30;
                        }
                    }
                }
                if (self.sub_man_count <= 200 || body.x >= fm.speed() * 2.4)
                    && !(self.stormovik && self.alt < 80.0)
                    && self.alt >= 40.0
                {
                    self.aim(fm, ve);
                    self.attack_turn(fm, d, dt, 10.0 + sk * 2.0, false);
                    self.set_speed_mode(4);
                    self.sm_const_speed = 100.0;
                    self.sub_man_count += 1;
                } else {
                    // The leader (or a pilot without one) ends its pass.
                    if self.leader.is_none() {
                        self.end_gattack = true;
                    }
                    self.push(NONE);
                    self.push(55);
                    self.push(10);
                    self.push(100);
                    self.pop();
                    self.dont_switch = true;
                }
            }
        }
    }

    fn run_in_speed(&mut self, fm: &Fm, z: f64) {
        if fm.s.pos.z < z {
            self.set_speed_mode(6);
        } else {
            self.set_speed_mode(4);
            self.sm_const_speed = 100.0;
        }
    }

    /// The climb of `ZOOM` (97) and the cloud climb: nose to 15°, the elevator from the speed
    /// over the flaps-down stall.
    fn zoom_climb(&mut self, fm: &mut Fm, dt: f64) {
        let tang = fm.tangage();
        let mut d = fm.ct.elevator;
        if tang <= 15.0 {
            d = (fm.speed() / fm.s.ac.vmin_flaps.max(1.0) * 140.0 - 50.0 - tang * 20.0) * 0.004;
        } else {
            d -= (tang - 15.0) * 0.1 * dt;
        }
        fm.ct.elevator = d + 0.5 * fm.get_w().y;
    }

    /// Fighters going into a fight drop their bombs (the AI's `bombsOut` without
    /// `bKeepOrdnance`).
    fn jettison(&mut self, world: &World) {
        if world.has_bombs && !self.keep_ordnance {
            self.bombs_out = true;
        }
    }

    /// `BE_NEAR` (59): an escort weaving around its client, 1 km out and 400 m above, moving
    /// round a quarter turn each time it gets there.
    fn be_near(&mut self, fm: &mut Fm, world: &World) {
        let Some(c) = self
            .air_client
            .and_then(|c| world.get(c))
            .filter(|c| c.ok)
            .cloned()
        else {
            self.air_client = None;
            self.set_maneuver(NONE);
            return;
        };
        self.max_aoa = 5.0;
        if self.first {
            let ph = self.be_near_phase as f64 * 0.7854;
            self.follow_offset = DVec3::new(1000.0 * ph.sin(), 1000.0 * ph.cos(), -400.0);
        }
        let frame = Self::flight_frame(c.vel, 4.0);
        let aim = c.pos - frame * (self.follow_offset - DVec3::new(300.0, 0.0, 0.0));
        let dist = (aim - fm.s.pos).length();
        self.aim(fm, aim - fm.s.pos);
        self.far_turn_to_direction(fm, 4.0);
        self.set_speed_mode(2);
        self.tail_for_staying = Some(c.id);
        self.tail_offset = -self.follow_offset;
        if dist < 300.0 {
            self.be_near_phase = (self.be_near_phase + 1) % 4;
            let r = self.follow_offset.truncate().length();
            let ph = self.be_near_phase as f64 * 1.5708;
            self.follow_offset = DVec3::new(r * ph.sin(), r * ph.cos(), self.follow_offset.z);
        }
        if fm.aoa() > 12.0 && self.alt > 15.0 {
            let a = fm.aoa();
            fm.or_increment(0.0, 12.0 - a, 0.0);
        }
        if (self.mn_time > 15.0 && (self.ve.x < 0.0 || dist > 3000.0)) || self.mn_time > 30.0 {
            self.pop();
        }
    }

    /// `COVER` (65), `COVER_DRAG_AND_BAG` (74), `COVER_AGRESSIVE` (76): stay with the leader
    /// (74 and 76 offset by `spread`) and go for whoever threatens it.
    fn cover(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let kind = self.maneuver;
        let Some(c) = self
            .leader
            .and_then(|l| world.get(l))
            .filter(|l| l.ok)
            .cloned()
        else {
            self.set_maneuver(NONE);
            return;
        };
        let has_guns = world.bullet_speed.is_some();
        let sk = self.skill as f64;
        if let Some(d) = c
            .danger
            .and_then(|d| world.get(d))
            .filter(|d| d.ok)
            .cloned()
        {
            let near =
                (d.pos - c.pos).length() < if kind == 65 { 600.0 } else { 700.0 } || c.bomber;
            let go = match kind {
                65 => near && c.danger_aggr >= 0.8 - sk * 0.2 && has_guns,
                76 => near && c.danger_aggr >= 0.8 - sk * 0.25 && has_guns,
                _ => {
                    let rel = d.pos - fm.s.pos;
                    let dist = rel.length();
                    let ahead = fm.to_body(rel).normalize_or_zero().x;
                    has_guns
                        && ((near && (c.danger_aggr >= 0.5 || (dist < 800.0 && ahead > -0.33)))
                            || dist < 300.0)
                }
            };
            if go {
                if kind != 74 {
                    self.check_six = Some((c.id, crate::radio::your_clock(c.ori, c.pos, d.pos)));
                }
                self.task = TASK_ATTACK_AIR;
                self.target = Some(d.id);
                if kind == 74 {
                    self.push_current();
                }
                self.set_maneuver(ATTACK);
                return;
            }
        }
        let spread = if kind == 65 { DVec3::ZERO } else { self.spread };
        let rel = c.pos - fm.s.pos + spread;
        let dist = rel.length();
        self.aim(fm, rel);
        self.attack_turn(fm, dist, dt, 10.0 + sk * 8.0, false);
        let low = if kind == 76 { 20.0 } else { 50.0 };
        self.set_speed_mode(if self.alt > low { 1 } else { 6 });
        self.tail_for_staying = Some(c.id);
        self.tail_offset = -self.follow_offset;
        let far = match kind {
            65 => 1200.0 + self.ve.x * 400.0,
            76 => 2000.0 + self.ve.x * 500.0,
            _ => 2500.0,
        };
        if kind == 74 && dist > 2500.0 {
            self.push_current();
            self.push(65);
            self.pop();
        } else if dist > far {
            self.push_current();
            self.push(53);
            self.pop();
        } else if self.mn_time > if kind == 74 { 120.0 } else { 100.0 } {
            self.pop();
        }
    }

    /// `Pilot.wingmanAttacks(1)`: how a wingman covers its leader in a fight.
    pub fn wingman_attacks(&mut self) {
        self.wingman_attacks_mode(1, 0);
    }

    /// `Pilot.wingmanAttacks(mode)`, by skill, flying and courage sub-skills: 0 fight freely,
    /// 1 cover closely, 2 cover loosely, 3 bracket (on the side opposite the client's
    /// `bracket_side`), 4 cover. Offsets go to `follow_offset` (COVER, 65) or `spread`
    /// (74, 76).
    pub fn wingman_attacks_mode(&mut self, mode: i32, client_bracket: i32) {
        let r = &mut self.rnd;
        // `base - nextInt(0, 1)·2·base`: one side or the other.
        let side = |r: &mut Rnd, base: f64, span: f64| base - r.int(0, 1) as f64 * span;
        let f = self.sk.flying;
        let bracket = -1400.0 + client_bracket as f64 * 2800.0;
        // (maneuver, offset); 65 sets follow_offset, others spread; 0 none.
        let mut out: (i32, DVec3) = (0, DVec3::ZERO);
        let v = DVec3::new;
        match self.skill {
            0 => match (mode, f) {
                (0 | 1 | 3 | 4, 0) => {
                    out = (
                        65,
                        v(
                            r.range(150.0, 200.0),
                            side(r, 100.0, 200.0) + r.range(-50.0, 50.0),
                            r.range(-10.0, 50.0),
                        ),
                    )
                }
                (0 | 1 | 3 | 4, 1) => {
                    out = (
                        65,
                        v(
                            r.range(100.0, 150.0),
                            side(r, 200.0, 400.0) + r.range(-50.0, 50.0),
                            r.range(-10.0, 20.0),
                        ),
                    )
                }
                (0 | 1 | 3 | 4, 2) => {
                    out = (
                        65,
                        v(
                            r.range(50.0, 100.0),
                            side(r, 300.0, 600.0) + r.range(-50.0, 50.0),
                            r.range(-20.0, 10.0),
                        ),
                    )
                }
                (2, 0) => {
                    out = (
                        65,
                        v(
                            r.range(100.0, 200.0),
                            side(r, 100.0, 300.0) + r.range(-50.0, 50.0),
                            r.range(-100.0, 150.0),
                        ),
                    )
                }
                (2, 1) => {
                    out = (
                        65,
                        v(
                            r.range(100.0, 250.0),
                            side(r, 200.0, 500.0) + r.range(-50.0, 50.0),
                            r.range(-100.0, 120.0),
                        ),
                    )
                }
                (2, 2) => {
                    out = (
                        65,
                        v(
                            r.range(50.0, 200.0),
                            side(r, 300.0, 600.0) + r.range(-50.0, 50.0),
                            r.range(-200.0, 100.0),
                        ),
                    )
                }
                _ => {}
            },
            1 => {
                let close = |r: &mut Rnd, f: i32| match f {
                    1 => Some((
                        76,
                        v(
                            r.range(50.0, 100.0),
                            side(r, 300.0, 600.0) + r.range(-50.0, 50.0),
                            r.range(-20.0, 10.0),
                        ),
                    )),
                    2 => Some((
                        76,
                        v(
                            r.range(-50.0, 50.0),
                            side(r, 300.0, 600.0) + r.range(-50.0, 50.0),
                            r.range(-10.0, 10.0),
                        ),
                    )),
                    3 => Some((
                        76,
                        v(
                            r.range(-20.0, 20.0),
                            side(r, 350.0, 700.0) + r.range(-50.0, 50.0),
                            r.range(-10.0, 10.0),
                        ),
                    )),
                    _ => None,
                };
                match mode {
                    0 if self.sk.courage == 3 => match r.int(0, 2) {
                        0 => out = (ATTACK, DVec3::ZERO),
                        1 => out = (81, DVec3::ZERO),
                        _ => {
                            out = (
                                74,
                                v(
                                    r.range(-20.0, 20.0),
                                    side(r, 350.0, 700.0) + r.range(-50.0, 100.0),
                                    0.0,
                                ),
                            )
                        }
                    },
                    0 | 1 => {
                        if let Some(o) = close(r, f) {
                            out = o;
                        }
                    }
                    2 => match f {
                        1 => {
                            out = (
                                65,
                                v(
                                    r.range(100.0, 200.0),
                                    side(r, 100.0, 300.0) + r.range(-50.0, 50.0),
                                    r.range(-100.0, 150.0),
                                ),
                            )
                        }
                        2 => {
                            out = (
                                65,
                                v(
                                    r.range(100.0, 250.0),
                                    side(r, 200.0, 500.0) + r.range(-50.0, 50.0),
                                    r.range(-100.0, 120.0),
                                ),
                            )
                        }
                        3 => {
                            out = (
                                65,
                                v(
                                    r.range(50.0, 200.0),
                                    side(r, 300.0, 600.0) + r.range(-50.0, 50.0),
                                    r.range(-200.0, 100.0),
                                ),
                            )
                        }
                        _ => {}
                    },
                    3 => {
                        out = (
                            74,
                            v(
                                r.range(-10.0, 50.0),
                                bracket + r.range(-200.0, 200.0),
                                r.range(0.0, 250.0),
                            ),
                        )
                    }
                    4 => out = (-65, DVec3::ZERO),
                    _ => {}
                }
            }
            2 | 3 => {
                let k = f - self.skill;
                let hi = self.skill == 3;
                match mode {
                    0 => {
                        if (0..=2).contains(&k) {
                            out = (81, DVec3::ZERO);
                        }
                    }
                    1 => match k {
                        0 => {
                            out = (
                                74,
                                v(
                                    r.range(-20.0, 20.0),
                                    side(r, 350.0, 700.0) + r.range(-50.0, 100.0),
                                    0.0,
                                ),
                            )
                        }
                        1 => {
                            out = (
                                74,
                                v(
                                    r.range(-300.0, -100.0),
                                    side(r, 350.0, 700.0) + r.range(-50.0, 100.0),
                                    0.0,
                                ),
                            )
                        }
                        2 => {
                            out = (
                                74,
                                v(
                                    r.range(-100.0, -10.0),
                                    side(r, 350.0, 700.0) + r.range(-50.0, 100.0),
                                    -20.0,
                                ),
                            )
                        }
                        _ => {}
                    },
                    2 | 4 if hi => {
                        out = (
                            65,
                            v(
                                r.range(-10.0, 20.0),
                                side(r, 100.0, 200.0) + r.range(-50.0, 50.0),
                                0.0,
                            ),
                        )
                    }
                    2 => {
                        out = (
                            65,
                            v(
                                r.range(-10.0, 50.0),
                                side(r, 100.0, 250.0) + r.range(-50.0, 50.0),
                                0.0,
                            ),
                        )
                    }
                    3 => {
                        let w = if hi { 200.0 } else { 150.0 };
                        out = (
                            74,
                            v(
                                r.range(-10.0, 50.0),
                                bracket + r.range(-w, w),
                                r.range(0.0, 550.0),
                            ),
                        );
                    }
                    4 => out = (-65, DVec3::ZERO),
                    _ => {}
                }
            }
            _ => out = (-65, DVec3::ZERO),
        }
        match out {
            (0, _) => {}
            (-65, _) => self.set_maneuver(65),
            (65, o) => {
                // Skill 2–3 loose cover sets the spread in the runtime, the offset stays.
                if self.skill >= 2 {
                    self.spread = o;
                } else {
                    self.follow_offset = o;
                }
                self.set_maneuver(65);
            }
            (m @ (74 | 76), o) => {
                self.spread = o;
                self.set_maneuver(m);
            }
            (m, _) => self.set_maneuver(m),
        }
    }

    /// `setBomberAttackType(kind)` against `t`.
    pub fn set_bomber_attack_type(&mut self, kind: i32, t: &Other, bullet_speed: Option<f64>) {
        let r = t.radius;
        let mut engine = || {
            if t.engines.is_empty() {
                DVec3::ZERO
            } else {
                t.engines[self.rnd.int(0, t.engines.len() as i32 - 1) as usize]
            }
        };
        let e = engine();
        let rnd = &mut self.rnd;
        let (av, tv, ar, ty, tz, tys, tzs) = match kind {
            0 => (
                DVec3::new(
                    -300.0 + rnd.range(-100.0, 100.0),
                    0.0,
                    600.0 + rnd.range(-100.0, 100.0),
                ),
                DVec3::ZERO,
                150.0,
                2.1 * r,
                3.9 * r,
                0.43 * r,
                0.43 * r,
            ),
            1 => (
                DVec3::new(
                    -300.0 + rnd.range(-100.0, 100.0),
                    0.0,
                    600.0 + rnd.range(-100.0, 100.0),
                ),
                e - DVec3::X,
                150.0,
                2.1 * r,
                3.9 * r,
                0.43 * r,
                0.43 * r,
            ),
            2 => (
                DVec3::new(
                    -600.0 + rnd.range(-200.0, 200.0),
                    0.0,
                    100.0 + rnd.range(-50.0, 50.0),
                ),
                e - DVec3::X,
                300.0,
                2.1 * r,
                3.9 * r,
                0.43 * r,
                0.43 * r,
            ),
            3 => (
                DVec3::new(2600.0, 0.0, 300.0 + rnd.range(-100.0, 100.0)),
                DVec3::ZERO,
                800.0,
                25.0,
                15.0,
                3.0,
                3.0,
            ),
            4 => (
                DVec3::new(
                    -400.0 + rnd.range(-100.0, 100.0),
                    0.0,
                    -200.0 + rnd.range(-50.0, 50.0),
                ),
                DVec3::ZERO,
                300.0,
                2.1 * r,
                1.3 * r,
                0.26 * r,
                0.26 * r,
            ),
            5 => (
                DVec3::ZERO,
                DVec3::ZERO,
                600.0,
                25.0,
                12.0,
                0.26 * r,
                0.26 * r,
            ),
            6 => {
                let side = 600.0 - rnd.int(0, 1) as f64 * 1200.0 + rnd.range(-100.0, 100.0);
                (
                    DVec3::new(600.0, side, 300.0),
                    DVec3::ZERO,
                    300.0,
                    2.1 * r,
                    1.2 * r,
                    0.26 * r,
                    0.26 * r,
                )
            }
            8 => (
                DVec3::new(
                    -1000.0 + rnd.range(-200.0, 200.0),
                    0.0,
                    100.0 + rnd.range(-50.0, 50.0),
                ),
                DVec3::ZERO,
                200.0,
                2.1 * r,
                3.9 * r,
                0.2 * r,
                0.2 * r,
            ),
            9 => (
                DVec3::new(
                    -600.0 + rnd.range(-100.0, 100.0),
                    0.0,
                    600.0 + rnd.range(-100.0, 100.0),
                ),
                DVec3::ZERO,
                300.0,
                2.1 * r,
                3.9 * r,
                0.2 * r,
                0.2 * r,
            ),
            _ => (
                DVec3::new(
                    -1000.0 + rnd.range(-200.0, 200.0),
                    0.0,
                    100.0 + rnd.range(-50.0, 50.0),
                ),
                e,
                200.0,
                10.0,
                10.0,
                2.0,
                2.0,
            ),
        };
        self.approach_v = av;
        self.targ_v = tv;
        self.approach_r = ar;
        self.targ_y = ty;
        self.targ_z = tz;
        self.targ_ys = tys;
        self.targ_zs = tzs;
        self.targ_dev = DVec3::ZERO;
        if let Some(v) = bullet_speed.filter(|v| *v > 0.01) {
            self.bull_time = 1.0 / v;
        }
    }

    /// `Pilot.attackBombers`: the attack type by skill and cannon calibre (kg per round), then
    /// `ATTACK_BOMBER`.
    pub fn attack_bombers(&mut self, t: &Other, cannon_mass: f64, bullet_speed: Option<f64>) {
        let r = &mut self.rnd;
        let kind = match self.skill {
            0 => match r.int(0, 5) {
                0 => 7,
                1 => 2,
                _ => 5,
            },
            1 if cannon_mass > 0.12 => match r.int(0, 3) {
                0 => 2,
                1 => 1,
                _ => 0,
            },
            1 => match r.int(0, 6) {
                0 => 1,
                1 => 7,
                _ => 2,
            },
            2 if cannon_mass > 0.12 => match r.int(0, 6) {
                0 => 2,
                1 => 1,
                _ => 0,
            },
            2 if cannon_mass > 0.05 => match r.int(0, 10) {
                0..=2 => 1,
                3 => 7,
                4 => 6,
                _ => 2,
            },
            2 => match r.int(0, 6) {
                0 => 1,
                1 => 7,
                2 => 3,
                _ => 2,
            },
            _ if cannon_mass > 0.12 => match r.int(0, 7) {
                0 => 2,
                1 => 1,
                2 => 6,
                _ => 0,
            },
            _ if cannon_mass > 0.05 => match r.int(0, 10) {
                0..=2 => 1,
                3 => 7,
                4 => 3,
                5 => 6,
                _ => 2,
            },
            _ => match r.int(0, 4) {
                0 => 1,
                1 => 7,
                2 => 3,
                _ => 2,
            },
        };
        self.set_bomber_attack_type(kind, t, bullet_speed);
        self.set_maneuver(63);
    }

    /// `Pilot.attackStormoviks`.
    pub fn attack_stormoviks(&mut self, t: &Other, bullet_speed: Option<f64>) {
        let r = &mut self.rnd;
        let kind = match self.skill {
            0 => match r.int(0, 5) {
                0 => 8,
                1 => 9,
                _ => 5,
            },
            _ if t.crew > 1 => match r.int(0, 6) {
                0 => 9,
                1 | 2 => 0,
                _ => 4,
            },
            _ => {
                if r.int(0, 3) == 0 {
                    9
                } else {
                    8
                }
            }
        };
        self.set_bomber_attack_type(kind, t, bullet_speed);
        self.set_maneuver(63);
    }

    /// `fighterVsBomber`: run in to the approach point, close in, then fire within the
    /// window the target's size sets.
    fn fighter_vs_bomber(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dt: f64,
        out: &mut Vec<Message>,
    ) {
        self.max_aoa = 15.0;
        let tframe = Self::flight_frame(t.vel, 0.0);
        let sk = self.skill as f64;
        let de = (fm.energy() - t.energy) * 0.1019;
        match self.submaneuver {
            0 => {
                self.bullet_delay = 0;
                let h = 1.0e-4 * t.pos.z;
                let mut sa = self.approach_v;
                sa.x -= 700.0 * h;
                sa.z += 500.0 * h;
                let toward = (tframe.inverse() * (t.pos - fm.s.pos) + sa).normalize_or_zero();
                let a = toward.dot((-sa).normalize_or_zero());
                let b = fm.s.vel.normalize_or_zero().dot(t.vel.normalize_or_zero());
                let mut v = sa;
                v.x += 60.0 * (2.0 * (1.0 - a) + 4.0 * (1.0 - b));
                let mut ve = tframe * v + t.pos - fm.s.pos;
                let up = ve.z;
                let flat = DVec3::new(ve.x, ve.y, 0.0);
                let dist = flat.length();
                let mut tv = t.vel;
                tv.z = 0.0;
                let closing = (fm.speed() - flat.normalize_or_zero().dot(tv)).max(10.0);
                ve += tv * ((dist / closing).max(0.0) * (0.55 + 0.15 * sk));
                self.aim(fm, ve);
                if up > -200.0 {
                    self.set_speed_mode(9);
                } else {
                    self.set_speed_mode(4);
                    self.sm_const_speed = 180.0;
                }
                self.attack_turn(fm, dist, dt, 10.0 * (1.0 + h), false);
                self.sub_man_count += 1;
                if dist < self.approach_r * (1.0 + h) && up < 200.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            1 => {
                let mut ve = t.ori * self.targ_v + t.pos - fm.s.pos;
                let d = ve.length();
                let k = (d * self.bull_time * 0.0025).min(0.05);
                ve += (t.vel - fm.s.vel) * (d * k * (0.55 + 0.15 * sk));
                let mut vt = ve;
                self.aim(fm, ve);
                out.push(Message::Danger {
                    target: t.id,
                    a: self.ve.x,
                    dist: d,
                    from: world.my_id,
                    de,
                });
                if d > 3200.0 || vt.z > 1500.0 {
                    self.submaneuver = 0;
                    self.sub_man_count = 0;
                    self.set_maneuver(NONE);
                    return;
                }
                if self.ve.x < 0.3 {
                    vt.z += 0.012 * sk * (800.0 + d) * (0.3 - self.ve.x);
                    self.aim(fm, vt);
                }
                self.attack_turn(fm, d, dt, 10.0 + sk * 8.0, true);
                self.set_speed_mode(4);
                self.sm_const_speed = 180.0;
                if d < 400.0 {
                    self.submaneuver += 1;
                    self.sub_man_count = 0;
                }
            }
            2 => {
                if self.bullet_delay > 0 {
                    self.bullet_delay -= 1;
                }
                if self.bullet_delay == 120 {
                    self.bullet_delay = 0;
                }
                // `setRandomTargDeviation(0.8)`: a new wander every 16 ticks, approached slowly.
                if self.is_tick(16, 0) {
                    let w = 0.8 * (8.0 - 1.5 * sk);
                    self.targ_dev_new = DVec3::new(
                        self.rnd.range(-w, w),
                        self.rnd.range(-w, w),
                        self.rnd.range(-w, w),
                    );
                }
                self.targ_dev = self.targ_dev.lerp(self.targ_dev_new, 0.01);
                let mut ve = t.ori * (self.targ_v + self.targ_dev) + t.pos - fm.s.pos;
                let mut vt = ve;
                let d = ve.length();
                let k = 0.55 + 0.15 * sk;
                let closing = t.vel - fm.s.vel;
                ve += closing * (d * (self.bull_time + 2.0e-4 * sk) * k);
                vt += closing * (d * self.bull_time * k);
                if d > 4000.0 || vt.z > 2000.0 {
                    self.submaneuver = 0;
                    self.sub_man_count = 0;
                    self.set_maneuver(NONE);
                    return;
                }
                let vb = fm.to_body(vt);
                if vb.x > 0.0
                    && d < 500.0
                    && vb.y.abs() < self.targ_y - self.targ_ys * sk
                    && vb.z.abs() < self.targ_z - self.targ_zs * sk
                    && self.bullet_delay < 120
                {
                    self.triggers[0] = true;
                    self.triggers[1] = true;
                    self.bullet_delay += 2;
                    if self.bullet_delay >= 118 {
                        let n = ((t.w.length() * 150.0) as i32).min(60);
                        self.bullet_delay += self.rnd.int(n * self.skill, 2 * n * self.skill);
                    }
                    out.push(Message::Danger {
                        target: t.id,
                        a: 0.8,
                        dist: d,
                        from: world.my_id,
                        de,
                    });
                    out.push(Message::ShotAt {
                        target: t.id,
                        from: world.my_id,
                    });
                }
                let mut vt2 = ve;
                self.aim(fm, ve);
                out.push(Message::Danger {
                    target: t.id,
                    a: self.ve.x,
                    dist: d,
                    from: world.my_id,
                    de,
                });
                if self.ve.x < 0.3 {
                    vt2.z += 0.01 * sk * (800.0 + d) * (0.3 - self.ve.x);
                    self.aim(fm, vt2);
                }
                self.attack_turn(fm, d, dt, 10.0 + sk * 8.0, true);
                if t.vel.length() > 70.0 {
                    self.set_speed_mode(2);
                    self.tail_for_staying = Some(t.id);
                    self.tail_offset = DVec3::new(-20.0, 0.0, 0.0);
                } else {
                    self.set_speed_mode(4);
                    self.sm_const_speed = 70.0;
                }
                self.sub_man_count += 1;
                if self.sub_man_count > 600 {
                    self.push(8);
                    self.pop();
                }
            }
            _ => {
                self.submaneuver = 0;
                self.sub_man_count = 0;
                self.set_maneuver(NONE);
            }
        }
    }

    /// The leader's flight-path frame (`setAT0(Vwld)`, raised by `pitch_up` degrees).
    fn flight_frame(vel: DVec3, pitch_up: f64) -> DQuat {
        let heading = vel.y.atan2(vel.x);
        let climb = vel.z.atan2(vel.truncate().length());
        DQuat::from_rotation_z(heading) * DQuat::from_rotation_y(-climb - pitch_up.to_radians())
    }

    /// `FOLLOW` (24): keep the slot behind the leader, aiming 300 m ahead of it.
    fn follow(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let Some(l) = self
            .leader
            .and_then(|l| world.get(l))
            .filter(|l| l.ok && !l.busy)
            .cloned()
        else {
            // The leader is gone or busy: fly the route meanwhile.
            self.task = TASK_FLY_WAYPOINT;
            self.set_maneuver(WAYPOINT);
            return;
        };
        let l_alt = l.pos.z - (world.height)(l.pos.x, l.pos.y);
        if l.vel.length() < 30.0 || l_alt < 51.5 {
            // The leader is landing or on the ground: stay near and low.
            self.push_current();
            self.push(82);
            self.pop();
            return;
        }
        if l.bombs_out && !self.bombs_out && world.has_bombs {
            self.bombs_out = true;
        }
        let frame = Self::flight_frame(l.vel, l.aoa);
        let drift = self.follow_targ_shift - self.follow_cur_shift;
        if drift.length_squared() < 0.5 {
            self.follow_targ_shift = DVec3::new(
                self.rnd.range(0.0, 10.0),
                self.rnd.range(-5.0, 5.0),
                self.rnd.range(-3.5, 3.5),
            );
        }
        self.follow_cur_shift += drift.normalize_or_zero() * 2.0 * dt;
        let slot = |m: &Self, back: f64| {
            let off = DVec3::new(
                m.follow_offset.x - back,
                m.follow_offset.y,
                m.follow_offset.z,
            ) + m.follow_cur_shift;
            l.pos - frame * off
        };
        if std::env::var_os("IL2_TRACE_FOLLOW").is_some() && self.tick % 60 == 0 {
            let err = fm.to_body(slot(self, 0.0) - fm.s.pos);
            eprintln!(
                "follow {}: slot error fwd {:+.0} left {:+.0} up {:+.0} m, mode {}",
                world.my_id, err.x, err.y, err.z, self.speed_mode
            );
        }
        let aim = slot(self, 300.0);
        let dist = (aim - fm.s.pos).length();
        let mut dir = aim - fm.s.pos;
        if self.follow_offset.x > 600.0 {
            dir = slot(self, 0.5 * self.follow_offset.x) - fm.s.pos;
        }
        self.aim(fm, dir);
        if dist > 600.0 + self.ve.x * 400.0 {
            self.push_current();
            self.push(53);
            self.pop();
            return;
        }
        self.attack_turn(fm, dist, dt, 10.0, false);
        self.set_speed_mode(10);
        self.tail_for_staying = Some(l.id);
        self.tail_offset = -self.follow_offset;
    }

    /// `FAR_FOLLOW` (53): catch up with the leader's slot from afar.
    fn far_follow(&mut self, fm: &mut Fm, world: &World) {
        let Some(l) = self
            .leader
            .and_then(|l| world.get(l))
            .filter(|l| l.ok)
            .cloned()
        else {
            self.set_maneuver(NONE);
            return;
        };
        self.max_aoa = 5.0;
        let frame = Self::flight_frame(l.vel, 4.0);
        let off = self.follow_offset - DVec3::new(300.0, 0.0, 0.0);
        let aim = l.pos - frame * off;
        let dist = (aim - fm.s.pos).length();
        self.aim(fm, aim - fm.s.pos);
        let k = if fm.s.ac.vmax < 83.0 { 8.5 } else { 7.0 };
        self.far_turn_to_direction(fm, k);
        let de = (fm.energy() - l.energy) * 0.1019;
        self.set_speed_mode(if de < -50.0 + self.follow_offset.z {
            9
        } else {
            10
        });
        self.tail_for_staying = Some(l.id);
        self.tail_offset = -self.follow_offset;
        if dist < 500.0 + self.ve.x * 200.0 {
            self.pop();
            return;
        }
        if fm.aoa() > 12.0 && self.alt > 15.0 {
            let a = fm.aoa();
            fm.or_increment(0.0, 12.0 - a, 0.0);
        }
        if self.mn_time > 30.0 && (self.ve.x < 0.0 || dist > 10000.0) {
            self.pop();
        }
    }

    /// `ZIGZAG_SPIT` (32): roll inverted, pull down, then reverse and climb away.
    fn zigzag_spit(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        if self.first {
            self.set_speed_mode(6);
            self.submaneuver = 0;
            self.direction = 178.0 - self.rnd.range(0.0, 8.0) * self.skill as f64;
        }
        self.max_aoa = if fm.s.vel.z > 0.0 { 14.0 } else { 24.0 };
        let mut dist = 0.0;
        let mut ve = DVec3::ZERO;
        let mut vpl = DVec3::X;
        let danger = self.danger.and_then(|d| world.get(d)).cloned();
        if let Some(d) = &danger {
            let rel = d.pos - fm.s.pos;
            dist = rel.length();
            ve = fm.to_body(rel);
            vpl = fm.to_body(d.vel).normalize_or_zero();
        }
        let kren = fm.kren();
        let tang = fm.tangage();
        let sk = self.skill;
        if self.submaneuver == 0 {
            let d = -0.08 * wrap180(kren - 180.0);
            fm.ct.aileron = d;
            fm.ct.rudder = if d > 0.0 { 1.0 } else { -1.0 };
            fm.ct.elevator = 0.011111111 * kren.abs();
            if self.mn_time > 2.0 || kren.abs() > self.direction {
                self.submaneuver += 1;
                fm.ct.rudder = self.rnd.range(-0.5, 0.5);
                self.direction = self.rnd.range(-60.0, -30.0);
                self.mn_time = 0.5;
            }
        } else if self.submaneuver == 1 {
            fm.ct.aileron = -0.04 * wrap180(kren - 180.0);
            if tang > self.direction + 5.0 && fm.overload() < self.max_g && fm.aoa() < self.max_aoa
            {
                fm.ct.elevator = fm.ct.elevator.max(0.0) + dt;
            } else {
                fm.ct.elevator = fm.ct.elevator.min(0.0) - dt;
            }
            if self.mn_time > 2.0 && tang < self.direction + 20.0 {
                self.submaneuver += 1;
            }
            if let Some(d) = &danger {
                if sk >= 2 && tang < -30.0 && vpl.x > 0.9986295 {
                    self.submaneuver += 1;
                }
                let d_tang = (d.ori * DVec3::X).z.clamp(-1.0, 1.0).asin().to_degrees();
                if sk >= 3 && tang.abs() > 145.0 && d_tang.abs() > 135.0 && dist < 400.0 {
                    self.submaneuver += 1;
                }
            }
        } else {
            if self.submaneuver == 2 {
                self.direction = self.rnd.range(-60.0, 60.0);
                self.set_speed_mode(6);
                self.submaneuver += 1;
            }
            if self.submaneuver == 3 {
                let d = kren - self.direction;
                fm.ct.aileron = -0.04 * d;
                fm.ct.rudder = if d > 0.0 { 1.0 } else { -1.0 };
                fm.ct.elevator = 0.5;
                if d.abs() < 4.0 + 3.0 * sk as f64 {
                    self.submaneuver += 1;
                }
            } else {
                if self.submaneuver == 4 {
                    self.direction *= self.rnd.range(0.5, 1.0);
                    self.set_speed_mode(6);
                    self.submaneuver += 1;
                }
                fm.ct.aileron = -0.04 * (kren - self.direction);
                fm.ct.rudder = -0.1 * fm.aos();
                if !(fm.overload() > self.max_g)
                    && !(fm.aoa() > self.max_aoa)
                    && !(fm.ct.elevator > 1.0)
                    && !(tang > 40.0)
                {
                    fm.ct.elevator += 1.6 * dt;
                } else {
                    fm.ct.elevator -= 0.8 * dt;
                }
                if tang > 80.0 || self.mn_time > 4.0 || fm.speed() < fm.s.ac.vmin * 1.5 {
                    self.pop();
                    return;
                }
                if danger.is_some() && (ve.z < -1.0 || dist > 600.0 || vpl.x < 0.78801) {
                    self.pop();
                    return;
                }
            }
        }
        if self.alt < -7.0 * fm.s.vel.z {
            self.pop();
        }
    }

    /// `HALF_LOOP_DOWN_135` (33): roll to 107–160° of bank and pull down through.
    fn half_loop_down_135(&mut self, fm: &mut Fm, dt: f64) {
        if self.first {
            if self.alt < 1000.0 {
                self.pop();
                return;
            }
            self.submaneuver = 0;
            let side = if self.rnd.uniform() < 0.5 { -1.0 } else { 1.0 };
            self.direction = side * self.rnd.range(107.0, 160.0);
        }
        self.max_aoa = if fm.s.vel.z > 0.0 { 14.0 } else { 24.0 };
        let kren = fm.kren();
        let tang = fm.tangage();
        let pull = |m: &Self, fm: &mut Fm, lim: f64, up: f64, down: f64| {
            if !(fm.overload() > m.max_g) && !(fm.aoa() > m.max_aoa) && !(fm.ct.elevator > lim) {
                fm.ct.elevator += up * dt;
            } else {
                fm.ct.elevator -= down * dt;
            }
        };
        match self.submaneuver {
            0 => {
                if kren.abs() >= 45.0 {
                    pull(self, fm, 1.0, 1.2, 0.2);
                } else {
                    fm.ct.elevator = 0.0055555557 * kren.abs();
                }
                let d = kren - self.direction;
                fm.ct.aileron = -0.04 * d;
                fm.ct.rudder = -0.1 * fm.aos();
                if d.abs() < 4.0 + self.skill as f64 {
                    self.submaneuver += 1;
                }
            }
            1 => {
                self.set_speed_mode(7);
                self.sm_const_power = 0.5;
                fm.ct.aileron = 0.0;
                fm.ct.rudder = -0.1 * fm.aos();
                pull(self, fm, 1.0, 1.2, 0.2);
                if tang < -60.0 {
                    self.submaneuver += 1;
                }
            }
            _ => {
                if tang > -45.0 {
                    fm.ct.aileron = -0.04 * kren;
                    self.set_speed_mode(9);
                    self.max_aoa = 7.0;
                }
                fm.ct.rudder = -0.1 * fm.aos();
                pull(self, fm, 1.0, 0.4, 0.8);
                if tang > fm.aoa() - 10.0 || fm.s.vel.z > -1.0 {
                    self.pop();
                    return;
                }
            }
        }
        if self.alt < -7.0 * fm.s.vel.z {
            self.pop();
        }
    }

    /// `TURN_HARD` (77): a maximum-performance level turn at ±72° of bank, the bank trimmed to
    /// hold the height it started at.
    fn turn_hard(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let _ = world;
        let kren = fm.kren();
        match self.submaneuver {
            0 => {
                self.desired_alt = fm.s.pos.z;
                self.bank_angle = if self.rnd.int(0, 100) <= 50 {
                    288.0
                } else {
                    72.0
                };
                self.submaneuver += 1;
            }
            1 => {
                if self.rnd.int(0, 100) >= 30 {
                    self.set_speed_mode(11);
                } else {
                    let k = self.rnd.range(0.4, 0.8);
                    self.set_speed_mode(4);
                    self.sm_const_speed = fm.s.ac.vmax * k;
                }
                self.submaneuver += 1;
            }
            _ => {
                let err = fm.s.pos.z - self.desired_alt;
                let trend = err - self.old_error;
                self.old_error = err;
                if fm.overload() < 2.5 + 1.0 / kren.to_radians().cos().abs().max(0.05)
                    && fm.aoa() < fm.aoa_crit() * 0.95
                {
                    fm.ct.elevator = 1.0;
                } else {
                    fm.ct.elevator -= 0.1 * dt;
                }
                let more = |b: &mut f64, k: f64| {
                    if *b > 180.0 {
                        *b -= k;
                    } else {
                        *b += k;
                    }
                };
                if err > 0.0 {
                    if trend > 0.0 {
                        more(&mut self.bank_angle, 0.5);
                    } else if trend < 0.0 {
                        more(&mut self.bank_angle, -0.4);
                    }
                } else if err < 0.0 {
                    if trend < 0.0 {
                        more(&mut self.bank_angle, -0.5);
                    } else if trend > 0.0 {
                        more(&mut self.bank_angle, 0.4);
                    }
                }
                let mut d = kren - self.bank_angle;
                if d < -180.0 {
                    d += 360.0;
                }
                fm.ct.aileron = -0.01 * d;
                fm.ct.rudder = -0.1 * fm.aos();
            }
        }
        if fm.aoa() > fm.aoa_crit() {
            self.pop();
            return;
        }
        if self.mn_time > 20.0 {
            self.mn_time = 0.0;
            if self.danger_aggressiveness < 0.8 {
                self.push(ATTACK_HARD);
            }
            self.pop();
        }
    }

    /// `IVAN` (87): snap into a steep bank against the attacker's turn, pull, then push away.
    fn ivan(&mut self, fm: &mut Fm, world: &World, dt: f64) {
        let kren = fm.kren();
        match self.submaneuver {
            0 => {
                if self.sub_man_count == 0 {
                    if let Some(d) = self.danger.and_then(|d| world.get(d)) {
                        let dw = d.ori * d.w;
                        let k = self.rnd.range(75.0, 90.0);
                        self.sin_kren = if dw.z > 0.0 { -k } else { k };
                    }
                }
                self.set_speed_mode(8);
                fm.ct.aileron = -0.2 * (kren + self.sin_kren);
                self.sub_man_count += 1;
                if self.sub_man_count > 16 + self.rnd.int(0, 14) {
                    self.sub_man_count = 0;
                    self.submaneuver += 1;
                }
            }
            1 => {
                self.sub_man_count += 1;
                fm.ct.aileron = 0.0;
                fm.ct.flaps = 0.2;
                if fm.aoa() < fm.aoa_crit() * 0.8 {
                    fm.ct.elevator = 1.0;
                } else {
                    fm.ct.elevator -= 0.02 * dt;
                }
                if self.sub_man_count > 32 {
                    self.set_speed_mode(11);
                }
                if self.sub_man_count > 75 + self.rnd.int(0, 30) {
                    self.sin_kren = self.rnd.range(-270.0, 90.0);
                    fm.ct.flaps = 0.0;
                    self.sub_man_count = 0;
                    self.submaneuver += 1;
                }
            }
            _ => {
                self.sub_man_count += 1;
                fm.ct.aileron = -0.2 * (kren + self.sin_kren);
                self.set_speed_mode(8);
                fm.ct.rudder = -fm.ct.aileron;
                fm.ct.elevator = -1.0;
                if self.sub_man_count > 18 + self.rnd.int(0, 18) {
                    self.sub_man_count = 0;
                    self.submaneuver = 0;
                    self.pop();
                }
            }
        }
    }

    /// Leaving `PULL_UP_EMERGENCY` (which `set_maneuver` and `pop` otherwise keep).
    fn pop_after_emergency(&mut self) {
        let m = self.program[0];
        self.program.copy_within(1.., 0);
        self.program[7] = 0;
        self.maneuver = m;
        self.set_flags();
    }

    /// `LOOP` (16) and `HALF_LOOP_UP` (18).
    fn loop_maneuver(&mut self, fm: &mut Fm, dt: f64) {
        let half = self.maneuver == 18;
        if self.first {
            self.set_speed_mode(6);
            if fm.speed() < 0.75 * fm.s.ac.vmax {
                self.push_current();
                self.push(SPEEDUP);
                self.pop();
                return;
            }
            self.submaneuver = 0;
        }
        self.max_aoa = if fm.s.vel.z > 0.0 { 7.0 } else { 12.0 };
        let kren = fm.kren();
        let tang = fm.tangage();
        let pull = |m: &Self, fm: &mut Fm, lim: f64, up: f64, down: f64| {
            if !(fm.overload() > m.max_g) && !(fm.aoa() > m.max_aoa) && !(fm.ct.elevator > lim) {
                fm.ct.elevator += up * dt;
            } else {
                fm.ct.elevator -= down * dt;
            }
        };
        let rud = if fm.speed() > 300.0 { 1.0 } else { 0.0 };
        match self.submaneuver {
            0 => {
                if !half {
                    fm.ct.elevator = 0.05;
                }
                fm.ct.aileron = -0.04 * kren;
                fm.ct.rudder = -0.1 * fm.aos();
                if kren.abs() < 2.0 {
                    self.submaneuver += 1;
                }
            }
            1 => {
                fm.ct.aileron = -0.04 * kren;
                fm.ct.rudder = -0.1 * fm.aos();
                if half {
                    pull(self, fm, 1.0, 0.8, 0.4);
                } else {
                    pull(self, fm, 0.5, 0.4, 0.4);
                }
                if tang > 80.0 {
                    self.submaneuver += 1;
                }
                if fm.speed() < fm.s.ac.vmin * 1.5 {
                    self.pop();
                }
            }
            2 => {
                fm.ct.rudder = -0.1 * fm.aos() * rud;
                pull(self, fm, 1.0, 0.4, 0.4);
                if (half && tang < 12.0) || (!half && tang < 0.0) {
                    self.submaneuver += 1;
                }
            }
            3 if half => {
                if kren.abs() < 60.0 {
                    fm.ct.elevator = 0.05;
                }
                fm.ct.aileron = -0.04 * kren;
                fm.ct.rudder = -0.1 * fm.aos();
                if kren.abs() < 30.0 {
                    self.submaneuver += 1;
                }
            }
            3 => {
                fm.ct.rudder = -0.1 * fm.aos() * rud;
                pull(self, fm, 1.0, 0.2, 0.2);
                if tang < -60.0 {
                    self.submaneuver += 1;
                }
            }
            4 if !half => {
                if tang > -45.0 {
                    fm.ct.aileron = -0.04 * kren;
                    self.max_aoa = 3.5;
                }
                fm.ct.rudder = -0.1 * fm.aos();
                pull(self, fm, 0.5, 0.4, 1.0);
                if tang > 3.0 || fm.s.vel.z > 0.0 {
                    self.pop();
                }
            }
            _ => self.pop(),
        }
    }

    /// `HALF_LOOP_DOWN` (19): roll inverted and pull through.
    fn half_loop_down(&mut self, fm: &mut Fm, dt: f64) {
        if self.first {
            if self.alt < 1000.0 {
                self.pop();
                return;
            }
            self.submaneuver = 0;
        }
        self.max_aoa = if fm.s.vel.z > 0.0 { 7.0 } else { 12.0 };
        let kren = fm.kren();
        let tang = fm.tangage();
        let pull = |m: &Self, fm: &mut Fm, lim: f64, up: f64, down: f64| {
            if !(fm.overload() > m.max_g) && !(fm.aoa() > m.max_aoa) && !(fm.ct.elevator > lim) {
                fm.ct.elevator += up * dt;
            } else {
                fm.ct.elevator -= down * dt;
            }
        };
        match self.submaneuver {
            0 => {
                fm.ct.elevator = 0.05;
                fm.ct.aileron = 0.04
                    * if kren > 0.0 {
                        180.0 - kren
                    } else {
                        -180.0 + kren
                    };
                fm.ct.rudder = -0.1 * fm.aos();
                if kren.abs() > 178.0 {
                    self.submaneuver += 1;
                }
            }
            1 => {
                self.set_speed_mode(7);
                self.sm_const_power = 0.5;
                fm.ct.aileron = 0.0;
                fm.ct.rudder = -0.1 * fm.aos();
                pull(self, fm, 1.0, 1.2, 0.2);
                if tang < -60.0 {
                    self.submaneuver += 1;
                }
            }
            _ => {
                if tang > -45.0 {
                    fm.ct.aileron = -0.04 * kren;
                    self.set_speed_mode(11);
                    self.max_aoa = 7.0;
                }
                fm.ct.rudder = -0.1 * fm.aos();
                pull(self, fm, 0.5, 0.4, 0.8);
                if tang > fm.aoa() - 1.0 || fm.s.vel.z > 0.0 {
                    self.pop();
                }
            }
        }
    }

    /// The bullet time per metre (`bullTime`), set at the start of an attack.
    fn set_bull_time(&mut self, world: &World, add_own: f64) {
        if let Some(v) = world.bullet_speed.filter(|v| *v > 0.01) {
            self.bull_time = 1.0 / (v + add_own);
        }
    }

    /// Lead, aim error and the firing decision shared by `fighterVsFighter` and `boomAttack`.
    /// Returns `None` when the target is closing head-on fast (the caller turns away), else the
    /// distance and the aim point (world, relative).
    #[allow(clippy::too_many_arguments)]
    fn gun_pass(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dt: f64,
        lead_extra: f64,
        reach: f64,
        cone_scale: f64,
        out: &mut Vec<Message>,
    ) -> Option<(f64, DVec3)> {
        if self.bullet_delay > 0 {
            self.bullet_delay -= 1;
        }
        if self.bullet_delay == 122 {
            self.bullet_delay = 0;
        }
        let los = fm.s.ori * DVec3::X;
        let mut ve = t.pos - fm.s.pos;
        let dist = ve.length();
        let k = 1.0 + 0.15 * self.sp;
        let closing = t.vel - fm.s.vel;
        ve += closing * dist * (self.bull_time + lead_extra) * k;
        let mut corr = (ve - los * ve.length()) * k;
        let (g, f) = (self.sk.gunnery, self.sk.flying);
        corr.z += aim_error(g, f, 0, world.time_ms);
        corr.y += aim_error(g, f, 1, world.time_ms);
        let mut vtarg = ve;
        let ve_aim = ve + corr;
        let vpl = fm.to_body(closing);
        let approach = (-vpl.x).max(0.001);
        if vpl.normalize_or_zero().x < -0.94 && dist / approach < 1.5 * (3 - self.skill) as f64 {
            self.push_current();
            self.set_maneuver(14);
            return None;
        }
        vtarg = fm.to_body(vtarg);
        let de = (fm.energy() - t.energy) * 0.1019;
        if vtarg.x > 0.0 && dist < reach {
            if cone_scale > 0.9 && vtarg.y.abs() < 13.0 && vtarg.z.abs() < 13.0 {
                out.push(Message::Danger {
                    target: t.id,
                    a: 0.95,
                    dist,
                    from: world.my_id,
                    de,
                });
            }
            let cone = 5.5 + 2.5 * g as f64;
            if vtarg.y.abs() < cone && vtarg.z.abs() < cone && self.bullet_delay < 120 {
                if cone_scale <= 0.9 {
                    out.push(Message::Danger {
                        target: t.id,
                        a: 0.8,
                        dist,
                        from: world.my_id,
                        de,
                    });
                }
                let over = fm.overload().max(0.1);
                let mg_reach = if cone_scale > 0.9 {
                    self.sk.conv_ai + (4 - self.skill) as f64 * 200.0 / over
                } else {
                    f64::INFINITY
                };
                if dist < mg_reach {
                    self.triggers[0] = true;
                    let thr = if cone_scale > 0.9 { 6 } else { 8 };
                    let rate = if cone_scale > 0.9 { 0.15 } else { 0.2 };
                    if self.sk.sub_skill > thr {
                        if self.sp >= 0.0 {
                            self.sp -= dt * rate;
                        } else {
                            self.sp += dt * rate;
                        }
                    }
                }
                self.bullet_delay += 2;
                if self.bullet_delay >= 118 {
                    let n = ((t.w.length() * 130.0) as i32).min(45);
                    let s1 = self.skill + 1;
                    self.bullet_delay += self.rnd.int(n * s1, 2 * n * s1);
                }
                let cannon_reach = self.sk.conv_ai
                    + (4 - self.skill) as f64 * if cone_scale > 0.9 { 75.0 } else { 50.0 };
                if dist < cannon_reach {
                    self.triggers[1] = true;
                }
                out.push(Message::ShotAt {
                    target: t.id,
                    from: world.my_id,
                });
            }
        }
        Some((dist, ve_aim))
    }

    /// `fighterVsFighter`: pursuit with lead, firing within the cone and range.
    fn fighter_vs_fighter(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dt: f64,
        out: &mut Vec<Message>,
    ) {
        if self.sub_man_count == 0 {
            self.set_bull_time(world, fm.speed());
            self.follow_type = self.rnd.int(0, 2);
        }
        self.max_aoa = 15.0;
        let lead_extra = 5.3e-4 * (1.0 + fm.aoa() * 0.007);
        let Some((dist, ve)) = self.gun_pass(fm, world, t, dt, lead_extra, 600.0, 1.0, out) else {
            return;
        };
        let mut vtarg = ve;
        self.aim(fm, ve);
        let de = (fm.energy() - t.energy) * 0.1019;
        out.push(Message::Danger {
            target: t.id,
            a: self.ve.x,
            dist,
            from: world.my_id,
            de,
        });
        if self.ve.x < 0.3 {
            vtarg.z += 0.045 * self.sk.flying as f64 * (800.0 + dist) * (0.3 - self.ve.x);
            self.aim(fm, vtarg);
        }
        let rate = 10.0 + self.skill as f64 * 8.0;
        self.attack_turn_or_hard(fm, world, t, dist, dt, rate);
        if self.alt > 5.0 + (4 - self.skill) as f64 * 5.0
            && self.ve.x > 0.975
            && dist < self.sk.conv_ai * 1.25
        {
            self.set_speed_mode(match self.follow_type {
                0 => 2,
                1 => 1,
                _ => 9,
            });
            self.tail_for_staying = Some(t.id);
            self.tail_offset = DVec3::new(-self.sk.conv_ai * 0.75, 0.0, 0.0);
        } else {
            self.set_speed_mode(9);
        }
        self.drift_sp(dt);
    }

    /// `attackTurn`, which hands over to `ATTACK_HARD` for a target behind when this pilot
    /// out-turns it.
    fn attack_turn_or_hard(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dist: f64,
        dt: f64,
        rate: f64,
    ) {
        let _ = world;
        if self.ve.x < 0.01
            && self.sk.sub_skill > 6
            && self.maneuver == ATTACK
            && dist < 800.0
            && fm.s.ac.t_turn < t.t_turn + self.skill as f64 * 0.33
        {
            self.set_maneuver(ATTACK_HARD);
            return;
        }
        self.attack_turn(fm, dist, dt, rate, true);
    }

    fn drift_sp(&mut self, dt: f64) {
        if self.sp > 0.0 && self.shooting_point > self.sp {
            self.sp += dt * 0.05;
        } else if self.shooting_point < self.sp {
            self.sp -= dt * 0.05;
        }
    }

    /// `boomAttack`: a diving pass, firing early.
    fn boom_attack(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dt: f64,
        out: &mut Vec<Message>,
    ) {
        if self.sub_man_count == 0 {
            self.set_bull_time(world, 0.0);
        }
        self.max_aoa = 15.0;
        let Some((dist, ve)) = self.gun_pass(fm, world, t, dt, 0.0, 700.0, 0.8, out) else {
            return;
        };
        let mut vtarg = ve;
        self.aim(fm, ve);
        let de = (fm.energy() - t.energy) * 0.1019;
        out.push(Message::Danger {
            target: t.id,
            a: self.ve.x,
            dist,
            from: world.my_id,
            de,
        });
        if self.ve.x < 0.9 {
            vtarg.z += 0.03 * self.skill as f64 * (800.0 + dist) * (0.9 - self.ve.x);
            self.aim(fm, vtarg);
        }
        let rate = 10.0 + self.skill as f64 * 8.0;
        self.attack_turn_or_hard(fm, world, t, dist, dt, rate);
        self.drift_sp(dt);
    }

    /// `goodFighterVsFighter`: energy fighting. Sub-maneuvers by energy and range: 0 gain
    /// position above or ahead of the target, 1 dive for speed, 2 extend in a gentle turn, 3
    /// climbing turn towards it, 4 boom-and-zoom pass, 5 steep climbing turn.
    fn good_fighter_vs_fighter(
        &mut self,
        fm: &mut Fm,
        world: &World,
        t: &Other,
        dt: f64,
        out: &mut Vec<Message>,
    ) {
        let rel = t.pos - fm.s.pos;
        let horiz = rel.truncate().length();
        let body = fm.to_body(rel);
        let dist = body.length();
        let vtarg = body / dist.max(1e-3);
        let de = (fm.energy() - t.energy) * 0.1019;
        if self.sub_man_count == 0 {
            self.set_bull_time(world, 0.0);
            self.subman_delay = 0;
        }
        let mut offset: Option<DVec3> = None;
        if horiz < 1500.0 {
            let mut lead = 0.0;
            let closing = 3.0 * (vtarg.x + 0.2);
            if vtarg.x > -0.2 {
                let vxy = (fm.to_body(t.vel - fm.s.vel) + body).normalize_or_zero();
                lead = (10.0 * (vxy.x - vtarg.x)).clamp(-1.0, 1.0);
            }
            if self.submaneuver == 4 && vtarg.x < 0.93 && dist < 300.0 {
                self.submaneuver = if de > 500.0 { 5 } else { 1 };
                self.subman_delay = 30;
            }
            if self.submaneuver != 4 && de > 300.0 && vtarg.x > 0.75 {
                self.submaneuver = 4;
                self.subman_delay = 240;
            }
            let k = 0.0015 * de + 6.0e-4 * horiz + closing + 0.5 * lead;
            if k > 0.9 && self.subman_delay == 0 {
                if !(vtarg.x > 0.5) && !(horiz * 2.0 < dist) {
                    self.submaneuver = 3;
                    self.subman_delay = 120;
                } else {
                    self.submaneuver = 4;
                    self.subman_delay = 240;
                }
            } else if (!(de > 800.0) || self.submaneuver != 0) && !(de > 1000.0) {
                if (!(dist > 450.0) || self.submaneuver != 2) && !(dist > 600.0) {
                    if self.subman_delay == 0 {
                        self.submaneuver = 1;
                        self.subman_delay = 30;
                    }
                } else if self.subman_delay == 0 {
                    self.submaneuver = 2;
                    self.subman_delay = 60;
                }
            } else {
                offset = Some(DVec3::new(0.0, 0.0, 800.0));
                if self.subman_delay == 0 {
                    self.submaneuver = 0;
                    self.subman_delay = 30;
                }
            }
        } else if horiz < 3000.0 {
            if vtarg.x < 0.5 {
                if self.subman_delay == 0 {
                    self.submaneuver = 3;
                    self.subman_delay = 120;
                }
            } else if (!(de > 600.0) || self.submaneuver != 0) && !(de > 800.0) {
                if (!(de > -200.0) || self.submaneuver < 4) && !(de > -100.0) {
                    offset = Some(DVec3::new(0.0, 0.0, fm.s.pos.z));
                    if self.subman_delay == 0 {
                        self.submaneuver = 0;
                        self.subman_delay = 120;
                    }
                } else if self.subman_delay == 0 {
                    self.submaneuver = 4;
                    self.subman_delay = 120;
                }
            } else {
                offset = Some(DVec3::new(0.0, 0.0, 800.0));
                if self.subman_delay == 0 {
                    self.submaneuver = 0;
                    self.subman_delay = 120;
                }
            }
        } else {
            offset = Some(DVec3::new(0.0, 0.0, 1000.0));
            if self.subman_delay == 0 {
                self.submaneuver = 0;
                self.subman_delay = 180;
            }
        }
        match self.submaneuver {
            0 => {
                // The point `offset` in the target's frame, led by the time to get there.
                let off = offset.unwrap_or(DVec3::X);
                let mut p = t.ori * off + t.pos - fm.s.pos;
                let mut flat = p;
                flat.z = 0.0;
                let d = flat.length();
                let fdir = flat.normalize_or_zero();
                let mut tv = t.vel;
                tv.z = 0.0;
                let closing = (fm.speed() - fdir.dot(tv)).max(10.0);
                p += tv * (d / closing).max(0.0);
                self.aim(fm, p);
                self.set_speed_mode(9);
                self.far_turn_to_direction(fm, 4.0);
                self.sub_man_count += 1;
            }
            1 => {
                self.set_speed_mode(11);
                fm.ct.aileron = -0.04 * fm.kren();
                fm.ct.elevator = -0.04 * (fm.tangage() + 5.0);
                fm.ct.rudder = 0.0;
            }
            2 => {
                self.set_speed_mode(9);
                let y = if fm.kren() > 0.0 { -6.0 } else { 6.0 };
                let d = fm.level_frame() * DVec3::new(100.0, y, 10.0);
                self.aim(fm, d);
                self.far_turn_to_direction(fm, 4.0);
            }
            3 | 5 => {
                self.set_speed_mode(if self.submaneuver == 3 { 9 } else { 11 });
                let mut d = rel;
                d.z = 0.0;
                let mut d = d.normalize_or_zero();
                d.z = if self.submaneuver == 3 { 0.4 } else { 0.95 };
                self.aim(fm, d);
                self.attack_turn(fm, 1000.0, dt, 15.0, false);
            }
            4 => {
                self.boom_attack(fm, world, t, dt, out);
                self.set_speed_mode(11);
            }
            _ => self.fighter_vs_fighter(fm, world, t, dt, out),
        }
        if self.subman_delay > 0 {
            self.subman_delay -= 1;
        }
    }
}

/// `ToKGUtils.setTorpedoGyroAngle`: the gyro angle (degrees) that brings a torpedo dropped at
/// `aspect` degrees off the target's bow onto a target making `knots`, from the torpedo's drop
/// speed and height, its running speed and a 2 km run; then stored as the aircraft state
/// stores it (`AircraftState.setGyroAngle`: ±50° in 65535 steps; 0 or no solution is none).
pub fn tokg_gyro_angle(t: Option<&crate::weapons::TorpedoSpec>, aspect: f64, knots: f64) -> f32 {
    let a = aspect.to_radians();
    let vt = knots * 0.514444;
    let (vd, h, vr) = t.map_or((200.0 / 3.6, 40.0, 21.0), |t| {
        (t.drop_speed / 3.6, t.drop_altitude, t.velocity)
    });
    let fall = (2.0 * h / 9.80665).sqrt();
    let lead = (vt * fall * a.sin()).atan2(2000.0 - (vd + vt * a.cos()) * fall);
    let turn = (vt / vr * (lead + a).sin()).asin();
    let g = ((turn + lead).to_degrees()) as f32;
    if g == 0.0 || g.is_nan() {
        return 0.0;
    }
    let q = (1.0 + 65534.0 * (g.clamp(-50.0, 50.0) + 50.0) / 100.0) as i32;
    -50.0 + 100.0 * (q - 1) as f32 / 65534.0
}

#[cfg(test)]
mod tokg_tests {
    use super::tokg_gyro_angle;

    #[test]
    fn gyro_leads_a_moving_ship() {
        // Beam on (90° off the bow) against a 15 kn ship: the torpedo is aimed ahead of it.
        let g = tokg_gyro_angle(None, 90.0, 15.0);
        assert!(g > 10.0 && g < 30.0, "{g}");
        // Still target: no gyro.
        assert!(tokg_gyro_angle(None, 90.0, 0.0).abs() < 0.01);
    }
}
