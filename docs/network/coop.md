# Co-op over the original protocol

How the runtime plays a cooperative mission between a server and its clients (`NetServerParams`,
`NetUser`, `GUINetAircraft`, `NetAircraft`). Everything not named here (the handshake, the
mission download, the relay, aircraft updates and news) is as in a dogfight (`handshake.md`,
`mission.md`, `objects.md`, `relay.md`).

## The mode
The server parameters' flags (`objects.md`) carry the mode in bits 0–2: 0 dogfight, 1 co-op,
2 single. A client of a co-op server loads the mission as soon as it has it, as in a dogfight,
but the game stays paused: the mission starts for everyone at once, after the lobby below.

## The mission's aircraft
In co-op every wing that starts with the mission (`StartTime` 0) is built on every machine, so
the actor list (`mission.md`, "Actor ids") names one network object per aircraft of those
wings. The server's copies are masters; a client's are mirrors, which take the server's
filtered updates (the aircraft update layout of `relay.md`) and its news like any aircraft.
An aircraft is named after its wing and its number in it (`r0100` + `0` = `r01000`).

## Places
The lobby lists places, which every machine numbers alike (`GUINetAircraft.fillListItems`):
the wings of army 1, then those of army 2, each in `[Wing]` order, taking a wing when:
- it has a section of its own and a name of at least three characters, and its regiment (the
  name without its last two digits) is of that army;
- its `Class` exists, its `StartTime` is 0 or less, and it is not `OnlyAI 1`;
- its class names cockpits (`cockpitClass`).

For each aircraft of the wing (`Planes`, 1–4), each cockpit in the class's order is a place
when it is the first (the pilot's) or not a `CockpitPilot`, with one exception: a gunner's
cockpit whose crew place (`astatePilotIndx`, below the flight model's `Crew`) is the same as
the cockpit's before it is left out (a bombardier who also mans that gun). The places are
numbered from 0 in that order.

The server's own pilot has a place like the others: by default the mission's `player` wing and
`playerNum`, when listed.

## The lobby (messages of the users)
- **`13`, a place asked for** (a client to its own user on the server): the place (1 byte,
  255 for none). Every client asks for none when the mission has loaded.
- **`14`, a place given** (from the server's user to every client): the place (255 for none:
  asked for one that is taken, or none), then the user it is for (reference). The server gives
  the place if no user (itself included) has it, and none otherwise. A user's place sets its
  army to the place's regiment's. Any change takes back the user's "ready".
- **`15`, ready** (a client to its own user on the server): the client pressed Fly. **`16`**
  is the server's word on it to every client: the user (reference).

When the client presses Fly with a pilot's place it first creates its aircraft from the
mission's: `spawn <class> PLAYER NAME net<wing><number> WEAPONS <loadout> FUEL <percent>`
(the mission's loadout and fuel with `WEAPONSCONSTANT 1`, else its arming choices). The mission's
aircraft of that name is hidden (renamed with a leading blank, colliding with nothing) and the
new one, the client's own, is replicated: a spawn whose first byte is 1 (no army byte; `relay.md`,
"Aircraft spawn data"), its name without `net`. Each machine that receives it hides its
own copy of that aircraft in the same way and the remote pilot's takes its place in the wing (the
server's AI then treats it as the wing's member it replaces). A gunner's place makes a
`NetGunner` instead (not done by OpenIL2).

The server takes no new connections once its own pilot presses Fly (`connect disabled`).

## The start (messages of the server parameters)
The server's pilot presses Fly when every client is ready (in OpenIL2: on its own key, or at a
set time). Then:
1. **`1`** (server → all, guaranteed): a sync stamp (1 byte). Each client goes into the game
   (still paused) and answers **`2`** (client → server): its user (reference). The server waits
   up to 32 s for every user's answer.
2. With all answered the server adds 1 to the stamp, sets the start 4 s ahead, and sends
   **`3`** (server → all, filtered, every update): the stamp, and the milliseconds left to the
   start (int). A client takes the time (its start = now + that) and, when the stamp is new to
   it, answers **`4`**: the stamp, its user (reference); with the same stamp it only moves its
   start earlier if the new time is earlier.
3. When half the time to the start passes before every user has answered for the current stamp,
   the server adds 1 to the stamp and doubles the time (4, 8, 16, 32 s); past 32 s it drops the
   users still missing and starts.
4. With every user's `4` for the current stamp, the server sends **`5`** (guaranteed) and every
   machine starts the mission at its start time: the aircraft of the places nobody took are
   shown again, the copies hidden for pilots are destroyed, and the game is unpaused.

During the mission the server's AI flies every aircraft but the pilots'; the clients see them
through the updates. The server's `18` (from each user, a byte: 1 won) ends the mission for a
side; with no clients the server starts at once.

## Damage to the mission's aircraft
The mission's aircraft are the server's like a dogfight pilot's aircraft is its owner's
(`relay.md`): a client's hits on one go to its actor id, unflagged, as messages to the owner
(`6` with bit 7: count and kind, the part, the shooter); the server's AI aircraft report what
comes of them, parts torn off (`8`) and death (`10`, the killer twice), from their actor ids to
everyone.

## OpenIL2
`openil2 --host <port> --original --mission <co-op mission>` hosts this way (without
`--original` co-op uses OpenIL2's own protocol, `behavior/multiplayer.md`). The game starts
paused with the lobby on screen: each pilot, its place and whether it is ready. Enter starts
(or `--coop-start <s>`, seconds after the first client is ready). The server's own place is
`--coop-wing`/`--coop-slot` or the mission's player. The AI aircraft go out as updates from
their actor ids ten times a second, with their torn parts and deaths; clients' hits on them
damage the host's AI. The host's columns move and its guns fire as in single play; clients see
the columns where the mission puts them, and an OpenIL2 client shows the host's AI as it is
told. Test hook: `IL2_COOP_HIT=n,t` (a client) tears the left wing off the host's AI aircraft n
at t s.
Tested with the original 4.13 client joining an OpenIL2 host: it lists the same places, takes
one, flies, starts in step with the host and sees the host's aircraft and AI (taking off, then
flying the mission). The original's event log entries (user message 31) are written to the
network log.
`openil2 --join <host:port> --original` with a co-op server asks for the place
`--coop-wing`/`--coop-slot` (else the first free pilot's place), creates its aircraft, says it
is ready and starts with the server.
