# Cockpit view

## Which cockpit an aircraft uses

An aircraft class names its cockpit in its static initializer as the property `cockpitClass`
(one class, or an array of classes for multi-crew aircraft whose first entry is the pilot's
seat). The cockpit class's constructor passes its hierarchy file, a path under `3do/cockpit/`
ending in `.him`, to the cockpit base class. OpenIL2 finds the first such string constant in the
cockpit class. Properties are keyed by class: many classes (393 in the aircraft package, the
Yak-15 and A-20C among them) get their own class object from the engine helper `CLASS.THIS()`, which
answers the class whose code calls it, rather than from a class literal. Of the 404 `air.ini` entries
300 have a cockpit; the others (B-17, Gladiator, MS.406, G.55, the ace skins …) are AI-only in this
version and have no cockpit class.

Of the 404 classes in `air.ini`, 241 have a cockpit. The rest are AI-only types and the "ace"
variants (`BF_109G6GRAF`, `LA_7KOJEDUB`, …), which the original doesn't let the player fly from
the cockpit either. For these OpenIL2 falls back to the chase view.

## Placement

The cockpit actor sits on the aircraft with a hook that copies only the orientation. Its origin
is the aircraft's origin and its axes are the body axes, so the cockpit mesh is in body
coordinates. The pilot's eye is the cockpit mesh's `CAMERA` hook (`CAMERAAIM` is the eye when
aiming through the gunsight). The world camera takes the same point: the aircraft position plus
the rotated `CAMERA` offset. Head movement turns the view around that point.

The original draws the cockpit in its own pass with its own camera and near clip plane. OpenIL2
does the same: the world is drawn with a 0.5 m near plane, then depth is cleared and the cockpit
is drawn with a 2 cm near plane, so instruments close to the eye neither clip nor fight with
distant terrain for depth precision. The default horizontal field of view is 90°.

## Materials

Cockpits use untextured layers (`tfNoTexture 1`) that draw their `ColorScale` colour. An example
is the `Mask` material: black with zero alpha and blending on, which hides geometry without
being seen. See `docs/formats/mat.md`.

Cockpits ship 1×1 placeholder textures for the aircraft's skin materials (`Gloss1D0o`,
`Matt1D0o`, `Gloss1D1o`, …, `OverlayD0o`). Most cockpit constructors replace them with the
aircraft's own materials (`mesh.materialReplace("Gloss1D0o", aircraft.material(...))`), so the
fuselage seen from inside wears the outside skin. OpenIL2 does this for every cockpit by name.

Materials named `…_night` are the lit versions of gauge faces, drawn as extra face groups.
`setNightMats(on)` enables them when the pilot switches on the panel lights. They are off at
start, so OpenIL2 leaves them out.

## The aircraft seen from its cockpit
The aircraft's own model stays in the world while its cockpit is shown (`drawing(true)` unless the cockpit
is hidden), so wings, nose and tail show around the cockpit, which is drawn over it. Seen from the cockpit
the crew figures are hidden: the runtime sets the near visibility distance of every material named
`Pilot…` to 15 m when the cockpit has a mirror or asks for it (`hidePilot`). OpenIL2 hides the nodes named
`Pilot…` and `Head…` in every cockpit view. Some bomber cockpits hide a few more of the aircraft's parts
(`Blister1_D0`, `fakeNose_D*`, turrets) from their own code.

Many cockpits carry their own copies of parts of the aircraft (inner wings with all damage levels
`WingLIn_D0` … `D3`), and their code shows the copy matching the aircraft
(`aircraft().hierMesh().isChunkVisible(name)`); those questions are answered from the aircraft's parts.
Unused marking slots in cockpits are materials whose alpha-tested layer has `ColorScale 0 0 0 0`: they draw
nothing (the colour scale multiplies the texture before the alpha test, `docs/formats/mat.md`). Seen from the
cockpit the aircraft's back faces are culled, as with single-sided materials in the original.

## Mirror
A cockpit with a rear-view mirror has a material named `MIRROR` (on the `Mirror` part, mounted on
`BaseMirror`). The runtime draws the world a second time, from a camera at the mirror, into an image that the
mirror's surface shows.

