# Weapons

Status: **specified from the runtime** for guns, bombs, rockets and fuzes; turrets, torpedoes: TODO.

## Data
- **Loadouts.** An aircraft class's static initializer calls `Aircraft.weaponTriggersRegister(cls, int[])`
  (trigger group per slot: 0 machine guns, 1 cannons, 2 rockets, 3 bombs, 9 other),
  `weaponHooksRegister(cls, String[])` (hook per slot, e.g. `_MGUN01`, `_CANNON01`, `_ExternalBomb01`) and,
  per loadout, `weaponsRegister(cls, name, String[])`, where each slot is `null` or `"<WeaponClass> <count>"`.
  The mission's `weapons` key picks the loadout (`default` otherwise). OpenIL2 runs the initializer in its
  restricted interpreter and records these calls.
- **Guns** (`com.maddox.il2.objects.weapons.<Class>`). `createProperties()` builds a `GunProperties`:
  - `shotFreq` (rounds/s), `shotFreqDeviation`, `maxDeltaAngle` (dispersion, degrees);
  - `traceFreq`, `bCannon`, `bullets` (default count);
  - `bullet[]` of `BulletProperties`: `massa` (kg), `kalibr`, `speed` (m/s), `power` (kg TNT),
    `powerType`, `powerRadius`, `timeLife` (s), `traceMesh`, `traceColor` (ARGB).

  After construction `bulletsCluster` is forced to 1.

## Firing
- **Rate.** One round every `1/shotFreq` s while the trigger is held, as long as ammunition remains.
- **Bullet type.** The type index advances before each shot and wraps. Aircraft guns (fixed and turret)
  start it before the first type, so the first round uses type 0; ground and anti-aircraft guns keep their
  type. Belts list their tracer round as type 0 and repeat it every few types (UB, .50 Browning: one in
  four, with `traceFreq 4`), so with the round count also starting at 0 the tracer rounds line up with
  `traceFreq`. (OpenIL2 first started at type 1: on those guns no round was ever both a tracer round and a
  type with a tracer mesh, so they showed no tracers.)
- **Tracers.** Every `traceFreq`-th round (`round number % traceFreq == 0`) is one.
- **Direction.** The hook's +x, deviated by a yaw of `N(0,1)·0.37·maxDeltaAngle` (clamped ±3·max) and a
  pitch of `N(0,1)·0.173·maxDeltaAngle` (clamped ±2·max). Anti-aircraft guns use a quarter of that.
- **Velocity.** `direction·speed + aircraft velocity`.
- **Recoil.** An impulse `massa·speed` per round against the aircraft.

