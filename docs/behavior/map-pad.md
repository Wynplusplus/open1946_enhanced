# Map pad (`GUIPad`)

The `pad` command (misc keys, M by default) opens and closes the map pad over the view; the game
runs on. Its place (`frameRegion`, saved as `mapPadX`/`mapPadY`) is 0.05, 0.1 by 0.35 × 0.6 of
a 4:3 area as high as the screen (half that on portrait screens), without a frame.

**View.** Zoom steps (`scale`): 0.064, 0.032, … 0.00025 pixels per metre on a 1024-pixel-wide
screen; the steps used start at 0.064 and halve while the whole map is still larger than the pad,
and a last step fits it (`computeScales`). The view starts at the closest step. On opening, the
pad centres on the player when the player may be shown (not No Player Icon), else (at the
mission's start) on the map's middle; the view never leaves the map (`clipCamera`). A left drag
pans; with the right button held too it moves the pad. The wheel zooms one step, keeping the
point under the cursor in place; a right click steps one way until the last step, then back
(`curScaleDirect`).

**Content** (`RenderMap2D.render`):
- the map's `[MAP2D]` picture, tinted 0.9 (OpenIL2 uses one picture of at most 2048 pixels
  where the original draws the map's tiled pictures at each scale);
- the front line (`Front`): on a 16-pixel screen grid anchored to the world, each cell takes the
  side of its nearest `[FrontMarker]`; cells with a neighbour of another side draw 32-pixel stroke
  tiles `icons/front1`…`front4` in their side's colour (front1 when the right neighbour shares the side
  and the diagonals differ, front2 for the upper-right diagonal, front3/front4 likewise upwards; see
  `tilesUpdate`); OpenIL2 leaves out tiles that would cross the pad's edge;
- the airfields (`drawAirports`, `icons/runaway`): one per group of runway ends within 3 km, in the
  player's side's colour when the nearest front marker is the player's side, white otherwise;
- the grid: the largest of 100 km, 10 km, 1 km, 100 m, 10 m whose three cells fit the pad's
  shorter side; lines grey 127, every tenth 192, the lighter ones labelled with their position
  in km to one decimal (`x.y`);
- the mission's targets with their objective icons (`ZutiSupportMethods.drawTargets`, as on the
  briefing map);
- unless No Map Icons: AAA (guns on the ground that fire at aircraft, `drawAAAandFillAir`) with the
  `antiaircraft` icon in their side's colour, and other aircraft as plane icons in their side's
  colour (red 1, blue 2), turned to their heading (`drawAir`); (columns show in the original only
  when they are targets, which the target icons cover);
- radio beacons (`drawRadioBeacons`, always): see "Radio beacons" below;
- unless No Minimap Path, the player's route (`drawPlayerPath`): black lines through its
  waypoints (not the take-off points `TAKEOFF_004`/`_005`), each waypoint's action icon
  (normfly, takeoff, landing, gattack) and, at the three closest zoom steps and more than 1 km
  before the next point, its number, height above the ground, course and distance to the next
  waypoint; with neither No Player Icon nor Realistic Navigation Instruments, a line from the
  aircraft to the waypoint it flies to;
- unless No Player Icon, the player's aircraft, white, turned to its heading.

**Radio beacons** (`Mission.populateBeacons`, `drawRadioBeacons`). Each side has a list of the
mission's `vehicles.radios.Beacon$…` objects it can use: its own side's radio beacons (`RadioBeacon`,
`RadioBeaconLowVis`, `YGBeacon`) and Lorenz blind-landing beacons (`LorenzBLBeacon…`), plus every
broadcasting station (`Radio_…`, `Grossdeutscher_Rundfunk`, `Magyar_Radio`) whatever its side, in
mission order, at most 32 (decoy `Meacon`s are not on it). A beacon's identifier is its place in the
list looked up in the `Beacon` class's static table of 32 two-letter codes (OpenIL2 reads the table
from the installed class), `XY` past its end. On the pad, in the player's side's colour: stations as
their icon (`technics.ini` `[<class>] Icon`, from `icons/`); beacons as their icon with the identifier
to the lower right (20 px across, 15 px down at 1024 wide); Lorenz beacons as the white `ILS` icon
turned to their landing course (the compass heading opposite the way the object faces), the
identifier beside it, and at the two closest zoom steps the course (`n°`) and the beacon's height
(`n m`) under it.

**The waypoint flown to** (`Way.isReached`): the start point is passed at once; a waypoint is
passed once the aircraft, within 10 km of the next one, starts to draw away from it; the last
once within 1 km of it and drawing away; take-off points once 20 m above the ground.

The original's default keys put the map pad on M and leave the magneto keys unbound; OpenIL2's
`MagnetoPlus` follows that (bind it in Controls).