- **Camera.** In the frame of the mirror's surface (its normal pointing towards the pilot), the eye at
  `(x, y, z)` gives the camera `0.45 · (x, y, −z)`: the eye's reflection behind the glass, pulled in towards
  it, which widens the view beyond a flat mirror's. The camera looks through the glass.
- **Image.** Only what lies on the pilot's side of the glass is drawn (the near plane is the glass). Each
  point of the surface shows the world point whose line to the camera crosses the glass there.

OpenIL2:
- The mirror's surface is the set of its triangles with that material, taken from the posed cockpit each
  frame: its plane from the triangles' normals, oriented towards the eye; its texture coordinates as the
  least-squares affine function of the position on the glass. The view-projection maps a world point to the
  clip position of the texture coordinate where its line to the camera meets the glass, so the picture lands
  on the surface the way the mirror's texture is laid out, whatever the model's axes.
- The image is 512 × 512 pixels and has sky, terrain and the world's objects, not the cockpit. It is drawn
  only in the cockpit view of an aircraft whose cockpit has a mirror, and not while the mirror is hidden.
- **`showMirror` (unbound; `Main3D.viewMirror`, default 2):** cycles 2 → 0 → 1.
  - 0: the mirror isn't drawn. OpenIL2 leaves the glass dark grey.
  - 1: drawn without the static objects and plates (`MaxStaticVisualDistance`,
    `MaxPlateVisualDistance`). OpenIL2 leaves out its instanced objects (buildings, trees).
  - 2: drawn with everything.

## Reticle brightness (`AUX_C`, `CockpitPilot.toggleReticleBrightness`)
The pilot's cockpit keeps a reticle brightness, 1.0 at first. `AUX_C` (unbound in the
original's defaults) raises it by 0.2; at 1.6 or more it goes back to 0. The reticle material
(`getReticleMatName`, `Reticle`; `ReticleGlow` and `ReviReticle` in two cockpits, plus a second
`Reticle1` in three) gets the brightness × 0.75 as its Shine (self-illumination; 0.05 at
brightness 0), against the 0.75 its file gives. The control log shows
`ReticleBrightness` with brightness × 5 + 1 (1 … 8).
OpenIL2 scales its reticle materials' colour by Shine / 0.75, for every cockpit's set of those
names.

## Head up (`cockpitUp`, `CockpitPilot.doToggleUp`, `HookPilot.doUp`)
- **What it does:** moves the pilot's eye to the cockpit's `CAMERAUP` hook, the head raised
  over an open canopy (to see over the nose), and back.
- **When:** only in the cockpit view, not while aiming (`cockpitAim`), with the pilot's
  cockpit focused, and only for aircraft with cockpit door control (`bHasCockpitDoorControl`).
  - Raising it needs the door open: control at least 0.5 and the door at least 0.99 open.
  - Lowering it is always allowed.
  - Raising also needs a `CAMERAUP` hook. In this install five cockpit meshes have one: the
    A6M5c, A6M7 (62), D.XXI early and late, and F4U-1.
  - The D.XXI's cockpits raise it only with the tilting canopy open (`tiltCanopyOpened`), and
    lower it when the blister is gone.
- **Reset:** entering a cockpit lowers the head (`focusEnter`).
- **Key:** unbound.

