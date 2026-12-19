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

Gamepad scheme (unless `--joy-map` is given; a stick uses "Joystick axes" below):
- Sticks: dead zone 0.12 of the travel, then `m · (0.35 + 0.65 m²)` of the rest, gentle around the centre.
  Left stick: aileron and elevator.
- Right stick: the view, at up to 2.5 rad/s: the head in the cockpit (as dragging the mouse), the orbit
  camera outside (the chase view turns into an orbit from behind), free look under mouse aim (back to the
  target when let go). R3 re-centres (head forward, chase view, end free look).
- Triggers (ZL / ZR, LT / RT): rudder left / right, in proportion (right minus left).
- L (LB): next weapon (as Tab); R (RB): fire the selected weapon while held ("Weapon selection").
- D-pad up/down: throttle at 0.6 per second (to 100 %, 110 % with boost on); left/right: flaps up/down.
- Buttons act as the keyboard's keys (README), pressed and released with the button: A gear, B wheel
  brakes (held), X dive brake, Y cockpit or outside view, Start boost, L3 engine start/stop.
- With Back held: d-pad up/down elevator trim (up = nose down), A canopy, B dive brake, X tail wheel lock,
  Y next view target, Start stability assist mode (F7).

## Joystick axes (`[HotKey move]`, `AircraftHotKeys.doCmdPilotMove`)
A stick's axes drive the original's move commands. Each takes the axis's position v (−1…1,
reversed for a command saved with a minus):
- **Flight controls:** `aileron`, `elevator`, `rudder` set the controls to v, through the stick
  response below. They follow the axis every frame (under mouse aim only once it's clearly
  moved).
- **The others act only when their axis moves**, as the original's axis events do, so the keys
  can still move those levers:
  - `power`: throttle `0.55·v + 0.55`, within 0…1.1, after the throttle's response curve; it
    acts once that moves by 0.01.
  - `power1`…`power4`: that engine's own throttle alone (`setPowerControl(v, engine)`).
  - `flaps`: `0.5·v + 0.5`. Up-and-down flaps (`CFlapPos` under 3) go up below the centre and
    down above it, logging `FlapsRaised` / `FlapsLanding`.
  - `brakes`, `brakes_left`, `brakes_right`: `0.5·v + 0.5`. OpenIL2's brakes act on both wheels
    together, so each side's axis brakes both.
  - `pitch`: the selected engines' propeller levers, `0.5·v + 0.5`, once that moves by 0.02.
  - `prop1`…`prop4`: that engine's propeller lever alone.
  - `radiator`: the selected engines' radiators, `0.5·v + 0.5`, by 0.02.
  - `mixture`: the selected engines' mixture, `0.6·v + 0.6`, by 0.02.
  - `trimaileron`, `trimelevator`, `trimrudder`: the trim lever at `0.5·v`.
  - `zoom`: the field of view, `(0.5·v + 0.5)·60 + 30` degrees.
  - `LeanF`, `LeanS`, `Raise`: the head's lean forward, to the side and its raise
    (`HookPilot`). The axis spans the range with a tenth to spare (forward from the default
    lean), within the head-move limits.
  - `boost` (a supercharger boost lever) has nothing to drive in OpenIL2.
- **Engine levers:** the main throttle reaches the selected engines only when it moves
  (`Controls.setPowerControl`), so an engine set by its own axis keeps its setting until then.
  OpenIL2 applies the engines' own axes from half a second into the flight, after the start
  has set the throttle.
- **Saved form:** the pilot's `controls.ini` under `[HotKey move]`, as the original's
  `settings.ini` has them: `JoystickDevice0 AXE_U=-power`.
  - The axis names are DirectInput's: X, Y, Z, RX, RY, RZ, and the sliders U and V.
  - OpenIL2 names the Linux axes by their input-event codes: `ABS_X`…`ABS_RZ` for those six,
    `ABS_THROTTLE` for U, `ABS_RUDDER` for V, `A<code>` for others, and `#n` for a raw axis
    number.
  - A file without the section keeps the defaults: X aileron, Y elevator, RZ (the twist)
    rudder, U (the slider) throttle reversed.
  - `--joy-map` replaces them for one flight.
  - OpenIL2 reads only the first device.
- **Binding:** the Controls screen lists the move commands at the end, under `move` ("HOTAS
  CONTROL"), with their axes. Click one and move an axis: the axis moved furthest past half its
  travel takes the command, reversed when moved down. The axis leaves the command it had, and
  the command its old axis. Backspace clears the command's axis and Escape gives up. (The
  original's screen is laid out differently; this is OpenIL2's.)

## Stability assist (OpenIL2)
An optional aid for flying, on unless started with `--no-assist`. It is not in the original. It has two
settings, cycled with F7 (gamepad: Back with Start) together with off:

1. **Rudder by hand** (the default): everything below except the yaw damper. The pedals move the rudder
   directly; an automatic rudder trim, learning only while the pedals are centred, slowly takes out the
   sideslip (rate `1.5 × kr × β` per second, at most ±0.5). After a rudder kick the sideslip dies out within
   about 5–7 s by the airframe's own damping plus the trim. Status line "Assist".
