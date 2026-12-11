# Mouse aim

Status: **OpenIL2's own addition** (the original game has no mouse aim). It works like War Thunder's
"instructor" controls. Code: `crates/il2-game/src/mouse_aim.rs` (target, controller, response
measurement) and `aim_test.rs` (headless scenarios and the gain tuner). The overlay is
`Hud::aim_overlay`.

## Using it
- `F4` turns mouse aim on or off. `--mouse-aim` starts with it on. While it is on, the cursor is captured.
- The mouse moves a **target direction**. The camera looks along it from behind and a little above the
  aircraft, so the target is always at the centre of the screen and the aircraft sits below it.
- The aircraft flies its nose onto the target with ailerons, elevator and rudder.
- Moving the mouse up past the vertical carries the camera over the top, as in a loop. Once the nose
  has caught up (within 25°), the view rolls upright again at 1.5 rad/s.
- Hold `C` for **free look**: the camera turns on its own and the target stays put. Release `C` and
  the camera returns to the target.
- The mouse wheel sets the camera distance (8–80 m). The mouse is finer when zoomed in.
- In the cockpit (`F1`) the head looks along the target, within the usual limits. `F2` (orbit)
  still works; the target holds while you orbit.
- **Overrides**: arrow keys, `Z`/`X`, or a stick moved more than 10 % take over their axis for as long
  as they are held. When released, the mouse aim takes the axis back.
- **On the ground** the controller steers along the target and locks the tail wheel while the target
  is within 15° of the nose. It never pushes the stick forward (`ground_push`, default 0) until the
  aircraft has flown for 2 s at 1.15 × `Vmin`. Tail-draggers nose over easily, and wheel bounces on
  the take-off run must not turn into a push. To take off: full throttle, target a few degrees above
  the horizon.

### The overlay (third person)
- **White circle**: the target, at the screen centre.
- **Green cross**: where the nose points, 1000 m ahead (about gun convergence). When the nose is off
  screen, a green chevron on a ring around the centre points towards it.
- **Top left panel**: IAS, altitude, throttle (WEP), heading, load factor; AGL below 300 m; gear,
  flaps and air brake when they are out. The old speed-bar lines are hidden in this view.
- **Warnings** at the top centre: `Critical angle of attack` (the stall protection is limiting the
  pull, or the AoA is within 2° of the stall), `STALL`, `OVERLOAD` (over the structure's limit load),
  `PULL UP` (below 150 m AGL and sinking faster than 15 m/s).

## The controller (`AimPilot::update`, once per flight-model tick)
Body frame: x forward, y left, z up. `t` is the target direction in the body frame. The controller
works with its components forward, right (−t.y) and up (t.z), and the off-axis angle
`off = acos(forward)`.

1. **Aircraft response.** When mouse aim starts, `Agility::measure` flies copies of the flight model
   at 2000 m, every 50 km/h from 150 km/h up to the flutter speed. Each copy gets a 2 s full-aileron
   step, which gives the steady roll rate `p_max` and the time to reach 63 % of it (`roll_tau`). It
   also gets 0.2 elevator and 0.3 rudder steps (mean rate over 0.3–0.8 s, minus a free run), which
   give the pitch and yaw rate per unit deflection. This costs a few milliseconds. In flight the
   values are interpolated at the current IAS, and each channel's gain is divided by its response
   relative to a reference fighter (`P_REF` 1.5, `Q_REF` 0.7, `R_REF` 0.35 rad/s). One gain set
   therefore fits a Yak-3 and a B-17. Without a measurement the gains follow `(v_ref / v)^speed_exp`.
2. **Roll goal.** The goal blends between two aims, by a smoothstep on `off` from `blend_lo` (22°)
   to `blend_hi` (37°):
   - *Coarse* (large `off`): put the target in the plane of symmetry above the canopy, so the lift
     vector points at it. For targets behind, aim the lift below them by up to `behind_bias`, so the
     aircraft turns level or downwards instead of looping up and bleeding speed.
   - *Fine* (small `off`): wings level plus the bank of a coordinated turn at the rate that closes
     the lateral error, `atan(v · r / g)` with `r = fine_turn · lateral − (target turn rate)`.
   - *Push*: targets mostly below (`−up > 2·|right|`) and within `push_max` (22°) are reached with
     negative g, rolling so the target lies under the floor, instead of rolling inverted. The exit
     has hysteresis.
3. **Roll.** First the roll error is predicted `roll_lead · roll_tau` ahead. The commanded roll rate
   is then `min(√(2·a·err), roll_lin·err, p_max)`, with `a = roll_acc · p_max / roll_tau`: the rate
   the aircraft can still stop from in time. Aileron = `roll_p` × the rate error, scaled.
4. **Pitch.** The pitch-plane error is `atan2(up, forward)`. For targets behind it is always a pull.
   The commanded pitch rate is `pitch_k · error` plus the target's own turn rate (feed-forward,
   `aim_ff`). It is limited to the rates of the load-factor limits,
   `(n − cos γ) · g / v` for `n` = 0.95 × the structure's limit load (−0.5× that when pushing).
   Elevator = `pitch_ff` × command + `pitch_p` × rate error, scaled.