## Keyboard views (`HookKeys`, `HookPilot.snapSet`, `panSet`)
Two sets of commands share the numpad: the pan views (on at the start, `bPanView`) and the snap
views. `SnapPanSwitch` (unbound in OpenIL2; F9 in the original, where OpenIL2 has
`cockpitAim`) changes between them. Each change forgets the held snaps and looks ahead.
- **Pan views:** each press moves the head's target one step from where it was going.
  - The steps are 45° in azimuth and 30° in tangage. The head is held within ±145° and
    −60°…90° (`CockpitPilot`'s defaults).
  - At an azimuth limit the target first goes back onto the step grid.
  - `PanReset` (numpad 5) looks ahead.
  - The keys: `PanUp` 8, `PanDown` 2, `PanLeft2` 4, `PanRight2` 6, and the diagonal ones
    `PanLeft` 7 and `PanRight` 9 (up), `PanLeft3` 1 and `PanRight3` 3 (down).
- **Snap views (`Snap_<a>_<t>`, `m` for minus):** while held, the head looks at the mean of
  the held keys' directions; with none held it looks ahead.
  - 45° per azimuth unit and 44° per tangage unit. `Snap_0_2` and `Snap_0_m2` leave the
    azimuth to the other keys held.
  - Defaults: 8 ahead, 7/9 front left/right, 4/6 left/right, 1/3 back left/right, 5 up,
    2 down.
- **Turning:** the head turns toward the target at `HookView.koofSpeed` (6) per 30 ms of
  real time, 200°/s.
- **When they act:** not while padlocked, and in OpenIL2 only in the pilot's cockpit. The
  original also turns the gunner's and the outside view.
- **Mouse look:** moving the mouse takes the head from the keys' target.

## Head moves (`HookKeys` "HeadMove", `HookPilot` 6DoF)
- **Limits:** the pilot's head is a neck on a spine. The cockpit's `limits6DoF` give the spine
  length, face length, spine offset forward, lean to the side, lean forward / back, and raise
  up / down. The default is 0.7, 0.055, −0.07, 0.11, 0.12, −0.11, 0.03, −0.03 (m, rad); some
  cockpits give their own, and OpenIL2 uses the default.
- **Geometry:**
  - Upright, the lean forward is `asin(offset/spine)`. The neck sits a face length behind
    the camera point, and the spine's foot below and behind the neck.
  - Leans and raise swing the neck: `spine foot + (L·sin lf, L·sin ls, L·cos lf·cos ls)`,
    with `L` the spine plus the raise.
  - The eye is a face length from the neck along the look.
- **Keys** `Head_UP`, `Head_DOWN`, `Head_LEANF`, `Head_LEANB`, `Head_LEANR`, `Head_LEANL`
  (unbound):
  - While held, they move the target by `koof · dt/400 ms`. Leans use twice their factor;
    `koofLeanF` and `koofLeanS` are 0.4 and `koofRaise` 0.2, halved as read from the config.
  - Targets are held within the limits; the original's rubber band lets them stretch 5 cm
    past, OpenIL2 stops at the limit.
  - The head follows at `koof · dt/150 ms`.
  - Not while aiming.
- **`Head_RET_TO_DEF`:** returns the leans and the look to the defaults.

## Screenshots (`ScreenShot`, `ScrShot`)
- **The key:** `ScreenShot`, PrintScreen in the original's `conf.ini`, saves the frame under
  the user's folder as `Screenshots/grabNNNN`.
- **Numbering:** the number is four digits, one past the highest `grab` file there.
- **Format:** `[game] ScreenshotType` sets it: 0 TGA, 1 JPEG (the shipped `conf.ini`'s), 2
  both. With both, the JPEG takes the next number.
- **Network games:** at most one every 10 s of real time.

## Speed bar (`HUD.renderSpeed`, `showPositionHint`)
- **What it shows:** the player's heading, altitude and indicated airspeed, bottom left, 5 px
  from the edges, one line each with the heading lowest. Font: the HUD's (`TTFont.font[1]`,
  `font[4]` with the dashboard). Colour: red at 75 % (ABGR `0xC00000FF`).
- **Texts (`i18n/hud_log`):** `HDG`, `ALT`, `SPD` and their units, `HDG.<u>`, `ALT.<u>`,
  `SPD.<u>`.
- **Units, by `iDrawSpeed`:**
  - 1 (`si`, the default): metres rounded down to 10, km/h rounded down to 10.
  - 2 (`gb`): feet rounded down to 50, knots rounded down to 10.
  - 3 (`us`): feet rounded down to 50, mph rounded down to 10.
  - The heading is the yaw rounded, as a compass heading.
- **No Speed Bar:** hides the altitude and speed lines; the heading stays.
- **G warning:** a fourth line, "G", above the others. It shows while the load is within a
  quarter of the limit load (and more than a tenth away). Within a tenth it blinks: shown for 22
  frames, then hidden for 125 ms.
- **`showPositionHint` (unbound):** cycles off (0) → 1 → 2 → 3.
- **OpenIL2's status panel:** `--status-panel` shows OpenIL2's own lines (speed, engine,
  controls, weapon, assist) instead of the speed bar.

## OpenIL2 controls

F1 cockpit, F2 free orbit camera, F3 chase camera. In the cockpit, dragging with the left mouse
button turns the head (up to 150° either side, 35° down, 80° up). These limits are OpenIL2's own.
`IL2_HIDE=node,node` hides cockpit nodes (diagnostics).

## Instruments

Each cockpit class moves its own needles. The constructor registers one or more interpolator
objects (`interpPut`). Each game tick, an interpolator's `tick()` copies "new" values to "old" and
samples fresh ones from the flight model, usually with first-order smoothing such as
`new = (10·old + x)/11`. Every frame, `reflectWorldToInstruments(f)` sets mesh nodes from them:
`mesh.chunkSetAngles("Z_…", a, b, c)`, `chunkSetLocate`, `chunkVisible`, with `f` being the
fraction between the last two ticks. Gauge scales are often piecewise linear tables read with
`floatindex`, and the code clamps and maps ranges with `cvt(x, x0, x1, y0, y1)`.

OpenIL2 runs this code from the user's installed classes (an extension of the animation importer,
`docs/behavior/animation.md`, the "Importer" section). The design is OpenIL2's own:

- The cockpit object is constructed once with its own field initializers and constructor body.
  Engine base constructors are skipped. Inner classes (the interpolator and the variable holder)
  and three world helpers, `AnglesFork` (angle smoothing that wraps), `Pitot` (indicated
  airspeed) and `Atmosphere`, are interpreted too.
- Everything reached through the flight model (`this.fm`) or other engine classes is symbolic.
  Field reads, array elements and calls extend a path, for example
  `fm.EI.engines[0].getRPM()` or `fm.actor.getGunByHookName("_MGUN01").countBullets()`. A
  number read at a path comes from a per-frame table filled from the simulation, and is 0 when
  the table doesn't have it. `World.getPlayerFM()` and `fm.actor.FM` are the same flight model.
  `isChunkVisible(…)` answers true and `materialFind(…)` answers −1 (no night materials).
- A helper call that the interpreter can't follow returns its type's default, so the remaining
  instruments still move.
- Interpolators step at the simulation tick (30 ms) and `reflectWorldToInstruments(1)` runs
  each frame. All 241 cockpits construct and update this way.

## World values

The table uses the original's units. The table below is OpenIL2's mapping from its simulation:

| Path | Value |
|------|-------|
| `fm.getAltitude()`, `fm.Loc.z` | altitude above sea level, m |
| `fm.getSpeedKMH()` | true airspeed along the body x axis, km/h (`Pitot.Indicator` turns it into IAS) |
| `fm.getVertSpeed()` | climb rate, m/s |
| `fm.Or.getKren()` | bank, degrees, right wing down positive |
| `fm.Or.getTangage()` | pitch, degrees, nose up positive |
| `fm.Or.getYaw()` | heading counter-clockwise from east (+x), degrees |
| `fm.Or.azimut()` | 360° − yaw (cockpit code adds its own 90° offsets for compass cards) |
| `fm.getBallAccel()` | gravity minus acceleration in body axes, m/s² (slip ball) |
| `fm.getW()` | body angular rates, rad/s |
| `fm.M.fuel`, `fm.M.maxFuel` | fuel, kg |
| `fm.CT.*Control`, `fm.CT.get…()` | control positions as the pilot sets them, −1..1 or 0..1 |
| `fm.EI.engines[i].getRPM()` | engine rpm |
| `fm.EI.engines[i].getManifoldPressure()` | manifold pressure, atmospheres |
| `fm.EI.engines[i].tOilIn`, `tOilOut`, `tWaterOut` | temperatures, °C |
| `fm.EI.engines[i].getPropPhi()` | propeller blade angle, rad |
| `World.getTimeofDay()` | hours since midnight |
| `World.cur().Atm.ro0`, `T0`, `P0` | sea-level density 1.225 kg/m³, 288.15 K, 101325 Pa |

`IL2_TRACE=1 openil2 --screenshot … --cockpit` lists the paths a cockpit read that have no value
yet. The example `cargo run -p il2-data --example instruments -- --all` runs every cockpit.

