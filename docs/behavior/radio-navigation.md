# Radio navigation (`AircraftState.setBeacon`, `Cockpit.updateBeacons`, `BeaconGeneric`)

With Realistic Navigation Instruments the player tunes the radio to the beacons on their side's
list (`map-pad.md`, "Radio beacons"). The cockpits' radio compasses and blind-landing
instruments read what the radio hears. Without that difficulty, the same instruments point at
the next waypoint.

## Tuning (`BEACON_PLUS`, `BEACON_MINUS`)
Both keys are unbound by default. They work only with Realistic Navigation Instruments, while
the pilot's or a navigator's cockpit is in use (`bWantBeaconKeys`, set by `CockpitPilot` and
`CockpitAuxiliary` on focus), and only if the side's list is not empty.

- **Channels:** 0 means no beacon; 1…n are the list's entries.
- **Plus:** moves to the next channel, wrapping from n to 0.
- **Minus:** moves to the previous channel, wrapping from 0 to n.

**Rotating YG beacons.** Only aircraft with a ZB receiver can use them (`hasPlaneZBReceiver`).
These are the A-20, B-17, B-24, B-25, F2A, F4F, F4U, F6F, Fulmar, Mosquito, PBY, SBD, Seafire
III, Seafire IIIF, Swordfish and TBF families, flown for Britain, the USA or New Zealand.

Without a ZB receiver, a step that lands on a YG beacon looks for the nearest channel that is
not one:
- It searches downwards when the step wrapped from 0 to n, upwards in every other case.
- It stops at the list's ends; if it finds none, the radio goes to channel 0.

**What the radio is set to listen to,** with the control-log message (`hudLogBeaconId`; each
message replaces the last):

| Channel | Message | Listens to |
|---------|---------|------------|
| 0 | `BeaconNONE` | nothing |
| Lorenz blind-landing beacon | `BeaconBA` + identifier | the Lorenz beam |
| YG beacon | `BeaconYG` + identifier | the YG beacon |
| broadcasting station | `BeaconRS` + the station's name (`getStationID`, e.g. "Radio Moscow") | the station |
| any other beacon | `BeaconND` + identifier | the beacon (non-directional) |

**Friendly radio while tuned.** At channel 0, a Lorenz beacon or a YG beacon, the radio is back
on the friendly frequency. Tuning to a station or a non-directional beacon in an aircraft with
one pilot or one engine switches the radio off (`ordersTree.setFrequency(null)`).

While the radio is off:
- no radio voices are heard;
- every line of the orders menu is greyed;
- opening any orders page past the main menu sets the radio back to channel 0.

## What the cockpit hears (`updateBeacons`, every frame)
**The beacon followed** (`Cockpit.getBeacon`):
- **YG beacons:** none is followed; the radio compass rests.
- **Decoys:** the other side's decoy `Meacon`s form a list of their own, in mission order, at
  most 32. A decoy at the same position in that list as the tuned beacon wins if it is alive and
  closer than the beacon, or if the beacon is dead. Lorenz beacons are never decoyed.
- **Emitting point:** the beacon's position, 20 m above the ground.

**Non-directional beacons and stations** (`listenNDBeacon`). Each frame the cockpit computes:
- **Bearing:** the bearing from the aircraft to the beacon, relative to the nose, folded into
  −90…90° (a radio compass cannot tell front from back).
- **Range value:** `BeaconGeneric.getSignalAttenuation` (below), 0 for a perfect signal and 1
  for none.
- **Terrain and night error:** about every 50th frame (a 2 % chance per frame), a new error is
  drawn (`getTerrainAndNightError`, below) and added to the bearing.
- **Volume:** `v = floatindex(cvt(1 − range, 0, 1, 0, 9), volumeLogScale)`. The table is
  `Cockpit`'s ten-step log scale, read from the installed class.
- **Needle:** `v × bearing + (rnd − 0.5) × range`.

With no beacon followed, or a dead one, the range value is 1 and the needle 0.

**Signal attenuation.** For an emitting point P and the aircraft at distance d:
1. **Terrain samples.** 20 new samples per frame go into a ring of 500 kept between frames. Each
   one, at distance `s = slot · d/500` from P along the line to the aircraft, takes how far the
   terrain (water counts as 0 m) rises above that line.
   - The line's height at the sample follows the earth's curvature (radius 6 371 000 m), between
     P's height and the aircraft's altitude.
