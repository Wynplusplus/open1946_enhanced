//! The IL-2 1946 network protocol, written from `docs/network/handshake.md`.
//!
//! So far: the out-of-band ("ext") messages, the join handshake and the channel key derivation.
//! [`Listener`] is a socket-free server-side state machine for the handshake.

pub mod aircraft;
pub mod channel;
pub mod control;
pub mod mission;
pub mod objects;
pub mod relay;
pub mod stat;

use std::collections::HashMap;
use std::net::SocketAddr;

/// The version word both sides send.
pub const VERSION: &str = "FB_PF_v_4.13.4m";
/// An older version word the original server lets connect, then kicks.
pub const OLD_VERSION: &str = "il2_r01_0f";
/// Kind byte of connection messages.
pub const EXT_CONNECT: u8 = 0x20;

/// Encodes an out-of-band message: kind byte, big-endian length, text.
pub fn encode_ext(kind: u8, text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let n = b.len().min(u16::MAX as usize);
    let mut v = Vec::with_capacity(3 + n);
    v.push(kind);
    v.extend_from_slice(&(n as u16).to_be_bytes());
    v.extend_from_slice(&b[..n]);
    v
}

/// Decodes an out-of-band message into its kind and text.
pub fn decode_ext(d: &[u8]) -> Option<(u8, &str)> {
    if d.len() < 3 {
        return None;
    }
    let n = u16::from_be_bytes([d[1], d[2]]) as usize;
    let text = std::str::from_utf8(d.get(3..3 + n)?).ok()?;
    Some((d[0], text))
}

/// A connection message (kind [`EXT_CONNECT`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Oob {
    Connect {
        version: String,
        client_id: i32,
        stamp: i32,
    },
    Connected {
        version: String,
        client_id: i32,
        stamp: i32,
        server_id: i32,
    },
    /// `stamp` is `None` when the word after the id is not a number; it is then part of `reason`.
    Reject {
        client_id: i32,
        stamp: Option<i32>,
        reason: String,
    },
    RequestInfo {
        token: String,
    },
    AnswerInfo(ServerInfo),
}

/// The server-list answer (`ainfo`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerInfo {
    pub token: String,
    pub version: String,
    pub master: bool,
    pub kind: u8,
    pub protected: bool,
    pub dedicated: bool,
    pub coop: bool,
    pub playing: bool,
    pub max_channels: i32,
    pub channels: i32,
    pub max_users: i32,
    pub users: i32,
    pub name: String,
}

fn flag(b: bool) -> &'static str {
    if b {
        "1"
    } else {
        "0"
    }
}

impl Oob {
    pub fn parse(text: &str) -> Option<Self> {
        let mut w = text.split(' ').filter(|s| !s.is_empty());
        let num = |s: Option<&str>| s?.parse::<i32>().ok();
        Some(match w.next()? {
            "connect" => Oob::Connect {
                version: w.next()?.to_owned(),
                client_id: num(w.next())?,
                stamp: num(w.next())?,
            },
            "connected" => Oob::Connected {
                version: w.next()?.to_owned(),
                client_id: num(w.next())?,
                stamp: num(w.next())?,
                server_id: num(w.next())?,
            },
            "reject" => {
                let client_id = num(w.next())?;
                let word = w.next()?;
                let rest: Vec<&str> = w.collect();
                let (stamp, reason) = match word.parse::<i32>() {
                    Ok(s) => (Some(s), rest.join(" ")),
                    Err(_) => (
                        None,
                        std::iter::once(word)
                            .chain(rest)
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                };
                Oob::Reject {
                    client_id,
                    stamp,
                    reason,
                }
            }
            "rinfo" => Oob::RequestInfo {
                token: w.next()?.to_owned(),
            },
            "ainfo" => {
                let token = w.next()?.to_owned();
                let version = w.next()?.to_owned();
                let mut f = || num(w.next());
                let (master, kind, protected, dedicated, coop, playing) =
                    (f()?, f()?, f()?, f()?, f()?, f()?);
                let (max_channels, channels, max_users, users) = (f()?, f()?, f()?, f()?);
                Oob::AnswerInfo(ServerInfo {
                    token,
                    version,
                    master: master != 0,
                    kind: kind as u8,
                    protected: protected != 0,
                    dedicated: dedicated != 0,
                    coop: coop != 0,
                    playing: playing != 0,
                    max_channels,
                    channels,
                    max_users,
                    users,
                    name: w.collect::<Vec<_>>().join(" "),
                })
            }
            _ => return None,
        })
    }

    pub fn to_text(&self) -> String {
        match self {
            Oob::Connect {
                version,
                client_id,
                stamp,
            } => format!("connect {version} {client_id} {stamp}"),
            Oob::Connected {
                version,
                client_id,
                stamp,
                server_id,
            } => format!("connected {version} {client_id} {stamp} {server_id}"),
            Oob::Reject {
                client_id,
                stamp,
                reason,
            } => match stamp {
                Some(s) => format!("reject {client_id} {s} {reason}"),
                None => format!("reject {client_id} {reason}"),
            },
            Oob::RequestInfo { token } => format!("rinfo {token}"),
            Oob::AnswerInfo(i) => format!(
                "ainfo {} {} {} {} {} {} {} {} {} {} {} {} {}",
                i.token,
                i.version,
                flag(i.master),
                i.kind & 7,
                flag(i.protected),
                flag(i.dedicated),
                flag(i.coop),
                flag(i.playing),
                i.max_channels,
                i.channels,
                i.max_users,
                i.users,
                i.name
            ),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        encode_ext(EXT_CONNECT, &self.to_text())
    }

    pub fn decode(d: &[u8]) -> Option<Self> {
        match decode_ext(d)? {
            (EXT_CONNECT, t) => Self::parse(t),
            _ => None,
        }
    }
}

/// Per-channel scramble parameters (`docs/network/handshake.md`, "Channel key").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelKey {
    pub table: Vec<u8>,
    pub crc_seed: [u8; 2],
}

impl ChannelKey {
    /// Derives the key from the handshake numbers and the game's key table (read from the
    /// install; never shipped).
    pub fn derive(stamp: i32, server_id: i32, client_id: i32, key_table: &[u8]) -> Self {
        let t = key_table.len() as i32;
        assert!(t > 0, "empty key table");
        let mut s = stamp.wrapping_add(server_id).wrapping_add(client_id);
        if s < 0 {
            s = s.wrapping_neg();
        }
        let mut len = s % 16 + 12;
        if len < 0 {
            len = -len % 16;
        }
        len = len.max(10);
        let mut k = s % t;
        if k < 0 {
            k = -k % t;
        }
        let at = |i: i32| key_table[((k + i) % t) as usize];
        ChannelKey {
            table: (0..len).map(at).collect(),
            crc_seed: [at(len), at(len + 1)],
        }
    }
}

/// A channel opened by [`Listener`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Channel {
    pub peer: SocketAddr,
    pub client_id: i32,
    pub server_id: i32,
    pub stamp: i32,
}

