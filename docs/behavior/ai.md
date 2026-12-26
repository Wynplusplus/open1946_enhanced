# AI aircraft

## AI flight model
AI aircraft fly a simplified flight model (the runtime's `AIFlightModel`; the player's aircraft
uses the full one). Engines, gear and damage are shared with the full model. The aerodynamics
differ:

- One force for the whole wing: `Cx = q·(Cx(α) + 2·gear Cx + 2·air brake Cx + radiator Cx)`,
  `Cy = q·Cy(α)·Kq`, side force `−q·0.7·sin β`. Ground effect below `0.4·length` scales lift and drag
  by `1 + 0.3·(1 − h/0.4L)`. The force is the coefficient times the sum of all six wing sections.
  Damage drag `ΔCx·q` and `−β·q·0.1` sideways are added. Above 50 g the force is limited and the
  fuselage fails.
- Roll moment from the difference of the left and right sections times their arms
  (`Wing_In`, `Wing_Mid`, `Wing_Out`). OpenIL2 lacks the root arm and uses half the middle one.
  Pitch and yaw moments come from the tail only beyond 33° of α or β.
- **The controls command rotation rates directly** (added to the dynamic rates):
  - roll `= aileron·min(Vx, 150)·min(SensRoll, 4)·S_aileron / max(S, 1)`;
  - pitch `= (α − elevator·max(20 − |α|, 4))·max(0.017|α|, 1)·min(Vx,150)·SensPitch·S_elevator/max(S,1)·0.017`;
  - yaw `= (β − rudder·max(12 − |β|, 0))·max(0.01|β|, 1)·min(Vx,150)·min(SensYaw, 0.2)·S_rudder/max(S,1)·0.15`.
- Weathervaning: `M_z += β·q·0.5` with a keel (else `M_x += β·q`). Below 20 m/s
  the lift also pitches (`M_y += k·F_z`, `k` falling to 0 within 1.5 lengths of the ground).
- With the tail gone, or one wing middle section gone, extra moments make the aircraft spin
  (as in the full model).
- Damping per step: roll rate × `1 − 0.12(0.2 + ΣS_wing)/max(0.1 + S, 1)`, pitch rate ×
  `1 − 0.5(0.2 + S_stab)/…`, yaw rate × `1 − 0.5(0.2 + S_keel)/…`; at most 6 rad/s.

## Waypoint autopilot
(The runtime's `AutopilotAI` in waypoint mode, run every step.)

- A waypoint is **reached** within 1 km horizontally once the distance starts to grow again.
- Target speed: the waypoint's speed, less 2 m/s per position in the flight. **Throttle**
  `= clamp(0.3 − 0.04·(v − v_target), 0, 1)`.
- **Elevator**, with `Δh = target altitude − altitude`. The target is at least 5 m over the ground.
  - Climb term (when `Δh > −50`): `min(α − α_max, pitch − 1)·dt + 0.5·a_x`, with
    `α_max = min(5 + 0.00025·h + 0.02·(250 − Vmax), 14)` and `a_x` the forward aerodynamic and
    thrust acceleration in g.
  - Descent term (when `Δh < 50`): `(pitch − p_min)·0.8·dt`, with `p_min = min(−15 + 0.00033·mass, −4)`.
  - Blend with `k = clamp(0.01·(Δh + 50), 0, 1)`: `e −= k·climb + (1 − k)·descent`, then
    `e += ω_y + 0.5·ω̇_y`. Below `1.3·VminFLAPS`, `e −= 0.004·dt`.
  - The command is limited to `(p_max − pitch)·0.1` and `(p_min − pitch)·0.2`, with
    `p_max = min(9·v/VminFLAPS, 25)` (10 for very slow types). The surface follows `0.8·old + 0.2·e`.
  - Banking adds `|bank|·0.004·dt`.
- **Ailerons**: heading error `azimut − bearing` (degrees, wrapped), limited to the bank limit
  `clamp(((v − VminFLAPS)·3.6 + climb rate·40)·0.25, 15, 65)`;
  `aileron = clamp(−0.01·(error + bank + 3ω_x + 0.5ω̇_x), −1, 1)`. Within 25 m sideways and 150 m
  ahead of the waypoint it only levels the wings (`−0.01·bank`).
- **Rudder** `−= β·0.04·dt`.

`VminFLAPS` is scaled by 0.2417 (km/h to m/s with a 0.87 factor), as the runtime loads it.

OpenIL2 additions (own design):
- The altitude target is at least 150 m over the highest ground of the next 3 km of the track.
  The runtime's waypoint flight trusts the mission's altitudes.
- More than 100 m below the target, the throttle is at least 0.9.

The waypoint autopilot also has a slow integral of heading errors below 10° (`0.5·error·dt`,
at most 6°) so tracks have no standing offset (OpenIL2).

## Takeoff
**Land runways** (the runtime's `AirportStatic.setTakeoff` and the `TAKEOFF` maneuver, 26,
with `START_ENGINE`, 64). The runway is the one whose end is nearest the first waypoint; the run
starts at the far end (the opposite end, or 1000 m back without one).

- **Queue**: every aircraft taking off from that runway, the player's too, stands on the centre
  line facing down the runway, in mission order. Each newcomer takes the runway's start and
  moves those already there `2·radius + 20` m further down (its own radius: half the larger of
  span and length), so the first listed stands in front.
- **Engines**: off at first, brakes on, flaps 0.4. The maneuver's clock runs at a quarter of
  game time. Past 1 s of it the pilot starts with a 5 % chance per tick (else once the clock
  passes a random 7 + index/4 … 10 s). Then each engine in turn: 5 % a tick to switch it on
  (elevator 0.5, brakes on), the next once it runs.
- **Clearance** (`canTakeoff`), from 8 s of the clock (counted again from the engine start):
  no friendly aircraft nearer than we are to a point 60 m ahead, within 70 m of it, and the
  runway not held. Cleared, the runway is held 300 ticks (9 s).
- **Run**: 110 % power; brakes off once the power passes 40 % (until then elevator full up).
  The nose is held at a pitch target of `(AOACritH₀ − 2°)·v/v₁`, with
  `v₁ = (Vmin + VminFLAPS)/2·√(mass/(empty mass + full fuel))` (nose-wheel types: `[Gear] Pitch
  + 4°`), between 1° and `AOACritH₀ − 2°`. The elevator moves at 3 per second towards
  `k·(pitch − target) + 1.5·pitch rate + 0.5·pitch acceleration`, `k` = −0.7 below the target,
  −0.1 above. Rudder `8·heading error` (radians; brakes on past 1 rad), plus, above 30 %
  power, `0.25·offset` from the centre line (m, left positive; at most ±1.5, faded out by
  `3 − 3·|error|`). Ailerons `−0.05·bank + 0.3·pitch rate`: as the runtime has it, the roll
  term reads the pitch rate. Gear up above 5 m.
- **Done** at 120 m, or above `1.8·Vmin`, or above 80 m and `1.6·Vmin`, or above 40 m and
  `1.3·Vmin` once the clock passes 60 + 3·index s (all heights and speeds ×1.7 with bombs
  aboard): flaps and gear up, on to the waypoints after the takeoff ones.

**Carriers** (`AirportCarrier`, the same maneuver's ship cases). The aircraft stand in
OpenIL2's deck slots (`carrier.md`; the runtime's deck cell grid is not ported). The line is
the deck's takeoff hook (`_RWY_TO`), moving with the ship; heights count from it. The engines,
clearance and run are as above, except:

- brakes (chocks) off only past 95 % power;
- the pitch target is 14° (rate term 0.3·pitch rate) above the deck, 18° (0.05) below it;
- below 9 m over the sea a sink is damped ×0.85 a tick;
- **OpenIL2**: the gear comes up once airborne (the runtime raises it on the deck, where our
  gear would fold).

**Take-off subtypes** (`Way.load`, `Wing.setOnAirport`, the `TAKEOFF` maneuver's cases;
the numbers come from the `TRIGGERS` line after the waypoint, `formats/mission.md`):
- **Delay** (every subtype `_001` … `_005`): the maneuver does nothing until the mission clock
  passes the delay (minutes); engines stay off, brakes on.
- **`TAKEOFF_002`, pairs** (`setonpair`): the leader stands on the waypoint facing the second
  waypoint; the second aircraft `spacing` m to its right, the third `spacing` behind it, the
  fourth `√2·spacing` behind and to the right (behind the second).
- **`TAKEOFF_003`, line abreast** (`setonline`): each aircraft `spacing·place` m to the
  leader's right.
- Pairs and lines take off on their own heading: no runway queue and no hold, no 8 s wait
  before asking (the clearance still needs nobody of ours nearer a point 60 m ahead), no
  centre-line steering, and the climb-out ends as with bombs aboard (×1.7).
- `TAKEOFF_001` is the ordinary take-off. `_004` lines up like `_003` at its parking place;
  `_005` stands in the runway's queue (or at a parked aircraft's place, below). Both then taxi
  out (below) and take off on their own heading like a pair.
- **Parked starts** (`spawnN` in the flight's section, `Aircraft.load` and
  `AirportStatic.setStationaryPlaneTakeoff`): the place names a parked aircraft of
  `[NStationary]` (class `vehicles.planes.Plane…`); the aircraft starts at its position and
  heading and the parked one is taken away. OpenIL2 does this for the taxiing take-offs
  (`_004`, `_005`), player included, which it can drive from there; other take-offs keep their
  runway places and leave the parked aircraft.

