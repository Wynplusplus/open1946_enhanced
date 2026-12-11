# Network: sending the mission

Verified against the original 4.13.4m client under Wine: it downloads a mission from OpenIL2's
listener, loads it, and shows the dogfight briefing screen (map, Fly, Arming); on a second join
it recognises its cached copy by the fingerprint and skips the download.

## Trigger
When a client's user object sends "connect ready" (`1`, `objects.md`), the server spawns its
mission object to that channel: class `com.maddox.il2.game.Mission`, no spawn data.
All messages below are guaranteed messages of the mission object; the first body byte is the
command. The server sends from its object (id with bit 15), the client to it (id without).

## Exchange
1. Client → `0`.
2. Server → `0`, mission name (length-prefixed; path under `Missions/`, `/` separators),
   fingerprint (8, long).
3. The client looks for `Missions/<name>`, then for its cache `Missions/Net/cache/<fingerprint>.mis`
   (fingerprint in decimal). If one exists and its fingerprint equals the server's it answers
   `3`, otherwise `1`.
4. On `1` the server streams the file: messages `1` followed by records, then a message `2`
   alone. The client saves the file to its cache and answers `3`.
5. On `3` the server sends the actor list: messages `3` followed by up to 64 ids (2 bytes each),
   then `4`.
6. The client loads the mission and answers `4`.
7. On `4`, if the mission is running, the server sends `10` (begin), `11` with the time of day
   (4, float, hours) and, once every other object it owns has been replicated to the channel,
   `12` (start). Otherwise it sends `5` and the begin follows when the mission starts.
   (Before that the original also replicates the state of bridges and houses on dogfight
   servers.)

Other commands: `13` server time (8, long; only to track recordings), `20` mission end.

## Records
A record is either `-1` (4, int) and a section name (length-prefixed), starting a section, or
the section's index (4, int, counted from 0 in the order sent), a key and a value (both
length-prefixed). The original starts a new message when the current one has reached 128
bytes before a section, or when a line would bring it to 250 bytes. Sections whose name
starts with `$$$` are not sent.

## The mission file and its fingerprint
The file is read like any of the runtime's section files: each line is trimmed; tabs count as
spaces; a comment starts at `#`, `;` or `//`; `[name]` starts a section; any other line is a key
(the first word) and a value (the rest, leading blanks removed). Lines before the first section
are ignored.

The fingerprint is the runtime's 64-bit string fingerprint (`Finger.incLong`, two 32-bit
table-driven rolling hashes, each character fed as its low byte, then its high byte; the two
tables are read from the install) folded over, for each section not starting with `$$$`: its
name, then all its keys, then all its values, skipping empty strings.

## Actor ids
The client creates the mission's actors in load order (wings, chiefs and their units,
stationary objects, the buildings manager, …) and takes one id from the list for each; `0`
means "create it locally, not networked", but chief units given `0` are destroyed. The list
must have exactly one entry per actor: leftover entries break the later born-place setup. The
test listener therefore only sends missions without actor sections so far.
