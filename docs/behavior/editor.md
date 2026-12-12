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
  New waypoints go after the selected one with its altitude and speed (500 m and 300 km/h for
  the first). Adding a waypoint on another flight's waypoint makes that its target (escort,
  intercept); on a column or an object it becomes a ground attack on it.
- **Ground**: the side, the column kinds and types of `chief.ini`, New column, Add points, the
  side of the selected column, Delete column. A column needs two road points; its road is
  straight between them (the original builder follows the map's roads).
- **Objects**: the side, the categories and objects of `stationary.ini`, the heading of new
  and selected objects (15° steps), Place, Delete, the selected object's side.
- **Goals**: the objective kinds, importance (primary, secondary, hidden) and Place. Area
  objectives (destroy ground, recon, defend ground) go where clicked with a 1000 m radius;
  the others (destroy, escort, cover, bridges) need a click on a flight's waypoint or a column.
  For the selected objective: importance, radius, share (destroy ground: 50 %; recon: landing
  instead), time limit.

## Saving and flying
Save writes `Missions/Builder/<name>.mis` and its briefing `<name>.properties` (`Name`,
`Short` with the briefing's first line, `Description`, in `.properties` escapes). A mission
opened from elsewhere in the install is saved as a new file in `Missions/Builder/`; the
original's files are not changed. Fly saves and starts the mission as from the single missions.
