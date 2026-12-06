# Track files (`.ntrk`, `InOutStreams` container)

The original's recorded tracks are `records/*.ntrk`. They are multi-stream archives
written by `com.maddox.rts.InOutStreams`, the same container the net code uses for
file payloads. The recording itself is the runtime's network replication stream
(the `traffic` stream below); the container around it is straightforward and
unencrypted.

All integers are big-endian (`java.io.DataOutput`).

## File layout

```
[ header 16 B ][ compressed blocks ... ][ index ][ entries ][ tailer 8 B ]
```

### Header (16 B)

| field | type | value |
|---|---|---|
| signature | int32 | `1245391901` (`0x4A3B2C1D`) |
| version | int32 | `101` |
| compressMethod | int32 | `0` none, `1` LZSS, `2` ZIP (zlib raw deflate) |
| blockSize | int32 | `32768` in the shipped files (range 2048–131072) |

### Tailer (8 B, last 8 bytes of the file)

| field | type | meaning |
|---|---|---|
| indexesSizeInFile | int32 | total bytes of the index region = `4 × blockCount` |
| entrysSizeInFile | int32 | total bytes of the entries region |

So, reading backwards from the end:

```
tailer      = last 8 bytes
entries     = [fileSize - 8 - entrysSizeInFile, fileSize - 8)
index       = [fileSize - 8 - entrysSizeInFile - indexesSizeInFile, fileSize - 8 - entrysSizeInFile)
blocks      = [16, fileSize - 8 - entrysSizeInFile - indexesSizeInFile)
```

### Index

`blockCount = indexesSizeInFile / 4` entries, each a single int32 `lenInFile` — the
on-disk byte length of that compressed block. Block `i`'s offset is
`16 + Σ lenInFile[0..i]`. Every block (except possibly the last of a stream) decompresses
to `blockSize` bytes.

### Entries (named streams)

Repeated until the region is exhausted:

| field | type |
|---|---|
| name | UTF (modified): `uint16 byteLen` then UTF-8 bytes |
| len | int32 — decompressed length of the stream |
| blockCount | int32 |
| blockIndex[blockCount] | int32 each — indices into the index list (0-based) |

The block list is the order the stream's data is split across blocks; concatenate and
decompress them to recover `len` bytes.

### Compression

`compressMethod 0` stores blocks verbatim. `compressMethod 2` (ZIP) is the same per-block
envelope `il2-sfs` uses:

- if the block's stored length is already at least its decompressed length (the block
  didn't shrink, or is the trailing partial block of a stored stream), it is stored
  verbatim;
- otherwise the block starts with a `u16` little-endian **method** (`8` = raw deflate,
  `0` = stored), followed by the payload. Method 8 is raw deflate (`zlib` `wbits = -15`),
  not the zlib-wrapped form.

`compressMethod 1` (LZSS) is native and not used by the shipped `.ntrk` files; OpenIL2
reads but does not write it.

The `traffic` stream's blocks are all deflate; the small `speed`, `version`, `states2`
streams are stored verbatim; `states0` and `states1` are single deflate blocks.

## Streams a track contains

`NetMissionTrack.startRecording` creates, in this order, the streams a playback needs:

| stream | contents |
|---|---|
| `speed` | one line: the record speed as a percentage float, e.g. `105.0`. |
| `version` | two lines: `playingVersion` then `playingOriginalVersion`. Single-player tracks write `109` for both; the shipped 4.13 tracks write `102`. |
| `traffic` | the replication stream: `NetChannelOutStream` messages (spawns, state, damage, …). This is the bulk of the file and the part that needs the network protocol to read. |
| `states0` | `Main3D.saveRecordedStates0` — the mission hash and a few seeds; starts with a modified-UTF string (an 8-hex-digit mission key). |
| `states1` | `Main3D.saveRecordedStates1` — camera / view state. |
| `states2` | `Main3D.saveRecordedStates2` — game settings; two lines, e.g. `70.0\r\n19`. |
| `NetFilesDir` | optional sub-directory for attached net files (skins, nose art); empty in single-player tracks. |

The `traffic` stream is the recorded network channel. OpenIL2 decodes the container
and the packet/message framing; interpreting each message type (spawn, state, damage)
for playback is the network-protocol work still tracked in the roadmap.

## `traffic` packet framing

`NetChannelOutStream.sendPacket` writes one packet per send. All integers big-endian.

