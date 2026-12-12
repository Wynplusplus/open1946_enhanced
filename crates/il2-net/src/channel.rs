//! The channel layer, written from `docs/network/channel.md`: packet codec ([`Packet`]) and the
//! per-channel state machine ([`Channel`]) with acknowledgements, resends and pacing.

use crate::ChannelKey;
use std::collections::{BTreeMap, VecDeque};

/// Built-in object indexes.
pub const OBJ_ACK: u16 = 1;
pub const OBJ_NAK: u16 = 2;
pub const OBJ_SPAWN: u16 = 3;
pub const OBJ_DESTROY: u16 = 4;
pub const OBJ_CONTROL: u16 = 5;

/// Channel flags.
pub const FLAG_REAL_TIME: u8 = 1;
pub const FLAG_PUBLIC: u8 = 2;
pub const FLAG_GLOBAL: u8 = 4;

const PACKET_SEQ: u16 = 0x3FFF;
const DEFAULT_TIMEOUT: u32 = 131_071;
const MIN_SEND_INTERVAL: u64 = 10;
const MAX_GUARANTEED_PER_PACKET: usize = 128;
const MAX_GUARANTEED_BYTES: usize = 400;
/// The largest datagram the original receives whole: its socket threads read into 512-byte
/// buffers, and a longer packet arrives cut short and fails its check
/// (`docs/network/channel.md`, "Packet size").
pub const MAX_PACKET: usize = 512;

/// CRC-16 (reflected polynomial 0xA001, start value given, no final XOR).
pub fn crc16(mut state: u16, data: &[u8]) -> u16 {
    for &b in data {
        state ^= b as u16;
        for _ in 0..8 {
            state = if state & 1 != 0 {
                (state >> 1) ^ 0xA001
            } else {
                state >> 1
            };
        }
    }
    state
}

/// XORs `data` with the channel table starting at index `len mod L`.
pub fn scramble(table: &[u8], data: &mut [u8]) {
    if table.is_empty() {
        return;
    }
    let mut k = data.len() % table.len();
    for b in data {
        *b ^= table[k];
        k = (k + 1) % table.len();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Sender's clock in ms, 17 bits.
    pub time: u32,
    /// ms since the sender last received a packet, 17 bits.
    pub since_receive: u32,
    /// Number of the last packet the sender received.
    pub last_received: u16,
}

/// A message: object index and body (trailing object references included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msg {
    pub obj: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuaranteedBlock {
    /// Number of the first message; the others follow consecutively.
    pub first: u16,
    pub msgs: Vec<Msg>,
}

/// A filtered message; `time` is its time minus the packet's time in ms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filtered {
    pub obj: u16,
    pub time: Option<i32>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    /// The receiver's id for the channel.
    pub channel: u16,
    /// Packet number, 14 bits.
    pub seq: u16,
    pub timing: Option<Timing>,
    pub guaranteed: Option<GuaranteedBlock>,
    pub filtered: Vec<Filtered>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    Short,
    Crc,
    Truncated,
}

struct Reader<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn u8(&mut self) -> Result<u8, DecodeError> {
        let b = *self.d.get(self.p).ok_or(DecodeError::Truncated)?;
        self.p += 1;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16, DecodeError> {
        Ok((self.u8()? as u16) << 8 | self.u8()? as u16)
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let s = self
            .d
            .get(self.p..self.p + n)
            .ok_or(DecodeError::Truncated)?;
        self.p += n;
        Ok(s)
    }
    fn left(&self) -> usize {
        self.d.len() - self.p
    }
}

