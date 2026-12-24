# Missions (`.mis`)

Status: **partial** (reading), **verified** (writing, see the end). A section file (`sectfile.md`):
- `[MAIN]`:
  - `MAP <path>` is relative to `maps/` (e.g. `Moscow/load.ini`),
  - `TIME <hours>`, `CloudType`, `CloudHeight`,
  - `player <wing>`, `army`, `playerNum <index in the wing>`.
- `[Wing]`: names of all flights.
- `[<wing>]`:
  - `Planes <n>`, `Skill`,
  - `Class air.<Name>` is a runtime aircraft class, `com.maddox.il2.objects.air.<Name>`,
  - `Fuel <percent>`, `weapons <loadout>`.
  - `Parachute 0`: the crews have no parachutes and cannot bail out (`bIsEnableToBailout`;
    1 when missing).
- `[<wing>_Way]`: waypoints, one per line: `TYPE x y z speed [target] …`.
  - Types: `TAKEOFF`, `NORMFLY`, `LANDING`, `GATTACK`, ….
  - `x, y` are world metres; `z` is altitude in metres; speed is km/h.
- Waypoint types may carry a suffix (`TAKEOFF_002`); compare by prefix.
- `[NStationary]`, `[Buildings]`: placed objects, see below. Ground units (`[Chiefs]`, `[*_Chief_Road]`): TODO.

## Placed objects
**Verified** from the runtime's mission loader.

`[NStationary]` lines: `name class army x y yaw [timeLen delay|country skill slowfire paramFile number]`.
`class` is relative to `com.maddox.il2.objects.`. `yaw` goes through `Orient.set`, so it is **clockwise**
from east (unlike `.static` houses).
- `vehicles.stationary.Stationary$X`, `vehicles.artillery.Artillery$X`: section `[X]` of
  `com/maddox/il2/objects/technics.ini`, mesh `MeshSummer` (`MeshWinter`, `MeshDesert` on those maps,
  defaulting to `MeshSummer`; `Mesh*Damage` when destroyed). Placed on the mesh's `Ground_Level` hook and tilted
  to the ground normal.
- `ships.Ship$X`: section `[X]` of `com/maddox/il2/objects/ships.ini`, `Mesh` (a `.him`). At the water surface
  (`z = 0` on shipped maps).
- `vehicles.planes.Plane$X`: `technics.ini [X] Class air.Y` names an aircraft class; its default model is
  shown with the gear down ("Static aircraft").
- `vehicles.aeronautics.Aeronautics$X` (barrage and observation balloons): `technics.ini [X]` with
  `MeshAnchor*`, `MeshBalloon*`, `MeshRope*` (season suffix as above), `Height` (25–4001, default 25) and
  `RopeSegLength` (10–1000, default 10). The anchor stands like a stationary object; the balloon floats `Height`
  m above the ground; the rope is the rope mesh (centred on its origin) repeated `1 + ⌊Height/RopeSegLength⌋`
  times with centres at `top − i·len − len/2`. Beyond 50 m the runtime draws the rope as lines instead, and
  not at all beyond 750 m.
- `vehicles.stationary.Smoke$*`, `Campfire$*`, `Siren$*`, `vehicles.lights.Searchlight$*`,
  `vehicles.radios.Beacon$*`: effects and sounds (TODO).

`[Buildings]` lines: `name class alive x y yaw`, `class` relative to `com.maddox.il2.objects.buildings.`
(`House$*`, `Plate$*`; `static.md`). `alive` 0 shows `MeshDead`. Yaw is clockwise. Plates placed by a mission
sit 0.04 m higher than map plates.

### Static aircraft
With the gear down, take the `_ClipLGear`, `_ClipRGear` and `_ClipCGear` hooks (x forward, z up). Let `M` be
the mid-point of the two main wheels and `C` the third wheel: `pitch = −atan2(Mz − Cz, Mx − Cx)` in degrees
(+180° if `Mx < Cx`), and `height` = distance from the origin to the line through `M` and `C`. If a hook is
missing or the flight model has `[Gear] FromIni ≠ 0`, use `[Gear] H` and `Pitch` (default −0.5). The aircraft
stands `height` above the ground, nose up by `pitch`, tilted to the ground normal. OpenIL2 also uses the
`[Gear]` figures when it has no decoded gear animation for the class.


## Aircraft classes
An aircraft class's static data names its flight model and models:
- the string constant `FlightModels/<name>.fmd`,
- one or more `3DO/Plane/<model>/hier.him` paths; the variant without a parenthesised country suffix is the default.

The model an aircraft wears depends on its regiment's country (`Aircraft.getPropertyMesh`): the
class property `meshName_<country>` (`meshName_us`, …) when the class sets one, else `meshName`.
A US P-51D-20NA, for instance, flies the `(USA)` model with its own markings and nose-art places,
others the `(Multi1)` one. OpenIL2 picks it so for the player, AI aircraft and co-op pilots;
static aircraft keep the default.

OpenIL2 reads these from the user's install by decrypting the class (`krypto.md`, "Game classes") and scanning
its constant pool and its static properties.


## Objectives (`[Target]`)
**Verified** from the runtime's loader. One objective per line:
`kind importance timed minutes flags x y radius index name nx ny`.
- `kind`: 0 destroy (a flight or column), 1 destroy ground (an area), 2 destroy bridge, 3 recon,
  4 escort, 5 cover, 6 defend ground, 7 defend bridge.
