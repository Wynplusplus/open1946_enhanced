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
   from its control object. (A protected server instead sends a request
   `SP <number>` and expects an answer `SP <n>`, where `n` is the runtime's 64-bit
   fingerprint of the number and then of the password; three wrong answers end with a nak
   "bad password". Not yet implemented.)
5. Both sides now replicate their objects to each other. The client first spawns its user
   object (`com.maddox.il2.net.NetUser`), data: name (length-prefixed string), birth place
   (1, 255 = none), seat (1, 255 = none), first channel id (2), track writer (1, 0/1).
   The observed spawn from a client called "Tester": `06 "Tester" ff ff 0000 00`.
6. The client's channel is complete once it has received the server parameters object
   (`com.maddox.il2.net.NetServerParams`). That and the server's own objects are the next
   step (not yet documented).