fn encode_filtered(out: &mut Vec<u8>, m: &Filtered) {
    out.extend_from_slice(&m.obj.to_be_bytes());
    let size = m.body.len().min(255);
    let (neg, t) = match m.time {
        Some(t) => (t < 0, Some(t.unsigned_abs())),
        None => (false, None),
    };
    if size < 32 {
        let sign = if neg { 0x80u8 } else { 0 };
        match t {
            None => out.push(size as u8),
            Some(t) if t < 0x80 => out.extend_from_slice(&[size as u8 | 0x40, sign | t as u8]),
            Some(t) if t < 0x8000 => {
                out.extend_from_slice(&[size as u8 | 0x80, sign | (t >> 8) as u8, t as u8])
            }
            Some(t) => {
                let t = t.min(0x7F_FFFF);
                out.extend_from_slice(&[
                    size as u8 | 0xC0,
                    sign | (t >> 16) as u8,
                    (t >> 8) as u8,
                    t as u8,
                ])
            }
        }
    } else {
        let h = 0x20u8 | if neg { 0x10 } else { 0 };
        match t {
            None => out.extend_from_slice(&[h, size as u8]),
            Some(t) if t < 0x10 => out.extend_from_slice(&[h | 0x40 | t as u8, size as u8]),
            Some(t) if t < 0x1000 => {
                out.extend_from_slice(&[h | 0x80 | (t >> 8) as u8, size as u8, t as u8])
            }
            Some(t) => {
                let t = t.min(0xF_FFFF);
                out.extend_from_slice(&[
                    h | 0xC0 | (t >> 16) as u8,
                    size as u8,
                    (t >> 8) as u8,
                    t as u8,
                ])
            }
        }
    }
    out.extend_from_slice(&m.body[..size]);
}

fn decode_filtered(r: &mut Reader) -> Result<Filtered, DecodeError> {
    let obj = r.u16()?;
    let h = r.u8()?;
    let n = (h >> 6) as usize;
    let (size, time) = if h & 0x20 == 0 {
        let time = if n > 0 {
            let first = r.u8()?;
            let mut v = (first & 0x7F) as i32;
            for _ in 1..n {
                v = v << 8 | r.u8()? as i32;
            }
            Some(if first & 0x80 != 0 { -v } else { v })
        } else {
            None
        };
        ((h & 31) as usize, time)
    } else {
        let size = r.u8()? as usize;
        let time = if n > 0 {
            let mut v = (h & 15) as i32;
            for _ in 1..n {
                v = v << 8 | r.u8()? as i32;
            }
            Some(if h & 0x10 != 0 { -v } else { v })
        } else {
            None
        };
        (size, time)
    };
    Ok(Filtered {
        obj,
        time,
        body: r.bytes(size)?.to_vec(),
    })
}

impl Packet {
    pub fn encode(&self, key: &ChannelKey) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(&self.channel.to_be_bytes());
        out.extend_from_slice(&key.crc_seed);
        let mut word = self.seq & PACKET_SEQ;
        if self.timing.is_some() {
            word |= 0x4000;
        }
        if self.guaranteed.is_some() {
            word |= 0x8000;
        }
        out.extend_from_slice(&word.to_be_bytes());
        if let Some(t) = self.timing {
            out.extend_from_slice(&(t.time as u16).to_be_bytes());
            out.extend_from_slice(&(t.since_receive as u16).to_be_bytes());
            let w = (t.last_received & PACKET_SEQ)
                | (((t.time >> 16) & 1) as u16) << 14
                | (((t.since_receive >> 16) & 1) as u16) << 15;
            out.extend_from_slice(&w.to_be_bytes());
        }
        if let Some(g) = &self.guaranteed {
            out.extend_from_slice(&g.first.to_be_bytes());
            out.push((g.msgs.len().max(1) - 1) as u8);
            out.push(0);
            let start = out.len();
            for m in &g.msgs {
                out.extend_from_slice(&m.obj.to_be_bytes());
                let n = m.body.len().min(255);
                out.push(n as u8);
                out.extend_from_slice(&m.body[..n]);
            }
            let m = (out.len() - start).min(255);
            out[start - 1] = m as u8;
            scramble(&key.table, &mut out[start..start + m]);
        }
        for f in &self.filtered {
            encode_filtered(&mut out, f);
        }
        let crc = crc16(0, &out);
        out[2..4].copy_from_slice(&crc.to_be_bytes());
        out
    }

    pub fn decode(data: &[u8], key: &ChannelKey) -> Result<Self, DecodeError> {
        if data.len() < 6 {
            return Err(DecodeError::Short);
        }
        let mut d = data.to_vec();
        let crc = u16::from_be_bytes([d[2], d[3]]);
        d[2..4].copy_from_slice(&key.crc_seed);
        if crc16(0, &d) != crc {
            return Err(DecodeError::Crc);
        }
        let mut r = Reader { d: &d, p: 4 };
        let channel = u16::from_be_bytes([d[0], d[1]]);
        let word = r.u16()?;
        let timing = if word & 0x4000 != 0 {
            let t = r.u16()? as u32;
            let s = r.u16()? as u32;
            let w = r.u16()?;
            Some(Timing {
                time: t | ((w as u32 >> 14) & 1) << 16,
                since_receive: s | ((w as u32 >> 15) & 1) << 16,
                last_received: w & PACKET_SEQ,
            })
        } else {
            None
        };
        let guaranteed = if word & 0x8000 != 0 {
            let first = r.u16()?;
            let count = r.u8()? as usize + 1;
            let m = r.u8()? as usize;
            let start = r.p;
            let end = (start + m).min(d.len());
            let table = key.table.clone();
            // Re-borrow mutably for descrambling, then continue reading.
            drop(r);
            scramble_at(&table, &mut d[start..end], m);
            r = Reader { d: &d, p: start };
            let mut msgs = Vec::new();
            for _ in 0..count {
                if r.left() == 0 {
                    break;
                }
                let obj = r.u16()?;
                let n = r.u8()? as usize;
                msgs.push(Msg {
                    obj,
                    body: r.bytes(n)?.to_vec(),
                });
            }
            Some(GuaranteedBlock { first, msgs })
        } else {
            None
        };
        let mut filtered = Vec::new();
        while r.left() > 0 {
            filtered.push(decode_filtered(&mut r)?);
        }
        Ok(Packet {
            channel,
            seq: word & PACKET_SEQ,
            timing,
            guaranteed,
            filtered,
        })
    }
}