/// Server side of the join handshake, without a socket: feed it datagrams, send what it returns.
#[derive(Debug)]
pub struct Listener {
    pub max_channels: usize,
    pub accepting: bool,
    /// The server's player limit (`NetServerParams.maxUsers`) and whether the server itself
    /// flies (then it counts as one): a connection that would reach the limit is refused.
    pub max_users: usize,
    pub host_flies: bool,
    next_id: i32,
    channels: HashMap<(SocketAddr, i32), Channel>,
}

/// What [`Listener::on_datagram`] did with a datagram.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// A reply to send back to the sender.
    Reply(Vec<u8>),
    /// A new channel was opened; the reply is the `connected` message.
    Opened(Channel, Vec<u8>),
    /// A channel was dropped because its client restarted the handshake.
    Dropped(Channel),
    /// Not a connection message (for example channel traffic).
    Other,
}

impl Listener {
    pub fn new(max_channels: usize) -> Self {
        Self {
            max_channels,
            accepting: true,
            max_users: usize::MAX,
            host_flies: false,
            next_id: 1,
            channels: HashMap::new(),
        }
    }

    pub fn channels(&self) -> impl Iterator<Item = &Channel> {
        self.channels.values()
    }

    pub fn on_datagram(&mut self, from: SocketAddr, d: &[u8]) -> Event {
        let Some(Oob::Connect {
            version,
            client_id,
            stamp,
        }) = Oob::decode(d)
        else {
            return Event::Other;
        };
        let reject = |reason: String| {
            Event::Reply(
                Oob::Reject {
                    client_id,
                    stamp: Some(stamp),
                    reason,
                }
                .encode(),
            )
        };
        if version != VERSION {
            return reject(format!(
                "Server uses a different version of the game ({}).",
                &VERSION[8..]
            ));
        }
        let connected = |server_id| {
            Oob::Connected {
                version: version.clone(),
                client_id,
                stamp,
                server_id,
            }
            .encode()
        };
        if let Some(ch) = self.channels.get(&(from, client_id)) {
            if ch.stamp == stamp {
                return Event::Reply(connected(ch.server_id));
            }
            let ch = self.channels.remove(&(from, client_id)).unwrap();
            return Event::Dropped(ch);
        }
        if !self.accepting || self.max_channels == 0 {
            return reject("connect disabled".into());
        }
        if self.channels.len() >= self.max_channels {
            return reject(format!("limit connections = {}", self.max_channels));
        }
        if self.channels.len() + self.host_flies as usize >= self.max_users {
            return reject(format!("limit users = {}", self.max_users));
        }
        let ch = Channel {
            peer: from,
            client_id,
            server_id: self.next_id,
            stamp,
        };
        self.next_id += 1;
        self.channels.insert((from, client_id), ch.clone());
        let reply = connected(ch.server_id);
        Event::Opened(ch, reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ext_round_trip_matches_capture() {
        // The first datagram of the original client (docs/network/handshake.md).
        let d = encode_ext(0x20, "connect FB_PF_v_4.13.4m 0 5970684");
        assert_eq!(&d[..3], &[0x20, 0x00, 0x21]);
        assert_eq!(d.len(), 36);
        assert_eq!(
            Oob::decode(&d),
            Some(Oob::Connect {
                version: VERSION.into(),
                client_id: 0,
                stamp: 5970684
            })
        );
        assert_eq!(decode_ext(&d[..10]), None);
    }

    #[test]
    fn messages_round_trip() {
        let msgs = [
            Oob::Connected {
                version: VERSION.into(),
                client_id: 0,
                stamp: 5,
                server_id: 1,
            },
            Oob::Reject {
                client_id: 3,
                stamp: Some(9),
                reason: "limit users = 8".into(),
            },
            Oob::Reject {
                client_id: 3,
                stamp: None,
                reason: "go away".into(),
            },
            Oob::RequestInfo { token: "7".into() },
            Oob::AnswerInfo(ServerInfo {
                token: "7".into(),
                version: VERSION.into(),
                master: true,
                kind: 3,
                dedicated: true,
                playing: true,
                max_channels: 31,
                channels: 2,
                max_users: 32,
                users: 2,
                name: "My test server".into(),
                ..Default::default()
            }),
        ];
        for m in msgs {
            assert_eq!(Oob::decode(&m.encode()), Some(m));
        }
    }

    #[test]
    fn channel_key_derivation() {
        let table: Vec<u8> = (0..=255).collect();
        // s = 100 + 1 + 0 = 101: length 101 % 16 + 12 = 17, start 101.
        let k = ChannelKey::derive(100, 1, 0, &table);
        assert_eq!(k.table, (101..118).collect::<Vec<u8>>());
        assert_eq!(k.crc_seed, [118, 119]);
        // Wraps around the end of the table; negative sums are negated.
        let k = ChannelKey::derive(-250, 0, 0, &table);
        assert_eq!(k.table.len(), 250 % 16 + 12);
        assert_eq!(k.table[6], 0);
        // The sum that cannot be negated still gives a valid key.
        let k = ChannelKey::derive(i32::MIN, 0, 0, &table);
        assert!(k.table.len() >= 10);
    }

    #[test]
    fn listener_user_limit() {
        let mut l = Listener::new(31);
        l.max_users = 2;
        l.host_flies = true;
        let req = |port: u16| {
            let a: SocketAddr = format!("10.0.0.2:{port}").parse().unwrap();
            let d = Oob::Connect {
                version: VERSION.into(),
                client_id: 0,
                stamp: 7,
            }
            .encode();
            (a, d)
        };
        let (a, d) = req(1);
        assert!(matches!(l.on_datagram(a, &d), Event::Opened(..)));
        let (b, d) = req(2);
        let Event::Reply(r) = l.on_datagram(b, &d) else {
            panic!("not refused")
        };
        let Some(Oob::Reject { reason, .. }) = Oob::decode(&r) else {
            panic!("no reject")
        };
        assert_eq!(reason, "limit users = 2");
    }

    #[test]
    fn listener_handshake() {
        let a: SocketAddr = "192.168.1.31:21000".parse().unwrap();
        let mut l = Listener::new(2);
        let req = Oob::Connect {
            version: VERSION.into(),
            client_id: 0,
            stamp: 42,
        }
        .encode();
        let Event::Opened(ch, reply) = l.on_datagram(a, &req) else {
            panic!("not opened")
        };
        assert_eq!(ch.server_id, 1);
        let ok = Oob::Connected {
            version: VERSION.into(),
            client_id: 0,
            stamp: 42,
            server_id: 1,
        }
        .encode();
        assert_eq!(reply, ok);
        // A resend gets the same answer; a new stamp drops the channel.
        assert_eq!(l.on_datagram(a, &req), Event::Reply(ok));
        let req2 = Oob::Connect {
            version: VERSION.into(),
            client_id: 0,
            stamp: 43,
        }
        .encode();
        assert!(matches!(l.on_datagram(a, &req2), Event::Dropped(_)));
        // Wrong version and channel traffic.
        let bad = Oob::Connect {
            version: "other".into(),
            client_id: 0,
            stamp: 1,
        }
        .encode();
        let Event::Reply(r) = l.on_datagram(a, &bad) else {
            panic!()
        };
        assert!(matches!(
            Oob::decode(&r),
            Some(Oob::Reject { stamp: Some(1), .. })
        ));
        assert_eq!(l.on_datagram(a, &[0, 1, 0x9e, 0]), Event::Other);
    }
}