**Taxiing out** (maneuver 102, pushed after the engines start, for `_004` and `_005`):
- **The path:** a point three collision radii (`collisionR`, OpenIL2: half the larger of span
  and length) ahead of the aircraft, then the flight's taxi waypoints: the run of `_004`/`_005`
  waypoints from the first (`_005`) or second (`_004`, which stands on the first), each but
  the last moved by up to 1 m either way at random.
- **Waiting:** an aircraft starts after `5 + 8·place` s of the maneuver clock (which runs at a
  quarter of real time, as for the take-off wait). Before it is off its first point a wingman
  also waits while the aircraft before it in the flight stands within 80 m and not well ahead
  (the direction to it more than ~45° off the nose), or moves slower than 5 m/s.
- **Moving** (the runtime sets position and heading itself, not the flight model): speed
  `3 + 0.1·(distance − 2 radii)` m/s to the point made for, kept within 2–7 m/s (2 when the
  error is more than 15°), changing by 2 m/s². The heading error to the point (less half the
  leg's direction, so corners are cut) feeds a turn rate built up at `2·error/radius` per
  second and capped at the error, applied as 0.01·rate rad/s; rudder −0.05·error.
- **Stops:** a point counts as reached within `5 + 0.75·radius` m; while someone stands in the
  way it stops (the runtime's `isTaxingCollisionDanger`; OpenIL2: anybody, the player too,
  in a lane as wide as 0.6 of the two radii and up to 20 m past touching).
- **The end:** at the last point the aircraft turns to face the first waypoint after the taxi
  points, brakes on, and takes off from there on its own heading (like a pair; when the
  flight's route has nothing after the taxi points the runtime parks it, which OpenIL2
  doesn't).
- The player's place in a pair or line is the one its `playerNum` has.
- Not used by the runtime: the trigger and ignore-altitude numbers.

## Flight patterns (`AirGroup.setCAP`)
A `NORMFLY_401` … `_405` waypoint is a pattern to fly. Its `TRIGGERS` line gives `cycles delay
orient size altDifference`. When the flight's leader makes for it (OpenIL2: the flight's lowest
place still following waypoints):
- **The shape:** a regular polygon centred on the waypoint, of `size` km sides: `_401` a
  triangle, `_402` a square, `_403` a pentagon, `_404` a hexagon. Its first corner lies at
  `orient` degrees counter-clockwise from east, the others counter-clockwise from it; a last
  point lies over the first again.
- **`_405`:** a triangle turned at random, of a whole number of km between half the size and
  the size (rounded down). (The runtime draws a random corner count of 3–7 but takes the
  corners from the triangle's table, so every count but 3 fails and is drawn again; only the
  triangle is ever laid.)
- **The points** go into every aircraft's route after the waypoint, at its speed. Corner `k` of
  `n` stands `altDifference·k/n` m above the waypoint's altitude (at least 100 m above sea
  level); the waypoint itself becomes an ordinary one.
- **Rounds:** when the leader makes for the last point and rounds remain, the whole flight goes
  back to the first point, every pattern point `altDifference` higher (at least 100 m), and a
  round is used up.
- **Timer** (`delay` minutes, if given): started when the leader makes for a pattern point;
  once it runs out while the flight is in the pattern, it goes on to the waypoint after it.
