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
- No Speed Bar: the speed bar text is not drawn. Done.
- No Icons off: aircraft get icons. OpenIL2 marks the enemy aircraft (the dogfight's markers),
  always with `--mark-enemies`. Done.
- The flight model's flags (Stalls & Spins, Torque & Gyro, Wind & Turbulence, Flutter, G
  Limits, Blackouts, Realistic Landings, Head Shake, Reliability): see "Flight model flags".
- Not yet: Separate Engine Start, Realistic Gunnery, Bomb Fuzes, Fragile Torpedoes, Rocket
  Spread, Realistic Bombsights, padlock, map icons, Realistic Pilot Vulnerability, No Instant
  Success, Realistic Navigation Instruments, Shared Kills, Clouds, the per-kind view flags.