## Crew stations (`cockpitClass`, `CockpitGunner`, `HookGunner`)
An aircraft's `cockpitClass` property lists its stations, the pilot's first. Each is a cockpit
class whose superclasses say what it is: `CockpitPilot`, `CockpitGunner`, and beneath the
gunner's `CockpitAuxiliary` with `CockpitBombardier` and `CockpitCopilot` (so these two are
checked first). A copilot's station (TB-3, U-2 in this install) is a seat with head look like
the bombardier's (below), without weapons; the aircraft flies on with the autopilot. A gunner station fires trigger group
`weaponControlNum` (class property, default 10) and stands in for AI turret `aiTuretNum`
(default 0); `Property.intValue` takes the class's value, else a superclass's.

- **`autopilotAuto` (unbound; on unless `viewSet` bit 4 is set, so on by default):**
  - On: `doSwitchToCockpit` turns the seat being left over to the AI (`cockpitRealOff`) and
    takes the new one (`cockpitRealOn`), unless both are pilot or auxiliary seats. So the AI
    flies while the player is at a gun, and gives the controls back at the pilot's seat.
  - Off: seats keep their modes, and the controls stay where the player left them.
  - The key logs "AutopilotAutoON" / "AutopilotAutoOFF". OpenIL2 keeps the setting in
    `setup.ini` (`autoAutopilot`). With it off, the gun is still the player's.
- **Switching** (`AircraftHotKeys.switchToCockpit`): "Pilot or Gunner Position"
  (`changeCockpit`) takes the next station, after the last the pilot's again; "Jump to Cockpit
  #n" (`cockpitView0`…`9`) takes station n (#1 the pilot's). Switching also returns to the
  cockpit view. OpenIL2 offers every station: pilot, gunners, bombardiers and copilots.
- **The gun** (`HookGunner.mouseMove`): the mouse turns it: the gun's `Orient` takes the
  movement (yaw to the right, tangage up), is wrapped (`Orient.wrap`: pitch within ±90°, yaw and
  roll within ±180°), then the station's own code clips it (`clipAnglesGun`: each cockpit class
  has its limits, e.g. the Ju 87 B-2 ±25° in yaw, −10…45° in tangage, and the gun at rest when
  its turret is out of action) and shows it (`moveGun`: the turret parts of the cockpit mesh
  turn). OpenIL2 runs both methods from the install, as it runs the instruments: the `Orient`
  methods (`getYaw` the yaw, `getAzimut` 360° − yaw, `getTangage` minus the pitch, `set`
  stores yaw and pitch negated, `setYPR` the pitch negated) are emulated; the turret reads as
  working and under the player (`bIsOperable` 1, `bIsAIControlled` 0).
- **The view** rides the station mesh's `CAMERA` hook, which hangs on the turret's (often
  hidden) bone, so it looks along the gun through its sight; hidden nodes still carry the
  hook.
- **Firing**: the fire keys (guns 1 and 2) and the left mouse button fire the station's guns
  (trigger group `weaponControlNum`) along the sight line; the pilot's weapons are silent
  while the player is at a gun. The aircraft's other turrets stay with the AI gunners.
- **The pilot's seat** (Auto Autopilot, on by default): leaving it hands the aircraft to the
  autopilot, the AI pilot flying the route (`controls.md`, "Autopilot"). Returning to the seat
  takes the controls back unless the player had switched the autopilot on. Fly again starts at
  the pilot's seat.
- Test hooks: `IL2_GUN_AT="t:yaw,tangage"` points the manned gun at flight time t,
  `IL2_GUN_FIRE="t0-t1"` fires it; a screenshot with `--station n --gun-aim yaw,tangage
  --cockpit=0,0` shows gunner station n.

## Head shake (`HookPilot.headRoll`, `RealFlightModel.shakeLevel`)
The airframe's shake level (0…1) is, each tick: on the ground 30·roughness·speed/mass; in the
air above 10 m/s indicated, 0.07·(sin²|α| − 0.0004)·(IAS − 10) when sin|α| > 0.02 (buffeting),
and above 35 m/s 0.002·(IAS − 35) per main gear leg's extension (retractable gear, legs
intact) plus 0.004·flaps·(IAS − 35). Beyond 80 % of the allowed speed it is instead
0.01·(IAS − 0.8·allowed). With Head Shake the produced shake is added and decays by 0.9 a tick;
engines keep it at least at their thrust over the `Thrust` entry times 0.21 (for propeller
engines without that entry, any thrust: 0.21), gun recoil at the recoil moment × 3.5·10⁻⁵
(OpenIL2: the recoil force with a 1 m arm), and a hit sets it to 1. The level is capped at 1.