2. **Shadow sum.** Walking the ring in order, every sample higher than a non-zero one before it
   adds `sample · d/500 + d/500 · (sample − previous)`. The sum is then scaled by 0.166666.
3. **Mountain sampling.** 10 more points of a 50 × 50 grid, 800 m apart and centred on the
   aircraft (±20 km), are sampled each frame, weighted from 1 at the centre to 0.5 at the edge.
   - Each quadrant's (NE, SE, SW, NW) mean is added to that quadrant's previous value before
     dividing by 625, so the old value fades by that factor each frame.
4. **Radio horizon.** `lineOfSightDelta = (√(12.476·hP) + √(12.476·hA))·1000 − d`, with hP and
   hA the heights of P and the aircraft.

**Combining.** A non-directional beacon and a station combine the same way:
`range = cvt((shadow + horizon) × n, 0, S, 0, 1) + cone + floatindex(cvt(d × n, 0, D, 0, 6), prop)`,
capped at 1. The two differ in these values:

| | horizon (when lineOfSightDelta < 0) | night factor n | S | D |
|---|---|---|---|---|
| Beacon | −2 × lineOfSightDelta | `cvt(sun z, −0.2, 0.1, 0.75, 1)`, plus up to 0.2 one frame in ten near the horizon | 7 000 000 | 270 km |
| Station | −3 × lineOfSightDelta | `cvt(sun z, −0.2, 0.2, 0.4, 1)`, plus up to 0.3 one frame in five near the horizon | 6 000 000 | 300 km |

- "Near the horizon" means sun z between −0.1 and 0.1.
- The cone of silence is `1 − cvt(atan2(d − dh, dh), 20°, 40°, 0, 1)`, where dh is the
  aircraft's height above P.
- `prop` is `BeaconGeneric`'s seven-step propagation table, read from the installed class.
- While n < 1, the night error becomes `cvt(range, 0.65, 1, 0, 1)`; otherwise it is 0.

**Terrain and night error.**
1. Take the quadrant with the highest mountain value; its direction is NE −45°, SE 45°,
   SW 135° or NW −135°.
2. Its strength is `cvt(value, 15, 1400, 0, 1) × cvt(altitude, 3000, 15000, 1, 0)`.
3. **Terrain sign:** −1 when the aircraft's yaw exceeds that direction, 1 otherwise, and 0 one
   time in a hundred.
4. **Night sign:** flips one time in 140, becomes 1 at random below 0.13, and 0 above 0.97.
5. The error is `terrain sign · (strength · 30 ± strength · 8) + night sign · (night error · 30 ± night error · 5)`.

**Lorenz beam** (`listenLorenzBlindLanding`, `LorenzBlindLandingBeacon.rideBeam`). With the
aircraft at horizontal distance r from the beacon and height h above it:
- **Cone of silence:** `cone = cvt(atan2(r, h), 20°, 40°, 0, 1)`.
- **Out of range:** beyond 35 km there is no signal.
- **Terrain:** if the ground blocks the line from the emitting point to the aircraft, the
  signal is `cvt(width of the ground in the way, 0, 5000 m, 1, 0.1)`; otherwise it is `cone`.
- **Distance fade:** either way the signal is multiplied by `cvt(r, 0, 35 km, 1, 0)`.
- **Beam angle:** the bearing from the beacon to the aircraft against the beacon's course,
  less 90°.
  - Beyond ±90° the aircraft is behind the beacon; the angle folds back, and nothing counts as
    on the approach.
  - The needle value is 18 × the angle (−18 × behind) × `cone`.
- **Markers:** in front, with the runway 1700 m long (2300 m when the inner marker distance
  exceeds 500 m), the aircraft is on the inner (or outer) marker within 10° of the beam and
  85 m of `marker distance + runway`.
  - The distances come from `technics.ini`'s `InnerMarkerDist` and `OuterMarkerDist`.

## Instrument answers (`Cockpit` helpers the cockpit classes call)
- **`getBeaconDirection()`:**
  - on a Lorenz beam: the needle value;
  - otherwise, with Realistic Navigation Instruments and beacons on the side's list: the
    radio-compass needle;
  - else 0.
- **`getBeaconRange()`:**
  - on a Lorenz beam: `7.0422 × (1 − signal)`;
  - otherwise, with Realistic Navigation Instruments: the range value plus up to 20 % of it at
    random;
  - else 1.
- **`getGlidePath()`** (Lorenz only, else 0):
  1. The glide point lies on the beam 1700 m (± (1 − signal) × 100 m at random) inside the
     beacon, 10 m above it.
  2. The answer is `(3° − elevation angle from the glide point) × signal`, clamped to ±1.