/// Like [`scramble`], with the start index taken from the declared length `m` (the bytes may be
/// fewer when the datagram is cut short).
fn scramble_at(table: &[u8], data: &mut [u8], m: usize) {
    if table.is_empty() {
        return;
    }
    let mut k = m % table.len();
    for b in data {
        *b ^= table[k];
        k = (k + 1) % table.len();
    }
}

/// `a` is newer than `b` in a window of `full + 1` numbers.
fn newer(a: u16, b: u16, full: u16) -> bool {
    let (a, b, full) = (a as u32, b as u32, full as u32);
    if a == b {
        return false;
    }
    let d = if a > b { a - b } else { a + full + 1 - b };
    d < (full + 1) / 2
}

/// Channel control commands (object 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    Close(Option<String>),
    RequestCreating {
        flags: u8,
        speed_milli: i32,
        control: Option<u8>,
    },
    ControlGranted,
    SetSpeed(i32),
    SetTimeout(i32),
}

impl Control {
    pub fn parse(body: &[u8]) -> Option<Self> {
        let int = |at: usize| -> Option<i32> {
            Some(i32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?))
        };
        Some(match *body.first()? {
            0 => Control::Close(body.get(1).map(|&n| {
                let s = body
                    .get(2..2 + n as usize)
                    .unwrap_or(&body[2.min(body.len())..]);
                String::from_utf8_lossy(s).into_owned()
            })),
            1 => {
                let flags = *body.get(1)?;
                Control::RequestCreating {
                    flags,
                    speed_milli: int(2)?,
                    control: if flags & FLAG_GLOBAL != 0 {
                        Some(*body.get(6)?)
                    } else {
                        None
                    },
                }
            }
            2 => Control::ControlGranted,
            3 => Control::SetSpeed(int(1)?),
            4 => Control::SetTimeout(int(1)?),
            _ => return None,
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Control::Close(reason) => {
                let mut v = vec![0];
                if let Some(r) = reason {
                    let b = &r.as_bytes()[..r.len().min(255)];
                    v.push(b.len() as u8);
                    v.extend_from_slice(b);
                }
                v
            }
            Control::RequestCreating {
                flags,
                speed_milli,
                control,
            } => {
                let mut v = vec![1, *flags];
                v.extend_from_slice(&speed_milli.to_be_bytes());
                if let Some(c) = control {
                    v.push(*c);
                }
                v
            }
            Control::ControlGranted => vec![2],
            Control::SetSpeed(s) => [&[3u8][..], &s.to_be_bytes()].concat(),
            Control::SetTimeout(t) => [&[4u8][..], &t.to_be_bytes()].concat(),
        }
    }
}

