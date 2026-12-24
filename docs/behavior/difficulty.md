# Difficulty settings

The runtime's `DifficultySettings`: 44 flags, one bit each of a 64-bit value. A pilot's
`settings.ini` keeps one value for single player (`[difficulty] single`) and one for
multiplayer (`net`); a missing value is 0, every flag off. Servers send theirs in the server
parameters; campaigns keep their own. OpenIL2 keeps the single-player value in its data
directory (`difficulty.ini`, `[difficulty] single <value>`), defaulting to Normal, and passes it
to every flight it starts (`--difficulty <value>`).

## Bits
In order from bit 0: Wind & Turbulence, Flutter, Stalls & Spins, Blackouts & Redouts, Engine
Overheat, Torque & Gyro Effects, Realistic Landings, Takeoff & Landing, Cockpit Always On, No
Outside Views, Head Shake, No Icons, Realistic Gunnery, Limited Ammo, Limited Fuel,
Vulnerability, No Padlock, Clouds, No Map Icons, Separate Engine Start, No Instant Success, No
Minimap Path, No Speed Bar, Complex Engine Management, New Clouds Render, Reliability, G Limits,
Realistic Pilot Vulnerability, Realistic Navigation Instruments, No Player Icon, No Fog of War
Icons, Bomb Fuzes, Fragile Torpedoes, No Enemy Views, No Friendly Views, No Sea Unit Views, No
Aircraft Views, No Own Player Views, Realistic Rocket Spread, Shared Kills, Shared Kills
Historical, No Ground Padlock, Realistic Bombsights, 24-bit Skins (bit 43).

Presets:
- Easy: Vulnerability, Clouds, New Clouds Render, No Fog of War Icons.
- Normal: Wind & Turbulence, Flutter, Stalls & Spins, Blackouts, Engine Overheat, Torque & Gyro,
  Realistic Landings, Takeoff & Landing, Head Shake, No Icons, Realistic Gunnery, Limited Ammo,
  Limited Fuel, Vulnerability, Clouds, No Map Icons, No Instant Success, Complex Engine
  Management, New Clouds Render, Reliability, G Limits, Realistic Pilot Vulnerability, Bomb
  Fuzes, Fragile Torpedoes, Realistic Bombsights.
- Realistic ("Hard"): bits 0–42, every flag but the 24-bit skins.

Rules of the screen: with No Outside Views on, the five "No … Views" flags are set and cannot be
changed; Shared Kills Historical can only be on with Shared Kills.

## Screen (`GUIDifficulty`)
Dialog at 92,32 832×736 on the 1024×768 grid; a vertical separator at 360,32 (560 high) and a
horizontal one at 32,640 (768 wide). Page lamps at x 56 and y 53 + 56·n for Flight Model,
Weapons & Stores, Views, Icons & Map and Misc (labels at x 96, y 28 + 56·n); the page shown has
the green lamp. The page's switches (`GUISwitchBox3`, 112×54: `staticelements` 80,172 on and
80,116 off; disabled `basicelements` 141,14 on and 141,82 off) are centred at x 488 and
y 52 + 56·n, labels at x 528; the 24-bit skins switch sits at 56,612 with its label at 96,588
(Misc page). Bottom: Back (red lamp, 56,682) and the presets Easy 392, Normal 584, Hard 776 at
y 682, labels right-aligned before them. Pages:

| Page | Switches |
|---|---|
| Flight Model | Separate Engine Start, Complex Engine Management, Engine Overheat, Torque & Gyro, Flutter, Stalls & Spins, Blackouts, G Limits, Reliability |
| Weapons | Realistic Gunnery, Limited Ammo, Limited Fuel, Bomb Fuzes, Fragile Torpedoes, Rocket Spread, Realistic Bombsights |
| Views | No Outside Views, No Own Views, No Enemy Views, No Friendly Views, No Aircraft Views, No Sea Unit Views, Cockpit Always On, No Speed Bar, No Padlock, No Ground Padlock |
| Icons | No Map Icons, No Player Icon, No Fog of War Icons, No Minimap Path, No Icons |
| Misc | Vulnerability, Realistic Pilot Vulnerability, No Instant Success, Takeoff & Landing, Realistic Landings, Realistic Navigation Instruments, Shared Kills, Shared Kills Historical, Head Shake, Wind & Turbulence, Clouds, 24-bit Skins |