2. **Rudder too** (`--assist-rudder` at start): the assist also works the rudder (Yaw, below). Status line
   "Assist+rudder".

 The stick and pedals no longer set the control surfaces directly; the
assist works them so that:

- **Roll:** full stick gives the aircraft's full roll rate. With the stick centred the roll is stopped and the
  bank held where it was let go (not while the nose is within about 30° of the vertical).
- **Pitch:** stick deflection asks for a pitch rate, up to the rate that gives 90 % of the airframe's limit
  load pulling (`structure.limit_load`) or 40 % of it pushing. Centred, the nose holds its attitude: an
  integrator finds the elevator that holds it (automatic trim). It only learns while the elevator follows,
  so it does not wind up against the limits.
- **Protection:** on the commanded pitch rate, not the elevator. The angle of attack changes at the pitch
  rate less the flight path's turn rate, `(n − cos θ cos φ)·g / v`; the command is capped at that turn rate
  plus 2.5/s times the distance to the limit, so the angle of attack runs smoothly up to the limit and stays
  there. The limit is 2° short of the stall angle at the current flaps (`aoa_crit`), or the angle at which
  the load factor would reach 90 % of the limit load (by proportion from the present angle and load), and
  for pushing the angle giving 40 % of it. The status line shows "Assist (limit)" while it holds back.
  (A first version clamped the elevator travel when the angle of attack predicted ahead neared the limit;
  closing and reopening made hard pulls oscillate.)
- **Yaw** (setting 2 only): the rudder works against sideslip and damps yawing beyond the rate of a coordinated turn at
  the present bank (`g·sin φ / v`, so that turns are not resisted); pedal input adds to it and takes over in
  proportion. (A first version weighted sideslip 8 to 1.5 for yaw rate and damped all yawing; that left the
  yaw rocking after a disturbance and a slip in turns. Now 3 to 4.)
- **Flaps** (aircraft with flaps): the pilot's own setting counts as a minimum. Take-off flaps (the first
  step) with the gear down and the throttle at 60 % or more; on the approach (gear down, less throttle,
  airborne) landing flaps below 78 m/s indicated and the take-off-and-landing step (0.33) below 95 m/s;
  combat flaps (first step) for 2 s after the angle of attack comes within 4° of the stall or the
  protection holds back, with the gear up. Never a setting that would jam: past the combat position flaps
  fail when `(IAS − 81 m/s) × position > 8` (`docs/behavior/damage.md`); the assist keeps that product
  under 5, as the flaps take time to come up. Aircraft with plain up/down flaps get landing flaps only.
- **Engines:** the mixture looks after itself (as with `--easy-engine`), the propeller pitch is on its
  governor (automatic), and where the aircraft has a radiator control the radiator stays closed while cool
  and opens over the last 13 % below critical: from 82 % of the critical oil or coolant temperature
  (`TOILMAX`, `TWATERMAX`) of the hottest engine, fully open at 95 %, at up to 0.3 of its travel per second.
  Above 95 % the boost (WEP) is switched off; above 97 % the throttle ceiling comes down by 0.1/s (no
  lower than 60 %), and goes back up by 0.05/s below 93 %. The status line shows "(engine hot)" while the
  throttle is held back. In a four-minute full-power climb with boost the Yak-1B, Bf 109 G-6 and F4U-1 peak
  at 97 % of critical. The pilot's radiator and propeller keys are overruled while the assist is on;
  turning it off hands back automatic radiator and propeller and, under full realism, the mixture.

The flap and engine management also runs under mouse aim. The gains are scaled per aircraft and speed by its measured response (`Agility`, as for mouse aim). The
assist fades in between 25 and 45 m/s indicated and is off on the ground, under mouse aim (which flies the
aircraft itself), while replaying a track and while DeviceLink sets the stick. The cockpit's stick shows
the surfaces' positions, so it moves on its own.

## Weapon selection (OpenIL2)
The gamepad has one fire button, so a selector chooses what it fires, by the original's trigger groups
(each gun and store carries one: 0 machine guns, 1 cannons, 2 rockets, 3 bombs and torpedoes). The choices,
in order: all guns (groups 0 and 1), machine guns and cannons on their own (offered only when the aircraft
carries both), rockets, bombs. Only groups with rounds or stores left are offered. Tab (gamepad L) moves to
the next; when the selected group runs dry the selector moves to the first that has something left. The
status line shows the selection and what is left of it. The keyboard's own fire keys (Space, Enter, U, K)
fire their groups as before, whatever is selected.

## Key bindings (`GUIControls`, `HotKeyEnv`)
- Each command of the original has a name (`HotKeyCmd`, e.g. `Gear`, `AIRCRAFT_FLAPS_NOTCH_DOWN`,
  `Power50`), belongs to a key group (`pilot`, `aircraftView`, `misc`, `timeCompression`) and
  is labelled from the install's `i18n/controls` (the group names are labelled there as well:
  `pilot` = "Aircraft controls"). Key names follow `VK.getKeyText` (`Up`, `Equals`,
  `OpenBracket`, `NumPad-5`, `BackQuote`); `i18n/controls` translates them for display.