5. **Protection.** Two elevator limits close in when the angle of attack, predicted `lim_lead`
   seconds ahead, nears the stall less `aoa_margin` (1.3°). They also close in near the AoA that
   would give the limit load (`α0 + (α − α0) · n_lim / n`, with α0 = −1.5°). On the way in, each
   limit first catches the current elevator and then moves by `lim_rate · (limit − predicted)` per
   second. When clear of the limits they relax at 3/s.
6. **Rudder.** When fine aiming: `yaw_k` × lateral error. When manoeuvring: `beta_k` × sideslip,
   with at most `rud_coarse` of travel. Both add yaw-rate damping.
7. **Integrators** for pitch, yaw and roll take out the steady errors left by trim, torque and
   speed changes. They run only within `int_band` (5°) of the target and never on the ground.

## Tuning and results
`openil2 --aim-test <classes|->` flies the scenarios in `aim_test::SCENARIOS` headless, in under
2 s for 13 aircraft. Each run starts in trimmed level flight at 3000 m and 80–100 % throttle, then
the target moves:
- small, 15° and 45° offsets;
- ±90°, 150° and 180° reversals;
- up 20, down 15 and down 60;
- slow (250 km/h) and fast (600 km/h) 90° turns;
- a steady 12°/s sweep and two wandering paths like a mouse.

It reports:
- reach: the first time within 3°;
- settle: the time after which the nose stays within 1°;
- overshoot, maximum G and minimum speed;
- seconds past the stall angle or over the limit load;
- RMS tracking error;
- a mouse-aim take-off on flat ground.

`IL2_AIM="name=value,..."` overrides gains (angles in degrees), `IL2_AIM_ONLY` filters scenarios,
and `IL2_AIM_TRACE=1` prints every few ticks. `IL2_AIM_AGILITY=1` prints the measured responses.
`IL2_AIM_TUNE=<rounds>` runs a coordinate search over all gains: each gain is tried ×(1 ± step) and
kept if the score improves, and the step halves when a round brings nothing. The score is
settle + ½ reach per scenario, 2 × RMS for the tracking runs, and penalties for stalling,
overload and failure.

The default gains came from four tuning passes. They were tuned on the Bf 109 G-6, Spitfire IX,
P-51D, Fw 190 A-8, Yak-3, A6M2, Il-2M, I-16 type 24, Me 262, B-25J, He 111 H-6, B-17G and
TB-3. They were checked on aircraft the tuner never saw (Hurricane IIb, P-47D-27, La-7, Ju 87 D-5,
Ki-84, Bf 110 G-2, MiG-3, G4M1): every fixed-target scenario settles, and all of them take off.

Times for the Bf 109 G-6 at 400 km/h:

| target | within 3° | within 1° | max G |
|---|---|---|---|
| right 15° | 1.8 s | 2.6 s | 2.0 |
| up 20° | 0.8 s | 1.1 s | 4.1 |
| down 15° (push) | 0.8 s | 1.0 s | 1.0 |
| left 90° | 4.6 s | 5.5 s | 4.7 |
| reverse 180° | 8.8 s | 10.1 s | 4.6 |
| steady 12°/s sweep | RMS 0.4° | | |

A 90° turn in 4.6 s is close to the aircraft's limit: about 26°/s instantaneous turn rate at the
stall-limited 4.7 g, plus the roll in. No scenario overloads or damages any of the 21 aircraft. The
only time past the stall angle is under a second, in some low-speed turns (250 km/h, or after a
150° turn has bled the speed off).

Known limits:
- The TB-3 is too sluggish to hold 1° in the wandering runs.
- In the flat-ground take-off test the A6M2 bounces on its gear and noses over at about 75 km/h,
  even with the stick held neutral. That is a ground-handling problem of the flight model, not of
  mouse aim.
- Jets (Me 262) spool up for well over 30 s from idle before they roll.