In the cockpit with Head Shake or Wind & Turbulence, every 50 ms (the step k = 0.003 per
millisecond, at most 200 ms): with Head Shake the head drifts with the roll and pitch
accelerations (rate changes over k): in the air the shift moves by k towards
(−0.7·Δpitch-rate, Δroll-rate, 0) plus 0.08 times the body-frame acceleration ×(−0.6) (its
upward part × 0.8) less a slowly following counter-force; on the ground it relaxes to zero. Its
x, y, z with jitter (air: ±0.15·level in x, ±0.2·level in z; ground: ±0.015·level,
±0.6·level), each clamped to ±1, set the eye's target offset ×0.02 m, which the eye approaches
by 40 % per update. The head also turns: azimuth 6·Py, tangage 6·Pz − 212.5·Py·sin(head
azimuth), roll 60·Py − 212.5·Py·cos(head azimuth), each with jitter of ±0.31·level (roll
±0.54·level) — the jitter also without Head Shake when only Wind & Turbulence is on. (The
original also shakes the head in cloud with Wind & Turbulence; OpenIL2 has no cloud fog yet.)

## Padlock (`PadlockView`, `Selector.look`, `HookPilot.padlockSet`)
In the cockpit the padlock key locks the head onto an enemy aircraft: of those within 3 km, the one
nearest the view's direction and within half the field of view (45°); pressed again it lets go and the
head looks ahead. PadlockViewNext moves to the next such aircraft by angle. While locked the head turns
to the aircraft as far as it can (±150° around, −35°…+80° up and down); out of that reach, or once the
aircraft is gone, for 4 s in all, the lock ends. Not with the difficulty's No Padlock. OpenIL2 puts
PadlockView on F6 (the original's F4 is OpenIL2's mouse aim) and leaves PadlockViewNext unbound (U fires
a weapon group). PadlockViewFriend locks onto own-side aircraft; PadlockViewGround (F5, as the
original) and PadlockViewFriendGround onto ground units within 5 km (`MAXGDIST`); the friend
padlocks have no default key (the original's are Shift F4/F5). Out of sight counts as out of reach
(`checkPadlockState`, `VisibilityChecker.computeVisibility`): the ground between the eye and the
target (a ground unit is looked at 3 m above its base), or clouds letting less than 0.05 of the view
through (docs/behavior/ai.md "Clouds"). The original's easing of the head, and its tests against
the cockpit frame, the own aircraft and other objects, are not ported.

## Bombardier stations (`CockpitBombardier`, `CockpitAuxiliary`)
A bombardier station is a `CockpitAuxiliary`: its view sits at the mesh's `CAMERA` hook and the
mouse turns the head (azimuth ±145°, tangage −60…90°). Its trigger group (`weaponControlNum`,
3 for bombardiers) is the bombs: the fire keys and the left button drop them.

- **Looking through the sight** (`cockpitAim`, "Toggle Gunsight", default Shift F1; OpenIL2
  binds F9 as it does not bind combinations): the station's `doToggleAim` moves the head to the
  `CAMERAAIM` hook (the sight's eyepiece), sets the cockpit's `bEntered` and narrows the view to
  the sight's field (`saveBSFov`, 23.913° across unless the cockpit keeps another). The
  constructor takes the eyepiece's direction as `aAim` (azimuth), `tAim` (tangage), `kAim`.
  While `bEntered` is set the cockpit's own code shows the reticle parts (`BlackBox`,
  `zReticle`, `zAngleMark…`, per cockpit) and steers the view each tick with
  `HookPilot.setInstantOrient(azimuth, tangage, roll)`, typically `aAim` less the sight's side
  slip and `tAim` plus its forward angle: the line of sight tilts forward with the sight.
  OpenIL2 runs that code from the install and takes the requested orientation for the camera
  (`Orient.set`: azimuth to the right, tangage up); the cockpit reads the aircraft's sight
  state as `fm.actor.fSightCurForwardAngle`, `fSightSetForwardAngle`, `fSightCurSideslip`,
  `fSightCurAltitude`, `fSightCurSpeed`, `bSightAutomation`. The original first swings the
  head down (`setSimpleAimOrient(0, −90, 0)`) and enters when it gets there; OpenIL2 enters at
  once. Leaving the sight or the station restores the head and field of view.
- The sight itself is the aircraft's: see `weapons.md`, "Bomb sights".

## Outside views (`AircraftHotKeys` view commands, `HookViewFly`, `HookViewEnemy`)
- **`NextView` (F8) / `NextViewEnemy`:** the next aircraft of the player's side (own aircraft
  included) or of the other sides that `isValidViewActor` allows, with the orbiting camera.
  `NextViewFollow`/`NextViewEnemyFollow` do the same with the chase camera. The original orders
  the aircraft by actor name; OpenIL2 uses the order the aircraft were created in.