```
u16  deltaTime          ms since the previous packet (0 if the gap exceeded 65535,
                       which forces a packet with at least 20 bytes)
u16  payloadLen         the bytes that follow = 3 + filtered + guaranted
u16  crc16              CRC16 over the bytes from here to the packet end; the writer
                       first writes 7361 here and then overwrites it with the checksum
u8   guarantedCount     number of guaranteed messages that follow
     guarantedCount ×    guaranteed messages
     …filtered messages  state updates
```

A guaranteed message (`NetChannel.putMessage`, 3-arg):

```
u16  objIndex           the sending object's id, or a spawn/destroy tag
u8   msgSize            body length, not counting the `iObjects` that follow
msgSize bytes           the message body
u16 × N                 referenced object ids (`iObjects`) — no count in the framing;
                       N is known only from the message type
```

A filtered message (`NetChannel.putMessage`, 5-arg) begins with `u16 objIndex`, then a
variable-length size/time byte (bit 5 = "size in next byte", the top two bits = the
time-delta width: none / 1 / 2 / 3 bytes), then `size` body bytes and the trailing
`iObjects`. The width encodings:

| top 2 bits | size < 32 (bit 5 clear) | size ≥ 32 (bit 5 set) |
|---|---|---|
| `00` | size = low 5 bits, no time (1 B) | size in next byte, no time (2 B) |
| `01` | size = low 5 bits, ±7-bit time (2 B) | size in next byte, 4-bit time (2 B) |
| `10` | size = low 5 bits, ±15-bit time (3 B) | size in next byte, 12-bit time (3 B) |
| `11` | size = low 5 bits, ±23-bit time (4 B) | size in next byte, 20-bit time (4 B) |

OpenIL2 verifies the packet layer against all 46 shipped tracks: every `traffic` stream
walks cleanly as a run of packets with no trailing bytes (Intro3b alone is 23 061 packets,
18 323 guaranteed messages).

## Guaranteed-message semantics

The channel tags every guaranteed message with the meaning in `objIndex`
(`NetChannel.setGMsg`):

| `objIndex` | meaning | body | trailing `iObjects` |
|---|---|---|---|
| `3` | **spawn** (`NetMsgSpawn`) | `u32 finger` (class hash, `Finger.Int` of the class name — `superObj`'s class first, else the object's own), then `u16 idLocal & 0x7fff` | appended by the spawned class's `netReplicate`/`netSpawn` data |
| `4` | **destroy** (`NetMsgDestroy`) | empty | exactly one ref: the destroyed object |
| other | a regular message from that object (bit 15 = mirrored on this channel) | class-specific | class-specific |

