# Network: a dogfight server's duties after the mission

What an original client expects from the server once it has loaded the mission, as
implemented by `openil2 --serve` (`crates/il2-net/src/relay.rs`,
`crates/il2-game/src/net_server.rs`). Verified with two original 4.13.4m clients flying
together on OpenIL2's server, each seeing the other's aircraft.

## Born place and parking spot
The briefing's born place choice is user message `2` (born place, `255` = none). The server
answers on the same user object with message `3`: born place (1), parking spot index (int).
Until a non-negative spot arrives the client refuses to fly ("Home Base location not
allocated").

Born places are the mission's `[BornPlace]` lines: `army radius x y ...`, whole numbers (a bad
or missing number takes its default: army 0, radius 1000, position 0; army is clamped to
0–16, radius to 500–10000). Parking spots are the map's first static file's parking polylines
(after runways and taxiways, `formats/static.md`), each standing for its last point. The server
gives the nearest spot whose point lies within the born place's radius and that no user
(itself included) holds; on a tie the later spot wins. No such spot: `-1`, and the client
keeps waiting.

The server also passes message `2` on to the other clients (see below).

## Objects the clients own
Each client spawns its user (`com.maddox.il2.net.NetUser`) at once and, when it flies, its
aircraft. The aircraft's class id is the fingerprint of its Java class:
`com.maddox.il2.objects.` followed by the second column of the `com/maddox/il2/objects/air.ini`
line (for example `air.A_20C`). The aircraft spawn data ends with one reference: the user
flying it.

Aircraft spawn data, in order: a co-op flag (1); unless it is set, the army (1); fuel as a
fraction of full (float); markings on (1); the network name and the loadout name
(length-prefixed); position, orientation (azimuth, pitch, roll) and velocity (nine floats);
damage levels of the 44 parts (22 bytes, one per pair of parts); the intact
parts (8, long, a bit per part); the propeller and gun pod bits (1); then the weapon states,
one bit per weapon of the loadout (each filled slot of the class's `weaponsRegister` list for
that loadout, in order), set while that weapon has rounds, rounded up to whole bytes and absent
when the loadout has no weapons; then the aircraft's state (engines, tanks, lights and so on),
which a receiver may find cut short. The weapon states must be there: a receiver reads them
before the state, and a spawn without them throws in its handler and the aircraft never
appears (seen with the original client in co-op).

The server keeps a copy of each and spawns it on the other clients under an id of its own:
users on every approved client, aircraft on clients that have loaded the mission (a client
that gets there later receives the ones already flying). A relayed user's host path is the
server's user (one reference). References in relayed data and messages are translated per
receiver: an object the receiver owns goes by its own id (bit 15 clear), everything else by
the server's id with bit 15 set.

A client that leaves, or destroys an object (built-in object 4, body: one reference), has the
object destroyed on the others the same way.

## Messages and their references
Messages don't say how many trailing references they carry; the server must know it from the
type (first byte).

**Aircraft** (bit 7 of the type marks a message to the owner):
| Type | Meaning | References |
|---|---|---|
| 0 | state change: three bytes, then the causing actor if any | 1 if the body is longer than 4 bytes, else 0 |
| 1, 2, 16 | route point, weapon states, new route point | 0 |
| 3, 4, 5, 15 | gun pods on / off, drop tanks, drop stores | 0 |
| 6 | hits: part and kind (1), count (1), shooter | 1 |
| 7, 8 | propeller hit, part cut off: two bytes, actor | 1 |
| 9, 11 | explosion, first update | 0 |
| 10 | killed: killer, then (if present) helper | 1 or 2 (body 5 bytes) |
| 12, 13, 14 | cockpit enter, cockpit auto, cockpit driver | 1 |

The owner's messages go to every client that has the aircraft. Another client's messages to
the aircraft: marked ones go to the owner (hits also, unmarked, to the clients that have the
aircraft other than the sender); unmarked ones go to the other non-owners. Filtered messages
(the position updates, about 60 a second; no references) from the owner go to everyone that
has the aircraft, others' go to the owner.

