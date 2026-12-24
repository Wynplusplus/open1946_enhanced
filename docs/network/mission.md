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
The client creates the mission's actors in load order and takes one id from the list for each.
The list must have exactly one entry per actor: leftover entries break the later born-place
setup, missing ones end the load with an index error. The order:

1. **The map** (only its first `[static]` file is loaded): one entry per bridge record, then one
   per land airfield. Runway ends (`com.maddox.il2.objects.air.Runaway` objects) are grouped into
   airfields in file order: an end joins the first airfield that has an end lying 800–2500 m
   behind it, within 15 m of its centre line, and facing the opposite way (direction cosine below
   −0.9); otherwise it starts a new one. Airfields whose first end stands on water (the map's 50 m water
   mask, `formats/map.md` "Water mask", not the land types) are seaplane bases and take no entry. Only versions newer than 102 list bridges and airfields (the shipped
   tracks predate that). Given `0`, both are still built, but without a network object; a land
   airfield then fails on every update (its lights logic expects one), so name one for each.
2. **Wings** that start with the mission (`StartTime` 0): one entry per aircraft. With `0` the
   client builds the aircraft and destroys it at once (it has no network object).
3. **Chief units**: for each `[Chiefs]` line whose type is in `chief.ini`, one entry per unit the
   type lists. A unit given `0` is destroyed.
4. **The buildings manager**: one entry if `[Buildings]` has any line.
5. **`[NStationary]`**, then **`[Stationary]`**: one entry per line (lines whose class doesn't
   exist, or whose name is taken, or whose skill or slowfire is out of range take none). With `0`
   the object is not created at all.
6. **`[Rocket]`**: one entry per line with at least seven fields; `0` skips it.
7. **`[StaticCamera]`**: one entry per line.

A server therefore names a network object for every entry. The client makes mirrors of those
objects with the given ids; no spawn message is needed.

Checked against the 34 shipped tracks that carry a mission (`Mission` message 3, recorded by
original servers): leaving out bridges, airfields and the view points (which those older
versions did not list either) the counts agree for 30; the others differ by a few column units
(the tracks were made with older `chief.ini` contents).