`iObjects` (`writeNetObj`) are `u16` references to other objects — bit 15 set means
"object mirrored on this channel" (looked up in the channel's own table), clear means
"global object id". They travel **after** the body with no count in the framing, but the
`u8 size` field counts them: `NetMsgOutput.size() = body + 2 × iObjects.len()`, and
`readNetObj` pops them from the *end* of the message.

Class-finger resolution: `Finger.incInt` hashes a class name char-by-char through the
256-entry `FPaTable` (rolling `h = (h << 8 \| byte) ^ FPaTable[h >> 24]` twice per char,
once for the low byte, once for the high byte of the UTF-16 code unit). OpenIL2's
`il2-formats::finger` module ports the algorithm; the class registry is supplied at
runtime, nothing is embedded.

Replay state: spawn creates an object (`idLocal` → class), destroy removes it. Verified
against Intro3b: 23 061 packets, 18 323 guaranteed messages, **all 6 spawns resolve** —
`NetUser` (the recording pilot), `NetServerParams`, `GameTrack` (the recorder),
`Mission`, `FlightModelTrack` (per-aircraft FM replay data, one per aircraft, holding
`readNetObj` → its `Aircraft`), and `Paratrooper`. The guaranteed-message count in the
packet header bounds the message walk — everything after it is filtered (state) traffic.

Per-class message bodies (what `NetUser.netInput`, `NetServerParams.netInput`, … read)
are the next layer: spawn bodies already decode for the protocol objects (e.g.
`NetUser`: `read255` name, `u8` bornPlace, `u8` place (255 = −1), `u16` idChannelFirst,
`bool` bTrackWriter).

## Class-level message interpretation (verified on Intro3b)

The guaranteed messages resolve into four recorders' worth of data, all decoded in
`il2-formats::ntrk_interp`:

**Key-record events** (`KeyRecord.NetKeyRecord.post`): `i32` hot-key id followed by
1–9 `i32` args (`p1..p9`, written while not −1). These are the recorded pilot's key
presses; the replay drives the player aircraft from them. In Intro3b: 12 333 events
from the recorder's `NetKeyRecord` object (8/12/16-byte bodies).

**`FlightModelTrack` state** (`netWrite`): `i32 flags`, then per-flag quantized fields.
Controls are `i8/32` (range −1…1); fuel is `u16·0.5`; prop phi is `u16/625` (0…1.6);
rpm is `u16/51.18125`; engine blocks start with a `u16` field mask (bit 1/2/4 oil/water
temps `i8/0.25`, bit 8 phi, bit 16 manifold `i8/40`, bit 32 rpm, bit 64/128/256
throttle/prop/mix, bits 512/1024 raw magneto/compressor bytes). Bits `0x80000000` adds
the gear/on-ground `bits` byte, `0x40000000` the `u32` weapon-control bitmap,
`0x20000000` sensitivity, `0x10000000` gun bullet counts. Bit 14+*n* marks engine *n*'s
block. All quantization ranges come from the runtime's `_field` tables.

**`NetAircraft` guaranteed messages** (`netGetGMsg`, first body byte = id, bit 7 = ask):
`0` aircraft-state update (flags/lag/CTL/WCT bytes, 3×f32 position, 3×i16 orientation
(yaw·32000/180, pitch·32000/90, roll·32000/180), 3×i16 world rotation ×32000/50,
3×i16 velocity ×32000/400, 3×i16 acceleration ×32000/2000, engine w/phi bytes, optional
turret u16s, packed control surfaces 2+1 bytes); `2` weapons bit states; `6` hits; `7`
prop hits; `8` part cuts; `9` explosion; `10` death (damager + assister refs); `11`
full first state = 3×f32 position, 3×f32 orientation, 3×f32 speed, 44 packed damage
nibbles (2 per byte), `i64` operate mask, prop-damage byte, weapon bytes, AS state.
Intro3b: 13 aircraft (3+4+3+3 across four wings), each one first-update; aircraft
1002/1003/1004 take hits, cuts, explode and die during the intro.

**The streamed mission** (`Mission` case-1, `doSendMission`): the whole `.mis` file
travels as records — `i32 −1` + length-prefixed name starts a section; `i32 section`
+ length-prefixed key + length-prefixed value adds an entry. The runtime chunks the
record stream at ~128/250 bytes purely for message size. Intro3b's 149 case-1
messages reassemble to the full 22-section CoralSea intro (`MAP CoralSea/load.ini`,
wings `USN_VT_9B01`/`IJN_H_703z01`/`USN_VT_9A02`/`IJN_H_701z02` with classes
`air.F4F3`/`air.A6M2_21`, fuel, weapons, waypoints, statics, bridges).

## Aircraft state updates (filtered messages)

After the `guarantedCount` guaranteed messages, the rest of a packet is filtered messages:
`u16 objIndex`, the size/time header above, then `size` bytes. In the size ≥ 32 form, bit 4
of the first byte is the sign of the time offset; in the size < 32 form the sign is bit 7 of the
first time byte. The message's time is the packet time (sum of `deltaTime`) plus the offset.

Every aircraft sends one update per tick (`NetAircraft.Master.netUpdate`), all big-endian:

| bytes | field |
|---|---|
| `u8` | flags: low nibble = engine pairs that follow (1 = all engines alike, 0 = unchanged), 16 = gunner-turret block, 32 = on the ground, 64 = parked on a carrier deck |
| `u8` | lag: ms from the message time to the state's time (`tickNext − current`, ≤ 255) |
| `u8` | control bits: 1 gear lever down, 2/4/6 flaps 0.2/0.33/1.0, 8 brake, 16 radiator, 32 bay doors, 64 air brake |
| `u8` | weapon triggers, bit *n* = trigger *n* |
| 3×`f32` | world position (m) |
| 3×`i16` | yaw ·32000/180, tangage ·32000/90, kren ·32000/180 (degrees) |
| 3×`i16` | body rotation rate ·32000/50 (rad/s); under the deck flag the orientation relative to the ship, same scales as above |
| 3×`i16` | world velocity ·32000/400 (m/s) |
| 3×`i16` | acceleration ·32000/2000 (m/s²); under the deck flag the position relative to the ship ·32000/200 (m) |
| n × 2 `u8` | engine shaft speed /255·640 (rad/s), prop pitch /255·1.6 |
| 2+2+1 | turret: azimuth, elevation (bit 15 = firing), multi-function flag (with flag 16) |
| 3 | optional: `u16`+`u8` = (((aileron·21 + elevator)·21 + rudder)·69 + view azimuth)·26 + view tangage, each index *i* meaning `(i + 0.5)·step + base`; controls use step 0.10001, base −1.05 |

The angles map to the runtime's internal `Orient`: the matrix is `Rz(yaw)·Ry(pitch)·Rx(roll)`
with pitch = −tangage and roll = kren, in the world frame (x east, y north, z up) with the
body x forward and z up, which is OpenIL2's own frame. Checked on Intro3b: in 8 636 of
8 760 banked turns the roll is opposite in sign to the yaw rate, as a right bank must be.
The shipped tracks never carry the trailer (the runtime makes it optional while
playing a track). The 4.0x-era tracks also set the control byte's high bits on aircraft
without air brakes or bays; only gear and flaps are used.

A plane's updates stop when it is gone; its guaranteed messages (first byte = id, bit 7 =
"ask" round trip, skipped) give the damage: `6` hits = `u8` (shot kind << 4 | count),
`u8` part, ref; `7` prop hit = `u8` prop; `8` cut = `u8` part, `u8` arg, ref; `9`
explosion (no body); `10` death = refs to damager and assister (assister only from track
version 105). Parts index the runtime's 44-entry part list (`AroneL` … `NullPart`).

