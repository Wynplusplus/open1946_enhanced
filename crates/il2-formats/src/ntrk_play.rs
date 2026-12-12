//! Playback data from an original `.ntrk` track: the streamed mission plus, for every
//! aircraft, its timeline of state updates (`NetAircraft` filtered messages) and damage
//! events (`NetAircraft` guaranteed messages). Spec: `docs/formats/ntrk.md`,
//! "Aircraft state updates" and "Playback".

use crate::ntrk::{Container, NtrkError};
use crate::ntrk_interp::{sectfile_from_messages, StreamedSection};
use crate::ntrk_msg::{decode_message, Message, MSG_TAG_DESTROY, MSG_TAG_SPAWN};
use crate::ntrk_traffic::{filtered_messages, guaranted_messages, GuarantedMsg, Packet};
use std::collections::BTreeMap;

/// Update flag bits (first byte of the update).
pub mod update_flags {
    /// Low nibble: number of engine (w, phi) byte pairs that follow; 1 = all engines alike.
    pub const ENGINES: u8 = 0x0f;
    /// A gunner-turret block (2 + 2 + 1 bytes) follows the engines.
    pub const TURRET: u8 = 0x10;
    pub const ON_GROUND: u8 = 0x20;
    /// Parked on a carrier deck: the rotation slot holds the orientation relative to the
    /// ship and the acceleration slot the position relative to it.
    pub const UNDER_DECK: u8 = 0x40;
}

/// One aircraft state update (`NetAircraft.Master.netUpdate`).
#[derive(Debug, Clone, PartialEq)]
pub struct NetUpdate {
    pub flags: u8,
    /// Milliseconds from the message time to the state's time (`tickNext - current`).
    pub lag_ms: u8,
    /// Control bits: 1 gear, 2/4/6 flaps (0.2/0.33/1.0), 8 brake, 16 radiator, 32 bay
    /// doors, 64 air brake.
    pub ctl: u8,
    /// Weapon triggers: bit n = trigger n.
    pub wct: u8,
    /// World position, metres.
    pub pos: [f64; 3],
    /// Euler angles in degrees for `Rz(yaw)·Ry(pitch)·Rx(roll)` (body x forward, z up):
    /// the runtime's internal `Orient` yaw/pitch/roll.
    pub ypr: [f32; 3],
    /// Body rotation rate (rad/s), or the deck-relative orientation under `UNDER_DECK`.
    pub rot: [f32; 3],
    /// World velocity, m/s.
    pub vel: [f32; 3],
    /// Acceleration (m/s²), or the deck-relative position under `UNDER_DECK`.
    pub accel: [f32; 3],
    /// Per engine: shaft speed (rad/s) and prop pitch (0..1.6).
    pub engines: Vec<(f32, f32)>,
    /// Aileron, elevator, rudder (−1..1), when the optional trailer is present.
    pub controls: Option<[f32; 3]>,
}

impl NetUpdate {
    pub fn parse(d: &[u8]) -> Option<Self> {
        if d.len() < 40 {
            return None;
        }
        let f32_at = |o: usize| f32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        let i16_at = |o: usize| i16::from_be_bytes([d[o], d[o + 1]]) as f32;
        let flags = d[0];
        let deck = flags & update_flags::UNDER_DECK != 0;
        let pos = [f32_at(4) as f64, f32_at(8) as f64, f32_at(12) as f64];
        let ypr = [
            i16_at(16) * 180.0 / 32000.0,
            -(i16_at(18) * 90.0 / 32000.0),
            i16_at(20) * 180.0 / 32000.0,
        ];
        let rot = if deck {
            [
                i16_at(22) * 180.0 / 32000.0,
                i16_at(24) * 90.0 / 32000.0,
                i16_at(26) * 180.0 / 32000.0,
            ]
        } else {
            [22, 24, 26].map(|o| i16_at(o) * 50.0 / 32000.0)
        };
        let vel = [28, 30, 32].map(|o| i16_at(o) * 400.0 / 32000.0);
        let accel = if deck {
            [34, 36, 38].map(|o| i16_at(o) * 200.0 / 32000.0)
        } else {
            [34, 36, 38].map(|o| i16_at(o) * 2000.0 / 32000.0)
        };
        let mut p = 40;
        let n = (flags & update_flags::ENGINES) as usize;
        let mut engines = Vec::with_capacity(n);
        for _ in 0..n {
            let w = *d.get(p)? as f32 / 255.0 * 640.0;
            let phi = *d.get(p + 1)? as f32 / 255.0 * 1.6;
            engines.push((w, phi));
            p += 2;
        }
        if flags & update_flags::TURRET != 0 && d.len() >= p + 5 {
            p += 5;
        }
        let controls = (d.len() >= p + 3).then(|| {
            let mut v = (u32::from(d[p]) << 16) | (u32::from(d[p + 1]) << 8) | u32::from(d[p + 2]);
            v /= 26; // view tangage
            v /= 69; // view azimuth
            let un = |i: u32| (i as f32 + 0.5) * 0.100_01 - 1.05;
            let rudder = un(v % 21);
            v /= 21;
            let elevator = un(v % 21);
            v /= 21;
            let aileron = un(v % 21);
            [aileron, elevator, rudder]
        });
        Some(NetUpdate {
            flags,
            lag_ms: d[1],
            ctl: d[2],
            wct: d[3],
            pos,
            ypr,
            rot,
            vel,
            accel,
            engines,
            controls,
        })
    }

