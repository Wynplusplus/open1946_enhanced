# Network: objects, spawns and opening a channel

Verified against the original 4.13.4m client under Wine (`original-server.md`): the steps
below up to "Approved" and the client's user spawn were observed with OpenIL2's listener.

## Objects and references
Every replicated object has a local id. Ids 1–254 are built-in objects every peer has
(`channel.md`); ids 255–32766 are allocated by the owner. On a channel:
- a message from an object the sender owns uses its id with bit 15 set;
- a message to a mirror the sender received from the other side uses the id the other side gave
  it (bit 15 clear).

A message body may end with object references, 2 bytes each in the same numbering, written
in reverse order (the last reference added comes first) and read from the end of the body.
Reference `0` means "none".

## Spawn
A spawn creates the receiver's mirror of an object. It is a guaranteed message from object 3:
| Field | Size |
|---|---|
| class id | 4 (int) |
| sender's object id | 2 (bit 15 clear) |
| class-specific data | rest |

The class id is the runtime's string fingerprint (`Finger.Int`, the same hash as in
`formats/ntrk.md`) of the full Java class name, for example `com.maddox.il2.net.NetUser`.
For objects owned by a helper class that has its own spawn handler, the helper's class name is
used instead.

## The control object
Each network has one control object (`com.maddox.rts.NetControl`), owned by the server.
Its messages (guaranteed) are: command (1), channel number (4, int; −1 = "this channel"), an
optional length-prefixed string, and one object reference (the user it is about; 0 = none).
Commands: `0` new client, `1` ask (approved), `2` nak (refused, the string is the reason),
`3` request (the server asks a question, for example the password challenge), `4` answer.

## Opening a channel (server side)
1. The client sends channel control "request creating" with flags `7` and control byte `0`
   (`channel.md`).
2. The server spawns its control object to the client (no class data).
3. The client's mirror checks in: command `0`, channel −1, no string, reference 0.
4. A server without a password approves at once: command `1`, channel −1, reference 0, sent
   from its control object. A protected server (flag `128` in its parameters) instead sends a
   request (`3`, channel −1, text `SP <key>`, reference 0) with a fresh number as the key. The
   client answers (`4`, channel −1, `SP <n>`, reference 0), where `n` is the runtime's 64-bit
   fingerprint (`mission.md`) started from 0 over the key's decimal text and continued over
   the password, written as a signed decimal. A right answer is approved; a wrong one gets a
   new request with a new key, and the third wrong one a nak "bad password". The original
   client shows a password box when the request arrives. Verified both ways: the original
   client gets into OpenIL2's protected server with the right password, and OpenIL2's client
   is refused with a wrong one.
5. Both sides now replicate their objects to each other. The client first spawns its user
   object (`com.maddox.il2.net.NetUser`), data: name (length-prefixed string), birth place
   (1, 255 = none), seat (1, 255 = none), first channel id (2), track writer (1, 0/1).
   The observed spawn from a client called "Tester": `06 "Tester" ff ff 0000 00`.
6. The server replicates its own objects; a minimal server sends two spawns, in this order:
   - its user object (`NetUser`, same layout as above; a dedicated server's user has no birth
     place or seat);
   - the server parameters (`com.maddox.il2.net.NetServerParams`), see below. It refers to the
     server's user, so that must be spawned first.
7. With the server parameters in place the client's channel is complete: the original client
   shows its lobby ("Client", "Stand by: Mission Loading"). Its user object then sends
   (guaranteed, to the server):
   - `1` connect ready, once. The server then sends the current mission to the channel
     (`mission.md`);
   - `9` ping report, every 10 s, optionally with the ping (4, int) the client measured to a
     further host. The server adds the channel ping and announces it to everyone from its own
     user object as `8`: ping (4, int) and a reference to the user.

Verified: the original client reaches its lobby with exactly these steps.

## Server parameters spawn data
In order: flags (4, int), difficulty (8, long), max users (1), server name (length-prefixed),
chat log detail (1), far and near maximum lag (4 + 4, float, seconds), cheater warning delay
(4, float), cheater warning count (4, int), nine booleans (statistics disabled; show pilot
number, ping, name, score, army, aircraft designation, aircraft type; filter user names), refly
delay after a death (4, int), maximum deaths (4, int, −1 = no limit), refly delay multiplier (4,
float), refly disabled, Morse as text, show team score, cumulative team score, custom sounds
allowed (five booleans), event log for clients (4, int, −1 = off; may be missing), then the
reference to the server's user. Booleans are one byte, 0 or 1; floats are IEEE big-endian.
(Track recordings of coop games carry an extra 8-byte time offset before the event log field.)

Flags: bits 0–2 mode (0 dogfight, 1 coop, 2 single), 8 dedicated, 16/32/48 lobby type
(BBGC, GameSpy, USGS), 128 password protected, 4096 show speed bar (set by default), 8192
extra occlusion. The original's defaults: chat log detail 3, lags 10 and 2 s, cheater warning
10 s / 3, all "show" flags on except team score, refly delay 0, no death limit, difficulty from
`[NET] difficulty` (default 193791).

## File requests
Every machine has a file transport object with the fixed id 6 (`NetFileTransport`), and file
servers with fixed ids: 254 mission descriptions (`missions/`, then `missions/Net/Cache`), 253
regiment emblems, 252 skins, 251 pilot faces, 249 nose art. Messages to the transport name it
by that id, without bit 15, both ways.
- **The words:** each message starts with a word (4 bytes): the type in the top four bits and
  a request id below. Bit 0 of the id is set on the requester's messages, clear on the
  owner's.
- **The requester's messages:**
  - `1` begins a request: a byte, the file name's length (2), then two references: the
    object the file is for, and the file server.
  - `2` carries the name, in parts: UTF-16 characters, low byte first.
  - Then `0` data (a fingerprint exchange), or `3` to cancel.
- **The owner's answers:** `0`/`1` data, `2` success, `3` owner gone, `4` not found, `5`
  read error.
- **Use:** a client asks the server's user for the mission's description files
  (`<mission>.properties` and `<mission>_<language>.properties`) as it loads a mission,
  even when it has them, to compare fingerprints.
- **OpenIL2's server** answers each named request "not found" (the word `4 << 28 | id`, bit 0
  clear). The client then loads with the descriptions it has.
- **Timing:** under Wine with software rendering the original client takes about six minutes
  to load a mission.