## Which object is which aircraft

**Mission-created aircraft** are not spawned on the channel. Each side creates them while
loading the streamed mission, so their ids rise in mission order: wings in `[Wing]` order,
planes in order. On all shipped tracks the aircraft with updates match the mission's
plane count, except he162ejection (8 planes, 5 sending; the rest stay parked). Intro2's
ids are not contiguous, but they are still ascending in mission order.

**Dogfight aircraft** are spawned (`NetAircraft._netReplicate`). The spawn body after the
finger and id is `u8` flag (0x0a red, 0x10 blue in the shipped tracks), `f32` fuel
fraction, `bool` number-on, `read255` actor name (e.g. `r012007`, regiment prefix),
`read255` weapons, 3×`f32` position, 3×`f32` azimuth/tangage/kren, 3×`f32` speed, then
the first-update damage and state fields; the last `u16` is the owning `NetUser` ref. The
class finger is `Finger.Int` of `com.maddox.il2.objects.air.<Class>`, resolved against the
install's `air.ini`.

**The recording pilot.** A `NetUser` spawn ends with `bool bTrackWriter`. The recorder's
aircraft is the one its `FlightModelTrack` spawn refers to (the body's last `u16`). It
holds in all three cases: a mission's `player` (Intro3b: the 8th aircraft, USN_VT_9A02 plane 0),
co-op missions that name no player, and dogfights. TheBlackDeath was recorded by a
spectator: no `FlightModelTrack`, `bTrackWriter` 0.

## Playback

`il2-formats::ntrk_play::read_recording` returns the mission text, the duration and one
timeline per aircraft (time-ordered updates plus events). `openil2 --play file.ntrk`
converts it into OpenIL2's own track frames (`formats/track.md`). It interpolates
position and orientation at 20 Hz, ramps gear and flaps toward their levers, carries the
last engine speed forward, and turns hits into damage levels, cuts into four levels,
explosions into a blast. Dogfight tracks get one single-plane flight per spawned
aircraft. Every shipped track converts; `il2-game`'s `all_shipped_tracks_convert` test
checks this.

**Weapons.** As in the original, where mirrors fire from the replicated trigger byte, the
aircraft fire their own guns and release their own bombs and rockets while a trigger bit
is held. The rounds are visual only, since hits come from the recorded events. Bombs and
rockets explode where they land and can destroy map objects.

**Aircraft-state commands** (guaranteed message id 0, mirror side: `u8` command, `u8` a,
`u8` b, optional ref). Replayed: 1 engine *a* to state *b* (4 = burning), 3 engine
explodes, 9 tank *a* to state *b* (5, 6 burning), 10 tank explodes, 11 oil *a* to state
*b*, 20 bail-out (*a* = bail-out step). Their smoke and fire trails come from the same
system states as in flight. Seen and not yet used: 7 engine dies, 8 soot, 16 stall
(toggles), 17 pilot state (*a* crew member, *b* wound level, 100 = dead), 22 internal
damage, 23 cockpit damage bits, 25 engine readiness, 27 cylinders knocked out, 29
engine stuck, 39 (once per plane early on).

**Mission time.** `Mission` message 13 is `u8 13` + `i64` mission time (ms) when
recording began; the player sets its clock to it (`NetMissionTrack.playingStartTime`).
It ranges from 0.5 s to 680 s across the shipped tracks (Intro3b: 39.6 s). Ships and
columns are not replicated continuously: they run locally on their mission routes, so
playback steps them forward by this time first and then simulates them. Their filtered
messages are sparse corrections (tens to hundreds per track). A ship starts on its
first route point at mission time 0 (`BigshipGeneric.setMovablePosition(serverTime)`);
with that, Intro3b's parked F4Fs sit 70 m aft of the Essex's centre and the Zeros 62 m
aft of the Akagi's. `Mission` message 3 lists the net ids of the mission's actors in
creation order (`u16` each, 0 = invalid), up to 64 per message.

**Mission actors.** `Mission` message 3 lists the actors the mission made, in creation order
(`Mission.actors`, sent 64 to a message; 0 for one no longer valid):
1. the wings' aircraft;
2. each chief's units in `[Chiefs]` order (a ship chief is one ship);
3. the `[NStationary]` objects (`[Stationary]` after them).

Columns come from `chief.ini`. A track recorded with an older version may have fewer units per
column than the installed file: TheBlackDeath's columns have 8, 11, 7, 1 and 7 units where
today's file lists 10, 12, 8, 1, 1 and 8. Their guaranteed messages show what kind of actor
each one is:

| Actor | Command 73 (state) | Command 68 (destroyed) |
|---|---|---|
| Car, tank | packed pose, 12 or 14 + 8·(guns−1) bytes | the same + killer ref |
| Gun (`ArtilleryGeneric`) | `i16` dying, `f32` yaw and pitch per gun: 11 + 8k | `i16`, angles, ref: 13 + 8k |
| Fixed object, parked plane | `i16` dying: 3 bytes | ref: 3 bytes |
| Big ship | `i64` time of death (−1 alive): 9 bytes | time, ref, settling targets: 27 or 35 bytes |

- Destroyed:
  - a fixed object on 68;
  - a gun or fixed object on 73 with dying > 0, and a gun on 68 with it;
  - a car or tank on 68, 65 (blown apart) or 67 (collision), and on 105 (dead at start);
  - a big ship on 68, or on 73 with a time ≥ 0.
- Big ships also send:
  - **83, part states.** An optional speed byte comes first: whole m/s, 127 for "not slowed".
    It is written outside dogfights, but the shipped tracks lack it, so its presence is told
    by the length. Then come `⌈parts/4⌉` bytes of 2-bit part states, low bits first (0 whole,
    1 damaged, 2 destroyed). A receiver only ever raises a part's state, and lowers the speed.
  - **100, settling targets.** Four big-endian 16-bit values: depth `1000·(v & 0x7fff)/32767`
    m; pitch and roll `90·v/32767`° (signed); the time to reach them `1200·(v & 0x7fff)/32767`
    s. The ship moves from where it stands now to these values over that time. A dying ship
    ignores the message.
- A car's or tank's packed position (`unpackPos`) is 8 bytes: x and y 24-bit little-endian in
  5 cm steps, then z 16-bit in 10 cm steps; 3 bytes of yaw, pitch and roll in 360/256° steps
  follow.

Cars and tanks send their movement as filtered messages 77 (forward) and 109 (backing up),
`CarGeneric`/`TankGeneric` `mov.set`. Each message is:
- the packed position to drive to;
- a packed normal: an `i8` z in 1/127 steps, then x and y the same way when z ≥ 0;
- a `u16` of milliseconds until it gets there, counted from the message time.

So a run of these messages is a path with arrival times: 12 or 14 bytes each, tens to hundreds
per vehicle. OpenIL2 hands each path to its nearest vehicle when the path's first point comes
due; the vehicle then drives it instead of its simulated route.

OpenIL2 replays the deaths, and no longer applies its own blast kills on these tracks:
- **Guns, fixed objects and ships:** matched to the mission's units by lining up the actor
  kinds with the units the mission should make. Entries that were never made, and actors the
  mission does not list, are skipped.
- **Cars and tanks:** the nearest live vehicle within 500 m of where the original destroyed one
  dies, since columns may differ from the recording's.

Big ships' part states and settling are replayed on the same matching. A destroyed part's
guns fall silent. Not yet replayed: the recording pilot's key events. `F8` (or `--view-plane n`) points the outside cameras at
another aircraft.

## Batches (`*.TRK`)

The shipped `records/*.TRK` files are not recordings but playlists: a `[batch]` line followed
by one track file name per line (`!ALL.TRK` lists 46). Names are matched case-insensitively
(`SPB1.ntrk` is `spb1.ntrk` on disk). `openil2 --play X.TRK` plays each track in turn, each in
its own run with the same viewing options and `--exit-at-end`.