- **`isOnBlindLandingMarker()`:** on the inner or outer marker.
- **`waypointAzimuth(noise)` and its `Invert` / `InvertMinus` forms:**
  - with Realistic Navigation Instruments: the heading bug;
  - otherwise: the direction to the current waypoint, with noise added at random up to ±noise.
  - The plain form is `atan2(dx, dy)`, `Invert` is `atan2(dy, dx)` and `InvertMinus` is
    `atan2(−dy, dx)`, in degrees, brought into −180…180 by steps of 180°. The original steps
    by 180°, not 360°, and OpenIL2 does the same.
  - With no waypoint the answer is 0.
- **`radioCompassAzimuthInvertMinus()`:** with Realistic Navigation Instruments and beacons on
  the side's list, it is updated every other call (the call in between repeats the last
  answer):
  - The `InvertMinus` direction to the followed beacon, plus the terrain and night error.
  - Then, if the range value is over 0.99, the aircraft's azimuth instead.
  - Otherwise ± (range value × 30)° at random is added.
  - With no beacon followed: the azimuth.
  - Without beacons on the list: the azimuth.
  - Without the difficulty: the `InvertMinus` direction to the current waypoint.

OpenIL2 answers these calls for every cockpit class that doesn't override them.

## The receiver's sounds (`SndAircraft` morse effects, `aircraft.morse` presets)
Heard only while a cockpit is in use. The loudness follows `(music volume + 1) / 15`; OpenIL2
keeps the original's default music volume of 8. Tuning stops every sound below
(`stopMorseSounds`).

- **Non-directional beacon:**
  - In the first half second of every minute, when no identifier is already playing, the
    beacon's identifier is keyed in morse, one `Morse_<letter>` sample after another, at
    `v × loudness × 0.75`.
  - **Show Morse As Text** (Misc Settings, `showMorseAsText`, off by default): each letter
    played at 0.1 or louder is also shown as the training line, as "Morse: K  — · —" (the
    character, two spaces, its dots `·` and dashes `—` with spaces between). The line is
    cleared when the identifier has been keyed. A multiplayer server may forbid it
    (`allowMorseAsText`).
  - Otherwise the carrier (`BeaconCarrier`) plays at 0.85 × `level`, with `BeaconStatic` at
    `(0.3 − level) × 3.333`. Here `level = v × loudness × 0.75 − rnd × range`.
- **Station:** two static loops (`RadioStatic`, `RadioStatic2`) drift in level by 0.1 steps
  at random. The louder of the two is set to `(0.5 − v × loudness) × 2` each frame. The
  station's music plays at `v` × the music volume. See sound.md, "Music".
- **Lorenz beam:**
  - The level is `cvt(2 × signal, 0, 0.75, 0, 1.2) − rnd × (0.5 − signal)`.
  - Within 0.3° of the beam, the steady tone (`Lorenz_Solid`) plays at that level.
  - Otherwise dots (`Lorenz_Dot`) at `cvt(angle, −6, 3, 0, 1)` and dashes (`Lorenz_Dash`) at
    `cvt(angle, −3, 6, 1, 0)` times the level, all dots past 12° and all dashes past −12°.
  - The marker tones (`Lorenz_Inner_Marker`, else `Lorenz_Outer_Marker`) play at full level
    over a marker.
- **YG beacon:** a 30° beam sweeps round every 30 s.
  - **Within 15° of the aircraft's bearing from the beacon:**
    - `Static` plays at half of `(1 − range) × (15 − off) / 15`. The range is a YG variant of
      the attenuation: `cvt(shadow, 0, 500 000, 0, 1) + cvt(lineOfSightDelta, −10 km, 0, 1, 0)
      + floatindex(cvt(d, 0, 190 km, 0, 6), prop)`, from 40 m above the beacon.
    - At each whole degree of the sweep divisible by 13, a letter is keyed:
      - in the first 30 s of every five minutes, the identifier's two letters in turn;
      - otherwise the sector's letter of `DWRKANUGMLFS`.
  - **Elsewhere:** the static stops.

## Not in OpenIL2 yet
- A server's `allowMorseAsText` (OpenIL2 shows the morse in multiplayer too).
- Hayrake carrier beacons.
- Lightning's interference.
- Dead beacons: OpenIL2 doesn't place the beacon objects in the world, so they never die.
- Sharing the tuned channel with other players (`netToMirrors` 41).
