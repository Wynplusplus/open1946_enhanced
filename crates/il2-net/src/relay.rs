//! Relaying the objects clients own (their users and aircraft) to the other clients, as the
//! original server's mirrors do (`docs/network/relay.md`).
//!
//! Object references are kept in the server's numbering ("global": our own objects under their
//! ids, a relayed object under the id we gave it) and translated per receiving client.

use std::collections::HashMap;

/// A client, numbered by the server for its lifetime.
pub type ClientId = u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    User,
    Aircraft,
    /// A pilot at a gun of another's aircraft (`NetGunner`, co-op).
    Gunner,
}

/// What a client may receive: users once it is approved, aircraft once its mission is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Peer {
    pub id: ClientId,
    pub users: bool,
    pub aircraft: bool,
}

impl Peer {
    fn takes(&self, k: Kind) -> bool {
        match k {
            Kind::User => self.users,
            Kind::Aircraft | Kind::Gunner => self.aircraft,
        }
    }
}

/// A message for one client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Guaranteed {
        to: ClientId,
        obj: u16,
        body: Vec<u8>,
    },
    Filtered {
        to: ClientId,
        obj: u16,
        body: Vec<u8>,
    },
}

/// Trailing references of an aircraft message, by its type (bit 7, "to the owner", ignored);
/// `None` for unknown types.
pub fn aircraft_refs(body: &[u8]) -> Option<usize> {
    let t = *body.first()? & 0x7f;
    Some(match t {
        // Aircraft state: three bytes, then the causing actor if there is one.
        0 => usize::from(body.len() > 4),
        1..=5 | 9 | 11 | 15 | 16 => 0,
        6..=8 | 12..=14 => 1,
        // Death: who killed it, then (optionally) who helped.
        10 => {
            if body.len() >= 5 {
                2
            } else {
                1
            }
        }
        _ => return None,
    })
}

/// Trailing references of the user messages the server passes on (`None`: not passed on).
/// 2 born place, 10 regiment, 11 skin, 12 pilot, 32 nose art; 19 camera base (one reference).
pub fn user_refs(body: &[u8]) -> Option<usize> {
    match *body.first()? {
        2 | 10 | 11 | 12 | 32 => Some(0),
        19 => Some(1),
        _ => None,
    }
}

/// Replaces the `n` trailing references of `body` with `f(reference)`.
pub fn remap(body: &[u8], n: usize, mut f: impl FnMut(u16) -> u16) -> Vec<u8> {
    let mut b = body.to_vec();
    let start = b.len().saturating_sub(2 * n);
    for c in b[start..].chunks_exact_mut(2) {
        let r = f(u16::from_be_bytes([c[0], c[1]]));
        c.copy_from_slice(&r.to_be_bytes());
    }
    b
}

/// A relayed object.
#[derive(Clone, Debug)]
pub struct Object {
    /// Our id for it.
    pub gid: u16,
    pub owner: ClientId,
    /// The owner's id for it.
    pub local: u16,
    pub class: i32,
    pub kind: Kind,
    /// Spawn data and its reference count, references in global numbering.
    pub spawn: Vec<u8>,
    pub spawn_refs: usize,
    /// The owner's messages a late joiner needs (global numbering) with their reference
    /// counts: every aircraft message, the latest user message of each type.
    pub history: Vec<(Vec<u8>, usize)>,
    /// The clients that have it.
    pub sent_to: Vec<ClientId>,
}

/// How many aircraft messages are kept for late joiners.
const HISTORY: usize = 2000;

pub struct Relay {
    pub objects: Vec<Object>,
    next: u16,
    by_local: HashMap<(ClientId, u16), u16>,
}

impl Relay {
    /// Relayed objects get ids from `first` up (keep it clear of the server's own ids).
    pub fn new(first: u16) -> Relay {
        Relay {
            objects: Vec::new(),
            next: first,
            by_local: HashMap::new(),
        }
    }

    pub fn get(&self, gid: u16) -> Option<&Object> {
        self.objects.iter().find(|o| o.gid == gid)
    }

    /// The object `owner` calls `local`.
    pub fn find(&self, owner: ClientId, local: u16) -> Option<&Object> {
        self.by_local
            .get(&(owner, local))
            .and_then(|&g| self.get(g))
    }