- **`OutsideViewFly`:** a camera left 2 s ahead on the viewed aircraft's flight path (at
  20 m/s along the nose when stopped). It sits 10 m to the side (2.5 m along the other ground
  axis) and 10 m up, or down when the nose is above the horizon, and at least 25 m above the
  ground. It watches the aircraft pass and is placed anew once the aircraft is twice as far from
  it as when it was placed (at least 20 m). It's refused on the own aircraft under
  `NoOwnPlayerViews`.
- **`OrdinanceView` (unbound):** the camera follows the player's latest bomb or rocket still in
  flight (`myLatestReleasedOrdinance`: the newest ordnance the player's aircraft owns). OpenIL2
  places it 15 m behind along the path and 3 m up, at least 1.5 m above the ground. When that
  bomb or rocket is gone the view returns to the aircraft. Refused under `NoOutsideViews` or
  with nothing in flight.
- **`StationaryCameraView` (unbound):** the mission's static cameras.
  - Source: `[StaticCamera]` lines give x y, height above the ground (default 100, 2…10000)
    and army (`Mission.loadViewPoint`), named `StaticCamera_<n>`.
  - Which: a camera of army 0 always; one of the player's side unless No Friendly Views; any
    other unless No Enemy Views.
  - Order: each press goes to the next camera by name (sorted as text), from the first. With
    only one camera, a second press does nothing.
  - View: the outside hook around the point at 10 m and 10° (`setViewFlow10`), turned with
    the mouse as the outside view is.
  - Refused under No Outside Views.
- **`ViewEnemyAir`, `ViewFriendAir`, `ViewEnemyDirectAir`, `ViewEnemyGround`, `ViewFriendGround`,
  `ViewEnemyDirectGround`:** these need outside views, own-aircraft views and the padlock to be
  allowed.
  - **Which target (`Selector.look`):** aircraft within 3 km or ground units within 5 km,
    enemies (another side, not neutral) or friends (the viewed aircraft's side). The nearest is
    taken, or for the directed forms the one nearest the line of sight; OpenIL2 uses the viewed
    aircraft's nose for that line. Pressed again with the same choice, it goes to the next in
    that order.
  - **The camera (`HookViewEnemy`):** it sits on the line from the target through the viewed
    aircraft, 25 m beyond it and 5 m higher, so both are in view, and never below 2 m over the
    ground. Low down the line is tipped by `(10 − clamp(h/10, 1, 10))/10`, with h the height
    above the ground. If the target is lost, the view goes back to the plain outside view.
- The original's keys for these are Ctrl and Shift combinations, so OpenIL2 leaves them unbound.

## Field of view (`fovSwitch`, `fovInc`, `fovDec`)
The cockpit view's horizontal field of view (`Main3D.FOVX`, 90° at the start):
- `fovSwitch` goes to 70° when nearest 30°, to 90° when nearest 70°, and to 30° otherwise;
- `fovInc` widens it by 5° up to 90°, and `fovDec` narrows it by 5° down to 30°.

- `fov90`, `fov85`, …, `fov30` (unbound) set that field of view directly.

The original's shipped settings leave these unbound, as OpenIL2 does.
The outside cameras keep their own fields of view.

## Cockpit show, padlock extras, sound mute
- **`CockpitShow`:** at the pilot's seat (not with Cockpit Always On) it hides the cockpit, and
  nothing of the own aircraft shows from inside; the instrument text stays. Pressed again, the
  cockpit is back. The original steps through more states (the turn-and-slip ball, the text
  dashboard); OpenIL2 has just shown and hidden.
- **`PadlockViewPrev`:** the previous padlock target of the same kind, in the same order as
  `PadlockViewNext`.
- **`PadlockViewForward`:** while held, the head looks straight ahead and the padlock waits
  (`setViewPadlockForward`); let go, the head goes back to the target.
- **`soundMuteKey`:** toggles all sound off and on (`AudioDevice.toggleMute`). `radioMuteKey` is
  the original's voice-chat push-to-talk; OpenIL2 has no voice chat, so it isn't carried over.
- None of these has a default key (the original's are combinations).

## Aircraft dots and icons (`Main3D.drawFarActors`, `FarActorFilter`, `DotRange`)
Every frame the original goes through the actors within 25 km of the camera. OpenIL2 does this
for the AI aircraft (the original also gives ground units, ships, bombs and rockets dots).
- **Who is skipped:** the aircraft being viewed, anything within 5 m, and actors of army 0.
- **Ranges (`DotRange`, single missions):** for friends, dots to 14 km and the icon parts
  (colour, type, name, number, range) to 6 km. Foes are the same, except that net names show only
  from 5 m. The icon range is the farthest part.
- **Size factor:**
  - The actor's visibility sphere (`hier.him` `[_ROOT_] VisibilitySphere`) times
    `0.078 + 1.2/FOVX`, with the horizontal field of view in degrees. Below 24° the multiplier is
    0.16.
  - For aircraft the factor is held within 0.65…2.2.
  - Nothing beyond the dot range times this factor is drawn.
  - OpenIL2 uses the cockpit's field of view inside, and 90° outside.
- **On screen** (projected within the view, 2 px slack):
  - **Dots:** beyond 1000 m, two 2×1 px tiles (`icons/faractor.mat`), one above the other.
    - Colour: grey at 127 × the light (`iconFarColor`), mixed with the fog colour by the fog at
      that point. The lower tile is half as bright.
    - Opacity: `1 − d/(dot·k)` for the lower tile, and the same at 2.2 × the distance for the
      upper one.
    - OpenIL2 scales the pixels by screen height/768.
  - **Padlock triangle:** the padlocked aircraft gets a triangle with 16 px sides around it.
    It shows only when the icon type isn't 0, and it is green under No Icons.
  - **Label:** without No Icons and with an icon type other than 0, within the icon range. It
    is built from:
    - the range (`lenToString`: kilometres with two decimals cut, no leading zero, ".85",
      "2.34");
    - then a space and the type (`iconFar_shortClassName`, else the class's short name), with
      icon type 3, within the type range;
    - then ":" and the number (`typedName`, from the paint scheme), with icon types 2 and 3,
      within the id range.

    Colour: the side's colour (red, blue) within the colour range, else black. Opacity: full
    to half the icon range, then fading to nothing, times what the fog leaves. Font:
    `arialSmallZ`, drawn 8 px above the aircraft, from its x. Labels are sorted nearest first,
    and a label overlapping a nearer one is dropped (`clipFarActorItems`).
  - **Depth:** the original tests depth, so land and the cockpit hide dots and labels.
    OpenIL2 hides them behind land (sampled every 25 m) but not behind the cockpit frame.
- **Off screen:** an aircraft within its dot range gets a pointer (`gui/game/hud/pointer.mat`).
  - When: unless the cockpit is shown (`isViewInsideShow`), and not under No Icons.
  - Place: on the screen's edge where the line from the centre toward the aircraft leaves the
    screen. For a point behind the camera, that direction is turned round.
  - Look: in the side's colour. Opacity and size factor `a = (1 − d/max)·0.8 + 0.2`; side
    `64·(width/1024)·(1.333/aspect)·a` px, which is height/12·a. It is turned to point outward.
- **`iconTypes` (unbound):** cycles 3 (range, type, number) → 0 (no labels) → 1 (range) →
  2 (range and number). It is kept as `[game] iconTypes` (default 3); OpenIL2 keeps it in
  `setup.ini`.
