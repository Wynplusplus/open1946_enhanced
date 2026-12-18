# Multiplayer (OpenIL2's own protocol)

The original's network game (and its `.ntrk` tracks) use the runtime's own replication protocol,
which OpenIL2 doesn't speak yet. OpenIL2 has its own: a host and clients over UDP, each machine
flying its own aircraft.

```sh
openil2 --host 27015 --name Anna --aircraft air.BF_109G6 --map maps/Slovakia/load.ini --at 214500,86500 --agl 1000
openil2 --join 192.168.1.10:27015 --name Ben --aircraft air.LAGG_3SERIES4
```

The host's options (map or mission, position, time; not its aircraft) are sent to each joining
pilot. That pilot starts 1.5 km from the host's start in a direction set by its number. Dogfight
missions hosted on this protocol fly without their AI aircraft and ground columns: each machine
would fly its own copy. Other missions are co-op (below).

A host on this protocol answers the original's out-of-band questions (`handshake.md`): a
`connect` is refused with the reason `openil2 own protocol`, upon which an OpenIL2 pilot joining
with `--original` (as the menu's Join does) joins this way instead; `rinfo` is answered with the
host's callsign as the server name, the co-op flag when hosting co-op, and the pilot count.

## Co-op

A host on this protocol with a mission that is not a dogfight (`--host <port> --mission <m>`, and
`--coop-wing <flight>` for co-op missions, which name no player flight; without it the mission's
player flight, else its first wing) hosts co-op: the mission's AI aircraft fly on the host only,
and joining pilots take the places of the host's flight.

- The places other than the host's are free at the start, in order. A joining pilot is given the
  first free one in its welcome's options (`--coop-slot k --coop-host-slot h`, besides the host's
  own options, `--coop-wing` included) and flies the flight's aircraft from that place's start
  (the place's start as the mission sets its AI up: in the takeoff queue, or in the air in
  formation). A pilot leaving frees its place; its aircraft is taken away. With no place free, a
  pilot joins as in a dogfight.
- The host flies the place's aircraft no more: it is that pilot's, seen by the host's AI where
  the pilot's states put it (attacked, escorted, led), and not drawn or hit as an AI aircraft (the
  pilot's own aircraft is).
- A client sets the mission's AI up as the host does (the host's place left out, so that the
  aircraft are numbered alike) and does not fly it: each aircraft takes the host's states (as the
  remote pilots' are shown: 0.1 s behind, interpolated), its fixed guns fire while the host's
  fire, for show. Aircraft the host stops listing are gone. Its own place is left out; ground
  units are set up for show without their guns.
- Pilots' aircraft wear their flight's markings and their place's number (`world::markings`);
  co-op pilots announce the flight's aircraft and side whatever they joined with.

| type | contents | direction |
|---|---|---|
| 9 co-op states | count (u16), then per aircraft: state (id = 1 + AI index), triggers held (u8) | host → all, at the Network speed |
| 10 AI damage | AI id (u32), chunk, levels | client → host |
| 11 credit | AI index (u32), score type (u32), points (f64), friendly points (f64), enemy (u8), killer (u8: 1 the receiver), assister (u8: 0 none, 1 the receiver, 2 someone else), victim branch | host → that client, twice |
| 12 ground unit lost | column (u16), unit (u16) | a client's kill → host; host → all, twice |

The pilot message (3) gains, in co-op, the flight's name and the pilot's place (u8) after the
army; readers that do not know them ignore the rest.

Damage: the host's AI hitting a pilot works as any shooter's hit on a remote aircraft (worked out
by the host, sent to the owner). A client's rounds hitting an AI aircraft damage its copy, and the
chunks and levels are sent to the host, which applies them to its aircraft (OpenIL2's own rule;
system damage such as engines and crew follows from the host's own model only).

Kills: the host keeps who damaged each AI aircraft last and before (`hit_by`), a client counting
from its AI damage messages (as pilot number + 2 000 000). When one goes down the host credits
its own player as usual (a client counting as someone else, so a shared kill is halved) and sends
each client with a part a credit, which it scores as its own kill or share (each aircraft once).
A client's AI copies follow the host and score nothing themselves. Ground units: each client's
weapons destroy units of its own copy and score them there; it tells the host, which destroys its
unit (counted as that client's) and tells everyone of every unit lost, so that all copies agree.
Not done: the original's co-op lobby (`GUINetServerCBrief`), and co-op over the original's
protocol.

Messages (first byte the type, then fields as in the track format, `docs/formats/track.md`):

| type | contents | direction |
|---|---|---|
| 1 hello | name, aircraft class, army | client → host, repeated until answered |
| 2 welcome | pilot number, flight options | host → client |
| 3 pilot | number, name, class, army | host → all (the host's own aircraft included) |
| 4 state | aircraft state, 20 times a second | each → host → others |
| 5 damage | target pilot, chunk, levels | shooter → host → all |
| 6 rounds | shooter, rounds fired | each → host → others |
| 7 bye | pilot number | leaving pilot → host → others |
| 8 chat | pilot number, text | each → host → others |

- Remote aircraft are shown 0.1 s behind real time, interpolated between the states around then.
- The shooter decides hits: rounds that hit a remote aircraft's chunks work out the damage
  levels locally (generic chunk damage, `damage.md`) and send them. The owner applies them to its
  aircraft, others to their copies.
- Other pilots' rounds are shown but do no damage where they arrive.
