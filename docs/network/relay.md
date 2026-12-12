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

**User**: `2` born place, `10` regiment, `11` skin, `12` pilot, `32` nose art (no references)
and `19` camera base (one reference) are passed on; the latest of each type is replayed to
late joiners. `9` (ping report) is answered with `8` from the server's user to everyone:
ping (int), the user (reference). `7` (statistics, every 20 s), `43` and `45` (mod requests
that need no answer when nothing is restricted) are taken without reply.

## Chat
The server owns a chat object (`com.maddox.il2.net.Chat`, spawned with the other server
objects; no spawn data). A chat message (guaranteed, to or from that object) is: flags (1),
text (length-prefixed string), then, by `(flags & 14) >> 1`: `6` one more string, `7` two more
strings; then the references: the sender (`0` for the server), reference parameters (`2`: one,
`3`: two), and the receivers (none: everyone). Since the strings come first, the reference
count is the rest of the body divided by two.

Clients send to the server's object; the server shows the message and passes it on to every
other client. Notices from the server itself have no sender and carry a translation key:
flags `2` (key only), `12` (key and a name), `14` (key and two names). The server sends
`user_joins` (name) when a client's user arrives and `user_leaves` when it goes. Kill and
crash lines (`gore_*`) are sent by the client whose aircraft died, as ordinary chat.