- `NORMFLY_407` (an artillery spotter's orbit) is not used by any shipped mission and is not
  ported.

Flights starting in the air begin at their first waypoint in echelon (40 m back, 30 m to the
side per aircraft). The player starts in its own place (`playerNum`) of that echelon, or of the
take-off line (40 m back per place, odd places 12 m aside), like the AI aircraft would.

A leader the player straggles behind (the player not leading, farther than 1.7 km from the place
before its own when odd, else the flight's first; looked at every 128 ticks in the air) flies
its route at 0.7 throttle at most from then on (`bSlowDown`, never cleared) and calls the
player back (`sound.md`).

## Landing
**Land runways** (the runtime's `Airport.makeLandWay`, `AirportStatic.landWay`, `AutopilotAI`
and the `LANDING` maneuver, 25). At the `LANDING` waypoint the pilot takes the runway end
nearest the waypoint (within 15 km; a runway end marker points out of the runway) and flies a
circuit of nine points given in that end's frame (x out of the runway, y to the left), from the
last point back to the first:

| point | x (m) | y (m) | height (m) | speed (km/h) |
|---|---|---|---|---|
| 8 | −500 | 0 | 0 | 0 |
| 7 | 0 | 0 | 6 | 180 |
| 6 | 220 | 0 | 20 | 220 |
| 5 | 2000 | 0 | 160 | 240 |
| 4 | 4000 | −500 | 500 | 270 |
| 3 | 5000 | −2000 | 600 | 280 |
| 2 | 4000 | −4000 | 700 | 300 |
| 1, 0 | 0 | −4000 | 700 | 300 |

- The waypoint's kind picks the shape: `LANDING` as above; `_101` with y mirrored; `_102` with
  y halved (−250, −1000, −2000); `_103` halved and mirrored; `_104` straight in (x 3000, 4000,
  5000, 5500, 6000 for points 4–0, y 0), which also does not hold the airfield (below).
- x and y scale with `min(empty mass/3000 kg, 1)`; jets use 1, rocket aircraft 1.5; heights
  scale with the same factor capped at 1. Speeds are capped at 0.7·Vmax.
- Heights are over the runway, less the rise of the ground under the point above the runway
  (the runtime subtracts the difference once more).
- Point 0 counts as passed at once; a point counts as reached within 1 km once the distance
  grows again. Above a later point (past 3) by more than 500 m, the pilot goes back to point 1.
- Points 1–5 are flown by the autopilot, gear up, the vertical speed eased by 1 m/s² towards
  reaching the height in 5 s (at most 10 m/s; `landUpdate`).
  **OpenIL2**: the wanted height slopes along each leg from the last point's to the next's
  (the runtime aims at the point's height), and 40 s within 2 km of a point counts as passing
  it (an autopilot turning wider than 1 km would circle it for ever).
- At points 6 and 7 the pilot asks the airfield (`landingFeedback`): with gear already down,
  cleared. Held (another aircraft was cleared within the last 2000 ticks, 60 s), or another
  aircraft on final (past point 5) within 800 m of the point: go around (back to point 0,
  flaps 0.4, gear up). An aircraft taking off within 800 m: go around too. Cleared: the gear
  goes down and the airfield is held (not for `_104`). OpenIL2 keys the hold by touchdown
  point (the runtime: by airport).
- **On rails** from point 6 while more than 4.5 m over the wheels: the runtime moves the
  aircraft itself, the flight model skipped. The point aimed at is 3 m below the waypoint.
  The velocity turns towards the line through the last and current points (the cross offset
  limited to `40·k` m, `k = 5·10⁻⁴·(3000 − distance)` in 0.1…1), by at most `(50·k − offset)`
  m/s per second, and changes speed by at most 2 m/s² towards 1.2·VminFLAPS (at least 14 m/s;
  2·VminFLAPS before point 6). The attitude eases at half the step's time towards the flight
  path, the nose `4° + 0.7°·(20 − height)` up (height under 20 m) and banked towards the line
  by 0.5° per m. Flaps: none above 160 m, 0.32 to 60 m, full below. Passing a point that lies
  more than 1 km behind restarts the circuit with the gear up.
- Wingmen leave formation when their leader starts its landing and fly their own route to
  their own circuit (`FOLLOW`).
- Stopped with the engines off, the aircraft is taken away after 12 s (25 s on a carrier).
- `openil2 --aircraft CLASS --ai-test` ends with a circuit landing on flat ground ("circuit:").

**Carriers** (`AirportCarrier.landWay`, `landingFeedback` and the `LANDING` maneuver's ship
cases). The circuit is given in the frame of the deck's landing hook (`_RWY_LDG`: x aft, y to
its left), rebuilt on the moving ship every step (heave and pitching left out), from the last
point back to the first:

| point | x (m) | y (m) | height (m) | speed (km/h) |
|---|---|---|---|---|
| 8 | −100 | 0 | −4 | 0 |
| 7 | −20 | 0 | 5 | 80 |
| 6 | −10 | 0 | 5 | 100 |
| 5 | 1000 | 0 | 150 | 180 |
| 4 | 3000 | −500 | 450 | 250 |
| 3 | 4000 | −1500 | 500 | 270 |
| 2 | 3000 | −3000 | 500 | 280 |
| 1, 0 | 0 | −3000 | 500 | 300 |

- All three axes scale with `empty mass/3000 kg`, between 0.4 and 1; speeds are capped at
  0.6·Vmax.
- At points 6 and 7 the carrier answers: another of ours within 50 m of the hook, go around;
  gear already down, go on; the deck held (another aircraft cleared within 3000 ticks, 90 s),
  go around; else cleared, gear down, the deck held.
- On rails up to point 8 (the height over the sea, so the whole way onto the deck): the speed
  after point 6 is VminFLAPS, or the ship's speed + 10 m/s if that is more (at least 14 m/s);
  the nose `4° + 0.9°·(45 − height)` up; the hook goes down with the gear. The rails carry
  the aircraft over the wires (the flight model, which would catch them, is skipped), so it
  touches down past them and brakes to a stop.
- Stopped, the aircraft is taken away after 25 s.
- `--test` from a deck start ends with an AI circuit landing on the mission's carrier
  ("carrier landing:").

The touchdown and roll-out after the rails use OpenIL2's own final-approach pilot (also
used when a carrier has no landing hook, which flies to a gate 5 km before the touchdown point,
400 m above it, at 1.6 `v_ref`, and down a 4° glide path):

- **Gate**: he takes the final within 1.5 km of the gate, or when 2–6 km out, within a quarter
  of the distance of the centre line and heading within 60° of the runway.
- **Final** (OpenIL2): gear and flaps down. `v_ref` is the faster of 1.25·VminFLAPS and the speed
  for a lift coefficient of 1.1 at sea level. The localizer intercept heading is
  `runway − 0.004·offset` (at most 30°), bank `−2·heading error` (at most 20°). The glide path is
  4°; the vertical speed wanted is `−c·tan 4° + 0.15·(path height − height)`, limited to −6…2 m/s,
  with `c` the closing speed over the touchdown point (it moves on a carrier, `carrier.md`).
  A cascade flies it: the vertical speed error `e` sets the pitch attitude `p_i + 1.2·e` (`p_i`
  integrating `0.4·e` °/s, limited to −8° … touchdown attitude), and the elevator holds it with
  `j + 0.05·(pitch error) + 0.6·pitch rate` (`j` integrating `0.04·pitch error`). The throttle holds
  `v_ref` alone (`k + 0.08·(v_ref − v)`, `k` integrating `0.03·(v_ref − v)`).
- **Flare** (OpenIL2) from 12 m wheel height: the wanted sink is `0.3 + 0.3·(wheel height − 0.5)`
  m/s, `p_i` learns at 1.5 °/s per m/s, the attitude is capped at the touchdown attitude (the
  three-point angle between main and tail wheels for tail-draggers, 6° for nose-wheel types).

**Both**:
- **Touchdown zone** (**Verified**, the runtime's `LANDING` maneuver below 60 m): the attitude is kept
  between −5° and `[Gear] Pitch` + 10°. Below 10 m, while faster than 0.6·VminFLAPS, the runtime acts
  on the velocity itself each 0.03 s tick: a sink beyond 0.6 m/s is multiplied by 0.94 and limited to
  2.5 m/s, a climb is multiplied by 0.91 (this is what keeps AI touchdowns from bouncing). The
  throttle is closed; below 7 m the elevator grows by 1.5/s while the nose is below
  max(Gear Pitch − 2°, 5°), plus `0.05·pitch rate` per tick.
- **On the ground** (runtime): with `[Gear] Pitch` ≤ 5° (nose wheel) the elevator is centred; else it
  grows by 1.5/s while the nose is below the gear pitch, plus `0.3·pitch rate`. Brakes (OpenIL2: 0.3,
  full below 0.75 `v_ref`), rudder on the runway heading; stopped is the end of the flight. After a
  touchdown a bounce does not restart the approach; a float beyond 1.2 km past the touchdown point
  does.
- `openil2 --aircraft CLASS --ai-test` ends with a landing from the 5 km gate onto flat ground: all
  55 aircraft of a sample across `air.ini` touch down within 300 m of the aim point at ≤ 3.5 m/s and
  stop within 600 m of it.

## Sides
A wing's name is its regiment followed by two digits. The regiment's army comes from
`PaintSchemes/regiments.ini`: regiments listed under `[Red]` are army 1, under `[Blue]` army 2.

## Bullet hits on aircraft
OpenIL2 tests bullets against a box per visible chunk (from the chunk's geometry), posed with the
aircraft. The runtime uses the meshes' collision shapes and, for most types, detailed internal
"bones" (`xx…`) handled per class. The hit applies the runtime's generic chunk damage
(`docs/behavior/damage.md`):

- Energy as TNT: `½mv²·2.4·10⁻⁷` kg, plus half the charge (`power + 0.03·mass`) for high explosive.
- Hits on an outer wing strike the aileron 20 % of the time, a stabilizer its elevator 45 %, a
  fin its rudder 33 %.
- Damage levels: on an intact `_D0` chunk (not gear) `1 + (TNT − 0.01)/toughness` above 0.01 kg,
  else `TNT/0.01`; on damaged chunks and gear `TNT/toughness`. Fractions carry over per part.
  `[Toughness]` in the `.fmd` gives per-part values (default 100, × 10⁻⁴).

## Formation
Formations are flown by the ported `FOLLOW` maneuver ("Formations" below). OpenIL2 keeps its
own station keeping for a wingman whose maneuver hands over to the route autopilot (`NONE`,
`WAYPOINT`, `TAKEOFF`) while an aircraft ahead of it in its flight is on its route. Such a
wingman flies station on the lowest-numbered aircraft of
its flight that is still on its route, or on the player when the player leads the flight. The
station is echelon right, 40 m back and 40 m out per place in the flight. The pilot steers with
the waypoint autopilot's laws at a point 300 m ahead of his station, at the station's height.
The throttle is `i + 0.05·e` with `e = 0.02·(distance ahead to the station) + (leader speed −
speed)`, and the integral `i` grows by `0.02·e·dt`.

## Gunners
Guns in trigger groups 10 and up are turrets (group `10 + n` is turret `n`). Each aircraft class
says where its turrets can aim in `turretAngles(turret, float[] {yaw, pitch, roll})`, which
clamps the angles and returns whether they were within reach. OpenIL2 evaluates this method from
the installed classes on a 10° grid at load (yaw −180…180°, pitch −90…90°, in the turret's
frame). It takes the gun hook's frame as the turret's.

OpenIL2's gunner (own design): each step every turret gun picks the nearest enemy aircraft within
500/600/700/800 m (rookie to ace) whose lead point lies inside its arc. The lead point is
`target + relative velocity × time of flight`, raised by the drop. The gun fires at its own rate
with a gaussian scatter of 2/1.4/1/0.7°. The player's aircraft has AI gunners of veteran skill.

An AI aircraft's gunners only take on enemies they have picked up (`visCheckTurret` without
clouds, "Seeing" below). About once a second they look at each enemy within 6822 m:
- one not yet held is picked up if it is not in the sun and lies within the light's range. At
  night that test is a draw `U(0, 1)·range > d`, with the range halved for an enemy the flight
  has not seen yet, and the skill adds 150 m a step.
- One already held is kept while it stays within that range.

The player's own gunners use the same check, at veteran skill. Their flight's knowledge comes
from the player's wing.

## Port of the runtime's AI (in progress)

The decision chain to port: `AirGroup` (formations, tasks, target assignment) → `Pilot`
(`setPriorities`, `setManeuverByTask`, defence choice) → `Maneuver.update` (about 100
maneuver modes setting the controls). Controls are recomputed every fourth tick (every tick
for combat and formation modes), and the autopilot then runs with 4·dt. Before the switch,
the AOA is pulled back inside `AOA_Crit − 2` … −5° (`Or.increment`), a stall above
`AOA_Crit + 5` after 10 s switches to `STALL`, and overspeed beyond 0.85·`VmaxAllowed`
cuts power (`SMOOTH_LEVEL` beyond `cCoeff`·`VmaxAllowed`). After the switch come the ground
check, speed control and clamping of the controls.

Conventions for the port: `Or.increment(y, p, r)` applies `Rz(−y)·Ry(−p)·Rx(r)` in the body
frame; `getW()` is the total rate (OpenIL2 `w + wtrue`), `W` the dynamic part (`w`).

**Pilot sub-skills** (`nCreateSubSkills(skill)`, native, `DT.dll`). It draws 0–3 points
(`rand() % 4`) and gives each to a random one of gunnery, sight, courage and flying. A
counter reaching 3 passes the point on to the next one, and from flying back to gunnery.
Each sub-skill is then its count plus `skill`:
- `subSkill = points + 4·skill`;
- `convAI = max(200, 100·g + 300 − 50·f − 40·U(0, skill + 1))`, with `g`, `f` the gunnery
  and flying counts;
- `wanderRate = 0.05/(U(flying, flying + 1) + 1) + 0.01`;
- `shootingPoint = U(−(5.2 − gunnery), 5.2 − gunnery)`; `nShootingPoint(skill)` is
  `U(skill − 3.5, 3.5 − skill)`.

**Aim error** `nSD(gunnery, flying, axis, t)`: with `k = 11 − gunnery − flying` and `t` the
low 16 bits of the time in ms, it is `k·sin(0.003·t)` for axis 0 (vertical) and
`0.3·k·cos(0.003·t)` for axis 1.

**Danger coefficient** `nDanCoeff(dE, a, d)`:
`max(0, 7·10⁻⁵·(a − 0.7)) · max(0, 1500 − d) · clamp(1 + 0.00125·dE, 0.8, 1.3)`.

`nShakeMe`, `nSmackMe` and `nFullPants` add small random moments or panic switches whose
JNI arguments the decompile does not show. OpenIL2 leaves them out.

### Fighter defence (`doFighterDefense`, native)

Inputs from `Pilot.fighterDefence`:
- `dE`, the energy lead in kgm/kg;
- the danger's x in our heading frame and our x in its body frame (`onMe`);
- distance, relative speed, height over the ground;
- skill, courage, flying;
- whether we turn better (`T_turn` smaller and `|km/h − V_turn| < 100`, the runtime comparing
  km/h with m/s) and whether we dive better.

The result is one to three maneuvers: the first is flown, the others are pushed (so they come
back last first). All comparisons are in single precision.
- **Skill 0**: danger ahead (x > 0.9) → `ATTACK`. Otherwise with `flying == 0` and a 1000-draw
  below 30 the pilot panics: 95 with courage 2, else 96. Otherwise a 16-way draw.
- **Skills 1–3**: a region picks a row, then one `rand() % n` draw picks the response. The
  distance term `t(d)` is 0 within 200 m and beyond 800 m, else `d/300 − 0.6667` up to
  500 m and `2.6667 − d/300` beyond.
  - `dE > 500`: danger ahead → attack. Otherwise the row depends on whether
    `onMe > 0.9` and `t² < 0.04`.
  - `dE > 200`: the same, with `0.04 < t²`.
  - `dE ≤ −250`: rows by height (≤ 350, ≤ 1100 or exactly 3500, below 3500, above).
  - Otherwise: danger ahead → attack. Relative speed ≥ 50 or `onMe ≤ 0.8` gives two rows
    (`onMe > 0.8` or not; the second is 67, followed by 85 when the pilot dives better).
    Otherwise rows by `t² ≥ 0.04` and height (`> 3500`, `> 1100`, `≥ 350`, below; for small
    `t²`, `1100 < h < 3500`, `≤ 350`, other).

The rows themselves are measured data in `il2-game/src/defence_table.rs` (19 regions × 3
skills × 2 × 2 flags × up to 18 draws). OpenIL2 measured them from the runtime's own
function and checked the region rules and table against it on 200 000 random situations,
boundaries included, with no difference. Better pilots chain more maneuvers (the count follows
the skill in most rows). "Dives better" (`isDiveBetter`) means three things: the height over the ground
exceeds 2 km, the class implements `TypeBNZFighter` (Bf 109 G-6, Fw 190, P-47, P-51, Me 262
and their kin), and our `VmaxAllowed` exceeds the attacker's by more than 10 m/s.

### Attack aircraft and transport defence (native)

`doStormovikDefense` (attack aircraft) gives one maneuver:
- beyond 400 m: keep to the route (21);
- skill 0: 14 or 56 (half each);
- skill 1: 14 when the attacker is in front, else 29, 35, 39 or 14 from an 8-way draw;
- skills 2–3: an 18-way draw among 29, 35, 28, 39, 38, 32, 7 and 8 when the attacker isn't
  visible. When it is visible: dead ahead (`x > 0.94`) a 14-way draw among 38, 39, 35, 6, 56,
  14 and 27; otherwise by whether x rounds to ±1 (4-way: 14, 29, 39) or to 0 (8-way: 16, 17,
  28, 6, 13).

`doTransportDefense` (bombers and transports): with distance weights near (1 → 0 at 500 m),
mid (peak at 500 m) and far (0 → 1 from 500 to 1000 m), it keeps the route when
`(mid/2 + far)/(near + mid + far) > 0.5`. Otherwise:
- skill 0: an 8-way draw (38, 38, 8, 14, else route);
- skill 1: the route with working gunners, else a 4-way draw (38, 38, 8, 14);
- skills 2–3: the route with gunners, else a 10-way draw (38, 38, 8, 14, 32 ×3, 56 ×3).

The runtime also calls a Java method first, by a name the decompile does not show; OpenIL2
takes its answer as false (so gunners decide).

### Seeing other flights (`War.checkGroupsContact`, `VisCheck`)

Flights whose leaders are within 20 km may notice each other. Every 32 ticks each pilot looks
at a random member of each enemy flight it hasn't seen (`commonCheck`):
- Apparent size: `a = atan(halfspan/d)/halfspan`. Nothing smaller than 1.5·10⁻⁴ is seen.
- `k = min((4000·a)⁵ · light(target height), 50)` (light below). `k` is ×10 when the target
  smokes, burns, shows lights or fires.
- The factor `f` depends on where the target is, and "against the sky" (the direction's z is at
  least `−1.296·10⁻⁵·height`) gives the higher value:

  | Where | `f` | Look factor `m` |
  |---|---|---|
  | Steeply below (direction z < −0.9) | 0.1 | down |
  | Ahead (body x > 0.9) | 3 against the sky, else 1.2 | front |
  | Sides (body x > −0.5) | 1.3 or 0.5 | left or right |
  | Behind | 0.2 or 0.05 | rear |

- The look factors `m` are 1 each. Fishtailing (88/89) makes rear 2. Looking down (90/91)
  takes the directions in the world frame and makes down 3.
- Gunners watching a side raise its factor by 0.2 each, up to 2 (`obsDir`):
  - Only the AI gunners of operable turrets count. OpenIL2 counts a turret whose guns still
    have rounds.
  - A turret's side (`setObservingDirection`) is the direction its gun chunk `Turret<n>B_D0`
    faces at rest, as an azimuth clockwise from the nose:

    | Azimuth | Side |
    |---|---|
    | within 45° of the nose | front |
    | 45–135° | right |
    | 225–315° | left |
    | otherwise | rear |
- It is noticed when `U(0, 100) ≤ m·(sight·0.3·f + (sight + 1)/2·f·k)`.
- Then the line must pass these tests (`visCheck`):
  - it is clear of the ground;
  - it is not within 5.7° of the sun (`|dir·toSun| > 0.995` while the sun is up);
  - the target is within the light's range (below);
  - the own airframe doesn't hide it (below).

A sighting is shared (`informOtherGroupsNearBy`):
- Our escorts take the enemy as their target flight, without an opening attack.
- Other friendly flights within 12 km just learn of it.

The flight that saw it gets a fresh opening attack (`bInitAttack`). Flights beyond 20 km are
dropped. Each change works out the flight's `enemyFighters` and `outNum` again
(`setEnemyFighters`): the first known enemy fighter flight, in the order they became known, and
its size minus ours.

### The flight's air attack (`AirGroup.update`, `setTaskAndManeuver` task 3)

- **Who attacks:**
  - fighters with guns, carrying no more than 220 kg of stores and ammunition
    (`getWeaponMass`);
  - attack aircraft without bombs, only at flights that aren't fighters;
  - bombers only defend.
- **Target** (`setAAttackObject`). A pilot keeps its target while it flies and is within 4 km.
  Otherwise the flight gives it one: a random aircraft of its target flight (`targetGroup`: a
  waypoint's named flight, or the one an escorted flight saw). Without one, the nearest known
  enemy flight with an aircraft still fit to fight (`chooseTargetGroup`, by leader position).
  OpenIL2 draws only among the fit aircraft.
- **Corridor** (`inCorridor`). Outside 25 km of the current route leg the flight keeps to the
  route; towards a landing waypoint the limit is 3 km. A target more than 2.5 km off towards a
  landing is left alone too.
- **Starting the attack:** stores are released (`bombsOut`).
  - The leader's first attack on fighters is the opening attack (`groupLove`).
  - Otherwise against fighters: an energy attack (62) when our `VmaxH·0.94` beats theirs and
    we are over 1 km away or 10 m/s faster; else a dogfight (27).
  - Attack aircraft and bombers are attacked with the bomber passes.
- **Ending:** the attack ends when nobody in the flight can fight on (`somebodyAttacks`: a
  leader or lone pilot, fit, with gun ammunition). The flight then holds off a new attack for
  90 group updates (`timeOutForTaskSwitch`). The runtime updates one flight per tick, so that
  is 90·(flights + 2) ticks. The runtime's push of maneuver 57 on the wingmen at that moment
  is left out.

**Light** (`Sun`). Each source's log brightness `zLight(z)`, for its direction's height `z`:
- above −0.104: `12.9364 − 1.43485/(z + 0.22759545)`;
- down to −0.31: the polynomial `0.4315 + z(−132.66 + z(−1830.9 + z(−6972.2 − 8738.5z)))`;
- below that: none.

The moon's value is lowered by 12.83, and by `0.01/m + 5.225 − 5.235m`, where
`m = 1 − 2|phase − ½|` (phase 0 is new, ½ is full).

The total `L = ln(e^sun + e^moon + 0.001076)` maps to a light level
`clamp((L or L/6 if negative)·0.11 + 0.211, 0, 1)`. Clouds of type 3–6 dim the light below
their layer by 4.8, 8, 12.8 or 16 before that mapping. The layer runs from base +200…+1000,
+200…+1600, +100…+1900 or +0…+1200 m. The light rises linearly through the layer to the full
value above it.
- The runtime works out the dimming for the *camera's* height. Above the layer there is none
  at all. OpenIL2 always dims, as for a camera under the clouds.
- The sun's position is OpenIL2's own (`sky.rs`), the one drawn.
- The moon runs the sun's daily path `phase` of a day behind. Its phase comes from the mean
  synodic month, from the new moon of 2000-01-06 18:14.
- The main light's direction `toLight` is the sun's and moon's directions weighted by their
  brightness. It is held at least 0.05 up (`z`).

**Range** (`checkAmbientPos`): `light(target height)`, +0.05 when the target is against the
sky.
- By day it is multiplied by 0.7 × 14000 m (offline `DotRange`). So full daylight reaches
  about 10 km, and heavy overcast under the clouds about 1.2 km.
- At night it is ×2500 m. A target with lights, fire, gunfire or a burning engine is seen from
  6000 m.
- At night, a target within 15° of the line through the moon or `toLight` (either way along
  it) is a silhouette, seen from 7000 m.
- At night 150 m are added (per skill step for gunners).

**Own airframe** (`checkIfOwnPlaneBlocksVisibility`). The eye sits at the `Head1_D0` chunk, plus
(0.2, ±lean, 0.1) m in body axes.
- The lean is `U(−s, s)`, where `s = 0.1 + 0.05·skill`, with chance `(skill + 2)/10` (else 0).
- From 1 m out along each sight line to the end point, the line must miss the aircraft's
  collision hulls; chunks without hulls don't block.
- The end points tried are:
  - the target;
  - 250 m behind it when it smokes;
  - 250 m ahead of it when it fires its guns;
  - within 2 km, its wingtips.

  One clear line is enough.
- If all are blocked, each AI gunner not firing tries the same from its `Turret{n}B_D0` chunk,
  +(0.3, 0, 0.2) m.
- `getEyeLevelCorrection` (0 for most types) is taken as 0.

**Out of the sun** (`checkDefense`): when a fighter's attack would make it a pilot's new danger,
it may go unnoticed. That happens when no flight-mate covers the pilot (`airClient`) and the
attacker is either:
- within 5.7° of the sun, or
- hidden by the own airframe at both wingtips (from the pilot and every idle gunner).

The pilot's danger level is then left unchanged.

**Clouds.** The runtime's cloud test (`EffClouds.getVisibility`) projects the point with the
render camera and looks it up in a 32×24 screen grid filled by the cloud renderer. That belongs to
the renderer; OpenIL2 instead asks its own cloud layer (docs/behavior/weather.md "Clouds") how much
of the line gets through: e^(−d/150 m) for the length d of the line inside puffs (each puff a ball
1.6 times its radius). Clouds count only when drawn (the difficulty's Clouds). In
`commonCheck`:
- cloud within 12 km behind the target (visibility of that stretch below 1) shows it up: the
  direction factors are those against the sky (looking down, 1 instead of 0.1), and the final
  light range is 1.15 times longer;
- `visCheck`: the target is hidden when the visibility from it to the pilot is at most
  0.5 − 100·atan(half span / distance), floored at 0.
Gunners (`visCheckTurret`) do not pick up an enemy with less than 0.05 of the view getting
through.

### Searching for a lost target (`SEEK`, 99)

Every 32 ticks a pilot in a fight (27, 6, 63, 62) checks its target. When the target is hidden
(`isVisibilityBlockedByDarkness`), the pilot keeps the fight on the stack and starts 99. Hidden
means night, with the target beyond the light's range (skill adding 150 m a step); clouds do not
count here.

The search gives up at once (clears the stack, 0) when the target is gone, dead or friendly, or
the guns are empty. Otherwise:
- **0**: remember the target, and leave our sighting with the flight (`convPoint`: target →
  place, who, time; kept a minute).
- **1**: guess. The last known place is where the target is now, moving with its velocity. If
  the flight's `outNum` is below 0, each aircraft adds an offset to that velocity and gets a
  search height. Index 0..3 at −3, −2 and −1:

  | `outNum` | Velocity offsets (m/s) | Search height (cloud base +) |
  |---|---|---|
  | −3 | (20–50, 20–50, 10–50), (−50…−120, −50…−120, 0–50), (20–50, 20–50, −20–50), (50–120, 50–120, −50–30) | 1500 ± (−200…500) for the first two, −(200–500) for the others |
  | −2 | (±50, ±50, 10–50), (−50…−120, −50…−120, 0–50), (20–50, 20–50, −20–50), (50–120, 50–120, −50–30) | +1500… for 0 and 2, −(200–500) for 1 and 3 |
  | −1 | (±50, ±50, ±25) for all | +1000 + (−200…500) |

  Search time (s of the maneuver clock):
  - −3: 100 + U(0, 200);
  - −2: 50 + U(0, 200);
  - −1: 5 + U(0, 20) in a flight of three or more, else 50 + U(0, 100);
  - 0: 100 + U(0, 200/flight size), with height +1500 + (−200…500).

  If `outNum` is above 0 the pilot simply takes another target (`getDifferentTarget`).
- **2**: fly the gunnery turn (rate 2 + 2·skill) at the guessed place, which moves on with
  the guessed velocity. Within 200 m of it the pilot looks (`seekCheck`). If the target is seen,
  the sighting goes to the flight and the fight resumes. Otherwise `U(0, 70 + 10·skill)` against
  `10 + 5·|target g| + d/20`:
  - above: guess again from where the target really is (back to 1);
  - else: go on to 3.
- **3**: circle at ±35° of bank with 0.9 power. The elevator is `−0.04·(pitch − 1°)` plus
  `min(0.002·(search height − z + 250), 0.66)`.

  Every 100 control steps the pilot looks again. If the target is not seen, the pilot goes back
  to 2, from a flight-mate's sighting of the last minute if there is one. Beyond 700 m that
  sighting is blurred by ±200 m up, ±d/10 sideways and −d/10 along x.
- After the search time a different target is taken from the flight (`setAAttackObject`, up to
  five tries). If none is found, wingmen drop to 0. The leader forgets that enemy flight and
  works out `outNum` again (`setEnemyFighters`): the first known enemy fighter flight's size
  minus ours.

`seekCheck` is `commonCheck` looking ahead (front 3, sides 2, rear and down 1). OpenIL2 leaves
out its own-airframe test.

### Damage: home, or down (`Pilot.setPriorities`, `EMERGENCY_LANDING`)

Each time the pilot weighs his priorities:
- engines' mean readiness under `0.7 + U(0, 0.15)`: ready to return; under `0.3 + U(0, 0.2)`:
  ready to die;
- under 30 % fuel, with `1000·Range·fuel/full` short of twice the distance to the last
  waypoint: ready to return; under 0.01 kg: ready to die;
- a control run (aileron, elevator, rudder) newly shot through: ready to return when
  `nextInt(−1, 8) < skill`, ready to die when `nextInt(−1, 16) < skill`. **OpenIL2** reads
  the runtime's lost-part cases this way, and mortal damage (lost wing, fire, dead crew)
  as ready to die.

Ready to die: bombs counted gone, task 0, and `EMERGENCY_LANDING` (49) unless already in it,
a spin (12) or the slow spiral (54). Ready to return, once no danger is pressing: the pilot
leaves his flight, which closes up behind him, and flies on from the waypoint before the
landing, bombs counted gone.

`EMERGENCY_LANDING` glides at 1.25·VminFLAPS (speed mode 4). The reach is
`r_max = 1.2·K·height`, `r_min = 0.6·K·height`, with `K = 0.8·min(Cy/Cx at 5°, 14)`. A field
is sought round the route's last point (or `r_max` towards it): 32 points a step along a spiral
growing by `0.01·r_max` a point and turning 0.3 rad. The first one that is within reach, more
than `r_min·clamp(1.5 − 0.0005·h, 1, 1.5)` away and ahead enough (body x of its direction
over `clamp(0.9 − 0.005·h, −1, 0.8)`) wins, if its quality beats the last. The quality is 50
less 1 for each water cell of the 3×3 round it at 500 m spacing. **OpenIL2** leaves out the
forest and slope terms (−2 each). The search stops at quality 50. The pilot turns towards the
field while more than 88 m off and keeps the wings level. The elevator moves towards
`0.2·(v − 1.3·Vmin) − 0.8·(AOA − 5°)` (pitch held between −10° and −1°). Below 40 m a flare
takes over, blended by height: `0.004·(40·(v − 1.15·VminFLAPS) − 60·(pitch + 3°) − 240·(vz + 1)
− 120·(n − 1))`, with gear-pitch-relative attitude for tail-draggers over 10°. Flaps go to
0.33, and below 9 m a sink is damped ×0.87. Below 2 m the nose is held at the gear pitch.
Stopped (under 0.3 m/s), the pilot gives up (`PILOT_DEAD`, 44), and the aircraft is taken
away after 30 s within 900 m of an airfield, else 60 s.

`PILOT_DEAD` (44), all pilots dead: the stick stays where it fell (elevator `U(−0.07, 0.4)`,
ailerons `U(−0.15, 0.15)`).

### Looking round (`checkBlindSpots`)

A fighter flying alone on its route (21), or last in its flight's formation (24), checks every
256 ticks. With one crew, not busy, healthy, able to fight and over 1 km from its waypoint, it
waits a first `U(5, 100 − 20·skill)` s. Then, flying level (bank under 10°, pitch under
20°), it draws `nextInt(1, 7)` (`nextInt(4, 7)` below 700 m): 2 looks down left (90), 3 down
right (91), 4–5 fishtails left (88), 6–7 right (89), else nothing. It waits
`U(60 − 15·skill, 200 − 55·skill)` s for the next look; **OpenIL2** has no front markers, so
the runtime's doubled wait over its own ground is left out.
- **Fishtail** (88/89, 0.8 s of the maneuver clock): the rudder steps 0.1 a step to 0.9 one
  way, wings level, the nose held towards 180 km/h above 50 m.
- **Look down** (90/91, 0.8 s): full rudder, rolled up to 60° and held, the elevator
  `−0.002·|roll|`.
- In formation both keep the leader's climb (and sideways speed when looking down).

### Special attacks

- **Tiny Tim** (47, `groundAttackTinyTim`): an F4U whose first rocket rail holds a rocket over
  100 kg, with no bombs. Out to 3 km behind the target (along its course, or our line to it)
  and 500 m up, then in at 80 m over it at 120 m/s. It fires within 1.5 km once the target
  sits within 40 m sideways and 30 m up or down, then pulls away. The game data installed
  here has no such rocket, so this is untried.
- **Hs 293** (71, `groundAttackHS293`), flown by guided-bomb carriers (`TypeGuidedBombCarrier`:
  the He 111 H-12, the only carrier with it here) when the bomb store holds the Hs 293.
  - At 120 m/s (speed mode 4), max 5 g and 8° angle of attack.
  - Out to 3 km behind the target along its course (or our line to it if it is still), 500 m
    up, until within 10 km.
  - Then at the target, aiming 2 km above it. With no guided bomb of ours in flight, it
    launches when 2–6.5 km out over the ground with the target within 0.9 rad of the flight
    path. It then flies straight on (10) and leaves the attack, and breaks off once past the
    target within 500 m.
  - The bomb's steering and flight are in `weapons.md`, "Guided rocket bombs".
- **Fritz X** (72, `groundAttackFritzX`): the same carriers when the store holds the Fritz X
  (the He 111 H-12's `1xFritzX`). It flies the Hs 293 run with these differences:
  - at 140 m/s;
  - it turns in once within 15 km of the run-in point;
  - it launches inside 4 km, and beyond 2 km only from more than 0.4 rad off the target
    line;
  - at launch it changes to speed mode 5.

  The bomb has no motor and no lift, so it must come from high: launched from 1.2 km, it
  falls 200 m short at 2.6 km; from 4.8 km it hits.
- **ToKG torpedo attack** (73, `groundAttackTorpedoToKG`).
  - **Who flies it:** chosen by `AirGroup` when four things hold:
    - the aircraft class implements `TypeHasToKG` (He 111 H-6 and H-11, the Ju 88 torpedo
      bombers);
    - the pilot's skill is at least 2;
    - the target is a big ship that is not stationary;
    - the ship's collision radius is over 45 m.

    `Pilot`'s own check for it tests the pilot rather than the aircraft, so it never holds.
  - **Flight:** at the torpedo's drop speed / 3.7 and its drop height + 10 m, with the plain
    torpedo attack's height keeping. After 60 ticks it heads out 3 km to the target's beam,
    on our side of it, at 80 m. Within 4 km of that point it turns at the target.
  - **Drop window.** It drops when three things hold:
    - it is more than 1.8 km from the target;
    - it is closer than the torpedo's reach. The reach is `velocity·traveltime − 10`, at most
      2.7 km. It shrinks by 8 m for every degree the attack aspect lies beyond 90° off the
      target's bow, and by 100 m more at skill 2. The aspect is 180° less our heading off the
      target's, wrapped to ±180°.
    - the target is within 0.2 rad of our flight path.
  - **Gyro setting:** at the drop the gyro is set (`ToKGUtils`) from the aspect `a`, the
    torpedo's drop speed `vd`, drop height `h` and running speed `vr`, and the target's speed
    `vt`.
    - The target's speed is passed in knots as `1.95·speed·k`, with `k` = 1.1 at skill 0 and 1,
      U(0.9, 1.3) at skill 2 and U(1.0, 1.2) at skill 3. It is turned back into m/s with
      0.514444.
    - The setting is `lead + asin(vt/vr·sin(lead + a))`, where
      `lead = atan2(vt·tf·sin a, 2000 − (vd + vt·cos a)·tf)` and `tf = √(2h/g)`.
    - It is stored as `AircraftState` stores it: clamped to ±50° in 65,535 steps. 0, or no
      solution, means none.

    A salvo crew also sets a spread angle. It has no effect (`weapons.md`, Torpedoes).
  - **After the drop:** it moves on a waypoint and flies straight (8).
  - **No drop:** if it gets within 1.5 km without dropping, it clears the gyro and flies the
    plain torpedo attack (51).
  - **Tried:** with skill-2 crews and the F5b torpedo (reach 1,986 m), the window was empty at
    a 111° aspect, so they fell back on 51. With skill-3 crews and the LTW torpedo, they
    dropped at 2.6 km with the gyro at −27° to −29°, and two of six torpedoes struck.
- Never set by the runtime: 68, 75 and 94. Only the He Lerche III uses 69 and 70.

### Ported so far (`il2-game/src/maneuver.rs`)

The maneuver stack and `set_flags`; the per-tick frame (AOA limits, stall, overspeed, the
every-fourth-tick control update, with timers and control rates advanced by one tick's time,
as the runtime does); `turnToDirection`, `farTurnToDirection`, `attackTurnToDirection` /
`attackTurn` (with the hand-over to `ATTACK_HARD` when this pilot out-turns a target behind),
`turnBaby`, `setTurn`; `doCheckGround` with `doGroundCheckFront` (the terrain ray sampled at
16 points); `setSpeedControl` modes 1–11. In modes 1/10 OpenIL2 takes the base power as 0.6
(the runtime uses the tail's own power for the same type) and leaves out the
forward-acceleration term.

Engine heat (`getAIOverheatFactor`): the hottest engine's oil or water temperature over its critical
value, as a fraction (−1 when cold). Past a margin by speed mode (−0.1 in mode 3, 0 in 6, 0.03 in
9, 0.04 in 11, else −0.05) the pilot cuts the wanted power by 15 × the excess (not in mode 10). Where
the radiators are not automatic it sets them to 0.1 + 75 × the excess (0.1 when not yet over),
at once when that opens them, else every 1024 ticks (veterans and aces) or 2048; back under the
margin it closes them again on that tick or at once with WEP. Radiators are automatic
(`isSelectionAllowsAutoRadiator`) without Complex Engine Management, and with it for thermostat
radiators, type 7 governors and type 8 on inline engines. Overheating damages only the player's
engines (`Motor.updateRadiator`); AI engines heat and cool but take no harm from it.
Maneuvers: 0, 2, 3, 4, 6, 7, 8, 10, 12–20, 22, 23, 27 (`fighterVsFighter`), 44, 47, 49, 56 (three
jinking pulls), 57, 58, 60, 61, 67 (random evasion, offsets growing within 700 m),
62 (`goodFighterVsFighter` with `boomAttack`), 74–81 (cover, cloud hide, run away, bracket,
free attack on the flight's object), 88–91 (looking round), 99 (search), 85 (fighters split-S, others push into a 45° dive), 84
(as `PULL_UP`: the native
`nLandAvoidance` is not specified), 86, 101, 103–105. Others return to the maneuver below
them. Waypoint and formation flight (21, 24) stay with the ported autopilot.

Gun pass: the lead is `(target velocity − own) · distance · (bullTime + extra) · (1 + 0.15·sp)`,
with `bullTime = 1/(muzzle speed + own speed)` and `extra = 5.3·10⁻⁴·(1 + 0.007·AOA)`. The aim
error `nSD` is added. A closing target nearly head-on, with less than `1.5·(3 − skill)` s to
go, makes the pilot break into a `TURN`. The guns fire within `5.5 + 2.5·gunnery` m of the aim
point and under 600 m: machine guns inside `convAI + (4 − skill)·200/g`, cannon inside
`convAI + (4 − skill)·75`. Bursts are rationed by a delay counter that grows with the target's
rotation rate.

Every 8 ticks a pilot whose danger passes `(1 − 0.12·skill)·U(0.95, 1.01)` turns to defence,
with the maneuvers above. The danger must be a fighter or an attack aircraft (`TypeStormovik`)
that is flying and fit. Each such pass the pilot also calls "clear my tail" (docs/behavior/
sound.md). Otherwise the flight's tasks (`AirGroup`, below) decide whether it
attacks or keeps to the route. Being shot at follows `Pilot.setAsDanger` (skill 0 notices 2 %, skill 1 3 %, skill
2–3 after a second in the maneuver). Danger grows with `nDanCoeff` from every look an
attacker takes.

### Formations (`Formation.gather`, `FOLLOW`, `FAR_FOLLOW`)

Each aircraft keeps formation on the nearest flying aircraft ahead of it in its flight. The
chain re-forms as aircraft are lost, and the player's place counts as a link. Wingmen keep
their leader's waypoint. Plane `k` (k ≥ 1, capped at 3) takes this slot behind the aircraft
ahead (back, right, down, metres):

| formation | slots |
|---|---|
| 2 echelon right | (25, 25, 0) |
| 3 echelon left | (25, −25, 0) |
| 4 line abreast | (1, 33, 0) |
| 5 line astern | (80, 0, 10), unscaled |
| 6 vic | (25, 25, 0), (0, −50, 0), (25, −25, 0) |
| 7 finger four | (15, 30, 0), (25, −60, 0), (15, −20, 0) |
| 8 diamond | (25, 25, 0), (0, −50, 0), (25, 25, 0) |
| 9 javelin | (25, 25, −10), (0, −50, 20), (25, 25, −10) |
| 10 line | (80, 0, 0), unscaled |

A formation of 0 means the type's default:
- finger four for Bf 109, Bf 110, Fw 190, P-38, P-47, P-51 and Tempest, and for Spitfires and
  Hurricanes after 1941 (`[SEASON] Year`, default 1940);
- vic for Il-2, Yak, Pe-2, Tu-2, the Japanese types, B-17, B-25 and B-29;
- diamond for Ju 88, He 111 H-2 and Me 323;
- echelon right otherwise.

Slots are scaled by the type's spacing: Me 323 5, Pe-8/TB-3/B-17/B-29 3.5, Ta 152 2, SBD 1.8,
TBF 1.9, Fw 190 1.4, single-engine (`Scheme1`) 1.2, others 2.2.

`FOLLOW` aims 300 m ahead of the slot in the leader's flight-path frame (its velocity, raised
by its AOA). A slow random drift of up to 10 m back, ±5 m sideways and ±3.5 m vertically is
added. The pilot steers with the attack turn and holds the slot with speed mode 10 (throttle
and a little speed bleed). More than `600 + 400·x` m out it switches to `FAR_FOLLOW`, which
steers with the far turn at the leader's flight path +4° and boosts when 50 m of energy
behind. A leader slower than 30 m/s or below 51.5 m sends the wingman to `BE_NEAR_LOW` (82).
In the intro mission, wingmen settle within 5–15 m of their slots. Also ported: `HANG_ON`
(45) and `DELAY` (48). Mission waypoints don't carry a formation for OpenIL2 yet, so the type
default is used.

### Attacking bombers (`attackBombers`, `attackStormoviks`, `ATTACK_BOMBER`)

A fighter attacking a non-fighter picks an attack type and flies maneuver 63:
- **Attack aircraft** (`TypeStormovik`):
  - skill 0: types 8, 9, or 5 (rare, rare, likely);
  - otherwise, against a multi-crew target 9, 0 or 4; against a single-seater 9 or 8.
- **Bombers**: by skill and the cannon's round mass.
  - skill 0: 7, 2, 5;
  - skill 1: above 0.12 kg 2, 1, 0; else 1, 7, 2;
  - skill 2: above 0.12 kg 2, 1, 0; above 0.05 kg 1 ×3, 7, 6, 2 ×6; else 1, 7, 3, 2;
  - skill 3: above 0.12 kg 2, 1, 6, 0; above 0.05 kg 1 ×3, 7, 3, 6, 2 ×5; else 1, 7, 3, 2.

Each type sets an approach point in the bomber's flight frame (back, right, up, with random
spread), an aim point (the centre or one engine), an approach radius and a firing window
`TargY × TargZ`, which shrinks per skill by `TargYS`/`TargZS`. Most of these scale with the
target's collision radius `r`.
- Type 0: high from behind (−300, 0, 600), aim at the centre, window 2.1r × 3.9r.
- Types 1 and 2: the same, or low from behind (−600, 0, 100), at a random engine.
- Type 3: head-on (2600, 0, 300).
- Type 4: from below (−400, 0, −200).
- Type 5: straight in.
- Type 6: from the side (600, ±600, 300).
- Types 7 and 8: long astern runs (−1000, 0, 100).
- Type 9: high astern (−600, 0, 600).

`fighterVsBomber` flies three phases:
1. To the approach point, corrected for height (`−700·h`, `+500·h` with `h = 10⁻⁴·altitude`)
   and for how far round it still has to come, led by the target's speed. Boost unless it
   is 200 m below.
2. Close in on the aim point, giving up beyond 3.2 km or 1.5 km above.
3. Fire inside 500 m when the aim point is within the window. The aim wanders (re-drawn every
   16 ticks, 0.8·(8 − 1.5·skill) m), the lead uses `bullTime + 2·10⁻⁴·skill`, and the pilot
   holds 20 m behind with speed mode 2. After 600 control steps it breaks off.

OpenIL2 takes engine positions from the `_Engine<n>Smoke` hooks and the collision radius as
half the larger of span and length. **`fighterUnderBomber`** (upward-firing guns) is not ported, because the runtime cannot reach
it in practice:
- It runs instead of `fighterVsBomber` when the attack's target vector `TargV` lies more than
  100 m below the bomber.
- No bomber attack type sets such a vector. Type 10 would, but it needs a `TypeJazzPlayer`
  class, and no aircraft class implements that interface.
- Wingman attack type 7 (`setWingmanAttackType`, from `wingmanAttacks`) sets `TargV` =
  (100, 0, −400). Its maneuver 81, though, leads to `ATTACK` (27), the fighter-versus-fighter
  attack.
- The vector would reach 63 only in a bomber attack the player ordered (`bFromPlayer`), which
  skips choosing a new attack type.

### Wingmen in a fight (`isWingman`, `wingmanAttacks`, `COVER`)

While enemy fighters are about, an odd-numbered aircraft whose leader just ahead still flies is
a wingman. Instead of picking a target it covers the leader (`wingmanAttacks(1)`, the
argument `AirGroup` always passes):
- skill 0: `COVER` (65) from a random offset: flying 0 → 150–200 m back, ±100 m; 1 →
  100–150 back, ±200; 2 → 50–100 back, ±300;
- skill 1: `COVER_AGRESSIVE` (76) with a spread of ±300 m (±350 at flying 3);
- skills 2–3: `COVER_DRAG_AND_BAG` (74) with a spread of ±350 m, level with the leader, 100–300
  m behind it, or 10–100 m behind and 20 m below (by flying − skill = 0, 1, 2).

In defence (`Pilot.setManeuverByTask`, task 4), a pilot with an enemy fighter within 300 m and
behind it (in its heading's frame), whose wingman is not already after that fighter, asks for
cover (`requestCoverFor`): a leader (of fighters, an even place; of others, one without a
leader; and only fighters, or attack aircraft of skill 2+ on a plain waypoint) asks its wingman,
and when that one declines the wingman's wingman, or with none at skill 2+ the nearest friendly
AI fighter within 8 km; a pilot not leading asks that fighter at skill 2+. The pilot asked
declines when an enemy fighter (not an attack aircraft or bomber) is on it within
600 + 200 × skill m; otherwise it goes for the asking pilot's attacker (within 3 km of that
pilot) with task attack and maneuver `ATTACK`, or finds the pilot clear. A transport
(`TypeTransport`) asked always declines, and an attacker that is a transport is not chased (the
pilot is found clear).

A wingman already covering is left to it (`COVER`, 74, 76, or the catch-up 53 while its task
is defending); 53 met in formation flying does not count.

A flight the player leads fights as any once it knows enemy flights: the runtime's
`AirGroup.somebodyAttacks` counts the player leading as attacking, so the group's task turns to
the attack and its AI aircraft leave formation (`FOLLOW`/53) for their places in it (the
wingman covering the player as above), unless told to rejoin. The player's own flight model
feels danger as any pilot's (`RealFlightModel` is a `Pilot`): an attacker's
`incDangerAggressiveness` sets the player's danger (a fighter out of the sun goes unnoticed
unless the player is escorted) and raises the danger felt, which loses 0.01 every tick; the
covering wingmen and "check your six" read it. Not done: the test of the player's own airframe
hiding the attacker (`VisCheck.checkDefense`'s other half).

The other modes of `wingmanAttacks`, used by the opening attack's cover orders below:
- mode 0 (free): skill 0 covers as in mode 1; skill 1 at courage 3 picks at random `ATTACK`,
  `ATTACK` on the flight's object (81) or 74 with a ±350 m spread, otherwise covers as in
  mode 1; skills 2–3 attack the flight's object (81) when flying − skill is 0–2;
- mode 2 (loose): `COVER` 100–250 m back, ±100–300 m to a side, −200…+150 m in height,
  widening with flying; skills 2–3 cover 10–50 m back, ±100–250 m out, level;
- mode 3 (bracket): skill 0 covers as in mode 1; skills 1–3 fly 74 with the spread
  `(10…50 back, −1400 + 2800·side ± 150–200, 0…550 up)`, `side` being the client's bracket
  side;
- mode 4: `COVER` keeping the current offset (skills 2–3: 10–20 m back, ±100–200 m).

A covering wingman attacks whoever threatens the leader:
- 65: within 600 m of the leader (or always for a bomber client) and the leader's danger
  ≥ 0.8 − 0.2·skill;
- 76: within 700 m and danger ≥ 0.8 − 0.25·skill;
- 74: within 700 m and danger ≥ 0.5, or the attacker within 800 m and not behind us, or within
  300 m whatever the leader's danger.

Otherwise it keeps station with speed mode 1. It falls back to `FAR_FOLLOW` beyond 1200 m
(65), 2000 m (76) or 4500 m (74; beyond 2500 m it switches to `COVER`), and gives up after
100 s (120 s for 74).

**Busy**: a pilot is busy (not to be followed, not re-tasked) in the runtime's busy maneuvers
(dead, takeoff, pull-ups, gain, evasions 60/61 …) and while fighting or defending. The flag
is cleared at each decision. A wingman whose leader is busy flies the route itself
meanwhile.

### Opening attack on fighters (`groupLove`, native)

The first time a flight engages enemy fighters (`bInitAttack`, cleared afterwards), its
leader's move and the other aircraft's orders come from `groupLove`, a native in `DT.dll`.
The target must be faster than 30 m/s and more than 50 m above the ground, otherwise the
leader just attacks (`ATTACK`; later engagements: `ATTACK` or, for the leader of a flight
that has opened, 62 or 27).

Inputs (with `sk` the flight's summed sub-skills, at most 60, and `n` its aircraft):
- the distance, target altitude and target speed are each multiplied by a noise factor
  `1 ± U·(16 − sk)/50` (three draws from the pilot's random stream);
- `t`: the aspect, the direction to the target in our flattened frame, read again in the
  target's flattened frame (its sideways part), fuzzified into low/mid/high;
- range memberships: near (full under 800 m, none past 6500 m), far (none under 6500 m, full
  past 12500 m), mid in between;
- energy `e = Δaltitude + Δspeed²/19.62` with bands ±5000 / ±7500 m into low/mid/high;
- the 13 inputs are `[t_low, t_mid, t_high, √near, mid², √far, √e_low, e_mid², √e_high,
  altitude/12000, (enemy aircraft − ours)/8, sk/60, n/4]`.

These feed a 13 → 17 → 21 network with sigmoid units; the strongest of the 21 outputs picks a
case. OpenIL2 reads the weights from the installed `DT.dll` (image base 0x65440000; second
layer 17×21 at VA 0x6545c120, its biases at 0x6545c6b4, first layer 13×17 at 0x6545c720, its
biases at 0x6545ca94; the float 1000.0 at 0x6545c100 confirms the layout) and does not ship
them. Without the DLL the leader just attacks.

Cases (maneuvers in order, then the flight's cover):
0 line abreast (92) or a free attack (27, free cover) by chance; 1 bracket then attack
(80, 27; standard cover); 2 box (93) if `sk` > 27, else a free attack; 3 line abreast; 4 a
boom-and-zoom fight (62, standard); 5 boom pass (98), 6 sharp evade (58), 7 run away (79),
all close cover; 8 one of five random choices; 9–15 combinations of zoom (97), evade (58),
run away (79), loop (12), turns (19) and cloud hide (78; only with clouds of type ≥ 4 and the
base 2000 m above to 4000 m below); 16 zoom, boom-and-zoom, turn (97, 62, 15; standard); 17
one of seven random plans with a fluid cover (`attackFluid(12)`) or standard; 18 two evades,
19 three evades, 20 two zooms, all close.

Cover orders for the other aircraft in place order:
- close: each follows the one before it in `COVER` (65);
- standard: odd places cover the one before them (`wingmanAttacks(1)`), even places bracket
  the leader (`wingmanAttacks(3)`);
- free: `wingmanAttacks(0)`;
- line / box: everyone attacks the flight's object in 92 / 93;
- fluid: odd places as standard, even places loop (12) then attack, covering the leader.

The opening maneuvers:
- 78 hide in the clouds: descend (from more than 500 m above) or zoom (from more than 500 m
  below) to the cloud base, then wander there with random turns until 50 s of maneuver time
  or below 120 m;
- 79 run away: full power toward a point 8.5–10.5 km ahead and 4–8 km to a side, until near
  it or 50 s;
- 80 bracket: jettison stores, swing out 1 km to the side given by the place's bracket side,
  above the target, then attack;
- 81 attack the flight's object (`setAAttackObject`; OpenIL2: the nearest aircraft of a seen
  enemy flight);
- 92 / 93 line / box: run in abreast at the place's offset to the object, then `ATTACK`;
- 97 zoom: full power, climb holding about 15° (elevator from speed over the flaps-down stall
  speed), level the wings, until 20 s of maneuver time pass (which the runtime counts at a
  quarter rate) or danger passes 0.65;
- 98 boom pass: dive on the object, firing in range, then zoom (97) and evade (58).

### Waypoint targets and escorts

A flight leader whose current waypoint names another flight (`NORMFLY … wing n`) checks it
within 12 km of that flight's lead:
- An enemy flight becomes known to fighters and attack aircraft, so they attack it.
- A friendly flight is escorted by fighters without bombs (while two waypoints remain): task
  `DEFENDING`, `BE_NEAR` (59). The escort circles its client 1 km out and 400 m above, in the
  client's flight frame raised 4°. It steps a quarter turn round each time it gets within
  300 m, matches speed with mode 2, and re-checks after 15–30 s.

### Ground attack

**Finding targets** (`AirGroup`, `setGTargMode`, `setGAttackObject`). Within 5 km of a
`GATTACK` waypoint the leader looks for a target when the waypoint names one, or the flight
is one of these:
- fighters;
- attack aircraft (`TypeStormovik`), except those that are also bombers and fly at 2.5 km or
  higher;
- the D3A, Ju 87 or MXY-7.

Other bombers bomb the waypoint itself on the route. The leader looks for:
- a column or ship named by the waypoint: each pilot takes a random live unit of it;
- a named stationary vehicle or gun: one of the (up to 32) nearest enemy units within 200 m of
  it, at random;
- if the named target is gone, or none is named, or it was found only beyond 12 km and the
  leader is within 1500 m of the waypoint: one of the nearest enemy units (not neutral) within
  800 m of the waypoint.

Found, the flight starts the ground task. Every pilot free to act (on the route, in formation,
circling, done with a pass) takes a target the same way when it has none, its own is destroyed
or more than 4 km away. Each pilot keeps its own target (`target_ground`). A pilot that finds
nothing, or is out of weapons, circles another aircraft of the flight still fighting
(`waitGroup`: `BE_NEAR` 59 with task `WAIT`; not the aircraft following it); with none, it
returns to the route, and a leader then ends the attack.

The attack ends when every aircraft is waiting, any pilot has made 7 passes
(`gattackCounter`), or the targets ran out after some were found. The flight then returns to
the route, past the attack waypoint.

An aircraft attacking runs dry (`Pilot`, task `ATTACK_GROUND`) when its first gun has no rounds
over 50 g left and under 15 kg of weapons remain aboard, or under 1 kg in any case: it returns to
its route, past the waypoint it was at unless that is the landing, and a fighter or attack
aircraft says it is out of ammunition (docs/behavior/sound.md).

**Weapons** (`setTaskAndManeuver`, task `ATTACK_GROUND`):
- a `GATTACK` as the last waypoint: kamikaze (46);
- out of weapons: everything left aboard (`getWeaponMass`, bombs and rounds) under 1 kg, or
  under 7 kg without rockets or cannon (rounds over 50 g);
- an armoured target needs the heaviest round or store at 80 g or more (550 g for ships),
  otherwise the pilot skips to the next waypoint;
- bombs: torpedoes attack ships (51) and anything else as level bombing (43); bombs under
  10 kg are strewn (52); a dive bomber above 1200 m dives (50); otherwise 43;
- no bombs: fighters and attack aircraft strafe (43); others keep to the route.

The maneuver depends on what the pilot carries:
- **Dive bomber** (`TypeDiveBomber`) with bombs, above 1200 m: `DIVE_BOMB` (50).
  - It runs in level to `man1Dist` from the target (400 m below 1200 m, 50 m above 4500 m,
    linear between), with an aim point raised by a random 60–350 m.
  - Then it rolls over (6) with dive brakes out and pulls until it is past the vertical (or
    150 steps), and dives on the target with a 30-rate gunnery turn.
  - The aim point walks along the bombs' throw after 80 steps. The bomb goes on target below
    1000 m, or at 600 m regardless, and the pilot pulls out (2, 8), ending the waypoint.
- **Fighter or attack aircraft** with bombs: a shallow dive (`groundAttackShallowDive`).
  - It glides from 250 m above the target, at no less than −0.1 of the range.
  - It releases once the throw (fall time × ground speed + 10 m) reaches the range, which is
    skewed by ±50 m × (3 − skill).
- **Other bombers** with bombs (`groundAttack`). They aim 200 m above the target until the
  bombs' throw plus 500 m, then fly level. They release when `range + 4·fall < speed·fall`
  and the flight path is within 0.98 of the aim, then climb away (48, 55).
  - The fall time is `√(2h·0.1019) + 0.0017h`.
  - Moving targets are led by `(fall + 5)/3 × skill` seconds.
- **Fighters and attack aircraft without bombs** strafe (`groundAttackGuns`).
  - They set up a run-in point `koeff` off the target's line of motion (beside it for
    stationary targets, turned a third of the bearing). `koeff` is
    `(12 − flying) · mass / (wing area · CyCrit)`, at least 800 m.
  - They come in from there and fire inside 650 m (cannon 550 m), with an aim that wanders by
    gunnery.
  - They break off (100, 10, 55) after 200 steps once close, or below 40 m (80 m for attack
    aircraft). Terrain in the way sends them round again (38).
  - After seven passes they go on to the next waypoint.
- **Torpedo carriers** against a ship: `TORPEDO_ATTACK` (51).
  - For a second they fly on.
  - Then they head for a point 3 km off the target's beam, on their own side of its course,
    80 s ahead of it, at 80 m. They hold the drop height (`dropAltitude + 10`) and fly at
    `dropSpeed / 3.7` m/s.
  - Within 1200 m of that point (2 km for a stationary target) they turn in. They aim at the
    ship led by `(950 + size − throw) / velocity` seconds, where `throw = speed·√(0.204·z)`,
    `size` is +50 m for a radius over 80 m, +100 m over 130 m and −50 m under 25 m, and the drop
    height adds `0.4·drop` above 110 m. The aim scatters by ±16 m × (3.5 − skill).
  - They drop inside `800 + size` m of the aim (a stationary target: within the torpedo's run
    less 150 m, over water) and break away level and sideways at full power. After 150 steps
    they go back to the route.
  - Below the drop height their sink is checked by a quarter of the shortfall per step. Below
    8 m, or below 20 m within 75 m of the aim, they pull up.
- **Small bombs** (under 10 kg): `CASSETTE` (52).
  - The pilot flies on for a second, then to a point 3 km behind the target along its course
    (or along our bearing to a stationary one) and 250 m up.
  - From 1 km out it goes to a point 1 km short of the target, 50 m up, at full power.
  - Within 155 m it starts the pass. It levels at 45 m by pulling the climb rate toward it,
    damps sideslip, and slides onto the target's line while more than 200 m off.
  - It strews the bombs from `1080 m + speed·√(2h/g)` out, and ends the pass past the target,
    within 350 m, or after 160 steps (10, 10).
- **A ground attack with no waypoint after it** is a kamikaze dive (46), whatever the load.
  - The pilot picks a run-in point 1.5 km back along its course (±100 m of jitter), 500 m up and
    1 km to the side, then turns over the target's point, 400 m up.
  - It dives at 130 m/s with a gunnery lead, holds every trigger inside 50 m, and, in OpenIL2,
    explodes with its remaining load (plus 10 kg) on the ship it reaches, or where it strikes
    within 40 m of the target.
- **Strafers with rockets** fire them inside 570 m when on aim, 30 control steps apart.
- **Other aircraft without bombs** keep to the route.

A bombing waypoint without a target makes a level bomber release on the route when the
waypoint is within `speed · √(0.20387h)`. Wingmen release with their leader (`bombsOut` is
copied in `FOLLOW`). A release holds the bomb trigger for up to 128 control steps or until the
racks are empty (`turnOffTheWeapon`).
