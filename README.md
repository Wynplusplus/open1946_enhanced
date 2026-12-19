# OpenIL2

A clean-room reimplementation of the IL-2 Sturmovik 1946 engine in Rust, in the spirit of OpenMW.
It needs a legally owned copy of the game (e.g. GOG); point `IL2_ROOT` at the install directory.

No game files, decompiled code or key material are part of this repository. Format knowledge lives in
`docs/formats/` as prose specifications, and the Rust code is written from those specs.

## Status: milestones 1–6 done

| Area | State |
|------|-------|
| SFS archives (`il2-sfs`) | All 76 archives, 266,627 files, 0 decode failures |
| Mount order and lookup (`il2-vfs`) | Matches the game: `.rc` mount list, later mounts win, protected dirs |
| Section files, binary section files | Text and binary encodings |
| Meshes `.msh`, hierarchies `.him`/`.sim`, materials `.mat` | 90,525 / 1,555 / 43,464 shipped files parse, 0 failures |
| Images | IMF types 0–2, TGA including colour-mapped variants |
| Maps | Height map, land-type texturing, water, forests, roads and railways, bridges, sun and sky by time and date |
| Map objects | Houses, tree lines, runway and taxiway plates from `*.static` + `static.ini`, instanced; all 102 shipped maps load |
| Mission objects | Stationary vehicles, guns, ships, parked aircraft, balloons, buildings; all 1,284 shipped missions resolve |
| Flight (`il2-fm`, `il2-data`) | All 404 aircraft fly: piston engines with boost, jets, rockets, gliders; median speed error 0 % low / −1.6 % high against the `.fmd` figures (`docs/behavior/validation.md`); engine start-up, temperatures, radiators; trim, flaps, dive brakes; the runtime's gear model; joystick |
| Game (`openil2`) | Fly any aircraft class over any map or from a mission's start (runway takeoff spots) |
| Cockpits | All 241 player cockpits, with every instrument driven by the cockpit's own code from the install; head look |
| Aircraft damage | Damage levels, parts torn off as tumbling wreckage, flight-model losses, G limits, flutter and ground strikes |
| Weapons | Loadouts and gun, bomb and rocket data from the install; ballistics, tracers, house destruction |
| Effects and sound | Particle effects from `.eff` files for impacts and explosions; engine, gun and explosion sounds from the game's presets (ALSA) |
| AI and the world | AI flights fly missions (takeoff, waypoints, formation, air combat, level bombing, landing), gunners, anti-aircraft guns, moving ground and naval columns |
| Menus | Single missions with localized briefings, Pilot Career (static campaigns), dynamic campaigns from the DGen data, Quick Mission Builder, Play Track |
| Multiplayer | Dogfights with the original game's clients and servers over its protocol: serve, host while flying, join; damage, kills, refly, chat, passwords; OpenIL2's own protocol for other missions |
| Mission editor | Flights, routes, columns, objects, objectives, weather and briefing on the map; writes missions the original loads |
| More | Mission objectives and results, track recording and playback (own format), DeviceLink |

