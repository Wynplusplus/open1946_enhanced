# Multiplayer (OpenIL2's own protocol)

The original's network game (and its `.ntrk` tracks) use the runtime's own replication protocol,
which OpenIL2 doesn't speak yet. OpenIL2 has its own: a host and clients over UDP, each machine
flying its own aircraft.

```sh
openil2 --host 27015 --name Anna --aircraft air.BF_109G6 --map maps/Slovakia/load.ini --at 214500,86500 --agl 1000
openil2 --join 192.168.1.10:27015 --name Ben --aircraft air.LAGG_3SERIES4
```

The host's options (map or mission, position, time; not its aircraft) are sent to each joining
pilot. That pilot starts 1.5 km from the host's start in a direction set by its number, with its own
loadout and fuel. Dogfight
missions hosted on this protocol fly without their AI aircraft and ground columns: each machine
would fly its own copy. Other missions are co-op (below).

A host on this protocol answers the original's out-of-band questions (`handshake.md`): a
`connect` is refused with the reason `openil2 own protocol`, upon which an OpenIL2 pilot joining
with `--original` (as the menu's Join does) joins this way instead; `rinfo` is answered with the
host's callsign as the server name, the co-op flag when hosting co-op, and the pilot count.

## Co-op
With `--original`, co-op missions are hosted and joined over the original protocol instead,
with the original's lobby and synchronized start (`network/coop.md`); the rest of this section
is OpenIL2's own protocol.

A host on this protocol with a mission that is not a dogfight (`--host <port> --mission <m>`, and
`--coop-wing <flight>` for co-op missions, which name no player flight; without it the mission's
player flight, else its first wing) hosts co-op: the mission's AI aircraft fly on the host only,
and joining pilots take places in its flights.

- The places (as the original's `GUINetAircraft` lists them): the red flights, then the blue, in
  the mission's order, each aircraft of the flights that start at once (no `StartTime` above 0),
  are not `OnlyAI` and have a cockpit. The host's own place is among them, taken.
- A joining pilot may name a place in its hello (flight and number, as the lobby below chose
  it). It is given that place when free, else the first free place of the host's flight; its
  welcome's options carry it (`--coop-wing w --coop-slot k`, replacing the host's own
  `--coop-wing`, and the host's place, `--coop-host-wing hw --coop-host-slot h`). It flies the
  place's aircraft, on its side, from that place's start (as the mission sets its AI up: in the
  takeoff queue, or in the air in formation). A pilot leaving frees its place; its aircraft is
  taken away. With no place free, a pilot joins as in a dogfight.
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
| 13 lobby question | (nothing) | anyone → host, no hello needed |
| 14 lobby | count (u16), then per place: flight, number (u8), aircraft class, army (u8), pilot's name (empty when free); then the mission as the host's `--mission` names it (OpenIL2's addition; may be missing) | host → the asker |

The hello (1) gains, after the army, the place asked for: the flight's name and the number (u8);
an empty name or none asks for no place.

### Lobby

The menu's Join first asks the server for its lobby (13, each second). An OpenIL2 co-op host
answers within 1.2 s and the server's briefing opens; any other server (the original's, an OpenIL2
dogfight) does not, and the pilot joins as before.

Any other server's mission is fetched over the original protocol, as the original's client
gets it on connecting: the menu joins on a thread, takes the mission and leaves at once (the
server sees the pilot join and leave). A dogfight (born places) then opens its briefing
(`GUINetClientDBrief`): the briefing screen with the born places drawn on the map (`born` in
the side's colour, `Army.color`; the one picked marked with `player`), a click on one of a side
picking it (within √2 × half the icon) and the text turning to its side's part (the sides'
names `None`, `Red`, `Blue`, `Green`, `Gold`, `Purple`, `Aqua`, `Maroon`, `Navy`, `Emerald`,
`Olive`, `Magenta`, `Teal`, `Orange`, `Turquoise`, `Brown`, `Salad`). The description is the
install's own for the mission's name, if it has it. Buttons: Disconnect, Difficulty (dark),
Fly and Arming (680,633; lamp at 768,689). Arming, or Fly before an aircraft is chosen, opens
arming state 2 for the born place picked (`arming.md`); without one picked, "select a home base".
Fly then joins with `--born <n> --aircraft <class>` and the pilot's loadout and fuel. A mission
without born places joins straight away as before.

The server's briefing (`GUINetClientCBrief`) is the briefing screen (menus.md) of the mission the
lobby names, found as given or, from another machine, from its `Missions/` part on under our own
install (without it, the lobby opens straight away). Its text is the side's part of the mission's
description (docs/behavior/menus.md: `<ARMY …>` blocks) for the side of the place picked, the
part for none (`<ARMY NONE>`, "choose your plane…") before one is. Its buttons: Disconnect (5,633,
160 wide; back to Join), Difficulty (the server's settings in the original; OpenIL2's lobby does not
carry them, so its lamp is dark), Fly (flies the place picked, or opens the lobby without one) and
Aircraft (680,633, 176 wide; lamp at 768,689), which opens the lobby.

The lobby screen is the original's `GUINetAircraft` layout: on the 1024×768 grid a table at
32,32 (960×560) with the columns N, Squadron, Plane, Number, Position, Player (widths 1:4:4:4:4:4;
N counts per side, in red for army 1 and blue for the others; the squadron is its `i18n/regShort`
name, the plane its `i18n/plane` name; the number is the aircraft's paint scheme's
`typedName(class, regiment, squadron, flight, place)`, run from the install as the markings are
(`markings.md`: "Black 10 + ", "07*"), else 4 × flight + place + 1; Position is Pilot), a
separator at 32,624, and lamps Brief (85,689), Fly (512,689) and Arming (768,689) with their
labels above. A click picks a free place; Fly (lit once one is picked) joins asking for it; Brief
or Esc returns to the server's briefing. Arming opens the arming screen for the picked place (`arming.md`, state 3).
The host's own briefing (`GUINetServerCBrief`), opened by Create for co-op, is the same screen with
Main Menu (15,633, 140 wide; back to Create) in place of Disconnect, its own Difficulty lit, and
Aircraft opening the lobby. Its lobby lists the mission's places as the host will (all free until it
flies). Fly with a place picked starts the server in it (`--coop-wing <flight> --coop-num
<place>`); the original's server runs while the host is in its briefing, so pilots can take places
before it flies, where OpenIL2's starts with the host's flight.
Not done in this protocol: the original's other crew positions (gunners) as lobby places. A
pilot can man its own aircraft's guns (`cockpit.md`, "Crew stations"), but a guest cannot take a
gunner's seat in another pilot's aircraft; over the original's protocol it can
(`network/coop.md`, "Gunners").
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
Co-op over the original's protocol is described in `network/coop.md`.

Bombs and rockets (18) fly on every machine from where they left the rack, without their fuze
type, and explode there as gun rounds from others hit: with their full effect, scored only by the
pilot who released them.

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
| 15 statistics | pilot number, score (f64), ping in ms (u16) | each → host → others, every 2 s |
| 16 ping | the sender's clock (f64) | client → host |
| 17 pong | the ping as received | host → that client |
| 18 ordnance | pilot number, count (u16), then per bomb or rocket as it left its rack: the rack's weapon class, position, velocity, nose direction, fuze delay and life in s (f32), jettisoned (u8) | each → host → others |

- Remote aircraft are shown 0.1 s behind real time, interpolated between the states around then.
- The shooter decides hits: rounds that hit a remote aircraft's chunks work out the damage
  levels locally (generic chunk damage, `damage.md`) and send them. The owner applies them to its
  aircraft, others to their copies.
- Other pilots' rounds are shown but do no damage where they arrive.

### In-flight statistics (`HUD.renderNetStat`)
- **Showing them:** `onlineRating` (S, as in the original) shows them while held, in a network
  game only; elsewhere S keeps OpenIL2's gunner seats. `onlineRatingPage` (unbound) turns the
  page, back to the first past the last.
- **Rows:** one per pilot, the host first, then by pilot number. Each row has:
  - the number;
  - the ping in brackets, in white;
  - the name and the score; co-op leaves the score out;
  - `(army)Army`, the aircraft's name and its type from `i18n/plane`.
  The row is in the army's colour.
- **Layout:**
  - The rows start at 740/768 of the screen height from the bottom, so near the top, and go
    down a line each.
  - Columns are as wide as their widest text, 16/1024 of the width apart. The numbers start
    at 40/1024.
  - A page holds as many rows as fit in 740/768 of the height less two lines.
- **Team scores:** a dogfight shows "Team Score:" (`netStat.TeamScore`) at 800/1024, then
  each army's total.
  - The original's server sums them; OpenIL2 adds the pilots' scores.
- **What a pilot's score is:** its kills' points less its friends'.
- **Pings:** each client times a ping to the host. The host's own ping is 0.
- **Sides:** in a game without a mission (`--map`), each pilot flies the side it asked for
  (`--army`). The host announces its own.