    /// Encodes the update the way `Master.netUpdate` writes it (`parse` reads it back; the
    /// turret block is not written, the controls trailer is when present; view angles 0).
    pub fn encode(&self) -> Vec<u8> {
        let flags = self.flags & !update_flags::TURRET & !update_flags::ENGINES
            | (self.engines.len().min(15) as u8);
        let mut b = vec![flags, self.lag_ms, self.ctl, self.wct];
        for v in self.pos {
            b.extend_from_slice(&(v as f32).to_be_bytes());
        }
        let sh = |b: &mut Vec<u8>, v: f32, scale: f32| {
            let i = (v * 32000.0 / scale).clamp(-32768.0, 32767.0) as i16;
            b.extend_from_slice(&i.to_be_bytes());
        };
        let deck = flags & update_flags::UNDER_DECK != 0;
        sh(&mut b, self.ypr[0], 180.0);
        sh(&mut b, -self.ypr[1], 90.0);
        sh(&mut b, self.ypr[2], 180.0);
        if deck {
            sh(&mut b, self.rot[0], 180.0);
            sh(&mut b, self.rot[1], 90.0);
            sh(&mut b, self.rot[2], 180.0);
        } else {
            for v in self.rot {
                sh(&mut b, v, 50.0);
            }
        }
        for v in self.vel {
            sh(&mut b, v, 400.0);
        }
        let accel_scale = if deck { 200.0 } else { 2000.0 };
        for v in self.accel {
            sh(&mut b, v, accel_scale);
        }
        for &(w, phi) in self.engines.iter().take(15) {
            b.push((w / 640.0 * 255.0).clamp(0.0, 255.0) as u8);
            b.push((phi / 1.6 * 255.0).clamp(0.0, 255.0) as u8);
        }
        if let Some([a, e, r]) = self.controls {
            let pack = |v: f32| (((v + 1.0) / 0.095_248_1) as u32).min(20);
            let view_az = ((0.0f32 + 107.0) / 3.101_459_3) as u32;
            let view_tan = ((0.0f32 + 22.0) / 3.038_471_5) as u32;
            let v = (((pack(a) * 21 + pack(e)) * 21 + pack(r)) * 69 + view_az) * 26 + view_tan;
            b.extend_from_slice(&((v >> 8) as u16).to_be_bytes());
            b.push(v as u8);
        }
        b
    }

    /// The update's size for these flags: 40 + engines + turret, + 3 with the trailer.
    pub fn expected_len(flags: u8) -> usize {
        40 + 2 * (flags & update_flags::ENGINES) as usize
            + if flags & update_flags::TURRET != 0 {
                5
            } else {
                0
            }
    }

    /// Flaps position from the control bits.
    pub fn flaps(&self) -> f32 {
        match self.ctl & 6 {
            2 => 0.2,
            4 => 0.33,
            6 => 1.0,
            _ => 0.0,
        }
    }
}