Where OpenIL2 uses its own designs instead of the original's code, and what is not reproduced yet
(cooperative multiplayer, the runtime's AI maneuvers, the detailed damage model, …), is listed
in `docs/roadmap.md`.

## Usage

```sh
export IL2_ROOT="$HOME/Games/Heroic/IL-2 Sturmovik 1946"
cargo build --release

# Archive tools
target/release/il2 validate                 # decode every block of every archive
target/release/il2 stat
target/release/il2 cat com/maddox/il2/objects/air.ini
target/release/il2 names --out names.txt    # recover archive path names (~83%, a few minutes)
target/release/il2 parse-all --names names.txt

# Menus: single missions with briefings, Quick Mission Builder, Full Mission Builder (mission editor), Dogfight (1 on 1) (no options = menus).
# Menus and flights run full screen; --windowed runs them in a window.
target/release/openil2

# Fly (arrows: stick, Z/X: rudder, PageUp/PageDown or 1-9/0/W: throttle (keys can be rebound in Controls), F/V: flaps, G: gear, B: brakes,
#      I: start/stop engines, R: radiator (auto / 33 / 67 / 100 %), W: emergency boost, ,/.: elevator trim, [/]: aileron trim, ;/': rudder trim, N: dive brake, L: tail wheel lock, O: prop pitch auto/manual, Q/E: prop lever, H/J: mixture, M: map pad (magnetos: unbound, set in Controls), Y: arrestor hook, T: wing fold, P: canopy, D: bomb bay doors,
#      Space: guns, Enter: cannons, U: rockets, K: bombs, Backslash: next weapon for the gamepad's fire button, Tab: radio orders (then 1–0),
#      F1: cockpit (mouse drag looks around), F2: free orbit view with mouse drag and wheel, F3: chase view,
#      F4: mouse aim on/off (War Thunder style: the mouse moves the target, the aircraft follows; C: free look,
#      wheel: camera distance; keys/stick override while held; docs/behavior/mouse-aim.md)),
#      Esc: the mission menu (Quit Mission, Return to mission; single-player time stops meanwhile),
#      F7: stability assist: rudder by hand (default) → rudder too → off (--no-assist starts without it,
#      --assist-rudder with the rudder: the stick asks for roll and pitch rates, hands off holds the attitude,
#      an automatic rudder trim (or, with the rudder too, the assist) keeps the ball centred, pulling stops
#      short of the stall;
#      it also runs flaps, radiator, propeller pitch and mixture, and holds boost/throttle back before overheating)
#   --mark-enemies: red brackets and distance on enemy aircraft, an arrow when off screen; enemy flights
#     know where the player is from the start (the dogfight uses it)
target/release/openil2 --aircraft air.BF_109G6 --map maps/Slovakia/load.ini --at 214500,86500 --agl 300
target/release/openil2 --mission Missions/Single/SK/Bf-109F-4/Bf-109F-4_1.mis
target/release/openil2 --test                                   # headless flight-model checks
target/release/openil2 --mouse-aim --aircraft air.SPITFIRE9C      # start with mouse aim
target/release/openil2 --aim-test -                               # headless mouse-aim scenarios (times, G, stalls)
target/release/openil2 --at 214500,86500 --time 19.5              # dusk; --time overrides the mission's
target/release/openil2 --at 214500,86500 --agl 150 --screenshot out.png --orbit 170,12,40
target/release/openil2 --screenshot out.png --cockpit=-30,-10        # from the cockpit, head turned
target/release/openil2 --screenshot out.png --damage WingLMid_D0 --seconds 0.5 --orbit 150,30,16
target/release/openil2 --map maps/Smolensk/load.ini --screenshot out.png --seconds 40 \
    --eye 60250,110480,30 --target 60100,110506,5 --blast 60100,110506,11.5,125,4   # bombed bridge
target/release/openil2 --mission Missions/Single/SK/Bf-109F-4/Bf-109F-4_1.mis --record flight.otrk
target/release/openil2 --play flight.otrk
target/release/openil2 --play "$IL2_ROOT/records/Intro3b.ntrk"     # the original game's tracks
target/release/openil2 --play "$IL2_ROOT/records/P40vsBf109.ntrk" --orbit 160,10,25 \
    --time-scale 4 --capture-at 30,90 --capture-prefix shot --quit-after 91   # frames as PNGs
target/release/openil2 --host 27015 --aircraft air.BF_109G6 --map maps/Slovakia/load.ini --at 214500,86500 --agl 1000
target/release/openil2 --join 192.168.1.10:27015 --aircraft air.LAGG_3SERIES4
# a dogfight mission is hosted over the original game's protocol: its clients can join too
target/release/openil2 --host 21000 --mission Missions/Net/dogfight/4/01_DF_mount.mis --aircraft air.A_20C --army 1
# join such a game, or a server hosted by the original game
target/release/openil2 --join 192.168.1.10:21000 --original --aircraft air.BF_109G6 --army 2
target/release/openil2 --devicelink 10000          # or [DeviceLink] port=10000 in conf.ini

# Joystick or gamepad (Linux /dev/input/js*): picked up automatically, a gamepad or stick before other
# devices (gaming mice also register as joysticks and are skipped).
# Flight stick: X/Y stick, twist rudder, slider throttle; buttons 1-4 fire weapons 1-4, button 5
#   brakes, the hat snaps the view (as the original; all rebindable on the Controls screen).
#   A stick's axes are set on the Controls screen (or the original's [HotKey move] lines in
#   controls.ini); --joy-map aileron=0,elevator=1,rudder=5,throttle=-2 overrides them for one
#   flight (and turns the gamepad scheme off).
# Gamepad (recognised by its buttons; works with Xbox-style and generic pads):
#   left stick: pitch and roll        right stick: look around (R3: re-centre the view)
#   ZL / ZR (triggers): rudder left / right      L: next weapon    R: fire the selected weapon
#   A: gear     B: wheel brakes    X: dive brake    Y: cockpit / outside view
#   d-pad up/down: throttle           d-pad left/right: flaps up / down
#   Start: emergency boost            L3: start/stop engine    Back+Start: stability assist mode
#   Back held: d-pad up/down elevator trim (up = nose down), A canopy, B dive brake,
#              X tail wheel lock, Y cycle view target

# Viewer (drag to orbit, wheel to zoom)
target/release/il2-viewer "3DO/Plane/Bf-109G-6Early/hier.him"
target/release/il2-viewer "3do/plane/Il-2-1941Early(Multi1)/hier.him" --season winter
target/release/il2-viewer maps/Slovakia/load.ini
target/release/il2-viewer maps/Slovakia/load.ini --screenshot out.png --zoom 0.1 --target 150000,100000,1500
```

## Tests

```sh
cargo test --workspace
IL2_ROOT=... cargo test --workspace -- --ignored   # against a real install
```
