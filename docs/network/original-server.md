# Testing against the original game under Wine

OpenIL2's network code is checked against the original 4.13.4m executables running under Wine
(GE-Proton through umu, the way Heroic runs the game). Nothing from this setup goes into the repo.

## The original client as a test partner (works)
`il2fb.exe -name <callsign> -connect <host>:<port>` starts the client straight on the
"Join to server" screen and starts joining after half a second, with no clicks. Likewise
`-room <name> -name <callsign>` opens the "create server" screen (that one still needs clicks).

Under Wine the client's UDP socket is bound to the network interface (shown by `ss` as
`0.0.0.0%<interface>:21000`), so it cannot reach `127.0.0.1`. Use the machine's LAN address.
The client binds its own `localPort` (21000), so a test server on the same machine must use
another port (for example 21001).

Turn on `[Console] LOG=1` in `conf.ini` to get `log.lst`; it records lines such as
`socket join to … failed: timeout`.

## The original dedicated server (does not run from this install)
The dedicated server is the class `com.maddox.il2.game.DServer`, the same launcher with a
different main class. What was found trying to run it from a GOG/Heroic install:

- It boots from `filesserver.SFS` (its `.rcs` script is in there), not `files.SFS`. The launcher
  opens the archive by a fixed name, and `filesserver.SFS` is a version `0xCA` archive whose key
  depends on its file name (`docs/formats/sfs.md`), so it cannot simply be renamed.
  `il2 sfs-rekey <archive> <new name>` writes a copy keyed for a new name.
- `.rcs` mounts `fb_3do*server.sfs` archives; the install has only five of them. The client
  archives are version `0xC9` (key from the header), so hard links under the server names work.
- With all of that in place the server starts, but loading any map crashes in the native core
  library: map loading calls into an object that only the 3D client creates. The client's core
  library does not support running without the renderer.

So the original server cannot be used as a test partner from this install; a server has to be
hosted from the client GUI instead.

## The next mission
A server goes on to another mission without dropping anyone: it destroys every aircraft and
gunner at the clients that have them, destroys each client's mission object (`OBJ_DESTROY`
with its id), and spawns the new mission object to each client, which starts the transfer of
`mission.md` again. The users, their statistics and the connection stay.
- **OpenIL2 as the server:** `--serve <port> --mission <first> --serve-cycle <next,…>
  --serve-time <s>` runs each mission that long, in turn, round and round.
- **OpenIL2 as a client:** when its mission object goes it forgets the mission (its actors,
  aircraft, ships, vehicles, co-op state) and takes the next transfer as at joining. Once the
  next mission's actor list has come, the flight ends and the game is set up anew for that
  mission on the same connection (a new aircraft as at joining, the same pilot and aircraft
  choice).
- **Tested:**
  - OpenIL2 against OpenIL2, through four changes.
  - The original client (4.13.4m under Wine) against OpenIL2's `--serve`: it loaded the
    first mission, and when the server changed missions it took the next one's transfer
    and loaded it on the same connection. A change that comes while the client is still
    loading fails there ("background task already executed"), so the cycle must leave it
    time.
  - Not tried: OpenIL2 following an original server.

## OpenIL2's server
`openil2 --serve <port> --mission <path under Missions/>` hosts a dogfight server for original
clients (`crates/il2-game/src/net_server.rs`, duties in `relay.md`). Verified with two original
clients at once: both join, download `Net/dogfight/4/01_DF_mount.mis` (172 stationary objects
on a map with 11 bridges and 12 airfields), load it with the actor list of `mission.md`, pick a
born place, get parking spots, fly, see each other's aircraft and chat.

## Flying in it
`openil2 --host <port> --mission <dogfight mission> --aircraft air.A_20C [--army 1|2]
[--born N]` runs the same server inside the game, and the player flies in it like one more
pilot. A mission is a dogfight when it has a `[BornPlace]` section; other missions keep
OpenIL2's own multiplayer protocol.

- The player starts at the nearest free parking spot of born place `N` (its index in the
  mission's list) or of the first born place of the army. The spot is the last point of a
  parking polyline, and the aircraft faces back along the line. The server counts the spot as
  taken, so clients choosing that born place get other spots. `--at` starts airborne instead.
- The player's aircraft belongs to the server's own side of the relay: its spawn goes to every
  client (and to late joiners from the object's history), and the client knows its pilot as
  the server's user object. The spawn is a fresh one: all weapons loaded (the weapon states,
  `relay.md`), nothing of the aircraft's state after them, and operate −1. Its network name must parse like a mission aircraft's: a regiment that
  exists, then squadron and wing digits and a two-digit number (`r010001` for red, `g010001`
  for blue) unless the arming screen's regiment, squadron and number name it,
  `arming.md`). A name that does not parse throws in the client's spawn handler, and the aircraft
  never appears.