- `importance`: 0 primary, 1 secondary, 2 hidden. `timed` 1 makes `minutes` (0–720) a limit.
- `flags`: the required share in percent times 10, plus 1 for recon's "land there".
- `x y radius`: the area (radius 2–3000 m, 1000 when missing).
- The kinds about something name it after the radius: the waypoint index of the flight (0 for
  columns and bridges), the name, and that point's position. Area kinds end after the radius.

## Writing missions
**Verified**: the original's Full Mission Builder writes missions this way, the original loads
OpenIL2's (its Single Missions list, briefing map and flight), and every shipped mission reads
the same after OpenIL2 writes it back (`il2_formats::mission_doc`, test
`shipped_missions_survive_writing`).
- A section line `[name]`, then one line per entry, indented by two spaces: `key value`, or just
  `key` (the `[Wing]` and `[Chiefs]` name lists).
- Coordinates, altitudes and speeds with two decimals.
- `[MAIN]`: `MAP`, `TIME`, `CloudType`, `CloudHeight`, `player` (left out without a player
  flight), `army`, `playerNum`. `[SEASON]`: `Year`, `Month`, `Day`. `[WEATHER]`:
  `WindDirection`, `WindSpeed`, `Gust`, `Turbulence`.
- A flight's name is its regiment, then a squadron and a wing digit (`r0100`, `g0112`; the
  builder's generic regiments are `r01` for red and `g01` for blue). Its section: `Planes`,
  `Skill` (or `Skill0`..`Skill3` where planes differ), `Class`, `Fuel`, `weapons` (`none`
  without a loadout), `StartTime` (minutes, when delayed: the runtime loads such a flight that many minutes
  of game time after the start, placed as it would have been at the start; never the player's
  flight, and in network games only the server does), and the optional `OnlyAI`,
  `Parachute 0`, `skinN`, `noseartN`, `pilotN`, `numberOnN 0`, `spawnN` (the name of a
  parked aircraft in `[NStationary]` the plane starts in place of; `behavior/ai.md`).
- `[<flight>_Way]`: `KIND x y altitude speed [target index] &0|&1 [Fn]`. `TAKEOFF` and
  `LANDING` carry altitude and speed 0. The target is a flight and its waypoint index, or a
  column or object and 0; `&1` is radio silence, `Fn` a formation.
- **Waypoint subtypes** (`Way.load`): `TAKEOFF_001` … `_005`, `LANDING_101` … `_104`,
  `NORMFLY_401` … `_405` and `_407`. A take-off or pattern subtype is followed by a `TRIGGERS`
  line with its numbers: take-offs `trigger delay spacing ignoreAlt` (minutes, metres),
  patterns `cycles delay orient size altDifference` (`_407` without the last). The line belongs
  to the waypoint before it and is not a waypoint (`behavior/ai.md`, "Take-off subtypes",
  "Flight patterns").
- `[Chiefs]`: `name Category.Type army`, ships with `sleep skill slowfire` after the army.
  `[<name>_Road]`: `x y width`, and on every point but the last `wait nodes speed` (minutes, the
  number of road nodes to the next point, m/s).
- `[NStationary]`: `name class army x y yaw` and the class's fields: aircraft `timeout country
  spawn 1.0 skin markings` (`null` for no skin), ships `timeout sleep skill slowfire`, artillery
  `timeout hideRadius skill spotter`, the rest `timeout`. New objects are named `<n>_Static`,
  columns `<n>_Chief`.
- `[BornPlace]` (dogfights): `army radius x y`, whole numbers, one line per base; the optional
  `[BornPlace<n>]` lists the aircraft (`air.ini` keys) allowed at line `n`'s base.
- The briefing is the mission's `.properties` file: `Name`, `Short`, `Description`, with
  `.properties` escapes (`\n`, `\uXXXX`).


## Saved damage (`[Bridge]`, `[AddBridge]`, `[House]`, `[AddHouse]`)
**Verified** from the runtime (`Statics.loadStateBridges`, `saveStateBridges`, `AsciiBitSet`).
Damage an earlier flight left, applied after the map's objects are placed (single, co-op and
dogfight missions alike).
- Each line is `<index> <state>`: the map's bridge index (`formats/static.md`, "Bridges") and its
  down halves, two bits per segment from the bridge's start, the begin half first.
- Both are bit strings of six bits per character, the lowest bit first, with the alphabet
  `0`–`9`, `a`–`z`, `A`–`Z`, `-`, `+` for 0–63. The index is a 32-bit number written so, its
  trailing `0` characters dropped; characters past the end of a state read as 0.
- `[Bridge]` sets the bridge to that state. `[AddBridge]`, read after it, adds its halves to
  what is already down. A half down brings down the half joined to it in the next or previous
  segment; there is no collapse to watch and no kill.
- Then the bridges the mission is about are made whole again: those a flight's `GATTACK`
  waypoint names, those a column's road crosses (`_Road` points with a negative width), and those
  of destroy- and defend-bridge objectives. Destroy- and defend-ground objectives make the houses
  in their area whole.
- `[House]`/`[AddHouse]` do the same for map houses: the key is a house block's key in the map's
  `.static` file (`formats/static.md`, `cx | cy << 16`), the state one bit per house of the
  block in the file's order. `[House]` sets each house dead or standing, `[AddHouse]` only puts
  houses down.
- The runtime packs a block's houses into bytes on the way (`Block.getDestruction`,
  `setDestruction`) and gets it wrong for big blocks: house `i` goes to byte `i >> 8`, bit
  `i & 31`. A bit number past 7 does not fit in the byte and is not stored, and reading it, the
  byte's sign makes it read bit 7. So houses 0–7 of a block keep their state; past those, house
  `i` shares bit `i & 31` with others of its 256 (the last one written wins) or reads bit 7.
  OpenIL2 packs and unpacks the same way.