/// A damage or life event of one aircraft (`NetAircraft.netGetGMsg`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AircraftEvent {
    /// `count` damage levels on part `part` (index into the runtime's 44-part list).
    Hits {
        part: u8,
        count: u8,
        kind: u8,
    },
    /// Part `part` torn off.
    Cut {
        part: u8,
    },
    /// Propeller `prop` (0..3) damaged.
    HitProp {
        prop: u8,
    },
    Explode,
    /// Killed (pilot or aircraft dead), `by` = the damager's net id if known.
    Dead {
        by: Option<u16>,
    },
    /// The net object went away (`NetMsgDestroy`).
    Destroyed,
    /// An aircraft-state command (`AircraftState.netUpdate`, message id 0): `cmd` with two
    /// byte arguments, e.g. 1 engine `a` to state `b`, 8 soot, 9 tank, 11 oil, 20 bail-out.
    State {
        cmd: u8,
        a: u8,
        b: u8,
    },
}

/// Aircraft-state command numbers (`AircraftState.netUpdate`).
pub mod as_cmd {
    pub const ENGINE_STATE: u8 = 1;
    pub const ENGINE_EXPLODE: u8 = 3;
    pub const ENGINE_DIES: u8 = 7;
    pub const SOOT: u8 = 8;
    pub const TANK_STATE: u8 = 9;
    pub const TANK_EXPLODE: u8 = 10;
    pub const OIL_STATE: u8 = 11;
    pub const PILOT_STATE: u8 = 17;
    pub const BAIL_OUT: u8 = 20;
}

/// One aircraft's recorded timeline.
#[derive(Debug, Clone, Default)]
pub struct AircraftTimeline {
    /// Net id (bit 15 stripped).
    pub id: u16,
    /// `(time ms, update)`, time-ordered.
    pub updates: Vec<(u32, NetUpdate)>,
    pub events: Vec<(u32, AircraftEvent)>,
}

/// An aircraft spawned over the net (dogfight tracks; `NetAircraft._netReplicate`):
/// the spawn body after the class finger and id.
#[derive(Debug, Clone, PartialEq)]
pub struct AircraftSpawn {
    pub id: u16,
    /// `Finger.Int` of the aircraft's class name (`com.maddox.il2.objects.air.…`).
    pub finger: u32,
    /// Leading byte (army / coop flag).
    pub flag: u8,
    /// Fuel fraction 0..1.
    pub fuel: f32,
    pub number_on: bool,
    /// The actor name, e.g. `r012007`.
    pub name: String,
    pub weapons: String,
    pub pos: [f32; 3],
    /// Azimuth, tangage, kren (degrees, the runtime's `Orient` getters).
    pub orient: [f32; 3],
    pub speed: [f32; 3],
    /// The owning pilot's `NetUser` id.
    pub user: Option<u16>,
}

impl AircraftSpawn {
    pub fn parse(id: u16, finger: u32, b: &[u8]) -> Option<Self> {
        let flag = *b.first()?;
        let fuel = f32::from_be_bytes(b.get(1..5)?.try_into().ok()?);
        let number_on = *b.get(5)? != 0;
        let (name, rest) = crate::ntrk_msg::read255(b.get(6..)?)?;
        let (weapons, rest) = crate::ntrk_msg::read255(rest)?;
        let f = |i: usize| -> Option<f32> {
            Some(f32::from_be_bytes(
                rest.get(i * 4..i * 4 + 4)?.try_into().ok()?,
            ))
        };
        let v: Vec<f32> = (0..9).map(f).collect::<Option<_>>()?;
        if !(0.0..=1.5).contains(&fuel)
            || v.iter().any(|x| !x.is_finite() || x.abs() > 1.0e7)
            || name.is_empty()
        {
            return None;
        }
        let user =
            (b.len() >= 2).then(|| u16::from_be_bytes([b[b.len() - 2], b[b.len() - 1]]) & 0x7fff);
        Some(AircraftSpawn {
            id,
            finger,
            flag,
            fuel,
            number_on,
            name,
            weapons,
            pos: [v[0], v[1], v[2]],
            orient: [v[3], v[4], v[5]],
            speed: [v[6], v[7], v[8]],
            user,
        })
    }
}

/// Everything a playback needs from a track.
#[derive(Debug, Clone)]
pub struct Recording {
    /// The mission as `.mis` text.
    pub mission: String,
    /// Track length in ms.
    pub duration_ms: u32,
    /// Aircraft by net id, ascending: mission-created aircraft get ids in mission order
    /// (wings as listed in `[Wing]`, planes in order).
    pub aircraft: BTreeMap<u16, AircraftTimeline>,
    /// Aircraft spawned over the net (dogfight tracks), for the timelines that have one.
    pub spawns: Vec<AircraftSpawn>,
    /// The `NetUser` that recorded the track (`bTrackWriter`).
    pub track_writer: Option<u16>,
    /// The recording pilot's aircraft: the one its `FlightModelTrack` refers to.
    pub player_aircraft: Option<u16>,
    /// Mission time (ms) when recording began (`Mission` message 13); ships and columns have
    /// moved on their routes for this long at the track's start.
    pub start_time_ms: Option<u64>,
    /// The mission's actors in creation order (`Mission` message 3), with what their messages
    /// show of them.
    pub units: Vec<UnitTimeline>,
}