#[derive(Debug)]
struct OutMsg {
    seq: u16,
    msg: Msg,
    last_sent: Option<u64>,
}

/// What [`Channel::receive`] produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// A guaranteed message, in order (acknowledge messages are handled internally).
    Guaranteed(Msg),
    /// A filtered message with its time on the local clock, if it carried one.
    Filtered(Filtered),
}

/// One end of a channel. Times are local milliseconds.
#[derive(Debug)]
pub struct Channel {
    pub local_id: u16,
    pub remote_id: u16,
    pub flags: u8,
    pub key: ChannelKey,
    pub timeout_ms: u32,
    /// Packets accepted (valid CRC) and guaranteed messages received again (resends).
    pub packets_in: u64,
    pub repeats_in: u64,
    send_seq: u16,
    recv_seq: u16,
    recv_mask: u32,
    out: VecDeque<OutMsg>,
    next_out: u16,
    delivered: u16,
    held: BTreeMap<u16, Msg>,
    ack_due: bool,
    last_nak: u64,
    filtered_out: Vec<Filtered>,
    history: VecDeque<(u16, u64)>,
    ping: Option<u64>,
    last_send: Option<u64>,
    last_receive: u64,
    last_receive_seq: u16,
}

impl Channel {
    pub fn new(local_id: u16, remote_id: u16, flags: u8, key: ChannelKey, now: u64) -> Self {
        Self {
            local_id,
            remote_id,
            flags,
            key,
            timeout_ms: DEFAULT_TIMEOUT,
            packets_in: 0,
            repeats_in: 0,
            send_seq: 0,
            recv_seq: 0,
            recv_mask: 1,
            out: VecDeque::new(),
            next_out: 0,
            delivered: 0,
            held: BTreeMap::new(),
            ack_due: false,
            last_nak: 0,
            filtered_out: Vec::new(),
            history: VecDeque::new(),
            ping: None,
            last_send: None,
            last_receive: now,
            last_receive_seq: 0,
        }
    }

    pub fn ping(&self) -> Option<u64> {
        self.ping
    }

    pub fn real_time(&self) -> bool {
        self.flags & FLAG_REAL_TIME != 0
    }

    /// Guaranteed messages sent but not yet acknowledged.
    pub fn unacknowledged(&self) -> usize {
        self.out.len()
    }

    pub fn timed_out(&self, now: u64) -> bool {
        self.real_time() && now.saturating_sub(self.last_receive) >= self.timeout_ms as u64
    }

    pub fn send_guaranteed(&mut self, obj: u16, body: Vec<u8>) {
        self.next_out = self.next_out.wrapping_add(1);
        self.out.push_back(OutMsg {
            seq: self.next_out,
            msg: Msg { obj, body },
            last_sent: None,
        });
    }

    pub fn send_filtered(&mut self, obj: u16, time: Option<i32>, body: Vec<u8>) {
        self.filtered_out.push(Filtered { obj, time, body });
    }

