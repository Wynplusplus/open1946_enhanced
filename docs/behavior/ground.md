# Ground and naval columns

## Mission data
`[Chiefs]` lists moving columns, one per line: `name Category.Type army [delay skill slowfire]`,
e.g. `0_Chief Armor.3-BT5 1`. The route is `[name_Road]`, one point per line:
`x y width [wait …]`. A negative width marks a bridge segment (`−index − 1`), and widths above 100
count as 60. The fourth number is the time to wait at the point in minutes. Lines written by the
mission builder carry two more numbers, the last being the leg's speed in m/s.

`com/maddox/il2/objects/chief.ini` lists the types per category (`[Armor]`, `[Vehicles]`,
`[Trains]`, `[Ships]`) with the chief class and map icon. A section `[Category.Type]` lists the
units of such a column by class, one per line (`com.maddox.il2.objects.vehicles.tanks.Tank$BT5`
three times for `Armor.3-BT5`).

Unit models:
- vehicles: `technics.ini` section named after the class's short name (`[BT5]`): `MeshSummer`,
  `MeshWinter`, `MeshDesert`, armour `PanzerBody*`, `SpeedAverage` (km/h), `BestSpace` (m, the
  gap in a column);
- ships: `ships.ini` (`[Tramp]`): `Mesh`, `Speed`;
- trains: the wagon and locomotive classes name their models in their code (the first `3do/…`
  `.him`/`.sim` string constant).

## Movement and damage (OpenIL2's own design)
The runtime's `ChiefGround` formations, bridges and making way are ported (the sections
below). The rest is OpenIL2's own:
- The head moves along the route at the leg's speed (else the lead unit's `SpeedAverage`, ships
  `2·Speed/3.6`), waiting at points with a wait time. Units follow at `1.6·BestSpace` (at least
  12.8 m; ships 250 m; trains 18 m), on the terrain (ships at sea level), facing along the road.
- Gunfire: a round with kinetic energy above `1.5·10⁸·PanzerBodyTop²` J destroys a vehicle one
  time in four.
- Blasts: TNT received (the realistic bomb-sight falloff, `damage.md`, radius 3 m) above
  `40·PanzerBodyTop` kg (at least 0.08 kg) destroys a vehicle.