A client that receives the aircraft late also gets the owner's guaranteed messages since the
spawn.

### Damage
The pilot who shoots works the hit out on their copy of the target and tells the owner; the
owner applies it and tells everyone what came of it.

- **Hits** (6, marked, to the owner): the first byte holds the number of damage levels (1–4)
  in its low four bits and the kind in its high four (0 other, 1 explosion, 2 bullet); the
  second is the part index, then the shooter. The part index (0–43) points into the runtime's
  fixed part list, the same one that names a chunk's part by prefix (`AroneL`, `AroneR`, `CF`,
  `Engine1`–`4`, … `WingROut`, `Flap01`–`04`, `NullPart`; `il2_fm::damage::PART_NAMES`). The
  owner moves that part's `_D` chunk one level on per count, from `Part_D0`, and tears the part
  off when it runs out of levels. Copies show the hit too, but only the owner tears parts off.
- **System damage** (0, marked, to the owner): three bytes and the actor that caused it. The
  first is a command, the other two its values: 1 engine state (engine, state), 2 engine damage
  of a kind (engine, kind), 3 engine explodes, 7 engine dies, 8 soot, 9 tank state (tank,
  state), 10 tank explodes, 11 oil (engine, 0/1), 17 crew health (seat, 0–100, only ever
  rises; above 95 is dead), 21 controls cut (−, which), 22 internal damage (−, kind), 23 cockpit
  glass, 24 guns jammed, 27–29 cylinders, magneto, engine seized. The owner applies them and
  sends the resulting states (1, 9, 11, 17 and others) unmarked, without an actor, to the copies,
  which show smoke and fire from them.
- **Owner news**, unmarked, to the copies: 7 propeller hit (engine, stage, actor), 8 part torn
  off (part index, kind, actor), 9 explosion, 10 dead (the aircraft that did it, and the one that
  helped or the same again). The owner sends 10 only when it knows who did it.

The client whose aircraft died also tells everyone in chat: `gore_kill1` with the killer's and
its own name (`gore_*` keys).


**User**: `2` born place, `10` regiment, `11` skin, `12` pilot, `32` nose art (no references)
and `19` camera base (one reference) are passed on; the latest of each type is replayed to
late joiners. `9` (ping report) is answered with `8` from the server's user to everyone:
ping (int), the user (reference). `43` and `45` (mod requests that need no answer when
nothing is restricted) are taken without reply. Statistics are below.

## Ground objects (`StationaryGeneric`, `PlaneGeneric`, `ArtilleryGeneric`)
The mission's actors (`mission.md`, "Actor ids") are the server's objects; each machine holds
a mirror. Their deaths:
- **A mirror that would die** asks the master instead and stays alive until told:
  stationary objects send a guaranteed `100`, parked aircraft and guns an untimed filtered
  `68`; both carry the killer (one reference, none for no killer). The master ignores the
  other kind of request.