## Convergence
The player's guns are aimed at mission start (`setConvDistance`): machine guns (trigger 0) at
the pilot's machine gun distance, cannons (trigger 1) at the cannon distance (arming.md). With
*d* the distance and the gun's hook at (x, y, z) in the aircraft frame (z up), a round fired
level is flown with the round's drag and gravity until it has covered *r* = *d* (or
√(y² + d²) for guns that converge sideways, `bUseHookAsRel`); its fall *f* there, plus the
aircraft's `LOSElevation` (the sight line's height, default 0.75 m), minus z gives the climb
needed, and the gun pitches up by atan((f + LOSElevation − z)/*r*). Guns with `bUseHookAsRel`
also turn by atan(−y/*d*) towards the centre line. Online players get 400 m; the AI's distance
(`convAI`) is never set in the code we have, so AI guns fire along their hooks.

## Flight
Per step: `v += KV·|v|·v·dt`, `v_z −= 9.8·dt`, with `KV = −1.3462751·kalibr²/(8·massa)` ("realistic
gunnery"; without it there is neither drag nor gravity). A round lives `timeLife` seconds.

## Tracers
- **Near.** Within 500 m of the camera, the tracer mesh (a `.sim`, glowing, additive) is drawn along the
  velocity.
- **Far.** Beyond that, a line of `traceColor` the mesh's length. Rounds are not drawn in their first tick.
- *OpenIL2:* tracer meshes are widened by `max(1, distance/50)` across their axis instead of drawing lines.

## Bombs and rockets
- **Data.** Bomb and rocket weapons (`BombGun*`, `RocketGun*`) set class properties in their static
  initializers (`Property.set(cls, key, value)`): `bulletClass` (the round's class), `bullets`, `shotFreq`,
  `external`, `cassette`. The round class sets:
  - `mesh`, `massa`, `kalibr` (m), `power` (kg TNT), `powerType`;
  - `radius` (bombs default `7.07·√massa`, rockets 0);
  - rockets also `force` (N, default 500), `timeFire` (4 s), `massaEnd` (2.52 kg), `timeLife` (45 s),
    `maxDeltaAngle`.
- **Release.** A slot lets go of a round at most every `1/shotFreq` s. The AI's slots release
  while their trigger is held. The player's bombs (trigger 3) and rockets (trigger 2) go by the
  release modes below.
- **Jettison (`AUX_A`, `Aircraft.dropExternalStores`):** every bomb and torpedo rack (not drop
  tanks, rockets or guided bombs) lets go of all it holds, its bomb-bay doors opening. The
  bombs are jettisoned (`Bomb.setJettisoned`): never armed, they break up where they land
  without exploding or counting as strikes. If no bomb went, the WfrGr 21 rocket tubes are
  dropped instead (`dropWfrGr21`, once): their rockets are gone with them. (OpenIL2 draws no
  pylons, so nothing else changes in sight.)
- **Release modes (the player's; `Controls`):**
  - **Racks in order.** The racks of a trigger are taken in the loadout's slot order. A rack
    hangs on a wing when its hook's chunk name starts with `wing`, on the fuselage when it
    starts with `cf`.
  - **A pass** (`weaponReleaseCycle`): from a starting rack, every rack or every second rack,
    asks for a round from the first one with a round left that the mode doesn't skip, and stops
    there. A cassette rack (`cassette` set) doesn't stop the pass, which goes on to the next.
    A bomb-bay rack (`_BombSpawn…`) also takes a round from the next rack if that rack's hook
    ends in `a`.
  - **Bomb modes** (`BOMB_RELEASE_MODE` cycles them):
    - 0 salvo: every rack empties.
    - 1 single, wings first: one pass over all racks. While both wing and fuselage bombs are
      left, fuselage racks are skipped.
    - 2 single, fuselage first: the same, skipping wing racks while both are left.
    - 3 pairs, wings first, and 4 pairs, fuselage first: one pass over the even racks and one
      over the odd ones, with the same skipping. Whether wing and fuselage bombs are left is
      decided once, before both passes.
    - 5 train: one pass every train delay until the train's amount has dropped or nothing is
      left.
  - **Cycling the bomb mode:** skips mode 2 and mode 4 unless both wing and fuselage bombs are
    left. Skips the train without an intervalometer. Does nothing while a train is dropping or
    with fewer than two bombs. Logs `BombReleaseSalvo`, `BombReleaseSingle` (`…WF`/`…FF` with
    both kinds left), `BombReleasePairs` (`…WF`/`…FF`) or `BombReleaseTrain`.
  - **Intervalometer:** only a bomber (`TypeBomber`) has one, and only with Limited Ammo on.
  - **Train settings:**
    - `BOMB_RELEASE_TRAIN_AMOUNT` adds a bomb to the train, wrapping to 1 past the bombs left,
      and logs `BombReleaseTrainAmount` (`…All` when the train takes all of them).
    - `BOMB_RELEASE_TRAIN_DELAY` steps through 50, 100, 200, 300 … 1000 ms and logs
      `BombReleaseTrainDelay`.
    - Both switch to the train first (logging `BombReleaseTrain`), and need an intervalometer.
  - **Rocket modes** (`ROCKET_RELEASE_MODE` cycles them, with two rockets or more):
    - 0 salvo: a pass over the even and one over the odd rails every 0.1 s, each emptying the
      rail it stops at, until nothing is left.
    - 1 single: one pass over all rails.
    - 2 pairs: one pass over the even rails and one over the odd ones.
    - Logs `RocketReleaseSalvo`, `RocketReleaseSingle` or `RocketReleasePairs`.
  - **A press acts once.** Holding the trigger does nothing more. The bomb sight's automatic
    release holds the bomb trigger, which acts every step.
  - **Defaults** (`setRocketModeDefaults`, `setBombModeDefaults`):
    - Rockets: pairs, or single with four-rocket racks (`RocketGunX4…`).
    - Bombs: pairs. Single with guided bombs or flares. The train with an intervalometer.
    - The train shares the bombs between the route's bombing waypoints (at least one bomb),
      200 ms apart.
  - **OpenIL2 difference:** the salvo's queued rounds leave each rack at its own `shotFreq`.
- **Bombs.**
  - Start with the aircraft's velocity and its axis plus `U(±0.04)` per component, with mass
    `massa·U(1, 1.06)`.
  - The initial spin axis is random, with an angle of `±U(2°, 35°)`, scaled above 60 m/s by
    `(1 − (V − 60)/290)·0.95 + 0.05` (0.05 from 350 m/s).
- **Rockets.** Launch along the aircraft axis at the aircraft's velocity plus 200 m/s along it, keeping a
  third of the vertical body speed. Thrust `force` acts for `timeFire` while the mass falls linearly to
  `massaEnd`. A rocket explodes after `timeLife`.
- **Drag.** With `S = π·kalibr²/4` and `KD(z) = 1 − 9.59387·10⁻⁵z + 3.53118·10⁻⁹z² − 5.83556·10⁻¹⁴z³`: above
  330 m/s `D = KF(v)·KD·S` with `KF(v) = (608.5 − 1.81327v + 0.00165114v²)·v`; below it `D = c·S·1.225·KD·v²/2`
  with `c = 0.06` for bombs and 0.2 for rockets.
  - Bombs: `v += (6·cos α·nose − 7·wind)·D/m·dt`, where `cos α = nose·wind` and `wind` is the airflow
    direction.
  - Rockets: `v += nose·(thrust − D)/m·dt`.
  - Both: `v_z −= g·dt`.
- **Bomb stability.** From 0.35 s: `F = −0.07·D·sin α·wind` (`sin α` taken as 0.08 at `cos α ≤ −0.996`) acts
  at `−0.2·kalibr` along the nose. The spin axis gains `(arm × F)/J·dt` with `J = 0.1·m·kalibr⁴`, is
  multiplied by 0.96 per step, and turns the nose.
- **Impact.** Rounds explode on the ground, on an object, or (rockets) at the end of their life; fuze delays:
  TODO.

## Guided rocket bombs (`RocketBomb`, `RocketHS_293`, `RocketFritzX`)
A round class descending from `RocketBomb` is a guided bomb: the Hs 293 rocket bomb or the
Fritz X. What follows is the Hs 293; the Fritz X's differences are at the end.

**Release and life**
- It drops away with the aircraft's velocity, 3.5 m/s down in the aircraft's frame.
- It lives 30 s (`RocketGunHS_293`'s and `RocketGunFritzX`'s own life), then bursts in the
  air. With radius 0 the burst
  takes 150 m.

**Each step**
- **Mass:** falls from `massa` to `massaEnd` over `timeFire` (12 s).
- **Steering** (by an AI owner). The target is the ground unit the owner was attacking at
  launch, aimed 2.5 m above it. The rocket's frame has its nose along its flight and wings
  level.
  - With the target no more than 10 m behind the nose, each axis gets a nudge of 0.002 rad per
    runtime tick (0.03 s) where the target lies more than the dead band off. The dead band is
    `10 − 8·skill·health/3` m (skill 0–3, health 0–1).
  - A nudge sideways or up/down adds `speed·0.002` across its flight per tick and costs 0.08 %
    of its speed.
- **Lift:** the wings hold up `0.0018·speed·g·dt·massa/mass`. While the motor burns (until
  `timeFire`), another `0.032·g·dt·massa/mass`.
- **Speed kept:** after steering and lift, the speed is put back to what it was (less the
  steering loss).
- **Flight** (`updateRocketBomb`):
  - motor thrust 17.5 kN from 1 s after release until `timeFire`;
  - drag `0.2·S·1.225·kd(z)·v²/2` below 330 m/s, else as for rockets, where `S` comes from
    `kalibr`;
  - gravity;
  - the nose follows the velocity.
- **Owner lost:** steering stops while the owner is dead, bailing out, has lost its pilot, or
  can no longer fight. The bomb bursts in the air (`doExplosionAir`) only once the owner is
  gone from the world.

**The Fritz X** (`RocketFritzX`: 1,568 kg throughout, `kalibr` 1.2, 650 kg TNT):
- **Steering:** it aims at the target itself, not 2.5 m above it, and is nudged at 0.9 of the
  Hs 293's rate. Nudges cost no speed.
- **Dead band:** `10 − 10·skill·health/3` m.
- **Flight:** no wing lift and no motor (its `force` is 2 N); it falls under drag and
  gravity.

Bombs dropped by the player fly unsteered: OpenIL2 has no controls for steering them.

## Torpedoes

A bomb whose round class descends from `Torpedo` is a torpedo. Its class properties are:
`velocity` (running speed, m/s), `traveltime` and `armingTime` (s, truncated to whole
seconds), `startingspeed` (added along the nose on release), and `dropSpeed` (km/h) and
`dropAltitude` (m), which the AI uses.
- It falls like a bomb. On meeting the water it enters it: the vertical speed is dropped and it
  runs on at the surface. On land, or against an object before it reaches the water, it breaks
  up without exploding.
- In the water its speed eases to `velocity` by 1 % a tick either way, and it runs straight.
- It explodes on a ship's hull (the ship's mesh boxes seen from above, 2 m wider) or a map
  object, if it has been in the water for its arming time. Before that it breaks up. It also
  explodes, harmlessly, when its travel time ends or it leaves the water.
- **Gyro** (`interpolateTick`). In the water the torpedo has a gyro angle that moves toward
  its setting by a turn rate each runtime tick (0.03 s):
  - The setting comes from the aircraft that dropped it (`TypeHasToKG`, see `ai.md` maneuver
    73) and is otherwise 0.
  - Each tick the torpedo moves along its velocity turned by the whole gyro angle (positive is
    to the right). The velocity itself is never turned.
  - Once the angle equals its setting exactly, as a 32-bit float, the torpedo moves along its
    velocity unturned. This is always the case at setting 0. Otherwise the angle goes on
    stepping across the setting, so the course stays turned.
  - The turn rate is 0.1° a tick.
  - Salvo spread (half the spread angle times the round class's `spreadDirection`) changes
    nothing: no torpedo class sets `spreadDirection`.
- **Circling torpedoes.** These slow to an entry speed in the water, and their turn rate drops
  each tick to a floor. They ignore any setting and turn one way for ever, so they run in
  circles:

  | Class | Entry speed | Turn rate (°/tick) | Drop a tick | Floor | Way |
  |---|---|---|---|---|---|
  | `BombTorpFFF1` | 5.2 m/s | 0.12 | 7.8·10⁻⁶ | 0.0084 | left |
  | `BombTorpFFF` | 5 m/s | 0.1 | 10⁻⁵ | 0.05 | right |
  | other `BombParaTorp` | 5 m/s | 0.08 | 10⁻⁵ | 0.05 | right; left for `BombTorp45_36AV_A1` |

  As above, each tick moves the torpedo along its velocity turned by the gyro angle.
- Not modelled: the `FragileTorps` difficulty checks on entry speed and angle.

## Bomb sights (`TypeBomber`, `Scheme…Bomber…`)
Level bombers carry a sight (`TypeBomber`); each family (`Scheme2BomberLotfe7C` for the
Lotfe 7C, `Scheme2BomberOPB1` for the OPB-1, `SchemeBomberNorden`, the Type 90…) has its own
steps and limits, and some aircraft their own sight on top (the He 111 H-2's BZG 2). OpenIL2
models one sight after the Lotfe 7C and OPB-1 pattern for every aircraft with a bombardier
station. Its state, read by the bombardier cockpits: forward angle (`fSightCurForwardAngle`,
degrees from straight down), the angle the bombs need (`fSightSetForwardAngle`), side slip
(`fSightCurSideslip`), altitude (`fSightCurAltitude`, m), speed (`fSightCurSpeed`, km/h true),
distance (`fSightCurDistance`, m ahead along the ground) and automation (`bSightAutomation`).

- **Bomb throw**: the drop distance for altitude h and speed v is the aircraft's ballistic
  table where it has one (`getBombDist`), else v·√(2h/g) (`v·√(0.2038736·h)`); the angle the
  bombs need is atan(distance / h).
- **Simple sights** (Realistic Bombsights off): every tick the altitude is the aircraft's height
  above the ground where the needed angle's line meets it, the speed the aircraft's, so the
  needed angle is always right. Toggling automation or resetting the distance moves the sight
  to it.
- **Realistic sights**: altitude (Increase/Decrease Sight Altitude, 10 m steps, 100…10000 m;
  reset 850 m) and speed (2 km/h steps, 100…700 km/h; reset 150 km/h) are set by hand and the
  needed angle follows them, so the bombs fall where the settings, not the aircraft, say.
- **Distance** (Increase/Decrease Sight Distance): the forward angle in 0.5° steps, −20…80°;
  the distance follows (altitude · tan angle). Changing it switches automation off. The log
  shows `BombsightElevation`.
- **Side slip** (Sight Right/Left): 1° steps within ±45° (the OPB-1's); the log shows
  `BombsightSlip`.
- **Automation** (Bombsight Automation On/Off): with it on the sight tracks the target set
  under the reticle: the distance shrinks with the speed each tick and the forward angle
  follows; once the distance falls below the drop distance the sight releases the bombs once
  (`bombsightAutoPickle`: bomb trigger held, log `BombsightBombdrop`), and at distance 0
  automation switches off. The log shows `BombsightAutomationON`/`OFF`. The original's
  Lotfe needs 850 m of altitude for automation; OpenIL2 has no such floor.
- The sight's keys work from the bombardier's station and from the pilot's seat.

## Fuzes (`Fuze`, `Fuze_EL_AZ`, Bomb Fuzes on)
A bomb class may list fuze classes (`fuze`). Each fuze class gives `type` (0 instant, 1 delay,
2 low level, 3 long delay, 4 electric, 5 electric (sea), 6 electric long delay, 7 electric air
burst, 8 barometric), `armingTime` (ms, 2000 without it), `airTravelToArm` (m), its delays
(`fixedDelay`, or `minDelay`…`maxDelay`), `dateStart`/`dateEnd` (yyyymmdd) and
`fuzeSelectionMode`. OpenIL2 reads them from the installed classes.
- **Choice (`Fuze.selectFuze`):**
  - The bomb takes the last of its fuzes of the chosen type that is in service on the mission's
    date and accepts the bomb delay.
  - Failing that, it takes the first fuze, or, when type 1 or 2 was asked for, the last fuze of
    the other of those two. The delay is then brought into that fuze's range, or to the nearest
    of its fixed delays.
  - The player's type is the arming screen's choice (`UserCfg.fuzeType`, kept as `fuzeType`
    in `arming.ini`); AI bombs ask for type 0.
- **Arming screen:** with Bomb Fuzes on and a loadout whose bombs list fuzes, it shows "Bomb
  Fuze Type" (`neta.BombFuze`, at 659/484 with the box at 822/484). The box offers the types of
  the fuzes in service on the mission's date (`arming.FuzeType_<n>`), or the first fuze's type
  if none is. The original also swaps the Bomb Delay field for a list of the fuze's delays
  (`addDelayValues`); OpenIL2 keeps the Bomb Delay field.
- **Armed or not, at impact (`isFuzeArmed`):** with `airTravelToArm` 0 the fuze is always
  armed; with it set, once the bomb has travelled that far; without it, once `armingTime` has
  passed since release.
- **Electric fuzes (`Fuze_EL_AZ`):**
  - **Modes:** instant, short delay and long delay. Each fuze class's code gives, per mode, a
    window in which its capacitor charges (`getProbableArmingMin`/`Max`, ms) and a detonation
    delay (`getDetonationDelay`). OpenIL2 runs that code from the installed classes.
  - **Arming:** before the window the fuze isn't armed; after it, it is; inside, it is armed
    with probability `(t − (max − min))/(max − min) + 0.1`. Not armed in the instant or short
    mode, it tries again in the long-delay mode (`switchToBackupMode`), whose delay then holds;
    not armed in that mode either, the bomb is a dud.
  - **Mode switch:** `AUX_B` (`AircraftLH.auxPressed(2)`; unbound) cycles instant → short →
    long for the player's bombs, with "EL_AZ_Mode_Short", "EL_AZ_Mode_Long" or
    "EL_AZ_Mode_Instant" in the control log. Each bomb keeps the mode it was released in. The
    mode's delay becomes the bomb delay.