    /// A reference from client `from` in global numbering (`0` if unknown).
    pub fn global(&self, from: ClientId, r: u16) -> u16 {
        if r & 0x8000 != 0 {
            self.by_local.get(&(from, r & 0x7fff)).copied().unwrap_or(0)
        } else {
            r
        }
    }

    /// A global reference as client `to` numbers it.
    pub fn local(&self, to: ClientId, g: u16) -> u16 {
        if g == 0 {
            return 0;
        }
        match self.get(g) {
            Some(o) if o.owner == to => o.local,
            _ => g | 0x8000,
        }
    }

    fn spawn_out(&self, o: &Object, to: ClientId, out: &mut Vec<Out>) {
        let mut body = o.class.to_be_bytes().to_vec();
        body.extend_from_slice(&o.gid.to_be_bytes());
        body.extend(remap(&o.spawn, o.spawn_refs, |r| self.local(to, r)));
        out.push(Out::Guaranteed { to, obj: 3, body });
        for (m, n) in &o.history {
            out.push(Out::Guaranteed {
                to,
                obj: o.gid | 0x8000,
                body: remap(m, *n, |r| self.local(to, r)),
            });
        }
    }

    /// Client `owner` spawned an object (`data` in its numbering, with `refs` references):
    /// spawns it on the peers that take its kind.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &mut self,
        owner: ClientId,
        local: u16,
        class: i32,
        kind: Kind,
        data: &[u8],
        refs: usize,
        peers: &[Peer],
    ) -> Vec<Out> {
        let spawn = remap(data, refs, |r| self.global(owner, r));
        self.spawn_global(owner, local, class, kind, spawn, refs, peers)
    }

    /// As `spawn`, with the data already in global numbering.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_global(
        &mut self,
        owner: ClientId,
        local: u16,
        class: i32,
        kind: Kind,
        spawn: Vec<u8>,
        refs: usize,
        peers: &[Peer],
    ) -> Vec<Out> {
        // A client reusing an id replaces the object.
        let mut out = self.destroy(owner, local, peers);
        let gid = self.next;
        self.next = self.next.wrapping_add(1).max(1) & 0x7fff;
        let mut o = Object {
            gid,
            owner,
            local,
            class,
            kind,
            spawn,
            spawn_refs: refs,
            history: Vec::new(),
            sent_to: Vec::new(),
        };
        for p in peers.iter().filter(|p| p.id != owner && p.takes(kind)) {
            self.spawn_out(&o, p.id, &mut out);
            o.sent_to.push(p.id);
        }
        self.by_local.insert((owner, local), gid);
        self.objects.push(o);
        out
    }

    /// A guaranteed message from an object's owner: passed on to the clients that have it.
    pub fn from_owner(&mut self, owner: ClientId, local: u16, body: &[u8]) -> Vec<Out> {
        let Some(&gid) = self.by_local.get(&(owner, local)) else {
            return Vec::new();
        };
        let Some(i) = self.objects.iter().position(|o| o.gid == gid) else {
            return Vec::new();
        };
        let kind = self.objects[i].kind;
        let refs = match kind {
            Kind::User => user_refs(body),
            Kind::Aircraft => aircraft_refs(body),
            // Its crew controls for the aircraft (copilot, bombardier): no references.
            Kind::Gunner => Some(0),
        };
        let Some(n) = refs else {
            return Vec::new();
        };
        let g = remap(body, n, |r| self.global(owner, r));
        let mut out = Vec::new();
        for &to in &self.objects[i].sent_to {
            out.push(Out::Guaranteed {
                to,
                obj: gid | 0x8000,
                body: remap(&g, n, |r| self.local(to, r)),
            });
        }
        let h = &mut self.objects[i].history;
        match kind {
            Kind::User => {
                h.retain(|(m, _)| m[0] != g[0]);
                h.push((g, n));
            }
            Kind::Aircraft => {
                if h.len() < HISTORY {
                    h.push((g, n));
                }
            }
            Kind::Gunner => {}
        }
        out
    }

    /// A guaranteed message from client `from` to the relayed object `gid` it does not own.
    /// Aircraft messages marked for the owner (bit 7) go to the owner; hits also go, unmarked,
    /// to the other clients that have the aircraft.
    pub fn to_object(&self, from: ClientId, gid: u16, body: &[u8]) -> Vec<Out> {
        let Some(o) = self.get(gid) else {
            return Vec::new();
        };
        if o.owner == from || o.kind != Kind::Aircraft {
            return Vec::new();
        }
        let Some(n) = aircraft_refs(body) else {
            return Vec::new();
        };
        let g = remap(body, n, |r| self.global(from, r));
        let mut out = Vec::new();
        if body[0] & 0x80 != 0 {
            out.push(Out::Guaranteed {
                to: o.owner,
                obj: o.local,
                body: remap(&g, n, |r| self.local(o.owner, r)),
            });
            if body[0] & 0x7f == 6 {
                for &to in o.sent_to.iter().filter(|&&c| c != from) {
                    let mut b = remap(&g, n, |r| self.local(to, r));
                    b[0] = 6;
                    out.push(Out::Guaranteed {
                        to,
                        obj: gid | 0x8000,
                        body: b,
                    });
                }
            }
        } else {
            // A gunner taking a place (`12`) or a gun (`13`) goes every way the aircraft is
            // known, the owner included (`netCockpitEnter`, `netCockpitAuto`: each copy passes
            // it on to all but the one it came from).
            if matches!(body[0], 12 | 13) {
                out.push(Out::Guaranteed {
                    to: o.owner,
                    obj: o.local,
                    body: remap(&g, n, |r| self.local(o.owner, r)),
                });
            }
            for &to in o.sent_to.iter().filter(|&&c| c != from) {
                out.push(Out::Guaranteed {
                    to,
                    obj: gid | 0x8000,
                    body: remap(&g, n, |r| self.local(to, r)),
                });
            }
        }
        out
    }

    /// A filtered message from client `from` to object index `obj` (its numbering): the
    /// owner's go to the clients that have the object, the others' to the owner.
    pub fn filtered(&self, from: ClientId, obj: u16, body: &[u8]) -> Vec<Out> {
        let mut out = Vec::new();
        if obj & 0x8000 != 0 {
            if let Some(o) = self.find(from, obj & 0x7fff) {
                for &to in &o.sent_to {
                    out.push(Out::Filtered {
                        to,
                        obj: o.gid | 0x8000,
                        body: body.to_vec(),
                    });
                }
            }
        } else if let Some(o) = self.get(obj) {
            if o.owner != from {
                out.push(Out::Filtered {
                    to: o.owner,
                    obj: o.local,
                    body: body.to_vec(),
                });
            }
        }
        out
    }

    /// Client `owner` destroyed its object `local`.
    pub fn destroy(&mut self, owner: ClientId, local: u16, _peers: &[Peer]) -> Vec<Out> {
        let Some(gid) = self.by_local.remove(&(owner, local)) else {
            return Vec::new();
        };
        let Some(i) = self.objects.iter().position(|o| o.gid == gid) else {
            return Vec::new();
        };
        let o = self.objects.remove(i);
        o.sent_to
            .iter()
            .map(|&to| Out::Guaranteed {
                to,
                obj: 4,
                body: (gid | 0x8000).to_be_bytes().to_vec(),
            })
            .collect()
    }

    /// The mission ended: every aircraft and gunner goes (at the clients that have it; its
    /// owner's own game ends it with the mission); the users stay.
    pub fn end_mission(&mut self) -> Vec<Out> {
        let gone: Vec<(ClientId, u16)> = self
            .objects
            .iter()
            .filter(|o| o.kind != Kind::User)
            .map(|o| (o.owner, o.local))
            .collect();
        let mut out = Vec::new();
        for (c, l) in gone {
            out.extend(self.destroy(c, l, &[]));
        }
        out
    }

    /// Client `c` left: its objects are destroyed and it holds nothing any more.
    pub fn left(&mut self, c: ClientId) -> Vec<Out> {
        let mine: Vec<u16> = self
            .objects
            .iter()
            .filter(|o| o.owner == c)
            .map(|o| o.local)
            .collect();
        let mut out = Vec::new();
        for l in mine {
            out.extend(self.destroy(c, l, &[]));
        }
        for o in &mut self.objects {
            o.sent_to.retain(|&x| x != c);
        }
        out.retain(|m| !matches!(m, Out::Guaranteed { to, .. } if *to == c));
        out
    }

    /// Peer `p` may now take more kinds: sends it the objects it lacks, users first.
    pub fn catch_up(&mut self, p: Peer) -> Vec<Out> {
        let mut out = Vec::new();
        for kind in [Kind::User, Kind::Aircraft, Kind::Gunner] {
            if !p.takes(kind) {
                continue;
            }
            for i in 0..self.objects.len() {
                let o = &self.objects[i];
                if o.kind != kind || o.owner == p.id || o.sent_to.contains(&p.id) {
                    continue;
                }
                self.spawn_out(o, p.id, &mut out);
                self.objects[i].sent_to.push(p.id);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Peer; 3] = [
        Peer {
            id: 1,
            users: true,
            aircraft: true,
        },
        Peer {
            id: 2,
            users: true,
            aircraft: true,
        },
        Peer {
            id: 3,
            users: true,
            aircraft: false,
        },
    ];

    fn obj(o: &Out) -> (ClientId, u16, Vec<u8>) {
        match o {
            Out::Guaranteed { to, obj, body } | Out::Filtered { to, obj, body } => {
                (*to, *obj, body.clone())
            }
        }
    }

    #[test]
    fn message_reference_counts() {
        assert_eq!(aircraft_refs(&[0, 1, 2, 3]), Some(0));
        assert_eq!(aircraft_refs(&[0x80, 1, 2, 3, 0x81, 0x2c]), Some(1));
        assert_eq!(aircraft_refs(&[0x86, 1, 2, 0, 5]), Some(1));
        assert_eq!(aircraft_refs(&[10, 0, 5]), Some(1));
        assert_eq!(aircraft_refs(&[10, 0, 5, 0, 6]), Some(2));
        assert_eq!(aircraft_refs(&[17]), None);
        assert_eq!(user_refs(&[19, 0x81, 0xaf]), Some(1));
        assert_eq!(user_refs(&[7, 0]), None);
    }

    #[test]
    fn spawns_reach_the_others_with_references_translated() {
        let mut r = Relay::new(5000);
        // Client 1's user (id 10), then its aircraft (id 11) referring to the user.
        let u = r.spawn(1, 10, 77, Kind::User, b"u", 0, &ALL);
        assert_eq!(u.len(), 2, "users reach 2 and 3");
        let a = r.spawn(1, 11, 99, Kind::Aircraft, &[7, 0x80, 10], 1, &ALL);
        assert_eq!(a.len(), 1, "aircraft reach only loaded clients");
        let (to, o, body) = obj(&a[0]);
        assert_eq!((to, o), (2, 3));
        // class, our id 5001, data with the user reference as client 2 sees it (5000 | 0x8000).
        assert_eq!(body, [0, 0, 0, 99, 0x13, 0x89, 7, 0x93, 0x88]);
        // Client 3 loads: it gets the aircraft and the owner's messages since.
        r.from_owner(1, 11, &[9]);
        let c = r.catch_up(Peer {
            id: 3,
            users: true,
            aircraft: true,
        });
        assert_eq!(
            c.iter().map(|m| obj(m).1).collect::<Vec<_>>(),
            [3, 5001 | 0x8000]
        );
    }

    #[test]
    fn hits_go_to_the_owner_and_the_others() {
        let mut r = Relay::new(5000);
        r.spawn(1, 11, 99, Kind::Aircraft, &[0, 0], 1, &ALL);
        r.spawn(2, 20, 99, Kind::Aircraft, &[0, 0], 1, &ALL);
        r.catch_up(Peer {
            id: 3,
            users: true,
            aircraft: true,
        });
        // Client 2 hits client 1's aircraft (5000), naming its own aircraft (20 | 0x8000).
        let out = r.to_object(2, 5000, &[0x86, 0x12, 3, 0x80, 20]);
        let got: Vec<_> = out.iter().map(obj).collect();
        assert_eq!(
            got,
            [
                (1, 11, vec![0x86, 0x12, 3, 0x93, 0x89]),
                (3, 5000 | 0x8000, vec![6, 0x12, 3, 0x93, 0x89]),
            ]
        );
    }

    #[test]
    fn a_gunner_taking_a_gun_reaches_the_owner_and_the_others() {
        let mut r = Relay::new(5000);
        r.spawn(1, 11, 99, Kind::Aircraft, &[0, 0], 1, &ALL);
        r.spawn(2, 20, 98, Kind::Gunner, &[0], 1, &ALL);
        r.catch_up(Peer {
            id: 3,
            users: true,
            aircraft: true,
        });
        // Client 2's gunner (20) takes cockpit 1 of client 1's aircraft (5000).
        let out = r.to_object(2, 5000, &[13, 1, 0x80, 20]);
        let got: Vec<_> = out.iter().map(obj).collect();
        assert_eq!(
            got,
            [
                (1, 11, vec![13, 1, 0x93, 0x89]),
                (3, 5000 | 0x8000, vec![13, 1, 0x93, 0x89]),
            ]
        );
    }

    #[test]
    fn a_mission_end_takes_the_aircraft_and_keeps_the_users() {
        let mut r = Relay::new(5000);
        r.spawn(1, 10, 77, Kind::User, b"u", 0, &ALL);
        r.spawn(1, 11, 99, Kind::Aircraft, &[0, 0], 1, &ALL);
        let out = r.end_mission();
        let got: Vec<_> = out.iter().map(obj).collect();
        assert_eq!(got, [(2, 4, vec![0x93, 0x89])]);
        assert_eq!(r.objects.len(), 1);
        assert_eq!(r.objects[0].kind, Kind::User);
    }

    #[test]
    fn leaving_destroys_the_objects_elsewhere() {
        let mut r = Relay::new(5000);
        r.spawn(1, 10, 77, Kind::User, b"u", 0, &ALL);
        let out = r.left(1);
        let got: Vec<_> = out.iter().map(obj).collect();
        assert_eq!(got, [(2, 4, vec![0x93, 0x88]), (3, 4, vec![0x93, 0x88])]);
        assert!(r.objects.is_empty());
    }

    #[test]
    fn user_history_keeps_the_latest_of_each_type() {
        let mut r = Relay::new(5000);
        r.spawn(1, 10, 77, Kind::User, b"u", 0, &ALL);
        r.from_owner(1, 10, &[11, 1]);
        r.from_owner(1, 10, &[11, 2]);
        r.from_owner(1, 10, &[7, 0]);
        assert_eq!(r.objects[0].history, [(vec![11, 2], 0)]);
    }
}

/// The chat object's class (`com.maddox.il2.net.Chat`); its spawn carries no data.
pub const CHAT: &str = "com.maddox.il2.net.Chat";

fn str255(b: &[u8], p: &mut usize) -> Option<String> {
    let n = *b.get(*p)? as usize;
    let s = b.get(*p + 1..*p + 1 + n)?;
    *p += 1 + n;
    Some(String::from_utf8_lossy(s).into_owned())
}

/// A chat message: flags, text, string parameters, and its trailing references (sender first,
/// then reference parameters, then the receivers; none = everyone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMsg {
    pub flags: u8,
    pub text: String,
    pub strings: Vec<String>,
    pub refs: usize,
}