- About 30 times a second its state goes out as a filtered update (the `.ntrk` update layout).
- Clients' aircraft become remote aircraft in the game, named after their pilots, and their
  updates drive the same interpolation as OpenIL2's own multiplayer.
- Chat lines and join/leave notices show on the player's screen, and the player's chat goes to
  every client from the server's user.
- Damage goes both ways as `relay.md` describes: our hits on a client's aircraft go to its
  owner, which tears parts off and tells us; clients' hits and system damage on our aircraft
  are applied to our airframe and systems, and what comes of them (parts torn off, engine,
  tank, oil and crew states, death) goes out to every client. When our aircraft dies, the
  clients get the death with the killer and a `gore_kill1` notice.
- Backspace flies again: the old aircraft leaves the game and a new one starts where the first
  did. F8 cycles the external view through other pilots' aircraft.
- Test hooks: `IL2_NET_START=x,y,heading` starts the player on the ground there (to stand in
  front of a parked client's guns), and `IL2_NET_HIT=part` makes the host send four damage
  levels on that part to each client aircraft 5 s after it appears.

Verified with an original client on the same born place: each sees the other's aircraft
parked, and the client follows the host's aircraft in flight with its external view. Hits on
the client's left wing tear it off there and, through the client's report, on our copy too.
The client's guns set our tanks on fire and kill our pilot; the client shows the smoke and fire
and "Friendly Aircraft: Destroyed", and after Backspace a fresh aircraft stands at the start.

## Joining
`openil2 --join <host:port> --original --aircraft air.A_20C [--army N] [--born N]` joins an
original-protocol game: a server the original game hosts, OpenIL2 hosting a dogfight, or
`openil2 --serve` (`crates/il2-game/src/net_client.rs`). It does the client's half of
`handshake.md`, `objects.md` and `mission.md`:

1. `connect` until `connected` arrives (30 s at most), then the channel with flags 7, speed
   25000 and control byte 0.
2. On the server's control object spawn it checks in (command 0, channel −1, no text, no
   host); on the approval (1) it spawns its user (name, no born place or seat, first channel
   0). A password request ends the join (not supported yet).
3. With the server parameters spawned it sends "connect ready" (1) from its user, and on the
   mission object's spawn asks for the mission (0). It always fetches the file (1), rebuilds
   it from the records, asks for the actor list (3) and, when that ends (4), answers that it
   has loaded (4). The game then starts from the received mission, saved as a file.
4. The born place goes to the server as user message 2, and the answer (3: place, parking
   spot) gives the start; the aircraft then spawns with its user as reference and sends its
   updates and news as when hosting.

Everything else is the same as hosting, seen from the other side: other pilots' aircraft come
as the server's spawns, their updates as filtered messages from the server's objects, their
news as guaranteed messages from them, and hits on ours as messages to our aircraft.

An original server binds to its network interface, not loopback: join it at the machine's
LAN address. It tells each new user its clock check ("checkTimeSpeed 17sec 20%"): it compares
the rate of the client's packet time stamps with its own clock over 32 one-second samples and
acts after 17 bad ones in a row; steady time stamps pass.

Verified: OpenIL2 joins a dogfight hosted from the original game's menus (16-army
"DOGFIGHT 1"), gets a parking spot, and each side sees the other's aircraft; it joins OpenIL2
hosting, and an original client in the same game sees both OpenIL2 pilots; hits between two
OpenIL2s tear the wing off on both.

## Driving original clients in tests
Synthetic input to the user's desktop needs its permission, so tests run the clients on their
own X servers instead: a headless compositor (`kwin_wayland --virtual`) hosting a rootful
`Xwayland :3 -geometry 1280x960` per client (XTEST is handled by Xwayland itself there; the
compositor's own Xwayland gets no input). The client runs windowed (`conf.ini` `[window]`
`FullScreen=0`, `ChangeScreenRes=0`, `DrawIfNotFocused=1`). It reads the mouse as relative
motion: move far up-left to pin the pointer in the corner, then move by the target offset.
Keys need the window to hold the X input focus. A second client needs its own Wine prefix (the
game allows one instance per Wine session) and its own game folder (a folder of links to the
install with its own `conf.ini`, `localPort` changed).