- **The master** kills the object and tells every mirror (guaranteed `68`): stationary
  objects and parked aircraft with the killer only; guns with their death seed (2, short,
  1…30000, which picks the wreck's pose), the first gun's yaw and pitch (4 + 4, floats), the
  killer, then the other guns' yaw and pitch.
- **A machine that joins** gets each object's state (guaranteed `73`): a short, positive when
  dead (statics 1, guns the seed), guns followed by their yaw and pitch pairs. A parked
  aircraft that is hidden also gets `72`.
- **A gun coming back** (dogfight respawn) is announced with `82`; its fire goes out as
  filtered `70` (target, time, gun) and `84` (tracking).
- OpenIL2 shares the deaths of statics and guns both ways, joining or hosting. Its server sends
  the gun angles as 0. It keeps a multiplayer mission's `[NStationary]` objects as ground
  units (destructible) but not the moving columns, whose movement it doesn't replicate, and no
  gun fires (the master's `70`/`84` are not ported). A unit it destroys dies at once instead
  of waiting for the master. Respawns (`82`) are left to each machine's own respawn timer.
  Columns, small ships and trains are shared (below). Test hook:
  `IL2_NET_KILL_GROUND=k,t` destroys the k-th shared object at t s as if we had.
  `IL2_NET_DAMAGE_SHIP=k,t` gives a vital part of the k-th shared object (a big ship) 0.8
  damage at t s.

## Columns (`TankGeneric`, `CarGeneric`)
A column's vehicles move on the master only; each mirror is driven by its messages.
- **Moving** (filtered, timed, from the master): `77` (forward; `109` backward), the target
  position (8 bytes, below), the ground normal's z (one byte; below 0 means "use the
  terrain's normal", and then x and y are left out, otherwise x and y follow, one byte each), and
  the time to get there in ms (unsigned short, at most 65535). The master sends one whenever it
  plans a new leg. The mirror heads for the target to arrive at the message's time plus that
  time, at up to twice the class's top speed (twice the reverse speed for `109`).
- **Stopping**: `83` (filtered, untimed): the mirror stands (and stands anyway when it reaches its
  target without another order).
- **Pose** (in the guaranteed messages): position packed in 8 bytes (x and y × 20 rounded, 24
  bits each, little-endian; z × 10, 16 bits), then yaw, pitch and roll as bytes (degrees ×
  256/360). Tanks add their first gun's yaw and pitch (one byte each, the same scale) and may
  add the other guns' yaw and pitch as floats. Cars stop after the orientation.
- **Death**: as for guns, a mirror asks the master with an untimed filtered `68` (the killer);
  `67` asks for a collision death. The master tells every mirror with a guaranteed `68` (pose,
  then the killer), `65` (absolute death: pose, killer) or `67` (collision: pose only). A
  normal byte is packed as `(v + 1) / 2 × 254` rounded, clamped to 0…254, minus 127.
- **Joining**: guaranteed `73` (alive) or `105` (dead) with the pose.
- OpenIL2 as host sends a `77` for each moving vehicle once a second, aiming 1.5 s ahead along
  its velocity with the terrain's normal, and `83` when it stops; deaths go out with the pose
  (the guns' angles 0). As a client it moves its mirrors to the targets it is sent and treats
  `105` as dead.

## Ships (`ShipGeneric`)
Small ships sail their routes on every machine by the server's clock (milliseconds since the
server started, `NetServerParams.getServerTime`); only their deaths travel.
- **A mirror that would sink** asks the master with an untimed filtered `68` (the killer).
- **The master** sinks it and tells every mirror (guaranteed `68`): the server time of the death
  (8, long), then the killer. The time seeds how the ship rolls and settles (`% 11073`) and how
  far its sinking has got.
- **Joining**: guaranteed `73` with the time of death, −1 for a ship afloat.
- **Dogfight respawn**: guaranteed `82`.
- Gunfire goes out as filtered `70` (gun, time float, target, aim) and `84` (tracking).
- OpenIL2 shares small ships' deaths both ways and sends no gunfire.

## Big ships (`BigshipGeneric`)
A big ship's parts are damaged on the master; mirrors report their hits and show what the
master tells. A short below scales a value v as `v / scale` clamped (to 0…1, or −1…1 when
signed) × 32767.
- **Damage reports** (mirror → master, filtered, untimed, at most every 65–115 ms): `80`, then
  up to 14 entries: part (byte), damage (byte: damage × 128 − 1, clamped 0…127, plus 128 when
  hit from the right), the one who did it (reference). Parts already destroyed, and damage
  under 1/128, are left out; the master adds each entry's `(byte & 127 + 1) / 128` to the part
  and works the part out as for its own hits. A dying ship ignores them.
- **Part states** (master, guaranteed, when they change, at most every 0.65–1.1 s): `83`, then
  outside dogfights the speed the ship is down to (rounded m/s, 0…126; 127 at full speed),
  then the parts' states (0 whole, 1 damaged, 2 destroyed) four to a byte, the first part in
  the lowest two bits. A mirror only raises its parts' states, and only lowers its speed.
- **Settling** (master, guaranteed, when a vital part's damage changes where the ship settles
  to): `100`, then four shorts: depth (scale 1000 m), pitch and roll (90°, signed), and the
  time to get there (1200 s).
- **Death** (master, guaranteed): `68`, the time of death (long, server ms), the killer
  (reference), then eight shorts: the settled depth, pitch and roll as above, the settling's
  length (1200 s), the sinking's depth (1000 m), pitch and roll (90°), and the sinking's length
  after the settling (1200 s). A joiner's copy adds a long: how long ago the settling began
  (ms).
- **Joining**: `73` with −1 (long), then `100` with the settling still to come, or the death,
  then `83`. A joiner reads these only once it has paired the mission's actors, so it keeps
  every actor message till then and reads them with all the kinds known.
- **Speed** (mirror → master, guaranteed): `86` and the speed byte; the master only slows
  down. Carrier deck places: `93` (below).
- **OpenIL2:**
  - As master it sends `83`, `100`, the death once its own sinking is worked out (at the
    latest 2 s after), and the joiner's three messages. OpenIL2 keeps no sinking pitch or
    roll, so those go as 0.
  - As a mirror it applies `83` and `100` and sinks the ship by its own model on `68`.
  - It sends `80` for the part damage its own hits do. It also keeps its own damage, as it
    does for every unit it destroys.
  - Not sent: the gunfire messages (`224` + n), speed reports (`86`). In multiplayer over
    the original protocol only stationary ships exist, because moving columns are left out.

## Trains (`Wagon`)
Each wagon and the locomotive is a mission actor. Trains run their routes on every machine.
- **Death**: a mirror asks with an untimed filtered `68` (the killer); the master tells every
  mirror with a guaranteed `68` (the killer).
- **Joining**: a wagon gets guaranteed `73` with its life (float; dead at 0 or less). The
  locomotive gets `83` (`115` once any wagon is dead) with its life and the train's state:
  head segment (int), distance along it (double), speed (float), milestone distance
  (double), required speed and acceleration (floats).
- Gunfire: filtered `70` and `84`, as for ships.
- OpenIL2 shares wagons' deaths both ways and tells a joiner which are dead (`73` with life 0,
  which a locomotive also takes); it sends no train state, so a joiner's live trains start
  where the mission puts them.

## Houses (`HouseManager`)
The mission's `[Buildings]` are one actor, numbering its houses in line order with plates left
out (from 0). It has no master: whichever machine destroys a house kills it at once and
tells the others.
- **A house destroyed:** guaranteed, the house's number (4, int) and the killer (one
  reference). A message without a killer is ignored. A machine that receives one for a house
  still standing kills it and passes the message on to every channel but the one it came
  from (the server thus relays it).