- A command has at most two keys. Binding a key (click the command, press the key): when the
  command already has that key, it keeps only that one; a key another command has is taken from
  that command (the original asks first, `ctrl.ReplaceCommand0/1`; OpenIL2 takes it and says
  so); otherwise the new key becomes the first and the old first key the second.
- The original saves the keys in the pilot's `settings.ini`, one `[HotKey <group>]` section per
  group with lines `<key>=<command>` (combinations as `Shift Z`, joystick buttons as
  `Joystick0 JoystickDevice0`). OpenIL2 writes the same form to `controls.ini` in the user data
  directory, headed `[OpenIL2 controls]` to say it lists every key (a command it doesn't name
  has no key); it can read an original `settings.ini`, where unnamed commands keep OpenIL2's
  defaults.
- **Combinations, stick buttons and the hat** (`HotKeyEnv` keys are pairs: a held key and the
  key pressed):
  - A combination is one modifier (Shift, Ctrl or Alt) held with a key: `Shift 4`. With
    several held, Ctrl counts first, then Alt, then Shift.
  - A key pressed with a modifier held runs the combination's command if one is bound; if
    not, the key's own command, as without the modifier. The command is released with the
    key, even if the modifier was let go first.
  - The first stick's buttons are `Joystick0 JoystickDevice0` … (from 0). Its hat's eight
    directions are `Pov0 JoystickPov0` … `Pov315` (degrees clockwise from forward). They press
    and release their commands as keys do.
  - In snap mode the hat's snap views come first, in pan mode its pan views (as for keys).
  - A command has at most two of these besides its two keys. Binding one works as for keys:
    on the screen, hold the modifier and press the key, or press the button or hat.
  - OpenIL2's file lists them since it is marked `[OpenIL2 triggers]`; older files keep the
    default ones. In an original file that has any, the commands keep only the ones listed.
  - The defaults are the original's: Ctrl and Shift arrows and Z/X for the trims and their
    resets, Shift 0–4 the propeller steps, Ctrl T drop tanks, Alt Space weapon 4, the Ctrl,
    Shift and Alt F-keys for the other outside and padlock views, Shift F1 gunsight, Ctrl E
    bail out, Ctrl L and Ctrl D cockpit light and dimmer; buttons 1–4 (`Joystick0`–`3`) fire
    weapons 1–4, and the hat snaps or pans the view. OpenIL2 adds the brakes on button 5
    (`Joystick4`).
- Escape is not bindable: it opens the Mission menu.
- The screen: the list at 32,32 962×562 (rows 32 units; group headings at x 16 in colour
  182,54,2, commands at x 48, their keys in a field 320 wide ending 48 from the right), the wheel
  scrolls; Back (`ctrl.Apply`) at 56,680, Default (`ctrl.Reset`) at 360,680, and at 664,680 the
  original's joystick Input setup, where OpenIL2 cycles its flight assist instead.