/// What kind of actor a mission actor's guaranteed messages show it to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnitKind {
    Aircraft,
    /// A car or tank (`CarGeneric`, `TankGeneric`).
    Vehicle,
    /// `ArtilleryGeneric`.
    Gun,
    /// `StationaryGeneric` and parked aircraft.
    Static,
    /// `ShipGeneric`, `BigshipGeneric`.
    Ship,
    /// Sent nothing that tells.
    Unknown,
}

/// One mission actor of a track.
#[derive(Debug, Clone)]
pub struct UnitTimeline {
    pub net_id: u16,
    pub kind: UnitKind,
    /// When it was destroyed (ms) and, for vehicles, where (`unpackPos`).
    pub death: Option<(u32, Option<[f64; 3]>)>,
    /// Cars and tanks: the points their movement messages send them to, and when they get
    /// there (ms).
    pub path: Vec<(u32, [f64; 3])>,
    /// Big ships: their part-state (83) and settling (100) messages, as sent: when (ms) and
    /// the message, command byte first.
    pub ship: Vec<(u32, Vec<u8>)>,
}

/// `TankGeneric.unpackPos`: x and y 24-bit little-endian in 5 cm, z 16-bit in 10 cm.
fn unpack_pos(b: &[u8]) -> [f64; 3] {
    let x = b[0] as u32 | (b[1] as u32) << 8 | (b[2] as u32) << 16;
    let y = b[3] as u32 | (b[4] as u32) << 8 | (b[5] as u32) << 16;
    let z = b[6] as u32 | (b[7] as u32) << 8;
    [x as f64 * 0.05, y as f64 * 0.05, z as f64 * 0.1]
}

/// The kind a ground unit's guaranteed message shows, from its command and length; see
/// `docs/formats/ntrk.md`.
fn unit_kind(d: &[u8]) -> Option<UnitKind> {
    let (&cmd, n) = (d.first()?, d.len());
    Some(match cmd {
        73 | 67 | 105 if n == 3 => UnitKind::Static,
        73 if n == 9 => UnitKind::Ship,
        73 | 67 | 105 if n >= 11 && n % 2 == 1 => UnitKind::Gun,
        73 | 67 | 105 | 65 if n >= 12 => UnitKind::Vehicle,
        68 if n == 3 => UnitKind::Static,
        68 if n == 27 || n == 35 => UnitKind::Ship,
        68 if n >= 13 && n % 2 == 1 => UnitKind::Gun,
        68 if n >= 14 => UnitKind::Vehicle,
        83 | 100 => UnitKind::Ship,
        0..=20 => UnitKind::Aircraft,
        _ => return None,
    })
}

/// Whether a ground unit's message destroys it, and where (vehicles).
fn unit_death(kind: UnitKind, d: &[u8]) -> Option<Option<[f64; 3]>> {
    let cmd = *d.first()?;
    let short = |d: &[u8]| d.len() >= 3 && i16::from_be_bytes([d[1], d[2]]) > 0;
    match (kind, cmd) {
        (UnitKind::Static, 68) => Some(None),
        (UnitKind::Static | UnitKind::Gun, 73) | (UnitKind::Gun, 68) => short(d).then_some(None),
        (UnitKind::Vehicle, 65 | 67 | 68 | 105) if d.len() >= 9 => Some(Some(unpack_pos(&d[1..9]))),
        (UnitKind::Ship, 68) => Some(None),
        (UnitKind::Ship, 73) if d.len() == 9 => {
            (i64::from_be_bytes(d[1..9].try_into().unwrap()) >= 0).then_some(None)
        }
        _ => None,
    }
}

