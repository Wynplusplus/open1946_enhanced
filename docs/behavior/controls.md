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
  defaults. Combinations with Shift/Ctrl/Alt and joystick buttons are not supported yet.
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
  next aircraft, \` chat; OpenIL2's own commands: F4 mouse aim, F7 flight assist, Tab next
  weapon group, C free look, Backspace fly again.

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
Tab (the `orders` group's `activate`, as the original's default) opens the orders menu, drawn at the
top left (5 % across, from two lines down; `HUD.renderOrder`) with the texts of `i18n/hud_order`: the
page's title, then its items numbered 1–9 and 0. While it is open the number keys and Esc go to it
(Esc or 0 is Back; Back on the main menu closes it). OpenIL2's pages: Main Menu (1 Wingman, 2 Group,
3 Technical, 4 Tactical, 5 Change Formation), Wingman and Group (1 Cover Me, 2 Target All, 3 Attack
Fighters, 4 Attack Bombers, 5 Attack My Target, 6 Break, 7 Rejoin), Technical (1 Aborting Mission),
Tactical (1 Tighten, 2 Loosen Formation: the flight's spacing ×0.667, at least 0.9, or ×1.333, at most
20) and Change Formation (1 echelon right, 2 echelon left, 3 vic, 4 finger four, 5 diamond, 6 line
abreast, 7 line astern, 8 javelin: formation types 2, 3, 6, 7, 8, 4, 5, 9 of `Formation.gather`, kept
at the flight's spacing). An order goes to the next
aircraft of the player's flight (Wingman) or all of it (Group; the original's sections, pairs and
squadron are not split out), stands until the next one, and closes the menu:
- Target All / Attack Fighters / Attack Bombers: each attacks the nearest enemy aircraft (of that
  kind) within 10 km, keeping its target while it lives;
- Attack My Target: the enemy the padlock would pick (nearest the view within 3 km), else as Target
  All;
- Cover Me: enemies within 1.5 km of the player, else formation;
- Break: fight at will (as Target All, out of formation);
- Rejoin: no attacks, back into formation;
- Aborting: turn for home (`readyToReturn`).
Ordered aircraft also leave the route corridor to fight. Ground control, frequency, drop tanks and
the voice replies are not ported. OpenIL2's weapon-group cycling moves from
Tab to Backslash for the keyboard (the gamepad keeps it on L1).