It opens from the briefing's Difficulty lamp and the Quick Mission Builder's.

## Effects
What the runtime does with each flag, and what OpenIL2 does so far:
- Takeoff & Landing off (`Mission.prepareWingTakeoff`): the player's flight's first waypoint, if
  a take-off, becomes a flying waypoint at the same place, at the next waypoint's height and
  speed (1000 m, 300 km/h when that is a landing or missing); its other take-off waypoints go
  (in multiplayer every flight's; flights taking off from the same spot are spread 200 m apart
  along x). Done.
- Limited Fuel off: the engines burn no fuel (`Motor.computeFuel` is skipped). Done.
- Limited Ammo off: guns and racks do not run out. Done.
- Vulnerability off: the player's aircraft takes no damage from rounds, blasts and collisions.
  Done (the airframe's damage entry points).
- Engine Overheat, Complex Engine Management: the engine model's overheating and the pilot's
  mixture and pitch handling. Done (`Sim.engine_overheat`, `Sim.complex_engine`).
- No Outside Views, No Own Player Views: no outside view of the own aircraft (F2, F3); No
  Aircraft Views: no view of other aircraft (F8). Done.
- No Enemy Views, No Friendly Views (`isValidViewActor`): F8 passes over the AI aircraft of
  the other side, resp. of the own side (and over aircraft already gone). Remote players are
  not filtered yet; No Sea Unit Views has nothing to act on, as OpenIL2 has no ship views.
- No Speed Bar: the speed bar's altitude and speed lines are not drawn (the heading stays;
  docs/behavior/cockpit.md, "Speed bar"). Done.