/// Lines a track's actors up with the actors the mission should have made (`expected`):
/// for each actor, the expected entry it is. Entries the original failed to make and
/// actors the mission does not list are skipped; a silent actor fits any entry, and an
/// entry of unknown kind any actor.
pub fn align(expected: &[UnitKind], actors: &[UnitKind]) -> Vec<Option<usize>> {
    let (n, m) = (expected.len(), actors.len());
    let fits =
        |e: UnitKind, a: UnitKind| a == UnitKind::Unknown || e == UnitKind::Unknown || a == e;
    // cost[i][j]: least skips to line up expected[i..] with actors[j..].
    let w = m + 1;
    let mut cost = vec![0u32; (n + 1) * w];
    for i in (0..=n).rev() {
        for j in (0..=m).rev() {
            cost[i * w + j] = if i == n {
                (m - j) as u32
            } else if j == m {
                (n - i) as u32
            } else {
                let mut c = 1 + cost[(i + 1) * w + j].min(cost[i * w + j + 1]);
                if fits(expected[i], actors[j]) {
                    c = c.min(cost[(i + 1) * w + j + 1]);
                }
                c
            };
        }
    }
    let mut out = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        let here = cost[i * w + j];
        if fits(expected[i], actors[j]) && cost[(i + 1) * w + j + 1] == here {
            out[j] = Some(i);
            i += 1;
            j += 1;
        } else if 1 + cost[(i + 1) * w + j] == here {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Reads a whole `.ntrk` file into a [`Recording`].
pub fn read_recording(file: &[u8]) -> Result<Recording, NtrkError> {
    let c = Container::open(file)?;
    let traffic = c.read("traffic").ok_or(NtrkError::Truncated)??;
    recording_from_traffic(&traffic)
}

/// Builds a [`Recording`] from a decoded `traffic` stream.
pub fn recording_from_traffic(traffic: &[u8]) -> Result<Recording, NtrkError> {
    // Pass 1: messages with their times.
    let mut time: u32 = 0;
    let mut guaranted: Vec<(u32, GuarantedMsg)> = Vec::new();
    let mut updates: BTreeMap<u16, Vec<(u32, NetUpdate)>> = BTreeMap::new();
    let mut spawned: Vec<u16> = Vec::new();
    // Ground units' movement messages: sender, arrival time, point.
    let mut moves: Vec<(u16, u32, [f64; 3])> = Vec::new();
    for pkt in Packet::iter(traffic) {
        let pkt = pkt?;
        time = time.saturating_add(pkt.delta_time as u32);
        for m in guaranted_messages(pkt.body()).take(pkt.guaranted_count as usize) {
            let m = m?;
            guaranted.push((time, m));
        }
        for m in filtered_messages(pkt.body(), pkt.guaranted_count) {
            let m = m?;
            let d = m.data;
            // `CarGeneric`/`TankGeneric` 77 and 109 (backing up): packed position, packed
            // normal (z, then x and y if z ≥ 0), u16 ms to get there.
            if (d.len() == 12 || d.len() == 14) && (d[0] == 77 || d[0] == 109) {
                let ms = u16::from_be_bytes([d[d.len() - 2], d[d.len() - 1]]) as i64;
                let t = (time as i64 + m.time_delta.unwrap_or(0) as i64 + ms).max(0) as u32;
                moves.push((m.obj_index & 0x7fff, t, unpack_pos(&d[1..9])));
                continue;
            }
            if d.len() < 40 || d[0] & 0x80 != 0 {
                continue;
            }
            let base = NetUpdate::expected_len(d[0]);
            if d.len() != base && d.len() != base + 3 {
                continue;
            }
            if let Some(u) = NetUpdate::parse(d) {
                if !u.pos.iter().all(|v| v.is_finite()) {
                    continue;
                }
                let t = (time as i64 + m.time_delta.unwrap_or(0) as i64 + u.lag_ms as i64).max(0)
                    as u32;
                updates
                    .entry(m.obj_index & 0x7fff)
                    .or_default()
                    .push((t, u));
            }
        }
    }
    // The streamed mission's sender: the object whose case-1 records reassemble.
    let mut mission = None;
    let mut spawn_bodies = Vec::new();
    let mut track_writer = None;
    let mut player_aircraft = None;
    let fm_track = crate::finger::int("com.maddox.il2.fm.FlightModelTrack") as u32;
    for (_, m) in &guaranted {
        if let Ok(Message::Spawn {
            id_local,
            finger,
            body,
        }) = decode_message(m)
        {
            spawned.push(id_local);
            // NetUser: name, bornPlace, place, u16 idChannelFirst, bool bTrackWriter.
            if let Some((_, rest)) = crate::ntrk_msg::read255(&body) {
                if rest.len() == 5 && rest[4] == 1 {
                    track_writer = Some(id_local);
                }
            }
            if finger == fm_track && body.len() >= 2 && player_aircraft.is_none() {
                player_aircraft =
                    Some(u16::from_be_bytes([body[body.len() - 2], body[body.len() - 1]]) & 0x7fff);
            }
            spawn_bodies.push((id_local, finger, body));
        }
    }
    let msgs: Vec<GuarantedMsg> = guaranted
        .iter()
        .map(|(_, m)| GuarantedMsg {
            obj_index: m.obj_index,
            data: m.data,
        })
        .collect();
    let mut mission_id = None;
    for &id in &spawned {
        if let Some(s) = sectfile_from_messages(&msgs, id) {
            if s.iter().any(|sec| sec.name == "MAIN") {
                mission = Some(StreamedSection::render_mis_text(&s));
                mission_id = Some(id);
                break;
            }
        }
    }
    let mission = mission.ok_or(NtrkError::Truncated)?;
    // Mission message 13: `i64` mission time at the start of the recording.
    let start_time_ms = guaranted.iter().find_map(|(_, m)| {
        let d = m.data;
        (Some(m.obj_index & 0x7fff) == mission_id && d.len() == 9 && d[0] == 13)
            .then(|| u64::from_be_bytes(d[1..9].try_into().unwrap()))
    });
    // Mission message 3: the mission's actors in creation order, 64 to a message.
    let actor_ids: Vec<u16> = guaranted
        .iter()
        .filter(|(_, m)| {
            Some(m.obj_index & 0x7fff) == mission_id && m.data.len() % 2 == 1 && m.data[0] == 3
        })
        .flat_map(|(_, m)| {
            m.data[1..]
                .chunks(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]) & 0x7fff)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut units: Vec<UnitTimeline> = actor_ids
        .iter()
        .map(|&net_id| UnitTimeline {
            net_id,
            kind: UnitKind::Unknown,
            death: None,
            path: Vec::new(),
            ship: Vec::new(),
        })
        .collect();
    let by_id: BTreeMap<u16, usize> = actor_ids
        .iter()
        .enumerate()
        .filter(|(_, &id)| id != 0)
        .map(|(k, &id)| (id, k))
        .collect();
    for (t, m) in &guaranted {
        let Some(&k) = by_id.get(&(m.obj_index & 0x7fff)) else {
            continue;
        };
        let u = &mut units[k];
        if u.kind == UnitKind::Unknown {
            if let Some(kind) = unit_kind(m.data) {
                u.kind = kind;
            }
        }
        if m.data.len() > 1 && (m.data[0] == 83 || m.data[0] == 100) {
            u.ship.push((*t, m.data.to_vec()));
        }
        if u.death.is_none() {
            if let Some(at) = unit_death(u.kind, m.data) {
                u.death = Some((*t, at));
            }
        }
    }
    for (id, t, p) in moves {
        if let Some(&k) = by_id.get(&id) {
            units[k].path.push((t, p));
        }
    }
    for u in &mut units {
        u.path.sort_by_key(|p| p.0);
    }
    // Aircraft = senders of state updates that look like aircraft: at least a few updates.
    let mut aircraft: BTreeMap<u16, AircraftTimeline> = updates
        .into_iter()
        .filter(|(_, u)| u.len() >= 4)
        .map(|(id, mut u)| {
            u.sort_by_key(|(t, _)| *t);
            (
                id,
                AircraftTimeline {
                    id,
                    updates: u,
                    events: Vec::new(),
                },
            )
        })
        .collect();
    // Pass 2: guaranteed aircraft messages.
    for (t, m) in &guaranted {
        match m.obj_index {
            MSG_TAG_SPAWN => {}
            MSG_TAG_DESTROY => {
                if m.data.len() == 2 {
                    let id = u16::from_be_bytes([m.data[0], m.data[1]]) & 0x7fff;
                    if let Some(a) = aircraft.get_mut(&id) {
                        a.events.push((*t, AircraftEvent::Destroyed));
                    }
                }
            }
            idx => {
                let Some(a) = aircraft.get_mut(&(idx & 0x7fff)) else {
                    continue;
                };
                let d = m.data;
                let Some(&id) = d.first() else { continue };
                if id & 0x80 != 0 {
                    continue; // ask round trips
                }
                let ev = match id {
                    0 if d.len() >= 4 => Some(AircraftEvent::State {
                        cmd: d[1],
                        a: d[2],
                        b: d[3],
                    }),
                    6 if d.len() >= 3 => Some(AircraftEvent::Hits {
                        part: d[2],
                        count: d[1] & 15,
                        kind: d[1] >> 4,
                    }),
                    7 if d.len() >= 2 => Some(AircraftEvent::HitProp { prop: d[1] }),
                    8 if d.len() >= 2 => Some(AircraftEvent::Cut { part: d[1] }),
                    9 if d.len() == 1 => Some(AircraftEvent::Explode),
                    10 if d.len() >= 3 => Some(AircraftEvent::Dead {
                        by: Some(u16::from_be_bytes([d[d.len() - 2], d[d.len() - 1]]) & 0x7fff),
                    }),
                    10 => Some(AircraftEvent::Dead { by: None }),
                    _ => None,
                };
                if let Some(ev) = ev {
                    if !matches!(&ev, AircraftEvent::Hits { part, .. } | AircraftEvent::Cut { part } if *part >= 44)
                    {
                        a.events.push((*t, ev));
                    }
                }
            }
        }
    }
    let spawns = spawn_bodies
        .iter()
        .filter(|(id, _, _)| aircraft.contains_key(id))
        .filter_map(|(id, f, b)| AircraftSpawn::parse(*id, *f, b))
        .collect();
    let player_aircraft = player_aircraft.filter(|id| aircraft.contains_key(id));
    Ok(Recording {
        mission,
        duration_ms: time,
        aircraft,
        spawns,
        track_writer,
        player_aircraft,
        start_time_ms,
        units,
    })
}

impl AircraftTimeline {
    /// The state at time `t` ms: the two updates around it and the blend factor.
    pub fn sample(&self, t: u32) -> Option<(&NetUpdate, &NetUpdate, f32)> {
        let u = &self.updates;
        let first = u.first()?;
        if t <= first.0 {
            return Some((&first.1, &first.1, 0.0));
        }
        let i = u.partition_point(|(ut, _)| *ut <= t);
        if i >= u.len() {
            let last = &u[u.len() - 1].1;
            return Some((last, last, 0.0));
        }
        let (ta, a) = &u[i - 1];
        let (tb, b) = &u[i];
        let k = if tb > ta {
            (t - ta) as f32 / (tb - ta) as f32
        } else {
            0.0
        };
        Some((a, b, k))
    }

    /// Time of the last update.
    pub fn last_update_ms(&self) -> u32 {
        self.updates.last().map_or(0, |(t, _)| *t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_synthetic_update() {
        let mut d = vec![0x21u8, 5, 0x07, 1];
        for v in [100.0f32, -200.0, 1500.0] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        // yaw 90°, pitch 10° (wire tangage), roll -45°
        for v in [16000i16, 3555, -8000, 0, 0, 0, 8000, 0, 0, 0, 0, 0] {
            d.extend_from_slice(&v.to_be_bytes());
        }
        d.extend_from_slice(&[255, 128]);
        let u = NetUpdate::parse(&d).unwrap();
        assert_eq!(u.pos, [100.0, -200.0, 1500.0]);
        assert!((u.ypr[0] - 90.0).abs() < 0.01);
        assert!((u.ypr[1] + 10.0).abs() < 0.01);
        assert!((u.ypr[2] + 45.0).abs() < 0.01);
        assert!((u.vel[0] - 100.0).abs() < 0.01);
        assert_eq!(u.engines.len(), 1);
        assert!((u.engines[0].0 - 640.0).abs() < 0.01);
        assert_eq!(u.flaps(), 1.0);
        assert!(u.controls.is_none());
    }

    #[test]
    fn intro3b_recording() {
        let Ok(root) = std::env::var("IL2_ROOT") else {
            return;
        };
        let Ok(file) = std::fs::read(format!("{root}/records/Intro3b.ntrk")) else {
            return;
        };
        let r = read_recording(&file).expect("recording");
        let m = crate::mission::Mission::parse(r.mission.as_bytes());
        let planes: u32 = m.wings.iter().map(|w| w.planes).sum();
        assert_eq!(
            r.aircraft.len(),
            planes as usize,
            "one timeline per mission plane"
        );
        // Mission order: ids are contiguous from the first aircraft.
        let ids: Vec<u16> = r.aircraft.keys().copied().collect();
        assert!(ids.windows(2).all(|w| w[1] == w[0] + 1), "{ids:?}");
        // The first wing starts on the carrier near its take-off waypoint.
        let first = &r.aircraft[&ids[0]].updates[0].1;
        let w0 = &m.wings[0].waypoints[0];
        let dx = first.pos[0] - w0.x as f64;
        let dy = first.pos[1] - w0.y as f64;
        assert!(
            dx.hypot(dy) < 500.0,
            "first plane {:?} vs waypoint {:?}",
            first.pos,
            (w0.x, w0.y)
        );
        // Three aircraft die during the intro.
        let dead = r
            .aircraft
            .values()
            .filter(|a| {
                a.events
                    .iter()
                    .any(|(_, e)| matches!(e, AircraftEvent::Dead { .. } | AircraftEvent::Explode))
            })
            .count();
        assert!(dead >= 3, "{dead} aircraft die");
        assert!(r.duration_ms > 150_000);
        // The recorder flew USN_VT_9A02's first plane: the 8th aircraft (3 + 4 before it).
        assert_eq!(r.player_aircraft, Some(ids[7]));
        // Bank and turn agree: with `Rz(yaw)·Ry(pitch)·Rx(roll)`, positive roll lowers the right
        // wing, so steady turns have roll opposite to the yaw rate.
        let (mut agree, mut disagree) = (0, 0);
        for a in r.aircraft.values() {
            for w in a.updates.windows(2) {
                let (t0, u0) = &w[0];
                let (t1, u1) = &w[1];
                let dt = (*t1 as f32 - *t0 as f32) / 1000.0;
                if dt <= 0.0 || u0.flags & update_flags::ON_GROUND != 0 {
                    continue;
                }
                let dyaw = ((u1.ypr[0] - u0.ypr[0] + 540.0).rem_euclid(360.0) - 180.0) / dt;
                let roll = u0.ypr[2];
                if roll.abs() > 30.0 && roll.abs() < 80.0 && dyaw.abs() > 3.0 {
                    if roll.signum() != dyaw.signum() {
                        agree += 1;
                    } else {
                        disagree += 1;
                    }
                }
            }
        }
        eprintln!("bank/turn: {agree} agree, {disagree} disagree");
        assert!(agree > 10 * disagree, "{agree} vs {disagree}");
    }
}

#[cfg(test)]
mod align_tests {
    use super::{align, UnitKind as K};

    #[test]
    fn skips_units_never_made() {
        // A column whose last two units failed, then a gun.
        let exp = [
            K::Aircraft,
            K::Vehicle,
            K::Vehicle,
            K::Vehicle,
            K::Vehicle,
            K::Static,
            K::Gun,
        ];
        let act = [
            K::Aircraft,
            K::Vehicle,
            K::Unknown,
            K::Static,
            K::Gun,
            K::Unknown,
        ];
        assert_eq!(
            align(&exp, &act),
            vec![Some(0), Some(1), Some(2), Some(5), Some(6), None]
        );
    }
}

#[cfg(test)]
mod encode_tests {
    use super::*;

    #[test]
    fn updates_survive_encoding() {
        let u = NetUpdate {
            flags: update_flags::ON_GROUND | 1,
            lag_ms: 3,
            ctl: 1,
            wct: 2,
            pos: [12000.5, 34000.25, 150.0],
            ypr: [119.0, -5.0, 10.0],
            rot: [0.5, -0.25, 1.0],
            vel: [50.0, -20.0, 3.0],
            accel: [1.0, 2.0, -9.0],
            engines: vec![(200.0, 0.8)],
            controls: Some([0.0, 0.5, -0.5]),
        };
        let b = u.encode();
        assert_eq!(b.len(), NetUpdate::expected_len(u.flags) + 3);
        let v = NetUpdate::parse(&b).unwrap();
        assert_eq!(v.flags, u.flags);
        assert_eq!(v.pos, u.pos);
        for i in 0..3 {
            assert!((v.ypr[i] - u.ypr[i]).abs() < 0.01, "{:?}", v.ypr);
            assert!((v.vel[i] - u.vel[i]).abs() < 0.02);
            assert!((v.rot[i] - u.rot[i]).abs() < 0.01);
        }
        assert!((v.engines[0].0 - 200.0).abs() < 3.0);
        let c = v.controls.unwrap();
        assert!(
            c.iter()
                .zip([0.0, 0.5, -0.5])
                .all(|(a, b)| (a - b).abs() < 0.1),
            "{c:?}"
        );
    }
}
