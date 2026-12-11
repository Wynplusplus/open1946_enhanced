# Network: out-of-band messages and the join handshake

Verified against the original client (4.13.4m) under Wine, see `original-server.md`.

## Transport
All traffic is UDP. The default server port is 21000 (`[NET] localPort` in `conf.ini`); a client
also binds its own `localPort` and connects to `remoteHost:remotePort` or to the address given with
`-connect`.

## Out-of-band ("ext") messages
Before a channel exists, peers exchange text messages outside any channel. One datagram carries
one message:

| Offset | Size | Meaning |
|---|---|---|
| 0 | 1 | Kind, `0x20` for connection messages |
| 1 | 2 | Big-endian byte length `n` of the text |
| 3 | n | Text, Java "modified UTF-8" (plain ASCII in practice) |

The text is space-separated words; the first word is the command. Receivers ignore datagrams
shorter than 2 bytes, other kinds, and unknown commands.

## Commands
`VERSION` is the literal `FB_PF_v_4.13.4m`.

- **`connect VERSION <clientId> <stamp>`**: client → server, resent every 0.5 s until an answer
  arrives; the client gives up after 30 s ("socket join to … failed: timeout").
  `clientId` is the client's id for the new channel, `stamp` a time value that identifies this
  attempt.
- **`connected VERSION <clientId> <stamp> <serverId>`**: server → client. The client accepts it
  only if the version, `clientId` and `stamp` match its request and it comes from the address and
  port it is joining. `serverId` is the server's id for the channel. The client then opens the
  channel and starts channel traffic at once.
- **`reject <clientId> <stamp> <reason…>`**: server → client; the rest of the line is the reason
  shown to the user. Reasons the original server sends: a different version
  ("Server uses a different version of the game (4.13.4m)."), `connect disabled`,
  `limit connections = N`, `limit users = N`. A client that cannot parse the stamp as a number treats
  that word as the start of the reason.
- **`rinfo <token>`**: anyone → server, asks for the server-list line.
- **`ainfo <token> VERSION <master> <type> <protected> <dedicated> <coop> <playing>
  <maxChannels> <channels> <maxUsers> <users> <name…>`**: the answer; the flags are `0`/`1`, `type`
  is 0–7, `users` counts the host player on a non-dedicated server, and the server name is the rest
  of the line.

A server answers a repeated `connect` for a channel it already opened with the same
`connected` line (the client may not have seen the first one). If the existing channel is
past its first state, or the stamp differs, the server drops that channel ("Reconnect user")
and the client has to start again.

A server that accepts a client with the other accepted version string, `il2_r01_0f`, kicks that
channel as soon as it is open.

## Channel key
Both sides derive the channel's scramble parameters from `s = stamp + serverId + clientId`
(32-bit wrap-around; negative sums are negated):

- table length `L = s mod 16 + 12`, at least 10;
- start index `k = s mod T`, where `T` is the length of the game's key table;
- the channel table is the `L` key-table bytes from `k` on, wrapping at the end;
- two CRC seed bytes are the key-table bytes at `k + L` and `k + L + 1` (wrapping).

The key table is game data. OpenIL2 reads it from the user's install at run time and never ships
it. How the table and seeds are applied to channel packets is not yet documented (`channel.md`, to be written).

## Observed channel start
Right after `connected`, the original client sends a 26-byte channel packet about every 14 ms.
Each begins with the server's channel id as a big-endian 16-bit value (`00 01` for `serverId` 1).
