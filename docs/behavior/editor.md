# Mission editor

OpenIL2's mission editor stands where the original has its Full Mission Builder (main menu,
"Full Mission Builder"). It writes `.mis` files the way the original builder does
(`docs/formats/mission.md`, "Writing missions"), so missions made in it load in the original,
and it opens any mission of the install.

## Pages
- **Start**: the maps of `maps/all.ini` (`title load.ini-path` lines in `[all]`) for a new
  mission, and the missions to open: those in `Missions/Builder/` first, then every other
  mission in `Missions/`.
- **Editing**: a tool bar (Close, Save, Fly, Main Menu, the mission's name and map), the map,
  a side panel with five tabs and a status line (the cursor's world position, what a click
  does, the last message).

## The map
The map's `[MAP2D]` picture (`briefing.md`) under a grid of 1 km or 10 km squares. The wheel
zooms about the cursor; dragging empty ground pans. A click selects the nearest waypoint,
road point, object or objective (the selected flight's waypoints first) and opens its tab;
dragging one moves it. Delete removes the selected point (the whole flight or column when it
has only one), Escape ends adding and then clears the selection.

Drawn: flights as their routes in the side's colour (red 1, blue 2) with the waypoint icons
(`icons/normfly`, `takeoff`, `landing`, `gattack`), the flight's name, size and aircraft at the
first waypoint, and a thin white line from a waypoint to its target; columns as their roads;
objects as squares with a tick along their heading; objectives as their icons, with the radius
of area objectives. The selection is magenta.

Also drawn: the map's runways (from its first static file) and, zoomed in to under 20 m per
pixel, its parking spots.

## Tabs
- **Mission**: the name (also the file name, letters and digits kept), time of day in quarter
  hours, year, month and day (`[SEASON]`), weather (`CloudType` 0–6: clear, good, hazy, poor,
  blind, rain/snow, thunderstorm), cloud height (500–1500 m), wind direction and speed
  (`[WEATHER]`), the player flight, and the briefing text.
- **Air**: the side, the aircraft of `air.ini` for it, New flight (two aircraft, average skill,
  full fuel, the first loadout; then clicks add its route), Add points, Player (the player's
  flight; `[MAIN] army` follows its side), Delete flight; for the selected flight its aircraft,
  number (1–4), skill, fuel (10–100 %), loadout and start delay (`StartTime`, minutes); for the
  selected waypoint its kind, altitude (50–15,000 m) and speed (100–1000 km/h) and its target.
  Switching a waypoint to TAKEOFF or LANDING moves it onto the nearest runway end within 3 km.
  New waypoints go after the selected one with its altitude and speed (500 m and 300 km/h for
  the first). Adding a waypoint on another flight's waypoint makes that its target (escort,
  intercept); on a column or an object it becomes a ground attack on it.
- **Ground**: the side, the column kinds and types of `chief.ini`, New column, Add points, the
  side of the selected column, Delete column. A column needs two road points; its road
  follows the map's roads between them ("Column routes").
- **Objects**: the side, the categories and objects of `stationary.ini`, the heading of new
  and selected objects (15° steps), Place, Delete, the selected object's side.
- **Goals**: the objective kinds, importance (primary, secondary, hidden) and Place. Area
  objectives (destroy ground, recon, defend ground) go where clicked with a 1000 m radius;
  the others (destroy, escort, cover, bridges) need a click on a flight's waypoint or a column.
  For the selected objective: importance, radius, share (destroy ground: 50 %; recon: landing
  instead), time limit.
- **Bases**: born places for dogfights (`[BornPlace]`): the side, Place base (a 1000 m radius
  where clicked), and for the selected one its side, radius (500–10,000 m), Delete and the
  aircraft allowed there (`[BornPlace<n>]`, `air.ini` keys): a list of the side's aircraft, the
  allowed first and ticked, a click adding or removing one; with none ticked every aircraft is
  allowed and the section is not written. Deleting renumbers the aircraft lists of the later
  ones. Players start on the parking spots of the airfield inside the radius, so place bases on
  airfields. Also here: front markers (`[FrontMarker]`, `FrontMarker<n> x y army`, numbered
  from 0 on saving): Front marker places one of the side where clicked; the selected one can
  change side or be deleted; drawn as diamonds in the side's colour; the briefing map draws the
  front from them. And the respawn times of destroyed objects in dogfights (`[RespawnTime]`:
  Bigship, Ship, Aeroanchored, Artillery, Searchlight, in seconds; 30 minutes when missing), in
  5-minute steps from 1 minute; a change writes all five, as the original builder does.

## Saving and flying
Save writes `Missions/Builder/<name>.mis` and its briefing `<name>.properties` (`Name`,
`Short` with the briefing's first line, `Description`, in `.properties` escapes). A mission
opened from elsewhere in the install is saved as a new file in `Missions/Builder/`; the
original's files are not changed. Fly saves and starts the mission as from the single
missions. A mission with born places and no player flight is a dogfight: serve or host it
(`network/original-server.md`). Checked: a dogfight made in the editor on Kiev, served by
OpenIL2, loads in the original client, whose pilot starts on the parking spot of the base
placed in the editor.

## Column routes
The original builder lays a column's road along the map's roads (`PNodes.moveTo` asks the
native `PathFind` for the path from the previous and to the next point). How that library
searches was not studied; OpenIL2's search is its own design, writing the result the way the
builder does.
- **The column's own points** are the ones clicked: the first, the last and every point with a
  tail (`wait nodes speed`). Only these are drawn as boxes, selected, dragged and deleted.
  Between two of them lies the leg the search found.
- **Saved form** (as the builder writes it; `formats/mission.md`): each own point but the last
  carries `nodes`, the leg's point count with both ends; its width is 120. The leg's points are
  land-type pixel centres with width 20, except a bridge's two ends, which carry
  `-(bridge + 1)` (the bridge's index in the map's `.static` file).
- **The search:** A* over the 200 m land-type pixels, eight neighbours.
  - Vehicles and armour: a step between two pixels sharing a road or highway bit costs its
    length; a step across open country six times that; water can't be entered. A bridge
    carrying a road or highway links its two end pixels.
  - Trains: only steps between railway pixels and railway bridges. A train's points must lie
    within 1.5 km of a railway, and a train has two points (as in the original).
  - Ships: water pixels only, every step its length.
  - The clicked points are linked to the nearest pixel the column may stand on (within 1 km,
    1.5 km for trains). The leg keeps the pixels on a road (and bridge ends); open-country
    pixels are left out, so the column drives straight across. A ship's leg keeps only its
    turns.
- **Editing:** adding a point routes the legs to it (from the selected point, and on to the next
  one when added in the middle); dragging a point routes its legs again when it is let go;
  deleting one routes a leg between its neighbours. A point no route reaches is refused with a
  note ("no railway reaches there"), as the original refuses it.
- Without the map's land types the legs are straight.