- Wrecks stay where they were lost, sunk a little and tilted. The rest of the column drives on.
- Respawn (`Mission.respawnTime`, the guns' `send_DeathCommand` and `Move.tick`): in a dogfight
  (a mission with `[BornPlace]`) a destroyed `[NStationary]` gun (`vehicles.artillery`),
  searchlight (`vehicles.lights`), balloon (`vehicles.aeronautics`) or ship (`ships`, big ships
  with parts as Bigship, the rest as Ship) comes back whole where it stood after its kind's
  `[RespawnTime]` (seconds, 1800 when missing, 20–1 000 000) × a random 1–1.2. Other statics,
  columns, and everything in other missions stay destroyed; track playback leaves respawns to
  the track. Over the original protocol the runtime's master sends the respawn as message 82;
  OpenIL2 shares deaths of statics and guns there but leaves respawns to each machine's timer
  (`network/relay.md`, "Ground objects").

## Column formations (`ChiefGround`)
A vehicle column moves at its slowest live unit's `SpeedAverage` (`groupSpeed`), or the
route's own speed where the mission gives one. Its spacing is the widest `BestSpace` among its
live units (`maxSpace`).

It drives in one of two formations (`AutoChooseFormation`):
- **Single file** (state 0), `maxSpace` apart.
- **Spread out** (state 1):
  - Entered when an enemy comes within reach of one of its units' guns, and only if every live
    unit is armed (no `Prey` without a gun). The state lasts U(50, 90) s, renewed by every new
    sighting; then the column closes up into single file again.
  - `n = ⌊roadWidth/maxSpace⌋` abreast, clamped to 1…units. With three or more abreast and
    fewer than `2·(n − 1)` units, `n` is halved (at least 2).
  - Rows alternate `n − 1` and `n` units, starting with `n − 1`, `maxSpace` apart along and
    across the road, centred on its middle.
  - `roadWidth` is the narrowest route width over the column's length. Widths over 100 count
    as 60, and bridge points don't count.
  - With only one abreast, the column stays single file.

- **Making way** (states 2 and 3, `CollisionOccured`, `reformForSHIFT`):
  - **Trigger:** units of two columns run into each other, either friendly or one of them a
    wreck. OpenIL2 takes footprint circles that overlap, and starts this only for columns not
    already making way.
  - **Both columns** go into state 2 for U(47, 72) s each and drive single file at a road edge.
    Each unit is offset toward the edge, clamped to the half road width less its size.
  - **Head on** (their road directions more than 90° apart): both keep right and carry on
    afterwards.
  - **Same way:** one keeps right, the other left. The one that keeps right is the one whose
    rival waits less (`waitTime`), or, waiting alike, is faster, or, alike in that too, has
    the lower name.
    - Its state 2 ends U(18, 25) s before the other's.
    - It then stops (state 3) for U(38, 65) s, still at the edge, and so lets the other by.
    - Then it closes up into its normal formation.
  - **No alerts:** a column making way doesn't spread out for enemies.

Changing formation takes 10 s: OpenIL2 blends the units' places, where the runtime has each
unit drive to its new slot.

Ships keep their own spacing. Wrecks stay where they were lost; the live units keep the slots
they had.

## Bridges on the road (`RoadPath`, `ChiefGround`)
A road crosses a bridge where two points in a row have a negative width, `-(index + 1)`.
`index` is the map's bridge, in the order of the map's static file.

Some shipped missions name another index than the bridge lying there. OpenIL2 therefore takes:
- the named bridge if its end segments lie within 200 m of the two points;
- else the first bridge that does;
- else none.

On the crossing:
- **Height.** Vehicles drive on the deck. It rises up the end segments' ramps to the deck
  height and back down (the segments' key points, `damage.md` "Bridges").
- **A bridge with a part down.** The column halts with its head 10 m short of the first
  bridge point (`cantEnterIntoSegment`), and waits there.
- **Units on a part that goes down** are lost with it (`BridgeSegmentDestroyed`).

## Ship damage (`BigshipGeneric`, `ShipGeneric`)

**Strengths** (`StrengthProperties`). Each comes from six numbers in a `ships.ini` section,
read first from the section named by `strengthBasedOnThisSection`, then from the part's own:
- `MinShotCaliber`: the least round that hurts. Its energy is taken from a fixed table:

  | Calibre (m) | Energy (J) |
  |---|---|
  | 0.004 | 511.225 |
  | 0.00762 | 2453.88 |
  | 0.0127 | 10140 |
  | 0.02 | 23400 |
  | 0.03 | 75600 |
  | 0.037 | 131400 |
  | 0.045 | 252000 |
  | 0.05 | 369000 |
  | 0.075 | 1224000 |
  | 0.1 | 3295500 |
  | 0.203 | 5120000 |

- `NumShots`: that energy times this does full damage.
- `MinHitExplTNT` × `NumHitExpl`: the same for a blast on the part (kg TNT).
- `MinNearExplTNT` × `NumNearExpl`: the same for a blast near it.

**Big ships** have parts `[Type:Part0]`, `[Type:Part1]`, …:
- `BaseChunk` and up to four `AdditionalCollisionChunk`s.
- The part's centre is the base chunk's origin, and its radius how far that chunk's geometry
  reaches.
- `Vital` parts keep the ship afloat. Their `damageDepth` (m), `damagePitch`, `damageRoll` (°)
  and `damageTime` (s) say how their loss settles the ship.

Damage adds up per part:
- **Round** on a part's chunk: energy·U(1, 1.1). At least the part's least energy, it adds
  that over the full-damage energy.
- **Blast on a part.** A burst inside a chunk's box (1 m margin) counts as on the part:
  `power·U(0.5, 1.6)·hpDiv`. At least `MinHitExplTNT`, it adds
  `(that − MinHitExplTNT)/(full-damage TNT)`.
  - `hpDiv` is 1/`MAIN ShipHP`.
  - Bombs pass through ships to burst at sea level inside the hull.
  - Torpedoes burst 3 m in from where they meet the hull's outline, at the waterline.
- **Blast near a part:** every other part takes the TNT reaching it, `tnt_1m(d)·U(1, 1.1)·hpDiv`,
  with `d` = distance to the part's centre − its radius:
  - `tnt_1m(d)` = `power` within 1 m, else `power/d²`;
  - from a burst under water, on a hull part, with more than 2 kg: `tnt_water(d, depth)` =
    `min(power·(6.2 + 1.75·depth)/d^1.5, power)`, depth at most 15 m.

  At least `MinNearExplTNT`, it adds the TNT over the full-damage TNT. OpenIL2 has no cut-off
  radius here.
- **A vital part with damage over 0.2** slows the ship (`computeSpeedReduction`). The speed is
  capped at `round(0.4·S + (1 − q)·2·S)`, where S is the `Speed` and
  `q = clamp(⌊128·damage⌋ − 1, 0, 127)/128`. The slowest ship of a column sets its pace.
- **A vital part reaching 2/3 damage**, other parts 1, is *damaged*; at 1 it is *destroyed*.
  - Each time a vital part changes state, the ship settles further:
    - by `U(0.8, 1)·damageDepth` m, plus the same share of `damagePitch`;
    - by `U(0.8, 1)·damageRoll`, rolled away from the side hit;
    - over `U(0.7, 1.3)·damageTime` s, at most 1200.
  - The runtime's destruction of chunks hanging below a destroyed one is left out.

**Small ships** (types without parts) have one life of 1 with their type's strengths:
- a round takes `energy·U(1, 1.1)/full`;
- a blast on the hull takes `(power·U(0.5, 1.6) − MinHitExplTNT)/full`;
- a blast beside it takes `(tnt_water(d, depth)·U(0.5, 1.6) − MinHitExplTNT)/(near full)`, once
  at least `MinNearExplTNT` arrives. `d` is from the ship's outline.

**Sinking** (`computeSinkingParams`) starts when a vital part is destroyed, or a small ship's
life runs out.

The sea depth comes from the first land found in rings every 10 m out to 355 m (every 30°).
It is `scale·r/355` (big ships 150, small 50), or 1000 m with no land.

A big ship:
- Depth = sea depth·U(1, 1.25), at most 400. `k` = U(0.2, 0.25).
- In deep water (from 200 m) it takes `t` = U(90, 110) s. It pitches a further 30–50° and
  rolls a further 15–32° (in the direction already taken), and `k` grows ×1.6 after the first
  phase.
- In shallow water `t` = U(30, 40) s, with 2–4.5° more pitch and 6–13° more roll.
- First it sinks `t·k` m over 10·t s, pitch and roll capped at ±80°. Then it goes on down to
  the bottom at `k` m/s.

A small ship takes 40 s to pitch to ±(30–50)° and roll up to ±30°, and sinks at 0.55 m/s to
the bottom (sea depth·U(1, 1.2)).

`[NStationary]` vehicles, guns and ships (`vehicles.stationary.Stationary$…`,
`vehicles.artillery.Artillery$…`, `ships.Ship$…`) are fixed units of one each, named after the
object, with the object's army. They take hits and blasts like column units (ships as above);
a destroyed gun stops firing. A unit is *armoured* (proof against rifle-calibre rounds, the runtime's
`HITBY_MASK` −2) when its thinnest plate (`PanzerBodyBack`, `…Top`, `…Side`, `PanzerHeadTop`,
0.001 m when not given) is over 15 mm; ships always are.

## Gunfire
Which guns fire at aircraft follows the runtime (`ArtilleryGeneric`, `TankGeneric`); how they
aim is OpenIL2's own design.

Every vehicle with a `technics.ini` section may carry guns: `Gun`, `Gun_1`, `Gun_2`, … with
their other keys suffixed alike (`AttackMaxDistance_1`, …). This covers fixed `[NStationary]`
units and column units alike.

A gun engages aircraft:
- if `FireFastTargets` is over 0.5;
- without that key, if the class is artillery (`vehicles.artillery.Artillery$…`) whose
  `PanzerType` is not `Tank`.

Tanks and other classes fire at aircraft only with the key. Every vehicle gun also engages
enemy ground units and ships. The army is the unit's.

**Ground targets.** A gun takes the nearest enemy, aircraft or ground, it may engage. A ground
unit or ship qualifies if it is:
- within `AttackMaxRadius` (else `AttackMaxDistance`) over the ground;
- inside the gun's traverse and elevation limits;
- in sight: the terrain stays 2 m below the line, sampled every 25 m (OpenIL2's own check);
- a target the gun can hurt (the runtime's weapon and hit-by masks; OpenIL2's version):
  - an armoured unit only if the gun's most energetic round exceeds `1.5·10⁸·PanzerBodyTop²` J;
  - a ship only for rounds of 10 kJ or more.

Against ground targets OpenIL2 aims at the target's future position 1 m up, without time
fuses. A gun's rounds pass through its own unit.

A gun engages the nearest enemy aircraft:
- within `AttackMaxRadius` (else `AttackMaxDistance`);
- below `AttackMaxHeight` above the gun;
- more than 20 m up and 8° over the horizon;
- inside `±HeadYawHalfRange` of the unit's heading;
- between `GunMinPitch` and `GunMaxPitch`.

Guns move with their unit and stop when it is destroyed. Wrecked vehicles and sunk ships stay
where they were lost while the column moves on.

- **Aim**: at the target's position after the round's time of flight (two refinements), raised
  for the drop, with a gaussian scatter of three times the gun's dispersion (at least 0.3°).
- **Rate**: bursts of `ChainfireTime` seconds at the gun's rate (single rounds without it), then a
  pause of `DelayAfterShoot` seconds.
- **Fuses**: high-explosive rounds burst after 90–110 % of the predicted time of flight.

**Ship guns** use the same aiming and rate:
- They are the ship parts with `gunBasedOnThisSection`, except `TrackingOnly` directors. The
  gun section (in `ships.ini`) gives:
  - the `Gun` and its reach: `AttackMaxRadius`, else `AttackMaxDistance`; and `AttackMaxHeight`;
  - `ChainfireTime` and `DelayAfterShoot`;
  - `FireFastTargets`: 0 engages only slow targets (under 100 km/h, so never aircraft), 1
    anything, 2 only fast ones. So 0 engages only ships and ground units, and 2 only aircraft.
- The gun stands at its `GunHeadChunk` and moves with the ship.
- It engages aircraft:
  - more than 10 m above it;
  - inside its traverse, `HeadMinYaw`…`HeadMaxYaw` (from the part's section, else the gun
    section's) measured from the bow;
  - between `GunMinPitch` and `GunMaxPitch`.
- Against ships and ground units it takes the same rules as vehicle guns.
- A gun falls silent when its part is destroyed or the ship sinks.

A burst, and any other explosion, damages aircraft nearby. Half the TNT reaching the aircraft
(`damage.md`, the realistic falloff with the aircraft's radius) strikes its chunk nearest the burst
with the generic chunk damage.


Ships start on their first route point at mission time 0 (`BigshipGeneric` positions a ship
by mission time along its path); vehicle columns start drawn out behind their first point.
