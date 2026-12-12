//! Aircraft striking aircraft and ships (`docs/behavior/damage.md`, "Collisions").
//!
//! The runtime tests mesh against mesh natively. OpenIL2 traces sample points of every
//! visible chunk of an aircraft (its box centre and the box corners pulled 40 % inward) along
//! their motion over the tick, relative to the other body, through that body's collision
//! hulls (chunks without hulls don't count). A crossing is a collision of the aircraft's chunk
//! and, for another aircraft, of the chunk it struck. Two aircraft both on the ground don't
//! collide (OpenIL2's deck park is tighter than the runtime's cells), nor does an aircraft on
//! a deck with the ship.

use crate::hitbox::Target;
use glam::{DQuat, DVec3};
use std::collections::HashMap;

/// A body that can be struck: an aircraft (with probes) or a ship (without).
pub struct Collider<'a> {
    pub target: &'a Target,
    /// Aircraft: the node names, to keep the gear off ships' decks.
    pub names: Option<&'a [String]>,
    /// An aircraft on the ground or a deck: two of these don't strike each other.
    pub grounded: bool,
}

/// Aircraft `id`'s chunk `node` struck body `other`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strike {
    pub id: usize,
    pub node: usize,
    pub other: usize,
}

#[derive(Default)]
pub struct Collisions {
    prev: HashMap<usize, (DVec3, DQuat)>,
}

impl Collisions {
    /// The collisions since the last step; remembers the bodies' poses for the next one.
    pub fn step(&mut self, bodies: &[Collider]) -> Vec<Strike> {
        let mut out: Vec<Strike> = Vec::new();
        for a in bodies {
            let (aid, apos, aori) = (a.target.id, a.target.pos, a.target.ori);
            let Some(names) = a.names else { continue };
            let Some(&(pa, qa)) = self.prev.get(&aid) else {
                continue;
            };
            let probes = a.target.probes();
            for b in bodies {
                let (bid, bpos, bori) = (b.target.id, b.target.pos, b.target.ori);
                if bid == aid
                    || (apos - bpos).length() > a.target.radius + b.target.radius + 30.0
                    || b.target.hulls.is_none()
                {
                    continue;
                }
                // Did the other aircraft already find this pair?
                if out.iter().any(|s| s.id == bid && s.other == aid) {
                    continue;
                }
                let (pb, qb) = self.prev.get(&bid).copied().unwrap_or((bpos, bori));
                let ship = b.names.is_none();
                // Aircraft resting on a deck stay off the ship: OpenIL2's deck is rasterised
                // from the drawn mesh and the hull may stand a little above it.
                if (ship && a.grounded) || (!ship && a.grounded && b.grounded) {
                    continue;
                }
                for &(node, p) in &probes {
                    if ship
                        && names
                            .get(node)
                            .is_some_and(|n| n.to_ascii_lowercase().starts_with("gear"))
                    {
                        continue;
                    }
                    let now = apos + aori * p;
                    // Where it was, carried along with the other body to where that is now.
                    let was = bpos + bori * (qb.inverse() * (pa + qa * p - pb));
                    if let Some(h) = b.target.trace(was, now).iter().find(|h| h.hull.is_some()) {
                        out.push(Strike {
                            id: aid,
                            node,
                            other: bid,
                        });
                        if !ship {
                            out.push(Strike {
                                id: bid,
                                node: h.node,
                                other: aid,
                            });
                        }
                        break;
                    }
                }
            }
        }
        self.prev = bodies
            .iter()
            .map(|b| (b.target.id, (b.target.pos, b.target.ori)))
            .collect();
        out
    }
}

/// `Aircraft.msgCollision`: chunk `name` (whose node sits at `at`, body coordinates) struck
/// something. A crew member's chunk kills that crew member. Any other chunk takes four damage
/// levels, and the blow turns the aircraft: `at × (−v̂·2000/mass)`, with `v̂` its direction
/// of flight in body axes, is added to its rotation rate.
pub fn struck(
    af: &mut crate::airframe::Airframe,
    sim: &mut il2_fm::sim::Sim,
    name: &str,
    at: DVec3,
) {
    if af.invulnerable {
        return;
    }
    if std::env::var_os("IL2_TRACE").is_some() {
        eprintln!("collision: {name} at {:.0?}", sim.pos);
    }
    for crew in ["Pilot", "Head"] {
        if let Some(rest) = name.strip_prefix(crew) {
            if let Some(i) = rest.chars().next().and_then(|c| c.to_digit(10)) {
                sim.hit_crew((i as usize).saturating_sub(1), 100);
            }
            return;
        }
    }
    let v = (sim.ori.inverse() * sim.vel).normalize_or_zero();
    let kick = -v * (2000.0 / sim.mass().max(1.0));
    sim.w += at.cross(kick);
    af.collision(sim, name);
}