- OpenIL2's defaults (not the original's): arrows stick, Z/X rudder, `,`/`.` elevator trim,
  `[`/`]` aileron trim, `;`/`'` rudder trim, I engine, PageUp/= and PageDown/− throttle, W
  boost, 1 throttle 0 %, 2…9 throttle 20…90 %, 0 throttle 100 % (`Power10` unbound), O prop
  pitch auto, E/Q prop pitch ±, H/J mixture ±, M map pad (magnetos unbound, as the original), F/V flaps down/up, G gear, R
  radiator, N air brake, B brakes, L tail wheel lock, Space guns 1+2, Enter guns 2, U weapon 3,
  K weapon 4, T wing fold, Y hook, P canopy, D bomb bay, F1 cockpit, F2 outside, F3 chase, F8
  next aircraft, A autopilot (as the original), F12 bail out (and the original's Ctrl E), S pilot
  or gunner position (the original's C runs free look; the jumps to
  cockpit #1…#10 unbound, as the original), F9 toggle gunsight (and the original's Shift F1),
  Insert bomb sight automation, Home/End sight distance ± (the other sight commands unbound,
  as all are in the original), \` chat; OpenIL2's own commands: F4 mouse aim, F7 flight assist, Tab next
  weapon group, C free look, Backspace fly again.

## More pilot commands (`AircraftHotKeys.doCmdPilot`)
All are unbound by default, as in the original.
- **`GunPods`:** switches the gun pods off and on (`setGunPodsOn`, logging `GunPodsOff` /
  `GunPodsOn`) when the aircraft has guns that can be paused. No gun of the original can be
  (`isEnablePause` is false for all), so the command does nothing; OpenIL2 has it so it can be
  bound and saved.
- **`RudderLeft` / `RudderRight`:** full rudder while held; releasing centres it.
- **`AIRCRAFT_RUDDER_CENTRE`:** centres the rudder.
- **`AIRCRAFT_TRIM_V_0`, `_H_0`, `_R_0`:** put the elevator, aileron or rudder trim to zero,
  if the aircraft has that trim.
- **`Step0` … `Step100`:** set the propeller lever of the selected engines to 0–100 %. Only
  under complex engine management, and not while the pitch is automatic.
- **`Mix0` … `Mix100`:** set the mixture to 0–100 %, where 100 % is the normal mixture. Only
  under complex engine management.
- **`MagnetoMinus`:** steps the selected engines' magnetos down one (3 → 2 → 1 → 0; the original's
  `getControlMagnetos() − 1`) and logs `MagnetoSetup<n>`. Only under
  complex engine management.
- **`AIRCRAFT_DROP_TANKS`:** lets the external fuel tanks go (`Controls.dropFuelTanks`). They
  fall away as bombs with no power (`FuelTank` makes only wreckage).
- **`AIRCRAFT_BRAKESHOE`:** puts the wheel chocks on or takes them off (`FlightModel.brakeShoe`),
  logging `BrakeShoeOn` / `BrakeShoeOff`.
  - Only possible while the aircraft stands on its three wheels, touching the ground nowhere
    else, and moves less than about 1.2 m/s (`Gear`: speed² below 1.5). Never on seaplanes.
  - Chocked, it stays where it stands whatever the engines do.
  - The original also chocks aircraft parked on carriers and takes the chocks off when a
    wheel is hit; OpenIL2 does neither yet.
- **`EngineExtinguisher`:** fires the selected engines' extinguishers (`Motor.setExtinguisherFire`)
  and logs `ExtinguishersFired`.
  - **Charges:** each engine has the `Extinguishers` count of its `.emd` submodel (the Hs 129's
    Gnome-Rhône engines have one each; most engines have none). Nothing happens without a
    charge, or while the pilot bails out.
  - **What a charge does:**
    - past state 1, a 56 % chance of one state better; past 3, another 21 % chance of two
      more;
    - oil and water 4° cooler;
    - then a still-burning engine (past 2) goes to state 1 or 2 at random, and a damaged one
      to 0.
- **`CompressorPlus` / `CompressorMinus`:** step the selected engines' supercharger stage up or
  down (`Controls.setCompressorControl`, held within the first engine's stages) and log
  `CompressorSetup<n>`.
  - **Which engines:** engines with `cCompressor 1` in their `.emd` submodel, under complex
    engine management (the Yak-1B, LaGG-3, I-16 and La-5FN, for example).
  - **Picking the stage (`Motor`, compressor type 1):**
    - The engine tries every stage and takes the one giving most power (`compressorStepFound`).
    - With the pilot in charge, after that first search only the pilot's stage is used, so the
      stage stays where the pilot puts it as the aircraft climbs or descends.
    - Otherwise every stage is tried each step (the original every 128 ticks).
- **`EngineFeather`:** feathers the selected engines' propellers, or unfeathers them
  (`EnginesInterface.setFeather`), and logs `EngineFeather1` / `EngineFeather0`.
  - The first selected engine's switch decides which way. Only engines with `cFeather 1`
    (the Bf 110, Ju 88, He 111, B-25, P-38 and Mosquito, for example), and only under complex
    engine management.
  - Feathered, the blade angle runs to 1.55 rad, past the normal pitch range, at the
    pitch-change speed, unless the pitch gear is broken.
- **`Gear` (the lever):** works only in the air, with hydraulics, once the gear has finished
  its travel (`getGear` above 0.99 or below 0.01). It logs `GearUp` / `GearDown`.
- **`AIRCRAFT_GEAR_UP_MANUAL` / `_DOWN_MANUAL` (the hand crank):** move the gear 2 % a press,
  in the air, when the hydraulics are out and the gear is not jammed. They log `GearUp` /
  `GearDown` at the end of the travel.
  - **Without hydraulics:** the I-16's gear, flown by the player, always (`I_16.onAircraftLoaded`).
    The N1K's whenever its engine is not running. Any aircraft's after hydraulic damage.
  - Hydraulic damage leaves the flaps working (`setInternalDamage` 0); only flap-drive
    damage stops them.
- **`AUX_A`:** jettisons the bombs (`weapons.md`, "Jettison").
- **`BOMB_RELEASE_MODE`, `ROCKET_RELEASE_MODE`, `BOMB_RELEASE_TRAIN_AMOUNT`,
  `BOMB_RELEASE_TRAIN_DELAY`:** the release modes (`weapons.md`, "Release modes").
- **External tanks (`FuelTank`, `Mass.requestFuel`):**
  - A loadout's `FuelTankGun` tanks are carried on their own trigger (9), and the bomb
    triggers never release them.
  - Each tank's fuel is 0.9 of its `massa`, and the rest is the tank itself. Both count in
    the aircraft's mass.
  - The engines draw from the tanks first, shared evenly, and from the internal fuel only
    once they are dry.
- **`EngineSelect5`–`8` and `EngineToggle5`–`8`:** as the engine 1–4 commands, for engines
  past the fourth.

## Engine selection
Multi-engined aircraft (`[Aircraft] Type`, the FM's `Scheme`, above 1) have a selection of the
engines the pilot's engine controls act on (`EnginesInterface.bCurControl`), all at first. The
throttle, propeller pitch, mixture, magnetos, radiator and the engine start/stop key reach the
selected engines only; an unselected engine keeps its last setting (its throttle stays where it
was when it was deselected). The levers' current state, for the keys that step them, is the first
selected engine's.

Commands (`AircraftHotKeys` 90–110, none bound by default; OpenIL2 gives them the spare
canonical keys F15–F29): EngineSelectAll, EngineSelectNone, EngineSelectLeft, EngineSelectRight
(only that side's engines), EngineSelect1–4 (only that engine), EngineToggleAll,
EngineToggleLeft, EngineToggleRight (flip each engine's selection), EngineToggle1–4. The sides
(`getSublist`): layouts 2 and 3 left 0, right 1; 4 left 0–1, right 2–3; 5 left 0–1, right 3–4;
6 left 0, right 2; 7 left 0–2, right 3–5. Single-engined aircraft ignore them; a numbered
command for an engine the aircraft lacks does nothing.

## Control log (`HUD.log`)
Controls report their new state in a three-line log: the text of `i18n/hud_log` under the
control's key, right-aligned at 95 % of the screen's width, the newest line lowest, the three
slots counting down from 55 % of the height (fewer lines sit lower). A line lives 10 s and fades
from white to blue over its first 5 s; a fourth pushes out the oldest. Nothing is logged while a
track plays. OpenIL2 logs: gear (GearUp/GearDown, retractable gear only), flaps (FlapsRaised,
FlapsCombat at 0.2, FlapsTakeOff at 0.33, FlapsLanding), radiator (RadiatorOFF for automatic,
RadiatorControl*n* for tenths open), automatic pitch (PropAutoPitch), magnetos
(MagnetoSetup0–3), dive brake (DivebrakeON/OFF), tailwheel lock (TailwheelLockON/OFF) and the
engine selection commands (EngineSelect…, EngineSelect*n*OFF, EngineToggle…).

## Stick response (`Joy` sensitivity)
Each stick control (aileron, elevator, rudder, throttle) has a response setting, made on the Setup's
Input page and kept in the pilot's `input.ini` (`<control> dead p1 … p10 filter mode`; the original
keeps one per physical axis in `[rts_joystick]`, OpenIL2's sticks are already mapped to controls):
- filtering f (0–100): each update the position becomes 0.8·f % of the last plus the rest of the new;
- mode 0 (symmetrical): the position in raw units (−125…125); below the dead band (0–50) it is 0;
  else |raw|/12.5 picks the segment between the curve points (0 at the centre, then the outputs in
  per cent at 10 %, 20 % … 100 % input) and the output is interpolated, sign kept;
- mode 1 (one-sided, the throttle's default): the travel from the low end counts, 25 raw units a
  segment, the output spread over the whole range.
The default is straight, no dead band, unfiltered. Keyboard keys are not shaped. The gamepad scheme's
own centre curve comes first, the setting on top.

## Radio orders (`OrdersTree`)
Tab (the `orders` group's `activate`) opens the orders menu, drawn at the top left (5 % across, from
two lines down; `HUD.renderOrder`) with the texts of `i18n/hud_order`, `<key>_<country>` (the player's
regiment's country) before `<key>`. The page's title (the entry that opened it) comes first, then its
entries as "key. text". Entry k of a page is on command `order k`, keys 1–9 then Q W E R T Y U I for
10–17 (`[HotKey orders]` defaults), and the page's last entry (Back) is shown and picked on 0. Gaps are
blank lines. Esc closes the menu; Back goes up a page, or closes it on the main page. An order closes
the menu. Colours (`drawOrder`): red, dark red for an entry greyed out (picking it just closes the
menu), orange for a submenu; all grey while on the enemy's frequency.

Pages:
- Main: 1 Wingman, 2 Section, 3–6 Pair 1–4, 7 Group, 8 Anyone Help Me, 9 Ground Control,
  10 Frequency, 11 Bandits, 12 Technical, gap, Back. A flight of three or more has a group leader's
  names: Zveno 1–4 and Squadron for pairs and group. Side 2 uses the German names (`deWingman`,
  `deSection`, `dePara_k`, `deGroup`, `deZveno_k`, `deSquadron`).
- Wingman and Section: 1 Cover Me, 2 Target All, 3 Attack Fighters, 4 Attack Bombers, 5 Attack My
  Target, 6 Ground Targets, 7 Drop Tanks, 8 Break, 9 Rejoin, gap, Back.
- Pairs/zvenos and group/squadron: the same, with 8 Tactical and 9 Navigation instead of Break and
  Rejoin.
- Ground Targets: Attack All, Tanks, Flak, Vehicles, Train, Bridge, Ships, Drop With Me, Drop At Will.
- Tactical: Break, Rejoin, Tighten, Loosen, Change Formation, Keep Ordnance, Ordnance At Will.
- Change Formation: echelon right, echelon left, vic, finger four, diamond, line abreast, line astern,
  javelin (formation types 2, 3, 6, 7, 8, 4, 5, 9), Back on 0.
- Navigation: Next Checkpoint, Previous Checkpoint, Return To Base, Hang On Here.
- Technical: Start Engines, Aborting Mission.
- Ground Control: Request Assistance, Vector To Home Base, Vector To Target, Request For Landing,
  Request Take-Off Clearance, Request Runway Lights, Request Weather.
- Frequency: Friendly, Enemy.

Who hears an order (`cset`, chosen by the entry that opened the page): Wingman is the next aircraft of
the player's flight (the player's place + 1, for places 0–2); Section is places 2 and 3; pair/zveno k
is flight k of the player's squadron (the wings named like the player's but for the last digit, that
digit being the flight's place); group/squadron is all of them; Start Engines goes to the player's
flight. Aircraft flown by people are left out. On the enemy frequency the set is empty.

Greyed entries (`missionLoaded`), from the player's place: in a flight of two or fewer, Section. If
the player's flight is the squadron's first and the squadron has two or more: its leader sees the
missing flights greyed; anyone else in it is a wingman. Otherwise the leader of a flight of two or more
may only order its own pair/zveno (entries 3–7 greyed but its own). A wingman has 3–7 greyed, at an
odd place Wingman and Section too, and Start Engines unless at place 0.

What the orders do, and the reply from the first aircraft that heard it (`Voice.speak…`):
- Target All / Attack Fighters / Attack Bombers: each attacks the nearest enemy aircraft (of that
  kind) within 10 km, keeping its target while it lives ("Roger, we're targeting freely" …).
- Attack My Target: the enemy the padlock would pick, else as Target All ("Copy that").
- Cover Me: enemies within 1.5 km of the player, else formation ("Roger, I've got you covered" …).
- Break: fight at will; Rejoin: no attacks, back into formation.
- Ground Targets (`OrderGT`): each flight looks for an enemy unit of that kind (any; tanks; flak;
  vehicles; trains; ships) within 4 km of its leader (9 km for bridges and ships) and attacks it
  ("Roger, we are starting our attack run"); none found: "Unable". Bridges are map objects OpenIL2's
  ground attack does not pick yet, so they get "Unable".
- Drop With Me: aircraft with bombs keep formation instead of their own bombing run (maneuver 43
  becomes 24), and release theirs the moment the player releases bombs ("Bombs away"), once. Drop At
  Will undoes it. Both answer "Roger".
- Drop Tanks: external fuel tanks go ("Roger, we're dropping tanks"), "Unable" without any.
- Tighten / Loosen: each flight's spacing ×0.667 or ×1.5 (0.9 to 20). Change Formation: the new type
  at the same spacing. The replies name the formation where the original has a phrase for it, else
  "Roger".
- Keep Ordnance: no jettisoning bombs to fight (`bKeepOrdnance`); Ordnance At Will undoes it.
- Next / Previous Checkpoint: the route's next or previous waypoint (not while landing).
- Return To Base: as the AI's own return, to the waypoint before landing, bombs gone.
- Hang On Here: the flights' leaders circle (maneuver 45) for two minutes ("Roger, holding here").
- Start Engines: "Roger" from the player's flight.
- Aborting Mission: only the player leaves its flight; the others fly on.
- Anyone Help Me: the squadron goes for the enemy attacking the player, else for enemies within 10 km
  ("Roger, we're engaging"); with none: "You're all clear".
- Bandits: nothing visible.

Ground control speaks for the player's side (actor 4 home base, 6 the tower):
- Request Assistance: friendly fighter flights not of the player's squadron, on their route, not
  fighting and within 31.6 km (1e9 m²) escort the player (maneuver 59). "This is Home base" then
  "Vectoring fighters to your area, hang on tight" or "We are sending fighters to your location", or
  "Negative, no other fighters are near by" / "Negative, all available fighters are busy".
- Vector To Home Base: the bearing to the route's last waypoint in 30° steps rounded down ("0",
  "030" … "330"): "This is Home base", "Vector", the heading, "Good luck". Vector To Target: the next
  ground-attack or target waypoint from the current one, else the last ground-attack one: "Vector",
  heading, "Good luck". With Realistic Navigation Instruments a reply only comes within the radio
  horizon, (√(12.476·h₁) + √(12.476·h₂))·1000 m, and 90 km, after 10 s + random × distance/7000 s
  (/6000 for the target).
- Request For Landing (`landingFeedback` at the route's landing waypoint): gear down or the field
  free: the player's place word ("First" … "Sixteenth", flight × 4 + place) then "You're cleared for
  full stop" / "Control tower confirm you're cleared to land" / "Approach control here, proceed";
  an aircraft on final past point 5 within 800 m: "Attention, traffic is on the runway, go round" /
  "Abort approach"; one taking off there: "Abort approach" / "Wave off".
- Request Take-Off Clearance: "You're cleared for take off" when no aircraft is within 70 m of the
  point 69 m ahead, else "Ground control here, stand by".
- Request Runway Lights: with an airfield within 10 km, "Roger", or "Negative" with an enemy aircraft
  within 12 km.
- Request Weather: the wind's direction step word (`Wind.getHDG`, the mission's wind) and "Good luck".
- Frequency Friendly / Enemy: which side's radio the player hears; on Enemy no one of ours takes
  orders.

OpenIL2's weapon-group cycling moves from
Tab to Backslash for the keyboard (the gamepad keeps it on L1).

## Autopilot (`autopilot`, `AircraftHotKeys` record 270)
"Autopilot" (A, `[HotKey misc]`) switches the player's cockpit out of real mode: the aircraft's
AI pilot (`Maneuver`) flies it along the flight's route, from the waypoint it was flying to,
until the key is pressed again (log `Autopilot_On`/`Autopilot_Off`). At a gunner's or
bombardier's station it acts on the pilot's seat (single player only). Leaving the pilot's
seat engages it as well (Auto Autopilot), and coming back releases it unless the player had
switched it on.

OpenIL2 hands the aircraft to the AI pilot that flies its wingmen (`ai.rs`, the cruise
autopilot: waypoint speeds and heights, the heading to the next point), starting at the map
pad's current waypoint. Stick, rudder, throttle, flaps, gear, brakes and air brake are the AI
pilot's; the rest stays with the player. Differences: it takes over only in the air; with no
route it holds the heading and height it had; it keeps flying for the last waypoint, a landing
one included, instead of landing.

## Time compression (`HotKey timeCompression`, `TimeSkip`)
Single player only (no effect in multiplayer):
- `timeSpeedUp` doubles the speed up to 8×, `timeSpeedDown` halves it down to 1/4,
  `timeSpeedNormal` returns to 1×; each change is announced in the control log
  ("TimeSpeedDown4", "TimeSpeedDown2", "TimeSpeedNormal", "TimeSpeedUp2", "TimeSpeedUp4",
  "TimeSpeedUp8"). `timeSpeedPause` does nothing in flight (the original's pause is its menu).
  The original binds `[`, `]`, `'` and `P`, which are OpenIL2's trims and canopy, so OpenIL2
  binds keypad +, keypad − and keypad * (Pause for `timeSpeedPause`).
- `timeSkip` (unbound in the original; OpenIL2 binds keypad /) starts or stops the time skip:
  only flying, on a plain leg of the route (the current waypoint a `NORMFLY`; before an attack
  point "STargetIsNearby", otherwise "SNowhereToSkip"), with the aircraft able to fly and fight
  ("SAicraftDamaged"), at least 5 % of its fuel ("SFuelLow") and no enemy aircraft or ground unit
  within 4 km across ("SEnemiesAreNearby"). Time then runs at 256×, the autopilot flying (turned
  on for it, and off again after unless it was on), and the screen shows the flight time
  (`m:ss`) at the top right. Once a second of flight it checks, and stops saying why: the next
  waypoint taken ("WaypointReached"), the aircraft damaged ("AicraftDamaged"), a hit, blast or
  collision ("EnemiesAreNearby"), fuel under 5 % ("FuelLow"), an enemy within 4 km
  ("EnemiesAreNearby"). The speed changes are refused while it runs.
- OpenIL2 runs compressed time as fast as 40 ms of simulation work per frame allows, so on a
  slow machine 8× or the skip's 256× may run slower.

## Level stabilizer (`Stabilizer`, `Controls.update`)
Bombers, and aircraft whose flight model has `CStabilizer 1`, have a level stabilizer
(`StabilizerControl`), toggled with "StabilizerOn"/"StabilizerOff" in the control log. The
original binds N, OpenIL2's air brake, so it has no default key. While on (and the autopilot
off, at the pilot's seat) it flies the surfaces each tick:
- aileron `−0.1·bank° − 2·ω_x`;
- rudder `−0.1·sideslip° + 20·ω_z`;
- elevator `clamp(−500·(v̂_z − 0.001), ±0.8) − 0.2·pitch° − 0.05·AoA° + 25·ω_y`, holding the
  flight path level;
with ω the body rates and v̂ the direction of flight. Losing the stabilizer-trim and autopilot
control run to damage (`setControlsDamage(3)`) turns it off with "FailedAutopilot", and the
course autopilot with it. While either flies, the pilot's controls don't move the surfaces;
the rudder they hold carries over from tick to tick.

## Course autopilot (`CourseAutopilot`, `Controls.update`)
- **Who has one:**
  - Norden sights (`TypeHasNorden`: the B-17, B-24, B-25 and B-29). Logs `C1AutopilotOn` /
    `Off`.
  - Patin units (`TypePatinAutopilot`: the Ju 88 family, the Do 335, and the bombers with the
    Lotfe 7C sight such as the He 111). Logs `CourseAutopilotOn` / `Off`.
  - It toggles on bombers, Patin aircraft and aircraft with a level stabilizer, in single
    player. Turning it on turns the level stabilizer off (and the other way round).
- **Flying:** the stabilizer's law, while a steering signal p (−1 left … 1 right, the PDI) is 0.
  Otherwise:
  - |p| < 0.2: the rudder grows by `0.5·|p|·p` each tick, and aileron `−0.02·bank − 2·ω_x`.
  - Larger: the rudder grows by `0.3·|p|·p`, and the ailerons bank to `max(16·|p|, 4)°` toward
    the turn (fighters `max(25·|p|, 12)°`), aileron `−0.01·(bank − wanted)`.
  - The rudder stays within ±0.33. The elevator holds the flight path level as with the
    stabilizer.
  - It flies from every seat, the bombardier's included.
- **The steering signal:**
  - Lotfe 7C bombers: the heading bug's error over 20°, within ±1.
  - Do 335: the heading bug's error over 30°, within ±1.
  - Ju 88 (Patin) and the Ju 88 torpedo bomber's sight: 0, wings level only.
  - Norden: the sight's turn minus a third of its side slip.
- **Norden sight turn:**
  - Clutch free: `SIGHT_TURN_LEFT` / `RIGHT` move the turn by 1/60 (0.5° of its 30°), within
    ±1, logging `BombsightHead` with the degrees to 0.1. `SIGHT_TURN_CENTER` zeroes it.
  - `SIGHT_TOGGLE_CLUTCH` engages the clutch (`BombsightClutchENGAGED` / `DISENGAGED`) on the
    heading plus the turn. While engaged the turn is that heading's error over 30°, so the
    aircraft flies to it.
  - Clutched, the turn keys move that heading by 0.025° (logging `BombsightTurnLeft` /
    `Right` with the autopilot on). The centre key sets it to the heading now and logs
    `BombsightTurnCenter`.
  - The centre key also zeroes the side slip.
- **Heading bug** (`headingBug`, 0 at the start):
  - The sight's turn keys move it by 0.025° on the other sights, logging `BombsightTurnLeft` /
    `Right`. The centre key sets it to the heading now and logs `AutopilotCourseLevel`.
  - `AUX1_PLUS` / `AUX1_MINUS` move it by 1°. On Patin aircraft they log `AutopilotCourseRight`
    / `Left` with the bug's degrees. On others they move it silently (the original logs
    `CompassHeading` for cockpits that print it).
  - The bug wraps from below 0 to 359 and from 360 to 0.
- Holding a turn or `AUX1` key repeats it every frame after half a second.

## Lights and air-show smoke (`toggleNavLights`, `toggleLandingLight`, `toggleSmokes`)
The original's shipped settings leave navigation and landing lights unbound; the cockpit light
is `Ctrl L` (bound by default, "Key combinations").
- **Navigation lights** (`AS.setNavLightsState`): a flare sprite on each `_NavLight0..5` hook
  (`3DO/Effects/Fireworks/Flare{Red,Red,Green,Green,White,White}.eff`); the control log says
  "NavigationLightsON"/"NavigationLightsOFF" when the aircraft has the hooks.
- **Landing lights** (`AS.setLandingLightState`): `FlareWhiteWide.eff` on `_LandingLight00..03`,
  with "LandingLightON"/"LandingLightOFF".
- **Air-show smoke** (`AS.setAirShowState`): `AirShowRedTSPD.eff` from `_WingTipL` and
  `AirShowGreenTSPD.eff` from `_WingTipR`, silently.
- **AI aircraft** (`Maneuver.turnOnChristmasTree`/`turnOnCloudShine`): when the sun is more than
  0.22 below the horizon (`ToSun.z < −0.22`), the navigation lights burn taking off and landing
  and the landing lights landing; otherwise they're off.
- Sprites stay on their hooks. Beyond `PerspCompensDist` metres a sprite grows by
  `PerspCompensScale` × (distance / PerspCompensDist − 1), so the lights stay visible at range.
  This is OpenIL2's reading of those keys; the original's renderer isn't available to check.

## Cockpit light and gunsight dimmer (`cockpitLight`, `cockpitDim`)
Both work only from inside, and switch every crew station's cockpit at once (the original's
`doToggleLight`/`doToggleDim`). The original's defaults are Ctrl combinations, so neither has a
default key in OpenIL2.
- `cockpitLight` sets each cockpit's `cockpitLightControl`. In the original each cockpit class
  turns on its lamp lights and its listed `_night` materials (`setNightMats`: layer 0 of
  `<name>_night` enabled, the luminous instrument markings). OpenIL2 shows every `_night`
  material of the cockpit mesh while the light is on. In place of the lamp point lights, it
  lights the cockpit at least to 0.45 of daylight.
- `cockpitDim` sets `cockpitDimControl`, which the cockpits' own instrument code reads (the
  reflector sight's tint glass, for example).
