# Controls

Status: **specified from the runtime's control code** for the parts below.

## Which controls exist (`.fmd [Controls]`)
Each key is 0 or 1; other values make the flight model invalid.
- **Surfaces and trim.** `CAileron`, `CElevator`, `CRudder`, plus trims `CAileronTrim`, `CElevatorTrim`,
  `CRudderTrim`. The trim levers start at `DefaultAileronTrim`, `DefaultElevatorTrim` and
  `DefaultRudderTrim`, and can be moved only where the trim control exists.
- **Flaps.** `CFlap`. `CFlapPos` 0–3: with 3 the lever has four positions (0, 0.2 combat, 0.33 take-off,
  1 landing), below 3 only up (0) and down (1). Without `CFlap` the flaps stay at 0.
- **Other.**
  - `CDiveBrake`: dive brakes.
  - `CUndercarriage`: retractable gear; without it the gear is fixed down and has no gear drag.
  - `CDifferentialBrakes`, `CLockTailwheel`, `CWheelBrakes` (default 1).
  - `CArrestorHook`, `CWingFold`, `CCockpitDoor`, `CBombBay`, `CStabilizer`.
- **Speed limits.** `CAileronThreshold` (360), `CRudderThreshold` (360), `CElevatorThreshold` (403.2), in
  km/h.

## Per step
`filter(target, x, τ, r)`: `x ← target + (x − target)·e^(−dt/τ)`, then move `x` towards the target by up to
`r·dt`.

- **Speed limits.** With `V` the body-x airspeed (m/s) and thresholds `A`, `R`, `E` (m/s):
  - aileron travel `max(0.2, A³/V³)` above `A`;
  - rudder `max(0.2, R²/V²)` above `R`;
  - elevator `kE = max(0.4, E²/V²)` above `E`.
  - AI aircraft use `V = (speed + 50) / 2` here instead, so their authority fades much later.
- **Trim.** The applied trim follows its lever with `filter(…, τ = 999.9, r = 0.25)`. A stick input `s`,
  clamped to the travel limit, gives `(1 ∓ |trim|)·s + trim`, using `−` when trim and `s` have the same sign.
- **Surfaces.**
  - Ailerons: `filter(…, τ = 0.2(1 + 0.3|s|), r = 0.025)`.
  - Elevator: `filter(…, τ = 0.3(1 + 0.3|s|), r = 0.022)`, then `elevator = clamp(ev − 0.25(1 − kE), ±1)`.
  - Rudder: `filter(…, τ = 0.35(1 + 0.3|s|), r = 0.025)`.
- **Throttle.** The player's throttle acts directly.
- **Flaps.** `filter(…, τ = 999, r)`. Raising: `r` goes from 0.15 to 0.25 /s between 150 and 280 km/h.
  Lowering: from 0.15 to 0.02 /s.
- **Gear.** `filter(…, τ = 999.9, r = 0.2)` (5 s travel). **Dive brakes:** `r = 0.5`.
- **Wheel brakes.** Rise at 0.3 /s and release at once.
- **Trim keys.** Each press moves a trim lever by 0.00625.

## Drag terms
Added to each wing half's drag coefficient:
- `0.5·GearCX·gear` per main gear leg, `GearCX` = 0.035 (0 for fixed gear);
- `radiatorCX·(radiator + cockpit door + bomb bay)`, `radiatorCX` = 0.003 (radiators: TODO);
- `AirbrakeCxS·airbrake`.

## Joysticks and gamepads (OpenIL2)
The input device is chosen from the Linux joystick devices (`/dev/input/js*`) by what the driver reports
(`JSIOCGNAME`, `JSIOCGAXES`, `JSIOCGBUTTONS`, and the input-event code of every axis and button,
`JSIOCGAXMAP`, `JSIOCGBTNMAP`): devices with fewer than two axes are skipped (gaming mice register as
joysticks), a device with the gamepad buttons (`BTN_SOUTH` …) is a gamepad and preferred, anything else
with axes is a stick.

A gamepad's analog controls are found by their codes: left stick `ABS_X`/`ABS_Y`, d-pad
`ABS_HAT0X`/`ABS_HAT0Y`. Pads with `ABS_RX`/`ABS_RY` (Xbox style) have the right stick there and the
analog triggers on `ABS_Z` (left) and `ABS_RZ` (right); others have the right stick on `ABS_Z`/`ABS_RZ` and
the triggers on `ABS_BRAKE` (left) and `ABS_GAS` (right). Triggers rest at −1; pads without analog triggers
use the `BTN_TL2`/`BTN_TR2` buttons. Face buttons are taken by their letter codes (`BTN_A` 0x130, `BTN_B`
0x131, `BTN_X` 0x133, `BTN_Y` 0x134), the order generic HID pads number them in.

Gamepad scheme (unless `--joy-map` is given):
- Sticks: dead zone 0.12 of the travel, then `m · (0.35 + 0.65 m²)` of the rest, gentle around the centre.
  Left stick: aileron and elevator; right stick sideways: rudder; right stick up and down: throttle at up to
  0.6 per second (to 100 %, 110 % with boost on).
- Right trigger past half way: guns; left trigger: wheel brakes, in proportion.
- Buttons act as the keyboard's keys (README), pressed and released with the button: RB bombs, LB rockets,
  A gear, B dive brake, X engine start/stop, Y cockpit or outside view, Start boost, Back next view target,
  L3 tail wheel lock, R3 canopy; d-pad up/down elevator trim (up = nose down), left/right flaps up/down.