    /// Feeds a datagram addressed to this channel; returns the messages to hand on.
    pub fn receive(&mut self, now: u64, data: &[u8]) -> Result<Vec<Incoming>, DecodeError> {
        let p = Packet::decode(data, &self.key)?;
        self.packets_in += 1;
        let mut out = Vec::new();
        if p.seq == self.recv_seq {
            return Ok(out);
        }
        let mut take_filtered = true;
        if newer(self.recv_seq, p.seq, PACKET_SEQ) {
            // An older packet: only its guaranteed messages, once.
            let back = (self.recv_seq.wrapping_sub(p.seq)) & PACKET_SEQ;
            if p.guaranteed.is_none() || back > 31 || self.recv_mask & (1 << back) != 0 {
                return Ok(out);
            }
            self.recv_mask |= 1 << back;
            take_filtered = false;
        } else {
            while self.recv_seq != p.seq {
                self.recv_mask <<= 1;
                self.recv_seq = (self.recv_seq + 1) & PACKET_SEQ;
            }
            self.recv_mask |= 1;
            if let Some(t) = p.timing {
                if let Some(&(_, sent)) = self.history.iter().find(|(s, _)| *s == t.last_received) {
                    let rtt = now
                        .saturating_sub(sent)
                        .saturating_sub(t.since_receive as u64);
                    self.ping = Some(match self.ping {
                        Some(p) => (p * 3 + rtt) / 4,
                        None => rtt,
                    });
                }
            }
            self.last_receive = now;
            self.last_receive_seq = p.seq;
        }
        if let Some(g) = p.guaranteed {
            let mut seq = g.first;
            for m in g.msgs {
                let next = self.delivered.wrapping_add(1);
                if seq == next {
                    self.delivered = seq;
                    self.deliver(m, &mut out);
                    while let Some(m) = self.held.remove(&self.delivered.wrapping_add(1)) {
                        self.delivered = self.delivered.wrapping_add(1);
                        self.deliver(m, &mut out);
                    }
                } else if newer(seq, self.delivered, u16::MAX) {
                    self.held.entry(seq).or_insert(m);
                } else {
                    self.repeats_in += 1;
                }
                seq = seq.wrapping_add(1);
            }
            self.ack_due = true;
        }
        if take_filtered {
            for f in p.filtered {
                match f.obj {
                    OBJ_ACK if f.body.len() >= 2 => {
                        self.acknowledged(u16::from_be_bytes([f.body[0], f.body[1]]))
                    }
                    OBJ_NAK if f.body.len() >= 3 => self.resend(
                        u16::from_be_bytes([f.body[0], f.body[1]]),
                        f.body[2] as usize + 1,
                    ),
                    _ => out.push(Incoming::Filtered(f)),
                }
            }
        }
        Ok(out)
    }

    fn deliver(&mut self, m: Msg, out: &mut Vec<Incoming>) {
        out.push(Incoming::Guaranteed(m));
    }

    fn acknowledged(&mut self, upto: u16) {
        let Some(front) = self.out.front() else {
            return;
        };
        // Ignore acknowledges older than the queue or for messages never sent.
        if newer(front.seq, upto, u16::MAX) || newer(upto, self.next_out, u16::MAX) {
            return;
        }
        while let Some(m) = self.out.front() {
            let s = m.seq;
            self.out.pop_front();
            if s == upto {
                break;
            }
        }
    }

    fn resend(&mut self, mut first: u16, mut count: usize) {
        let Some(front) = self.out.front() else {
            return;
        };
        while count > 0 && newer(front.seq, first, u16::MAX) {
            count -= 1;
            first = first.wrapping_add(1);
        }
        let mut hit = false;
        for m in self.out.iter_mut() {
            if m.seq == first {
                hit = true;
            }
            if hit && count > 0 {
                m.last_sent = None;
                count -= 1;
            }
        }
    }

