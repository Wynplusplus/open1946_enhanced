# Network: the channel layer

After the handshake (`handshake.md`) both peers exchange channel packets over UDP. Verified
against the original 4.13.4m client: CRC, key and scrambling match its packets exactly.
All multi-byte numbers are big-endian.

## Channel ids and flags
Each side numbers the channel with its own id. The server's ids are odd, the client's even;
the side with the **even** id starts the channel (see "Opening a channel").
Channel flags: `1` real time (timing fields present, timeouts apply), `2` public, `4` global.
A joining client uses flags `7`.

## Packet
| Field | Size | Notes |
|---|---|---|
| channel id | 2 | the **receiver's** id for the channel |
| CRC | 2 | see below |
| sequence word | 2 | bits 0–13 packet number, bit 14 timing fields present, bit 15 guaranteed block present |
| timing | 6 | only with bit 14, see "Timing" |
| guaranteed block | var | only with bit 15 |
| filtered messages | rest | until the end of the datagram |

Packet numbers start at 1 and wrap at 16384 (0 follows 16383).

**CRC.** CRC-16 (the table form of the reflected polynomial `0xA001`, start 0, no final XOR,
the same as in `.ntrk` traffic, `formats/ntrk.md`) over the whole datagram, computed with the
two CRC bytes replaced by the channel's two CRC seed bytes (`handshake.md`, "Channel key").
A packet with a wrong CRC is dropped silently.

**Timing** (three 16-bit words):
1. the sender's clock in ms, low 16 bits;
2. ms since the sender last received a packet on this channel, low 16 bits;
3. bits 0–13: the number of the last packet the sender received; bit 14: bit 16 of word 1;
   bit 15: bit 16 of word 2.

The receiver uses them for the round-trip time: when the third word names a packet it sent at
local time `s`, and it now is `n`, the ping is `n − s − word2` (not below 0). It also keeps an
estimate of the remote clock offset (averaged over up to 256 packets) to place filtered message
times on its own clock.

**Guaranteed block.**
| Field | Size |
|---|---|
| number of the first message | 2 |
| message count − 1 | 1 |
| scrambled length `m` | 1 |
| messages | var |

Message numbers start at 1 and wrap at 65536; the messages in a block have consecutive
numbers. The first `m` bytes of the messages (`m` = their total length, at most 255) are
XORed with the channel table, starting at table index `m mod L` (`L` = table length) and
wrapping around the table. The original sends at most 128 messages per block.

A guaranteed message is: object index (2), body length (1), body. The body includes trailing
object references (2 bytes each, written last-first); a body is at most 255 bytes.

**Filtered messages** (not guaranteed, not scrambled): object index (2), then a header:
- header byte `h` with bit 5 clear: body length `h & 31`; `h >> 6` time bytes follow (0–3). The
  first time byte holds the sign (bit 7) and 7 value bits, the others 8 bits each.
- `h` with bit 5 set: the next byte is the body length; `h >> 6` says how many time bytes there
  are in total, the first being `h` itself: value bits `h & 15`, sign bit 4; the other
  `(h >> 6) − 1` bytes follow the length byte.
- then the body.

The time is the message's time minus the packet's time (ms; sign bit = negative); it is only
written on real-time channels for messages that ask for it.

**Object index.** Values below `0x8000` are objects every peer has under the same number;
values with bit 15 set are objects of this channel (`index & 0x7FFF`), created by spawn
messages. Built-in objects: `1` acknowledge, `2` negative acknowledge, `3` spawn, `4` destroy,
`5` channel control.

## Packet size
A datagram holds at most 512 bytes. The original's socket threads receive into buffers of the
socket's maximum data size, 512 bytes, so a longer datagram arrives cut short, fails its check
and is dropped; its resends fail the same way until the channel times out. The original's
sender sizes packets from the measured speed and ping, between 256 and 512 bytes of data.
OpenIL2 puts at most 400 bytes of guaranteed messages in a packet and leaves filtered messages
that do not fit for the next one, acknowledgements first. Seen with a mission of 431 actors:
the seven 129-byte actor-list messages went out in one 940-byte packet and the original client
never started loading.

## Receiving
- A packet whose number equals the last one received is a duplicate and dropped.
- A newer packet (within half the window) advances the last-received number; a 32-bit mask
  remembers which of the previous 31 numbers arrived.
- An older packet is used only if it has a guaranteed block, is at most 31 numbers back and was
  not seen before; its filtered messages are dropped.
- Guaranteed messages are delivered in number order. A message older than or equal to the last
  delivered one is a duplicate; a message ahead of the next expected one is held until the gap
  is filled. Whenever a packet carries a guaranteed message that is new or a duplicate, the
  receiver sends an **acknowledge**.

## Acknowledge and resend
- **Acknowledge** (object 1, filtered, high priority): the number of the last guaranteed message
  received in order. The sender drops every queued message up to and including it.
- **Negative acknowledge** (object 2, filtered): first missing number (2) and count − 1 (1). The
  receiver sends it while it holds out-of-order messages, at most every 1.5 pings; the count is
  the gap up to the next held message. The sender resends those messages at once.
- Otherwise the sender resends a queued message once `2 × ping` has passed since it last
  sent it (before a ping is known, in every packet).

## Pacing and timeout
The sender sends at most every 10 ms, slower when the channel's byte rate is used up
(the original estimates the rate from the speed setting and the ping). With nothing to send it
still sends a packet after a quarter of the timeout. On a real-time channel, when nothing
has arrived for the timeout (default 131071 ms) the channel is closed ("Timeout.").

## Channel control (object 5)
Guaranteed messages; the first body byte is the command:
- `0` close: an optional reason as a length-prefixed (1 byte) string. The peer closes the channel.
- `1` request creating: flags (1), speed × 1000 (4, int), then, if flags has `4`, one byte:
  `0` = the sender has taken the "control" slot itself and expects the receiver to send its
  control object, `1` = the sender expects to receive control instead.
  The receiver adopts the flags; if the offered speed is higher than its own it answers with
  `3` (its own speed), otherwise it takes the offered speed.
- `2` control granted (answer to `1` with byte `1`).
- `3` set speed: speed × 1000 (4, int).
- `4` set timeout: ms (4, int), clamped to 1000–131071.

## Opening a channel
The side with the even id (the joining client) sends "request creating" as its first
guaranteed message: the original client sends flags `7`, speed 25000 (25.0 × 1000) and byte
`0`. What follows (the control object and the first spawns) is in `objects.md`.
