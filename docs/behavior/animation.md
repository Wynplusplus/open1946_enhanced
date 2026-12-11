# Aircraft part animation

Status: **specified** for control surfaces, flaps and landing gear.

## Node transforms
A hierarchy node (`him.md`) can carry an extra local rotation and translation on top of its `Attaching`
transform. The runtime sets them with "chunk" calls naming the node:
- `setAngles(node, a, b, c)`: degrees. The local rotation is `Rz(a) · Ry(−b) · Rx(−c)`, about the node's
  own axes (verified from the engine's matrix builder). Here `Rz/Ry/Rx` are right-handed rotations, and the
  combined matrix uses the same Euler composition as aircraft orientation.
- `setLocate(node, xyz, ypr)`: a local translation `xyz` (metres) plus angles as above.
- `visible(node, bool)`.

A node's transform is `parent · Attaching · T(xyz) · R(angles)`. Values persist until set again.

## Inputs and ranges
- **rudder, elevator, aileron**: control surface positions in `[−1, 1]`.
- **flaps**: `[0, 1]`.
- **gear**: `[0, 1]`, where **1 = down** and 0 = up. The shipped meshes are modelled with the gear *retracted*
  (all angles 0), so a parked aircraft needs its gear animation applied.

Each aircraft defines, per input, a function from the input value to a set of node changes. The generic
default (used when an aircraft defines nothing else) is:
- rudder: `Rudder1_D0` pitch `−30·r`.
- elevator: `VatorL_D0` and `VatorR_D0` pitch `−30·e`.
- aileron: `AroneL_D0` and `AroneR_D0` pitch `−30·a`.
- flaps: `Flap01_D0` … `Flap04_D0` pitch `−50·f`.
- gear: none.

## Importer (OpenIL2)
The per-aircraft functions live in the user's installed runtime classes, as small methods that compute angles
from the input value. OpenIL2 does not ship them. At load time it evaluates these methods in a restricted
interpreter:
- **allowed**: float, double and int arithmetic and comparisons, branches, constants, local variables,
  `Math.sin/cos/abs/min/max`, the runtime's clamp-and-map helper `cvt(x, x0, x1, y0, y1)`
  (`y0 + (y1 − y0)·clamp((x − x0)/(x1 − x0), 0, 1)`), the shared scratch arrays used with `setLocate`, the
  chunk calls above, and calls to other such methods along the class chain.
- It **samples** each function at 41 points over its input range and stores the node states.
- The runtime then interpolates linearly between samples.
- Static fields: a class's static initializer runs once, on first use of one of its fields, in a lenient mode
  where unknown calls return zero values, and the fields it assigns are kept (gear angle tables are static
  `float[]` literals). Unassigned static fields and the fields of `this` start at zero/false and keep values
  the methods assign.
- `chunkFindCheck` reports the node as present.
- Any instruction outside this set (reading flight-model state, randomness, `World.cur()`, other objects'
  fields) aborts that method, and the default above is used for that input.

Coverage (2026-10-16, 404 aircraft × 5 channels): all but about 50 channels import; the rest read live
flight-model state.

The methods sampled are `moveRudder(F)`, `moveElevator(F)`, `moveAileron(F)`, `moveFlap(F)` (instance methods,
resolved along the class chain), and the gear statics `moveGear(HierMesh, F, F, F)` (left, right and tail/nose
gear, all driven by the same value) plus `moveGear(HierMesh, F)`.

## Parts that follow the flight model
Six more parts are driven by the aircraft's own methods, which read their value from the flight model
(`this.FM…`) rather than, or as well as, an argument. They are sampled like the others; while sampling, the
flight model answers: gear down (`FM.CT.getGearL/R/C()` and `getGear()` = 1), near and on the ground, the
channel's own value where it reads it, and 0 for everything else.

| Channel | Method | Value | Range sampled |
|---|---|---|---|
| bomb bay doors | `moveBayDoor(F)` | door position, 0 closed .. 1 open | 0 .. 1 |
| dive brakes | `moveAirBrake(F)` | brake position | 0 .. 1 |
| canopy | `moveCockpitDoor(F)` | canopy position, 0 closed .. 1 open | 0 .. 1 |
| steering | `moveSteering(F)` | nose or tail wheel angle, degrees | −90 .. 90 |
| wheel sinking | `moveWheelSink()` | `FM.Gears.gWheelSinking[0..2]`, how far the wheels are pressed in, m | 0 .. 0.5 |
| radiator | `update(F)` | `FM.EI.engines[i].getControlRadiator()` and `FM.EI.getRadiatorPos()` | 0 .. 1 |

- The radiator flaps have no method of their own: each class moves them in its `update`, along with much
  else. That method is run leniently (unknown calls answer zero values), and only the parts whose state
  changes with the radiator value are kept. The same filter applies to all six channels; a channel with no
  such part is left out.
- Many methods move a part only when the value differs from the one they saw last (`if (|old − x| > …)`).
  Before each sample the method is therefore run once with a value from the other end of the range, and what
  that call set is discarded; parts a sample does not touch stay at rest.
- Parts the methods hide at a position (`chunkVisible(name, false)`, e.g. canopy panes swapped as the canopy
  slides) are hidden there. This applies to every channel. Hiding a part hides only its own mesh.
- Inputs in OpenIL2: the dive brake and canopy positions from the controls, the steering angle and the
  deepest wheel sinking from the gear model, and the first engine's radiator flap position.

### Canopy and bomb bay doors
Aircraft with `CCockpitDoor 1` in their flight model have an opening canopy; its lever toggles only when the
canopy is fully closed or open, and the canopy then moves at 0.1 per second.

Bomb bay doors move in steps of the runtime's 30 ms tick: 0.05 per tick opening, 0.025 closing, until within
0.025 of the lever. The lever opens when a bomb is released from a bay (a hook named `_BombSpawn…`). Aircraft
with `CBombBay 1` also give the pilot a key, which toggles only when the doors are fully open or closed. AI
crews close the doors when their bomb attack ends.

## Propellers
Each engine `n` (1–6) has three propeller nodes: `Prop<n>_D0` (the blades), `PropRot<n>_D0`
(a spinning disc, hidden at first) and `Prop<n>_D1` (the stub left when it is shot away,
hidden at first). The disc and the stub hang below the blades' node, so they turn with it.

Every simulation step, for each engine with angular speed `w` (rad/s):
- Unless the propeller is shot off, it shows the blades while `|w| × 0.06 < 1` (below about
  160 rpm) and the disc above that. The swap happens only while the part currently shown is
  still visible (a damaged propeller is not replaced).
- With the blades shown (or when shot off) the angle advances by `57.3 × w` degrees per
  second, the real speed. With the disc shown it advances at a folded rate: take
  `57.3 × w` modulo 2880, divide by 2880, map `r ≤ 0.5` to `2r` and larger `r` to `2r − 2`,
  and multiply by 1200 degrees per second. The disc so turns visibly slowly, forwards or
  backwards, like a strobed propeller.
- The blades' node is set to angles (0, −angle, 0) (yaw, pitch, roll as for control surfaces).

The angles start at 0, 21.6, 45.9, 66.9, 45 and 9.2 degrees for engines 1 to 6.

When a hit takes a propeller off (`hitProp`), the engine seizes; if blades or disc were still
visible both are hidden and the stub shown, and the propeller stays in that state.