- No Icons off: aircraft get icons and off-screen pointers (docs/behavior/cockpit.md, "Aircraft
  dots and icons"). `--mark-enemies` adds OpenIL2's own enemy markers. Done.
- The flight model's flags: see "Flight model flags".
- Separate Engine Start: the engine key (`AIRCRAFT_TOGGLE_ENGINE`) does nothing when several
  engines are selected and the first of them is stopped: each engine is started on its own
  (docs/behavior/controls.md "Engine selection"). Done.
- Realistic Gunnery: off, the player's rounds fly with neither drag nor drop (`bulletAG`,
  `bulletKV` 0), and a round that misses every model still hits an enemy whose centre it passes
  within half its collision radius: it strikes the nearest part (OpenIL2: the first part on the
  line from where it passed towards the centre) at twice its speed (`CollideEnvXY` arcade
  flag, `Bullet.collided`); the player's guns don't kick the aircraft (`gunMomentum` only
  when on). For every bomb (the world's setting, `Ballistics`): off, no air forces act on a
  falling bomb; on together with Wind & Turbulence, a bomb faster than 35 m/s meets the air
  relative to the steady wind. Done.
- Bomb Fuzes (the world's setting, every bomb): a bomb striking before its fuze armed is a dud
  (`Bomb.isArmed`). Bombs that list fuzes (SC 50, Parafrag 8) arm as their fuze does
  (docs/behavior/weapons.md, "Fuzes"); every other bomb has a generic fuze armed after 1 s
  below 75 kg, 2 s from 75 kg. Torpedoes and rockets have none. Done.
- Fragile Torpedoes (aircraft's torpedoes, not parachute torpedoes): on entering the water a
  torpedo breaks up when faster than its `impactSpeed` (m/s), or when its entry angle is above
  `impactAngleMax`, below `impactAngleMin` (degrees) or within 8° of vertical; each value from
  the nearest class in its chain, 1 without one. AI aircraft get 20 % more room (minimum ×0.8,
  maximum and speed ×1.2). The player's control log says "TorpedoBrokenOnEntryIntoWater" (too
  fast) or "TorpedoFailedEntryIntoWater" (the angle); always, a running torpedo that meets a
  target before it armed logs "TorpedoDidNotArm", and one that strikes "TorpedoHit". Done.
- Realistic Pilot Vulnerability (every aircraft, read by the aircraft classes' `hitPilot`
  and `AircraftState`): on, a crew hit can also start bleeding (a further point of injury
  every 120/n s) and wound the pilot's arms (roll and pitch authority × 0.6) or legs (yaw
  × 0.2); off, hits only injure. The aircraft class code OpenIL2 interprets reads every
  `diffCur` field from the flight's difficulty (`difficulty::WORLD`). Done.
- Rocket Spread and Realistic Bombsights: no code in this version reads Rocket Spread. The
  bombsight flag is read by the bombers' sight code: off, the sight sets its altitude and speed
  itself (`weapons.md`, "Simple sights"). Done.
- No Instant Success (`GUICampaignStat`, `GUIDGenDeBriefing`): a mission counts as complete when
  the player came through and the primary objectives were met or the flight lasted more than
  20 minutes; with the flag off, coming through is enough. Done.
- Shared Kills (`World.onActorDied`): on, a kill also names an assister (the friendly aircraft
  that did the most other damage, at least half the killer's), and a player who killed with an
  assister or assisted gets half the kill and half its score; off, there is no assister: the
  killer's kill is whole. Done.
- Shared Kills Historical (`World.sharedKillUsers`): with Shared Kills on, a kill of an aircraft by
  an aircraft is shared only when both the killer's and the assister's regiments belong to Finland,
  Britain, Hungary, Poland, Romania, Russia, New Zealand or the USA (countries `fi gb hu pl ro ru rz
  us`, the air forces that counted shared victories); otherwise the killer's kill is whole. Done.
- No Padlock: the padlock key does nothing (docs/behavior/cockpit.md "Padlock"). Done.
- Realistic Navigation Instruments: the cockpits' instrument code reads it
  (`useRealisticNavigationInstruments`: e.g. compass repeaters showing the course to the waypoint)
  and the map pad drops the line to the next waypoint. Ground control's vectors to home and target
  only come within the radio horizon and 90 km, and late (docs/behavior/controls.md "Radio
  orders"). The radio beacons can be tuned with `BEACON_PLUS` and `BEACON_MINUS`
  (docs/behavior/radio-navigation.md).
- Clouds: on, the mission's clouds are drawn (docs/behavior/weather.md "Clouds"); off, none.

## Flight model flags (`RealFlightModel`)
They act on the player's aircraft only (the AI flies its own flight model).
- Stalls & Spins off: the stall and spin model is skipped (the spin coefficient is only kept in
  its bounds, the wing halves keep their lift); the fin's side force counts twice; after the
  rate damping the pitching moment gains half the lift times sin |angle of attack|, and above
  20 m/s forward airflow the yaw rate gains the sideslip angle (degrees) times the step.
- Torque & Gyro Effects off: the propeller swirl's side component (`addVside`) is left out of
  the wing halves' and the tail's flow, and the engines' gyroscopic moment is not added.
  On, the player's aircraft feels each piston engine's propeller as a gyroscope
  (`Motor.getEngineGyro`): the moment is the body rotation rate crossed with (I·ω·reduction,
  0, 0), I = PropMass·diameter²·0.083, the sign flipped for right-hand propellers, scaled in a
  stall by (1 − 0.2·(α − α_crit), at least 0.2) over the turbulence factor. AI aircraft never
  feel it.
- Flutter: on, beyond the allowed speed parts flutter off and above 310 m/s indicated, or with
  an excessive aerodynamic force, the airframe fails ("CF"); off, none of it.
- G Limits: on, the limit load follows the mass (`ReferenceForce` over the full mass, less the
  pylons' share unless a bomber), loads beyond the ultimate load (+2–4 g at random) or below the
  negative limit (−1–2.5 g) break a wing with a 2 % chance per step, and loads beyond the limit
  for more than 0.85 s fatigue the airframe (safety factor, allowed speed, sensitivities). Off,
  the limits stay as loaded and only beyond 13.5 g can a wing break (2 % per step), and only
  when flutter is on (`cutWing` acts with either flag).
- Wind & Turbulence: on, the world's wind enters the airflow (docs/behavior/weather.md "Wind"):
  the player's aircraft with gusts and turbulence, AI aircraft in the air with the steady wind.
- Blackouts & Redouts (`calcOverLoad`, `OverLoad`): the load beyond level flight along the
  pilot's spine, *e* = body-z load in g − ½·(body z of the world's up) − ½ (0 on the ground).
  Beyond 2.2 the excess *d* = *e* − 2.2 drains a 4-second tolerance at 0.8·*d* per second (it
  refills at 1 per second); once spent the depth is min(0.28·*d*, 0.8). Below −1.5 the excess
  (at least 0.84) drains the other tolerance at 1.2·*d* (refilling at 0.3 per second) and the
  depth is −0.37·*d*. Above 2.3 the excess also builds a knock-out time (0.75·*d* per second
  up to 18.4, or *d* per second up to 16.1 for negative load, both falling at 1 per second):
  beyond 14.03 the depth is 3.5 (black-out), beyond 10.81 −0.88 (red-out). The view's depth
  follows at 0.3 per second in and 0.2 out. The controls keep 1 − (depth − 0.8) of their
  authority beyond 0.8 and 1 + (depth + 0.4) below −0.4, times the pilot's health. Drawing:
  for a positive depth the view darkens from a ring 1.48 half-screens out towards the centre
  (with the depth tripled: up to 1 the ring's brightness falls to half, up to 2 to none, then
  the centre follows); for a negative one a red tint of 1.2·|depth| (plus the pilot's wounds)
  covers it, the colour (1 − x, 0, 0) at opacity x; wounds alone tint it the same way.
- Realistic Landings (`Gear`), the player's aircraft only: off, ground strikes do no harm
  (`landHit`: belly, tail and engine points scraping, gear legs; `testPropellorCollision`:
  propeller strikes) and every surface counts as smooth (`plateFriction` returns 0.2 instead of
  the surface's: 0 concrete, 0.8 packed earth, 5 rough, the default grass). On, the crash of a
  player sinking faster than 20 m/s can also end in an explosion (`processingCollisionEffect`):
  on land (not water), each tick its speed into the ground exceeds 20 m/s has a 2 % chance, once
  a flight, to set it burning (fire and heavy black smoke, `FireGND` and `BlackHeavyGND`) and
  blow it up 20–50 s later, at once if the first bomb rack still holds bombs. (OpenIL2 takes the
  vertical speed for the speed into the ground.)
- Head Shake: the cockpit view moves with the aircraft's motion and shakes with the airframe
  (docs/behavior/cockpit.md "Head shake"). Done.
- Reliability (`Motor.computeReliability`), the player's engines: each running engine may fail
  every tick. Piston engines: the load z = coolMult·throttle·ω/ω_WEP (throttle over 1.1 with
  boost; coolMult the supercharger's manifold pressure over its threshold, or the ram pressure
  ratio without one), chance z⁴·dt·1.4248·10⁻⁵; a failure is one of twenty: ten a cylinder,
  one each magneto, two the engine dies, one it seizes, two the pitch gear jams, three an oil
  leak. Other engines: throttle⁴·dt·6.198·10⁻⁵; two in ten smoke (engine hit 3), else 0–3
  cylinders' worth of power lost. Done.