- **A machine that joins** gets, for each block of 64 houses whose state differs from the
  mission's (a `[Buildings]` line's flag 0 is a house destroyed from the start): the block
  number (2, short) and the 64 houses' alive bits (8, long; house `64·block + k` is bit `k`).
  The two messages are told apart by length (more than 4 bytes plus a reference: a block).
- OpenIL2 shares house deaths both ways; it names its own aircraft as the killer, so it
  sends nothing for a house it destroys while not flying. Messages to the mission's actors
  that arrive before the game has loaded are kept until it has. Test hook:
  `IL2_NET_KILL_HOUSE=n,t` destroys mission house n at t s.

## The map's houses and bridges (`Statics`)
The map's own houses (blocks of its static file, keyed as in a mission's `[House]` section,
`formats/mission.md`) and bridges (in the map's order) travel as user messages:
- **`24`, a house destroyed:** block key (4, int), the house's place in the block (2, short),
  the killer (one reference). The machine that destroys it sends it from its user; whoever
  receives it for a house still standing kills it and passes it on, from the same user, to
  every channel but the one it came from.
- **`25`, a block's state** (from the server's user to a machine that joins, for each block
  that differs from the mission's saved state): key (4, int), then the destruction bytes
  (`Block.getDestruction`: house `i` sets bit `i & 31` of byte `i >> 8`; bits past 7 are lost
  and read back as bit 7).
- **`26`, a bridge part destroyed** (a client asks the server): bridge (2, short), segment
  (2, short), half (1), the killer. **`27`** is the server's word on it, the same fields, to
  everyone (the server destroys its own parts the same way). A half going down takes the
  neighbouring half of the next segment with it, and each is told.
- **`28`, a bridge's state** (to a machine that joins, for each bridge not whole): bridge
  (2, short), then bit `2·segment + half` set for each half down (byte `k / 8`, bit `k % 8`).
- OpenIL2 does all four, joining or hosting. Its server sends block states of 32 bytes and
  bridge states of 64 (the reader takes what it needs), for the houses and bridges destroyed
  since the mission began. Test hook: `IL2_NET_KILL_MAP=t` destroys a map house and a bridge
  half at t s.

## Statistics (`NetUser`, `NetUserStat`)
A record (big-endian): eight ints (missions, sorties, take-offs, landings, ditchings,
bail-outs, deaths, captures), nine floats (flying times: total, single, multiplayer, gunner,
night, instruments, cross-country; then rating and score), ten ints of enemy kills and ten of
friendly kills by score-item kind, seven ints (bullets fired, hit, hit in the air; rockets
fired, hit; bombs dropped, hit) and a byte, the player's state: 177 bytes. On servers with
`showTeamScore` (not co-op) one int per army follows (the team scores); OpenIL2's server
leaves the flag off.
- **A client reports** from its user object to the server: `5` with a sortie's numbers
  when it ends, `7` with the running numbers since the last `5` every 20 s (only when they
  changed).
- **The server keeps** two records per user: after sorties (`stat`) and running (`curstat`).
  In a dogfight `5` adds to `stat` (and the score to the user's army's team score) and sets
  `curstat` to it; `7` sets `curstat` to `stat` plus the report. In co-op the report replaces
  them instead.
- **Everyone is told** from the server's user: `4` (after `5`) or `6` (after `7`), the record,
  then the user (one reference). The server's own pilot's numbers go out the same way.
- **A new user** gets its own empty record (`4`, its user referenced) when it arrives.
- OpenIL2 joined sends `7` with its score (kills less friends) every 20 s and no `5`;
  hosting, it tells everyone its own the same way. The `onlineRating` table shows the scores.


## Chat
The server owns a chat object (`com.maddox.il2.net.Chat`, spawned with the other server
objects; no spawn data). A chat message (guaranteed, to or from that object) is: flags (1),
text (length-prefixed string), then, by `(flags & 14) >> 1`: `6` one more string, `7` two more
strings; then the references: the sender (`0` for the server), reference parameters (`2`: one,
`3`: two), and the receivers (none: everyone). Since the strings come first, the reference
count is the rest of the body divided by two.

Clients send to the server's object; the server shows the message and passes it on to every
other client. Messages with a key are translated from `i18n/netmessages.properties`, whose
lines are `key text` with `{0}`, `{1}` for the parameters (`''` is a quote): for (flags&14)>>1
of 2 or 3, the parameters are the users named by the references after the sender's; for 6 or
7, the strings. Notices from the server itself have no sender and carry a translation key:
flags `2` (key only), `12` (key and a name), `14` (key and two names). The server sends
`user_joins` (name) when a client's user arrives and `user_leaves` when it goes. Kill and
crash lines (`gore_*`) are sent by the client whose aircraft died, as ordinary chat.