impl ChatMsg {
    pub fn parse(b: &[u8]) -> Option<ChatMsg> {
        let flags = *b.first()?;
        let mut p = 1;
        let text = str255(b, &mut p)?;
        let mut strings = Vec::new();
        let n = match (flags & 14) >> 1 {
            6 => 1,
            7 => 2,
            _ => 0,
        };
        for _ in 0..n {
            strings.push(str255(b, &mut p)?);
        }
        let rest = b.len() - p;
        (rest % 2 == 0 && rest >= 2).then_some(ChatMsg {
            flags,
            text,
            strings,
            refs: rest / 2,
        })
    }

    /// A server notice: translation key `key` with up to two names (`sendLog`), no sender.
    pub fn notice(key: &str, names: &[&str]) -> Vec<u8> {
        let flags = match names.len() {
            0 => 2,
            1 => 12,
            _ => 14,
        };
        let mut b = vec![flags];
        for s in std::iter::once(key).chain(names.iter().copied().take(2)) {
            let s = &s.as_bytes()[..s.len().min(255)];
            b.push(s.len() as u8);
            b.extend_from_slice(s);
        }
        b.extend_from_slice(&[0, 0]);
        b
    }
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    #[test]
    fn chat_references_follow_the_strings() {
        // "hi" from object 0x81af to everyone.
        let m = ChatMsg::parse(&[0, 2, b'h', b'i', 0x81, 0xaf]).unwrap();
        assert_eq!((m.text.as_str(), m.refs), ("hi", 1));
        // A notice with one name and an empty sender.
        let n = ChatMsg::notice("user_joins", &["Tester"]);
        let m = ChatMsg::parse(&n).unwrap();
        assert_eq!(m.flags, 12);
        assert_eq!(m.strings, ["Tester"]);
        assert_eq!(m.refs, 1);
    }
}
