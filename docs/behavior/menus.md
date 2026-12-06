# Menus

`openil2` without options opens the menus (also `--menu`). Labels come from the install's
`i18n/gui.properties`, or `gui_<lang>.properties` for the language in `IL2_LANG` or `LANG`
(`de`, `fr`, `pl`, …). Text uses `lib/fonts/LucidaSansRegular.ttf` with Latin-1 and Latin
Extended-A. A chosen flight runs as a child process (`openil2 --mission …`); the menu window hides
until it ends. The main menu reproduces the original's (below). The other screens are OpenIL2's
own layout, set on the original background and panel.

## Original look
The runtime's GUI works on a 1024×768 grid scaled to the window: `x1024(v) = v·width/1024`,
`y1024(v) = v·height/768`. Picture-sized controls (the round buttons) scale with the height
only (48 grid pixels = `48·height/768`). The look-and-feel textures are in `GUI/game/`:
- **Background**: `GUI/background_<c>.mat` (`gui_background_<c>.tga`, 1024×512), or
  `wide_background_<c>` when the window is wider than 1.5:1, stretched over the window. `c` is
  `conf.ini [window] UIBackground`: `en`, `ru`, `de`, `jp`, or `rnd` (one of the first three at
  random).
- **Panel** (`GUIDialogClient`, 20, 20, 984×728 unless a screen sets its own):
  - a bevel from `basicelements.tga`. A bevel is an outer and an inner rectangle; the corners
    keep their size, the edges and the middle stretch. The panel's is 224,192 32×32 / 239,207
    2×2, a dark blue;
  - `detail.tga` (8-bit, 128×128) tiled one texel per pixel inside a 3-pixel margin.
    `detail.mat` makes it the alpha of a black layer (`ColorScale 0 0 0 0.15`): a faint dark
    grain over the panel;
  - bolts: 16×16 pictures from `staticelements.tga` (row 32, eight kinds in turn) along the
    frame's inner edge, about one per 156 pixels.
- **Buttons** (`GUIButton`): a 48×48 region of `buttons2.tga`, with the pressed picture 48 to its
  right. Lamp buttons are at 0,48, the green Training lamp at 0,192, the red Quit lamp at 0,96.
- **Separators**: `basicelements` texel 0,0 stretched, tinted grey (207, 208, 208), 2 pixels
  thick.
- **Plates**: bevels of `basicelements`. Red is 64,192 32×32 / 69,197 22×22; black is
  32,192 32×32 / 41,201 14×14.
- **Text buttons** (`bevelButtonUP` 160,160 32×32 / 172,172 8×8, pressed `bevelButtonDOWN`
  192,160 / 204,172) carry black text, moved one pixel right and down while pressed.
- **Lists and fields** sit in `bevelComboDown` (32,240 16×16 / 35,243 10×10), a light sunken
  field. Items are black; the chosen item is a black bar with white text (`renderComboList`).
- **Drop-downs** (`GWindowComboControl`): the sunken field with the value in black and the
  arrow button of `buttons.tga` (128,144 32×32, pressed 160,144). The open list sits under the
  field in `bevelComboUp` (32,224 16×16 / 36,228 8×8); the chosen and pointed-at items are black
  bars with white text. A click elsewhere closes it.
- **Text**: the runtime draws Windows Arial 10 (`arial10`, bold `arialb10`) in the canvas colour,
  grey 207,208,208 on panels. OpenIL2 uses the install's Lucida Sans, scaled to match.

Main menu (`GUIMainMenu`): panel 144,80 720×624. The positions below are relative to the panel.
- Left column: lamps centred at x 56, labels from x 104, for Single Missions (y 64), Pilot
  Career (120), Multiplay (176), Quick Mission Builder (232), Full Mission Builder (288), Training
  (376, green lamp) and Play Track (457).
- Quit: a red lamp at 120,568 and its label on a red plate at 152,548 128×40.
- Right column: the black Pilot Roster plate at 416,40 264×64, then labels right-aligned to
  x 616 with lamps at x 664 for Pilot (148), Controls (288), View Objects (376), Credits (457) and
  Setup (568).
- Separators: horizontal at y 336 and 496 in both columns, and vertical at x 384.

Single Missions (`GUISingleSelect`): panel 80,64 848×672. Labels Country (64,40), Mission Type
(64,156), Missions (64,264) and Description (464,264), each 32 high. Drop-downs of the countries
at 48,80 and of the mission directories at 48,192, 336 wide and two lines high. The mission table
is at 48,304 336×256, and the chosen mission's `Short` text is black at 448,312 354×212.
Separators at 432,546 (384 wide) and 416,32 (608 high). The red lamp at 56,616 with Main Menu
(104,592) goes back; the green lamp at 792,616 with Brief right-aligned to 744 goes on. The
original goes on to the briefing screen; OpenIL2 starts the mission.

OpenIL2's own screens answer Single Missions, Pilot Career, Quick Mission Builder, Play Track and
Quit. The other entries are drawn dimmed and do nothing. Dynamic campaigns are reached from the
Pilot Career screen, as the original lists DGen campaigns among the careers. A lamp shows its
pressed picture while the pointer is over it.

## Single missions
`Missions/Single/<country>/<aircraft>/*.mis`, three lists (country, aircraft, mission). Each
mission's `<name>.properties` (or `<name>_<lang>.properties`, Java properties in ISO-8859-1)
gives `Name`, `Short` and `Description`. The description is shown as the briefing.

## Quick Mission Builder
Templates are `Missions/Quick/<Map>/<Map><Red|Blue><Situation><nn>.mis` (for example
`KubanBlueAirbase00.mis`). The runtime's QMB keeps the template's ground objects and routes and
rewrites the flights:

- flights `r010n`/`r011n` (red) and `g010n`/`g011n` (blue): up to four own and four additional
  flights per side. Unused ones are removed from `[Wing]` together with their sections;
- a used flight's section becomes `Planes`, `Skill`, `Class`, `Fuel`, `weapons` (plus skins);
- waypoint heights become the chosen altitude, except `TAKEOFF` and `LANDING` (0). In the
  "situation" variants one side gets the position difference added.

OpenIL2's QMB: side, map, situation (the templates for that map and side), the player's aircraft,
count (1–4) and skill, one hostile flight's aircraft, count (0–4) and skill, altitude and time of
day. The player flies `r0100` or `g0100`, the hostiles are `g0100` or `r0100`; all other flights
are removed. The mission is written to the system's temporary directory as `openil2_quick.mis`.
Aircraft lists come from `air.ini` (the number after the class is the side) with names from
`i18n/plane.properties`.
