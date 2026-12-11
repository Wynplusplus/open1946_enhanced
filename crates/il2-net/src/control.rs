//! Spawn messages and the control object (`docs/network/objects.md`).

use crate::channel::{Channel, Control, Msg, OBJ_CONTROL, OBJ_SPAWN};

/// Class name of the control object.
pub const NET_CONTROL: &str = "com.maddox.rts.NetControl";

/// A class's spawn id: the runtime's string fingerprint of the full class name.
pub fn class_id(name: &str) -> i32 {
    il2_formats::finger::int(name)
}

/// Body of a spawn message (sent from object 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spawn {
    pub class: i32,
    /// The sender's object id (below 0x8000).
    pub id: u16,
    pub data: Vec<u8>,
}

impl Spawn {
    pub fn parse(body: &[u8]) -> Option<Self> {
        Some(Spawn {
            class: i32::from_be_bytes(body.get(0..4)?.try_into().ok()?),
            id: u16::from_be_bytes(body.get(4..6)?.try_into().ok()?),
            data: body[6..].to_vec(),
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut v = self.class.to_be_bytes().to_vec();
        v.extend_from_slice(&(self.id & 0x7FFF).to_be_bytes());
        v.extend_from_slice(&self.data);
        v
    }
}

/// Control object commands.
pub const CTL_NEW_CLIENT: u8 = 0;
pub const CTL_ASK: u8 = 1;
pub const CTL_NAK: u8 = 2;
pub const CTL_REQUEST: u8 = 3;
pub const CTL_ANSWER: u8 = 4;

/// A control object message: command, channel number (-1 = this channel), text, and one
/// object reference (0 = none; the last two bytes of the body).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlMsg {
    pub cmd: u8,
    pub channel: i32,
    pub text: Option<String>,
    pub host: u16,
}

impl ControlMsg {
    pub fn parse(body: &[u8]) -> Option<Self> {
        if body.len() < 7 {
            return None;
        }
        let refs_at = body.len() - 2;
        let mid = &body[5..refs_at];
        let text = match mid.first() {
            Some(&n) => Some(
                String::from_utf8_lossy(mid.get(1..1 + n as usize).unwrap_or(&mid[1..]))
                    .into_owned(),
            ),
            None => None,
        };
        Some(ControlMsg {
            cmd: body[0],
            channel: i32::from_be_bytes(body[1..5].try_into().ok()?),
            text,
            host: u16::from_be_bytes([body[refs_at], body[refs_at + 1]]),
        })
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut v = vec![self.cmd];
        v.extend_from_slice(&self.channel.to_be_bytes());
        if let Some(t) = &self.text {
            let b = &t.as_bytes()[..t.len().min(255)];
            v.push(b.len() as u8);
            v.extend_from_slice(b);
        }
        v.extend_from_slice(&self.host.to_be_bytes());
        v
    }
}

/// What happened on the server side of a new channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerEvent {
    /// The client asked to open the channel; our control object was spawned to it.
    Requested { flags: u8, speed_milli: i32 },
    /// The client's mirror of our control object checked in; the client was approved and both
    /// sides now replicate their objects.
    Approved,
    /// The client closed the channel.
    Closed(Option<String>),
    /// Anything else, for the caller.
    Other(Msg),
}

/// Server side of opening a channel, for a server without a password.
#[derive(Debug)]
pub struct ServerControl {
    /// Our control object's id (255 or above).
    pub id: u16,
    pub approved: bool,
    /// Objects spawned to the client once it is approved, in order.
    pub objects: Vec<Spawn>,
}

impl ServerControl {
    pub fn new(id: u16) -> Self {
        Self {
            id,
            approved: false,
            objects: Vec::new(),
        }
    }

    pub fn on_message(&mut self, ch: &mut Channel, m: Msg) -> ServerEvent {
        if m.obj == OBJ_CONTROL {
            match Control::parse(&m.body) {
                Some(Control::RequestCreating {
                    flags,
                    speed_milli,
                    control,
                }) => {
                    ch.flags = flags;
                    if control == Some(0) {
                        let spawn = Spawn {
                            class: class_id(NET_CONTROL),
                            id: self.id,
                            data: vec![],
                        };
                        ch.send_guaranteed(OBJ_SPAWN, spawn.encode());
                    }
                    return ServerEvent::Requested { flags, speed_milli };
                }
                Some(Control::Close(r)) => return ServerEvent::Closed(r),
                _ => {}
            }
        } else if m.obj == self.id {
            if let Some(c) = ControlMsg::parse(&m.body) {
                if c.cmd == CTL_NEW_CLIENT && c.host == 0 && !self.approved {
                    self.approved = true;
                    let ask = ControlMsg {
                        cmd: CTL_ASK,
                        channel: -1,
                        text: None,
                        host: 0,
                    };
                    ch.send_guaranteed(self.id | 0x8000, ask.encode());
                    for o in &self.objects {
                        ch.send_guaranteed(OBJ_SPAWN, o.encode());
                    }
                    return ServerEvent::Approved;
                }
            }
        }
        ServerEvent::Other(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_ids_match_the_original_client() {
        // The original client's spawn of its user object starts with this id.
        assert_eq!(class_id("com.maddox.il2.net.NetUser") as u32, 0xbbf1_0be6);
    }

    #[test]
    fn spawn_and_control_round_trip() {
        let s = Spawn {
            class: class_id(NET_CONTROL),
            id: 300,
            data: vec![1, 2],
        };
        assert_eq!(Spawn::parse(&s.encode()), Some(s));
        // The client's check-in to our control object: new client, this channel, no host.
        let check = [0, 0xff, 0xff, 0xff, 0xff, 0, 0];
        let c = ControlMsg::parse(&check).unwrap();
        assert_eq!(
            c,
            ControlMsg {
                cmd: CTL_NEW_CLIENT,
                channel: -1,
                text: None,
                host: 0
            }
        );
        assert_eq!(c.encode(), check);
        let r = ControlMsg {
            cmd: CTL_REQUEST,
            channel: 2,
            text: Some("SP 12345".into()),
            host: 0x8101,
        };
        assert_eq!(ControlMsg::parse(&r.encode()), Some(r));
    }
}