    /// Builds the next packet if one is due.
    pub fn poll(&mut self, now: u64) -> Option<Vec<u8>> {
        if let Some(last) = self.last_send {
            if now < last + MIN_SEND_INTERVAL {
                return None;
            }
        }
        // Negative acknowledge while holding out-of-order messages.
        if let Some(&next_held) = self.held.keys().next() {
            let wait = self.ping.unwrap_or(0) * 3 / 2;
            if now >= self.last_nak + wait {
                self.last_nak = now;
                let first = self.delivered.wrapping_add(1);
                let gap = next_held.wrapping_sub(first).clamp(1, 256);
                let mut body = first.to_be_bytes().to_vec();
                body.push((gap - 1) as u8);
                self.filtered_out.insert(
                    0,
                    Filtered {
                        obj: OBJ_NAK,
                        time: None,
                        body,
                    },
                );
            }
        }
        if self.ack_due {
            self.ack_due = false;
            self.filtered_out.insert(
                0,
                Filtered {
                    obj: OBJ_ACK,
                    time: None,
                    body: self.delivered.to_be_bytes().to_vec(),
                },
            );
        }
        let resend_before = now.saturating_sub(2 * self.ping.unwrap_or(0));
        let due = |m: &OutMsg| m.last_sent.is_none_or(|t| resend_before > t);
        let mut block: Option<GuaranteedBlock> = None;
        let mut bytes = 0;
        if let Some(start) = self.out.iter().position(due) {
            let mut msgs = Vec::new();
            let first = self.out[start].seq;
            for m in self.out.iter_mut().skip(start) {
                if !m.last_sent.is_none_or(|t| resend_before > t)
                    || msgs.len() == MAX_GUARANTEED_PER_PACKET
                    || (bytes > 0 && bytes + 3 + m.msg.body.len() > MAX_GUARANTEED_BYTES)
                {
                    break;
                }
                bytes += 3 + m.msg.body.len();
                m.last_sent = Some(now);
                msgs.push(m.msg.clone());
            }
            block = Some(GuaranteedBlock { first, msgs });
        }
        let keepalive = self
            .last_send
            .is_none_or(|t| now >= t + self.timeout_ms as u64 / 4);
        if block.is_none() && self.filtered_out.is_empty() && !keepalive {
            return None;
        }
        self.send_seq = (self.send_seq + 1) & PACKET_SEQ;
        let timing = self.real_time().then(|| Timing {
            time: (now & 0x1FFFF) as u32,
            since_receive: (now.saturating_sub(self.last_receive) & 0x1FFFF) as u32,
            last_received: self.last_receive_seq,
        });
        if timing.is_some() {
            self.history.push_back((self.send_seq, now));
            if self.history.len() > 64 {
                self.history.pop_front();
            }
        }
        let mut p = Packet {
            channel: self.remote_id,
            seq: self.send_seq,
            timing,
            guaranteed: block,
            filtered: std::mem::take(&mut self.filtered_out),
        };
        // Filtered messages that do not fit wait for the next packet.
        let mut bytes = p.encode(&self.key);
        let mut later = Vec::new();
        while bytes.len() > MAX_PACKET && p.filtered.len() > 1 {
            let n = p.filtered.len();
            later.extend(p.filtered.drain(n - (n / 4).max(1)..).rev());
            bytes = p.encode(&self.key);
        }
        later.reverse();
        self.filtered_out = later;
        self.last_send = Some(now);
        Some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> ChannelKey {
        ChannelKey {
            table: (0..19).map(|i| (i * 37 + 5) as u8).collect(),
            crc_seed: [0x41, 0x03],
        }
    }

    #[test]
    fn crc_matches_runtime_table_form() {
        // CRC-16/ARC check value.
        assert_eq!(crc16(0, b"123456789"), 0xBB3D);
    }

    #[test]
    fn packet_round_trip() {
        let k = key();
        let p = Packet {
            channel: 1,
            seq: 0x3FFF,
            timing: Some(Timing {
                time: 0x1_2345,
                since_receive: 0x1_0002,
                last_received: 77,
            }),
            guaranteed: Some(GuaranteedBlock {
                first: 65535,
                msgs: vec![
                    Msg {
                        obj: OBJ_CONTROL,
                        body: Control::RequestCreating {
                            flags: 7,
                            speed_milli: 25000,
                            control: Some(0),
                        }
                        .encode(),
                    },
                    Msg {
                        obj: 0x8003,
                        body: vec![9; 40],
                    },
                ],
            }),
            filtered: vec![
                Filtered {
                    obj: OBJ_ACK,
                    time: None,
                    body: vec![0, 1],
                },
                Filtered {
                    obj: 0x8001,
                    time: Some(-100),
                    body: vec![1, 2, 3],
                },
                Filtered {
                    obj: 0x8001,
                    time: Some(70_000),
                    body: vec![4; 20],
                },
                Filtered {
                    obj: 0x8002,
                    time: Some(-5),
                    body: vec![5; 50],
                },
                Filtered {
                    obj: 0x8002,
                    time: Some(4000),
                    body: vec![6; 33],
                },
                Filtered {
                    obj: 0x8002,
                    time: Some(-500_000),
                    body: vec![7; 64],
                },
            ],
        };
        let d = p.encode(&k);
        assert_eq!(Packet::decode(&d, &k), Ok(p));
        let mut bad = d.clone();
        bad[10] ^= 1;
        assert_eq!(Packet::decode(&bad, &k), Err(DecodeError::Crc));
    }

    #[test]
    fn control_messages_parse() {
        // The original client's first message (docs/network/channel.md).
        assert_eq!(
            Control::parse(&[1, 7, 0, 0, 0x61, 0xa8, 0]),
            Some(Control::RequestCreating {
                flags: 7,
                speed_milli: 25000,
                control: Some(0)
            })
        );
        for c in [
            Control::Close(Some("bye".into())),
            Control::Close(None),
            Control::ControlGranted,
            Control::SetSpeed(5000),
            Control::SetTimeout(30000),
        ] {
            assert_eq!(Control::parse(&c.encode()), Some(c));
        }
    }

    #[test]
    fn channels_deliver_in_order_and_acknowledge() {
        let k = key();
        let mut a = Channel::new(0, 1, 7, k.clone(), 0);
        let mut b = Channel::new(1, 0, 1, k, 0);
        for i in 0..5u8 {
            a.send_guaranteed(0x8001, vec![i]);
        }
        let mut t = 0;
        // Lose the first packet: nothing is acknowledged, so it is sent again.
        let lost = a.poll(t).unwrap();
        assert!(Packet::decode(&lost, &a.key).unwrap().guaranteed.is_some());
        t += 20;
        let p = a.poll(t).unwrap();
        let got = b.receive(t, &p).unwrap();
        assert_eq!(
            got,
            (0..5u8)
                .map(|i| Incoming::Guaranteed(Msg {
                    obj: 0x8001,
                    body: vec![i]
                }))
                .collect::<Vec<_>>()
        );
        // The late copy is a duplicate.
        assert!(b.receive(t, &lost).unwrap().is_empty());
        t += 20;
        let ack = b.poll(t).unwrap();
        a.receive(t, &ack).unwrap();
        assert_eq!(a.unacknowledged(), 0);
        // With nothing to send, no packet until the keep-alive.
        t += 20;
        assert!(a.poll(t).is_none());
        assert!(a.poll(t + 40_000).is_some());
    }

    #[test]
    fn packets_stay_within_the_original_receive_buffer() {
        let k = key();
        let mut a = Channel::new(0, 1, 7, k.clone(), 0);
        let mut b = Channel::new(1, 0, 1, k, 0);
        for i in 0..12u8 {
            a.send_guaranteed(0x8001, vec![i; 129]);
        }
        for i in 0..40u8 {
            a.send_filtered(0x8002, None, vec![i; 60]);
        }
        let (mut got_g, mut got_f) = (Vec::new(), Vec::new());
        let mut t = 0;
        for _ in 0..50 {
            t += 20;
            if let Some(p) = a.poll(t) {
                assert!(p.len() <= MAX_PACKET, "{} bytes", p.len());
                for m in b.receive(t, &p).unwrap() {
                    match m {
                        Incoming::Guaranteed(m) => got_g.push(m.body[0]),
                        Incoming::Filtered(f) => got_f.push(f.body[0]),
                    }
                }
            }
            if let Some(ack) = b.poll(t) {
                a.receive(t, &ack).unwrap();
            }
        }
        assert_eq!(got_g, (0..12).collect::<Vec<u8>>());
        assert_eq!(got_f, (0..40).collect::<Vec<u8>>());
    }

    #[test]
    fn out_of_order_messages_are_held_and_nakked() {
        let k = key();
        let mut b = Channel::new(1, 0, 1, k.clone(), 0);
        let pkt = |seq: u16, first: u16, n: u8| {
            Packet {
                channel: 1,
                seq,
                timing: None,
                guaranteed: Some(GuaranteedBlock {
                    first,
                    msgs: vec![Msg {
                        obj: 0x8001,
                        body: vec![n],
                    }],
                }),
                filtered: vec![],
            }
            .encode(&k)
        };
        // Message 2 arrives before message 1.
        assert!(b.receive(10, &pkt(2, 2, 2)).unwrap().is_empty());
        let nak = b.poll(20).unwrap();
        let p = Packet::decode(&nak, &k).unwrap();
        assert!(p
            .filtered
            .iter()
            .any(|f| f.obj == OBJ_NAK && f.body == vec![0, 1, 0]));
        // Packet 1 is older than packet 2 but carries a guaranteed block: still used.
        let got = b.receive(30, &pkt(1, 1, 1)).unwrap();
        assert_eq!(got.len(), 2);
    }
}
