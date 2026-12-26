# Menus

`openil2` without options opens the menus (also `--menu`). Labels come from the install's
`i18n/gui.properties`, or `gui_<lang>.properties` for the language in `IL2_LANG` or `LANG`
(`de`, `fr`, `pl`, …). Text uses `lib/fonts/LucidaSansRegular.ttf` with Latin-1 and Latin
Extended-A. A chosen flight runs as a child process (`openil2 --mission …`); the menu window hides
until it ends. The main menu, Single Missions, the Quick Mission Builder, Play Track, Pilot Career, the briefing, the debriefing and the dynamic campaign screens reproduce the original's (below). The other screens are OpenIL2's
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

Play Track (`GUIRecordSelect`): panel 128,112 784×576. The table at 32,32 384×400 lists the
install's `records` folder (file names, sorted; hidden files left out). OpenIL2 adds its own
recordings after them. On the right are switches (`GUISwitchBox2`, 64×80 pictures of
`buttons2`):
- Cycle at 496,57, on by default;
- Manual Time Compression 128, Manual View Control 199, Inflight Messages 270, Remove Icons 341,
  off by default.

Their labels are right-aligned to 752. Delete is a lamp at 488,418, with separators at 32,464
(720 wide), 448,372 (305) and 432,32 (400 high). Main Menu is the red lamp at 56,520 and Play
the green lamp at 728,520. OpenIL2's player has none of the switches' options, so they are drawn
disabled, and Delete is dimmed.

Pilot Career (`GUICampaigns`, panel 0,32 1024×736):
- The table of saved careers at 32,32 960×480. Its columns, in proportion 11:6:5:5:6, are
  Career (the country's `icon.tga`, then the campaign name), Rank, Awards (the count for the
  best score), Completed (`100%` or missions won) and Difficulty (empty: OpenIL2 has no
  difficulty settings).
- Lamps: Statistics at 456,568 (OpenIL2 shows the career's record there), View Difficulty
  968,568 (dimmed), Back 56,682 (red), Delete 456,682 (asks for a second press), New 696,682
  and Load 968,682 (green: flies the next mission).
- With no careers the screen goes straight to New.

New career (`GUICampaignNew`):
- Country drop-down at 112,80 288 wide, with the country icon at 32,64 (64×64, height-scaled).
- Rank at 112,192 and the career at 464,80 528 wide.
- The description in a sunken box at 464,256 528×336.
- Difficulty lamp at 375,313 (dimmed), Main Menu at 56,682 and Start at 968,682.
- Separators at 32,256 (368), 32,624 (960), 448,192 (544) and 432,32 (576 high).

The main menu's Single Missions, Pilot Career, Quick Mission Builder, Full Mission Builder
(OpenIL2's mission editor, `editor.md`), Play Track and Quit work. The other entries are drawn dimmed and do nothing. Dynamic campaigns are started from the
new-career screen, as in the original. A lamp shows its
pressed picture while the pointer is over it.

## Single missions
`Missions/Single/<country>/<aircraft>/*.mis`, three lists (country, aircraft, mission). Each
mission's `<name>.properties` (or `<name>_<lang>.properties`, Java properties in ISO-8859-1)
gives `Name`, `Short` and `Description`. The description is shown as the briefing, as the player's
side reads it (`prepareTextDescriptionArmy`): text outside `<ARMY …>…</ARMY>` blocks is kept; of
the blocks only the one whose tag names the side (after `<ARMY` and any spaces, `NONE>`, `RED>` or
`BLUE>` in capitals) is kept, without a line break straight after the tag; a line break straight
after `</ARMY>` goes too, and a block without its end runs to the end of the text.

## Quick Mission Builder
The runtime's `GUIQuick`, ported.

**Choices.**
- Side: Allies (red) or Axis (blue).
- Map: each directory of `Missions/Quick` with a template for the side, shown by its
  `i18n/maps` name.
- Target: None, Armor, Bridge, Airbase or Scramble. Only targets with a template are offered;
  None also takes a level, `=`, `+` or `-` (templates suffixed `N`, `A`, `D`).
- Defence: None or AAA (the default).
- Altitude: 100 to 10000 m (default 1000).
- Situation: None, Advantage or Disadvantage, with a height difference of 0 to 3000 m.
- Time: hour 00–23 (default 12) and minutes 00/15/30/45.
- Page two: weather (Clear, Good, Hazy, Poor, Blind, Rain/Snow, Thunder), cloud height 500 to
  3000 m (default 2000), the player's position in the flight (up to the flight's size), and the
  aircraft list order.
- 16 flights, each with count, skill (Rookie, Average, Veteran, Ace; default Average),
  aircraft and loadout:
  - flight 0 is the player's (1–4 aircraft, default 1);
  - flights 1–3 friendly and 8–11 hostile on page one;
  - flights 4–7 and 12–15 on page two (0–4 aircraft, default 0).
- Aircraft lists come from `air.ini` in file order, or sorted by name. Entries marked `NOQUICK`
  are left out, and the player's list only has classes with a `cockpitClass`. Loadouts are the
  class's registered weapon sets, shown by `i18n/weapons` `<air.ini key>.<set>`.

**Template.** A random file of `Missions/Quick/<Map>/` whose name starts with
`<Map><Red|Blue><Target>` (plus the level letter for None) and ends in `.mis`. If the template
has a `[r0100]` section, the regiments are `r01`/`g01`, else `usa01`/`ja01`. Flight `i` of
16 is wing `<regiment><0|1><i mod 4>`:
- flights 0–7 use the player's side's regiment, with `0` for 0–3 and `1` for 4–7;
- flights 8–15 use the other side's regiment, with `0` for 8–11 and `1` for 12–15.

**Writing the mission.**
1. `[MAIN]`:
   - `TIME <hour>.<minutes index × 25>`, `playerNum <position>`;
   - `CloudType <weather>`, `CloudHeight <height>`;
   - `player <flight 0's wing>`.
2. A flight with no aircraft is removed: its `[Wing]` line and its sections.
3. A flight's section is replaced by `Planes`, `Skill`, `Class`, `Fuel 100` and
   `weapons <set>`.
4. Waypoints:
   - Each keeps its type and x, y.
   - The height becomes the chosen altitude. With Advantage, flights 0–7 add the height
     difference; with Disadvantage, flights 8–15 do.
   - The speed is the template's, clamped to the class's `Vmin`…`VmaxH`. A missing speed is the
     average of the two.
   - `TAKEOFF` and `LANDING` get height and speed 0.
   - A target wing named like one of flights 0–7 is replaced by that flight's wing, or dropped
     when the flight is empty. The runtime builds those names with the flight number, so only
     flights 0–3 match.
   - Transports lose their targets, and tokens after the target's are dropped.
   - `TRIGGERS` lines keep five tokens.
5. Defence None takes away the other side's guns:
   - `Stationary`/`NStationary` objects of that side lose `AAA` classes;
   - their ships get 5940 s in the sixth field after the class (the line is cut after the
     seventh), so they hold fire;
   - `[Chiefs]` ships of that side become `<name> <class> <army> 5940 <next token>`.
6. The mission is written to the system's temporary directory as `openil2_quick.mis`.

**Screen** (panel 0,32 1024×736):
- Page one:
  - "Your Flight" at 38,13, with flight 0's row at y 70;
  - "Friendly" at 38,108, with flights 1–3 at y 175 + 34k;
  - "Hostile" at 38,291, with flights 8–11 at y 352 + 34k;
  - column heads Num. 43, Skill 109, Aircraft 258 and Loadout 553 above each block;
  - row fields at x 43 (55 wide), 109 (140), 258 (286) and 553 (388), with the arming
    button at 959;
  - Target, level and Defence at 139 (y 508/542/576);
  - Altitude, Situation and Diff. at 422;
  - Time at 702 and 792, with the map at 598,576;
  - the side lamp at 966,39 with "Chose Side" right-aligned before it.
- Page two:
  - "Additional Friendly" (flights 4–7 at y 104 + 34k) and "Additional Enemy" (12–15 at
    352 + 34k);
  - Position in flight at 222,508, Weather at 432, Clouds at 782 and Plane List at 698,576.
- Bottom row of lamps at y 689 with labels at 633: Back/Exit 85 (red), Load 228, Save 370, Fly
  512 (green), Difficulty 654, then Reset 796 (red) and Next 939 on page one, or Stats 939 on
  page two.
- Fields are 1.7 lines high. Aircraft lists show 16 rows, other lists 14; the wheel scrolls
  them.

**Load and Save** (`GUIQuickLoad`, `GUIQuickSave` on `GUILoadSave`): a dialog at 304,48 448×704
with the file table (32,32 384×336, "Quick Mission Files"), the name field under "Type Quick Mission
Name" (32,432; on Load chosen from the table only), and Delete, Load/Save and Done lamps at 56,504 /
568 / 648 with labels at 96. Files are `.quick` files: OpenIL2 writes them to `quicks/` of its data
directory and also lists the install's `Quicks`. Saving over a name, and Delete, ask first
("Warning !", Yes/No); Delete removes only OpenIL2's own copy. The format (`GUIQuick.save`):
`[states]` with `head (altitude=…,cldheight=…,defence=…,map=<folder>,noneTARGET=<level>,our=<red>,
pos=<height difference>,posInFlight=…,scramble=…,situation=…,target=…,timeH=…,timeM=<quarter>,
weather=…)` and `wing0`…`wing15 (fuel=…,noseart=[4,…],numberOn=[4,…],pilot=[4,…],plane=<air.ini
key>,planes=…,regiment=…,skill=…,skin=[4,…],weapon=…)`. Saves of the old eight-flight builder (no
`wing8`) fill flights 0–3 and 8–11 and give the map by number. Heights snap to the nearest list
value; unknown aircraft, loadouts or maps fall back to the first offered. Fly saves the state as
`.last.quick`, which the builder loads when first opened. A flight's regiment, fuel, skins, nose art,
pilots and number switches go into the mission (`skin<k>`, `noseart<k>`, `pilot<k>`, `numberOn<k> 0`,
the wing renamed to the regiment). Difficulty opens the difficulty screen.

Each flight row's arming button (at 975, not for an empty flight) opens the arming screen in
state 4 (docs/behavior/arming.md).

**Plane List** (second page, 698,576, 283 wide; `[QMB] PlaneList`, kept in OpenIL2's `qmb.ini`):
Standard (`air.ini` order), Alphabetical (by shown name), and Custom 1 and Custom 2 when
`Missions/Quick/QMBair_2.ini` and `QMBair_3.ini` exist and their first section names an aircraft
of `air.ini`. A custom list offers the aircraft its sections name, in its order, that `air.ini`
has and does not mark `NOQUICK`; flight 0 still only those with a cockpit. Choosing a list gives
flights whose aircraft it lacks its first. A saved choice of a list no longer there falls back to
Standard.

**Statistics** (`GUIQuickStats`, the Stats lamp of the second page at 939,689): a table at 80,32
880×540 with a label column and Last Mission, Current Session and Career columns (widths
34:22:22:22), 24 rows: rounds fired, hits on aircraft and their per cent, hits on other things
(rounds that struck something not the ground, less the aircraft hits) and per cent, bombs released,
struck and per cent, rockets fired, struck and per cent (guided bombs count as rockets), air kills
(shared ones a half), ground kills, then by score type tanks, cars, artillery, AAA, trains, parked
aircraft, ships, bridges, bailouts, deaths and score. Per cents are cut, not rounded, to two
decimals; floats print with at least one decimal. A bomb or rocket counts as struck when it hit a
map object, or came down on a ground unit (within 6 m) or a ship. Back (85,689) and Reset (370,689;
`q.RES`) under labels at 0 and 285, 633. Reset zeroes all three columns. After each builder flight
its debriefing is shown and its figures go into the three columns (`qmbMissionComplete`); the
session lives as long as the menu, the career in the pilot's `QMB.ini` (`[MAIN]`, keys
`qmbTotal<Name>`; the original encrypts the file, OpenIL2 writes it plain). The flight reports
`shots <fired> <hit> <hit air> <bombs> <bombs hit> <rockets> <rockets hit>` and
`fate <dead> <bailed>` for this.

## Dogfight (1 on 1) (OpenIL2)
Not in the original. The main menu's "Dogfight (1 on 1)" (in the original look, a lamp at 56,524
in the free space of the left column above Quit) starts a one-on-one fight at once, through the Quick Mission
Builder: its current player aircraft and side, against one aircraft of the other side, both at 2000 m, no
target (the "None" templates; the first level that has templates), no AAA, no altitude difference, the
opponent at average skill with its first loadout. The builder's map is used if it has such templates, else
the first map that does.

The player's aircraft must be a fighter (`TypeFighter`); otherwise (the builder starts on the first aircraft
of `air.ini`, a bomber) the first fighter of the player's side with a cockpit is flown. The opponent is a
dogfighter (`TypeFighter` and not `TypeStormovik`, which leaves out fighter-bombers and heavy fighters) of the
other army (`air.ini`'s column after the class: 1 red, 2 blue), preferably of a country the player's aircraft
met historically, by the default regiment's country (the column before the season): Soviet and Polish
against German, Italian, Romanian and Hungarian; German, Romanian and Hungarian against Soviet, American,
British and Polish; Italian against British, American and Soviet; American, British, Dutch and French
against German, Italian and Japanese; Japanese against American, British and Dutch. Among those the one
whose `yearService` is nearest the player's; off-theatre opponents only when there is no historical one.

It is an arranged duel: after the template is written, the opponent's first waypoint is moved 3 km ahead of
the player's start along the player's first leg (300 m to its right, at the player's height) and its
second 4 km behind the player's start, so the two meet head-on within seconds; and the opponent's flight
knows the player's flight from the start (`--mark-enemies`), instead of having to sight it first. The
sighting test alone could miss a head-on opponent for its whole approach: in level flight with some angle
of attack the own cowling blocks the line of sight to a target dead ahead.

The flight starts with `--mark-enemies`: every live enemy aircraft gets red corner brackets with its
distance beneath (metres below 1 km, then kilometres to a tenth), and when it is off screen a red arrow on a
ring around the screen centre points its way, with the distance inside the ring.

## Flight assist button (OpenIL2)
Not in the original. The main menu's "Flight assist: …" entry (in the original look, the Controls
screen's third lamp at 664,680, where the original has its joystick Input setup) cycles the stability assist every flight started from the menu begins
with: rudder by hand (the default) → full (`--assist-rudder`) → off (`--no-assist`). The choice is kept in
`assist.txt` in the data directory. F7 still cycles it in flight (docs/behavior/controls.md).

## Controls
The right-hand column's Controls lamp (664,288) opens the key bindings screen (`GUIControls`,
docs/behavior/controls.md "Key bindings").

## Setup
The right-hand column's Setup lamp (664,568) opens `GUISetup`: a dialog at 368,207 368×464 with
lamps at x 64 for Video Modes (y 88), Video Options (136), Sound Setup (184), Input (232),
Network (280) and Misc (328), labels at x 112, a separator at 32,368 (306 wide) and Back at
64,408. OpenIL2 has Video Modes and Sound; the others are greyed.
- Settings live in `setup.ini` of the user data directory (`[window] full width height`,
  `[sound] master objects`); the menu and every flight read it.
- **Video Modes** (`GUISetupVideo`, dialog 302,80 448×624): Driver label centred in 64…384 at
  32 over its list (32,64 384 wide; OpenIL2 shows its one renderer), Resolution at 112 over the
  list at 32,144 (for a window: 640×480 … 2560×1440; full screen takes the desktop's size),
  separators at y 208 and 460. The window/full-screen switch is a `GUISwitch16` dial centred at
  96,264 over the dial face (staticelements 192,96, 64×64), frames 10 (Windowed, label at
  192,216) and 15 (Full Screen, label at 192,280). The Stencil (120,360) and Wide FoV (120,424)
  switches are shown off and greyed. Apply (56,504) saves and switches the menu's own window;
  Back at 56,568.
- **Sound** (`GUISetupSound`, dialog 96,32 832×736): page lamps at x 56 (General 104, Audio 168,
  Music 232, Radio 296; the shown page's lamp green), separators at 32,624 (768) and 272,32
  (560 high). The General page has four 15-step dials (`GUISwitch16`, frames 0…14) over dial
  faces (staticelements 192,160) centred at x 552: Master volume (y 112, label centred in
  368…736 at 144), Objects volume (240/272), Music volume (336/368), Voice volume (432/464).
  Under them, the Play music switch (`GUISwitchBox2`, `MusFlags.play`) is centred at 344,552
  with its label at 384,528 (336×48). The Music page has the take-off, in-flight and crash
  play-list switches (`MusState`) at x 360, y 216, 328 and 440, labelled at x 400, 24 higher
  (352×48). The sounds play at master/14 × objects/14, the music at master/14 × music/14, and
  the radio's speech at master/14 × voice/14. Defaults are Music 8, Voice 12, and all switches
  on. The Audio page has a separator at 304,336 (496 wide) and four drop-downs (x 416, 272
  wide, 1.7 lines high) under labels centred in 384…720 (32 high): Sound engine (label y 80,
  field 112; no sound or on, on by default), Playback channels (160/192; default, 8, 16, 32),
  Audio quality (240/272; default, 22050, 44100 Hz, 22050 by default) and Speakers type
  (352/384; default, headphones, desktop speakers, quadraphonic, surround). The items are
  `sound.<name>` (`disable_sound`, `directx`, `default`, `8`…, `headphones`,
  `desktop_speakers`, `quadraphonic`, `surround`). Under them the Enable hardware switch at
  456,472 (label 480,448, 240×48; off by default) and Reverse stereo at 456,552 (label
  480,528; on by default). In OpenIL2 no sound engine silences sounds, speech and music, and
  the channels limit how many sounds are heard at once (the loudest; default 32); the other
  settings are kept but change nothing. The Radio page (voice chat) is not ported; its lamp
  is greyed. Apply & Back at 56,680.
- A `GUISwitch16` dial's state *n* points at 135° + 18°·frame (on screen, clockwise from the
  right); a click picks the state whose direction (±9°) it falls in, otherwise the next state.

## Multiplay
The left column's Multiplay lamp (56,176) opens `GUINet`: a dialog at 272,256 512×304 with Join
Server (`net.Client`, lamp 56,56), Create new Server (`net.Server`, 56,136), a separator at 32,192
(448 wide) and Main Menu (56,248). (The original adds GameSpy/channel entries when installed.)

Join (`GUINetNewClient`): a dialog at 240,240 544×320, "netnc.Server" centred
at 96,96 (352 wide) over the address field at 144,144 (256 wide; `host:port`, port 21000 when left
out), the password (label right-aligned at 32,192, 104 wide; field 144,192, 256 wide, shown as
stars), Back (56,264) and Join (488,264, label right-aligned at 288,240). Join starts a flight with
`--join <address> --original --name <pilot's callsign>` (the original's protocol, which both
original servers and OpenIL2's hosted dogfights speak), `--password` when one is typed, and the
Quick Mission Builder's player aircraft. Search (`netnc.Search`, label 96,32 416 wide, lamp 56,56)
starts the LAN search: the dialog becomes 32,144 960×480 with a table of the servers that answered
at 32,32 892×192 (columns Address, Name, Ping, Users `n/max`, Type in proportion 8:10:4:4:8; Type is
Dogfight or Cooperative, "(routing)" for a server that is not the game's master, and a leading `*`
when it asks for a password), "netnc.Server" centred at 304,256 (352 wide) over the address field at
352,304 (256 wide; a click on a row fills it), the password at 352,352 (OpenIL2's place; the
original asks in a dialog), Back (lamp 56,424, label 96,400) and Join (lamp 904,424, label
right-aligned at 672,400 192 wide). While the search runs, an `rinfo <ms>` line goes out each second
to the broadcast address on port 21000 (OpenIL2 also to this machine), and each `ainfo` answer
(docs/network/handshake.md) adds or updates its server's row, the ping being the time since the
request named by its token. Back ends the search. OpenIL2's servers answer `rinfo` with their
name, player count and limit, password flag and dedicated flag.

Create (`GUINetNewServer`): a dialog at 80,216 864×360 with the server's name (`netns.Name`, label
right-aligned at 32,32 160 wide, field 208,32 288 wide; the host's callsign when empty), the password
(label right-aligned at 512,32, field 640,32 192 wide; OpenIL2 types it in place where the original
opens a password dialog), the UDP port (208,88), the game type (`netns.GameType`, label
right-aligned at 384,88 240 wide, combo 640,88 192 wide: `netns.Dogfight`, `netns.Cooperative`),
the mission from `Missions/Net/dogfight` or `Missions/Net/coop` by type (any depth; combo 208,144
560 wide) and Max. Players (`netns.Max.Players`; OpenIL2 moves it right: label right-aligned at 480,200
160 wide, combo 656,200 176 wide: 2 to 32, the host included); Main Menu (56,304) and Create
(808,304). Create starts a flight with `--host <port> --mission <mission> --max-players <n>`, and
`--server-name`/`--password` when given, the callsign, and the builder's aircraft for a dogfight.
For co-op, Create opens the host's briefing first (`GUINetServerCBrief`, docs/behavior/multiplayer.md
"Lobby"); the host flies from there, adding `--coop-wing <flight> --coop-num <place>` for the
place it picked. A connection that would bring the players to the limit is refused
with `limit users = <n>` (`Connect`, counting the hosting pilot; a dedicated `--serve` server does
not count itself). Joining an OpenIL2 co-op host opens its briefing and lobby, where the pilot
picks a place in any flight (docs/behavior/multiplayer.md "Lobby").

## Video Options (Setup)
`GUISetup3D1`. Simple: a dialog at 0,512 480×256 with "setup3d.Common" and one combo at 80,56 (320
wide) of five levels, Back (56,200), Custom (424,144) and Apply (424,200). Custom: a dialog at 0,112
480×656 with six combos at x 80, y 56 + 80·i, each under its heading: Visibility (4 levels), Object
Lighting (3), Object Detail (4), Landscape Lighting (4), Landscape Detail (6), Sky (3); Back (56,600),
Simple (424,544), Apply (424,600). A common level sets all six (`cCommon`: 0,0,1,0,0,1 / 1,1,1,1,1,1 /
2,2,2,2,2,1 / 2,2,2,2,3,2 / 3,2,3,3,4,2); Simple after Custom picks the common level that matches, else
the last. Apply writes `setup.ini` (`[render] common`, `video0`…`video5`).

What OpenIL2's renderer takes from them: Visibility scales the fog's density (×2, ×1.4, ×1, ×0.75; the
original's numbers live in its renderer), and Landscape Detail's forest setting (`Forest`, none at the two
lowest levels) leaves the forests out. The lighting, detail and sky levels are kept but change nothing
yet.

## Network (Setup)
`GUISetupNet`: a dialog at 224,176 576×288 with "setupNet.Internet" at 32,32 and the speed combo at
256,32 (272 wide): Modem 9.6K, 14.4K, 28.8K, 56K, ISDN, Cable/xDSL, LAN (900, 1500, 3000, 5000, 10000,
25000, 100000 bytes/s; a stored speed shows as the nearest, `setComboSpeed`), "setupNet.Skin" right-
aligned at 32,96 (432 wide) with its switch at 520,120, a separator at 32,176 (512 wide), Back (lamp
56,232, label 88,208). Saved to `setup.ini` `[net]`. OpenIL2 sends its state 20 times a second from
5000 bytes/s and proportionally less often on slower links; skins are not sent yet.

## Misc Settings (Setup)
`GUISetupMisc` (from the Setup and the Esc menu): a dialog at 96,32 832×736, the page lamps at x 56
(General at 54, HUD at 118; the open page's lamp green), a separator at 320, the page's switches at x 368
from y 54, 58 apart, labelled at 400, and Apply & Back (lamp 56,680, label 96,656). General: radio
chatter, small waypoint labels on the map pad, track recording; HUD: subtitles, the control log, mission
info, kill info, the low-info HUD and Show Morse As Text (the control log in the lower right corner, 99.5 % across, 6 % up).
They go to `setup.ini` `[misc]`. OpenIL2 acts on the waypoint labels, recording (flights from the
menus are recorded unless it is off), subtitles (training), the control log and its low place, and kill info
(the player's aircraft victories logged as "EnemyAircraftDestroyed", or "EnemyAircraftKillAssisted" when
shared, as `ScoreCounter.enemyDestroyed`), radio chatter (docs/behavior/sound.md "Radio chatter"), the morse as text (docs/behavior/radio-navigation.md)
and mission info (the control log's "PrimaryTargetComplete", "SecondaryTargetComplete",
"SecretTargetComplete", "PrimaryTargetFailed", "SecondaryTargetFailed" as each target's outcome is
settled: an attack, bridge or inspection target complete when met, failed when its time runs out first;
an escort or defence target failed when lost, complete when its time runs out with it held; hidden
targets announced only when complete; OpenIL2 checks once a second). Changes made from the Esc menu
take effect at once. The original's other pages (online statistics, server,
6DoF, user interface, icons) are not ported.

## Input (Setup)
`GUISetupInput`: a dialog at 64,48 896×688; "setupIn.JoystickAxes" at 48,32 and the control combo at
32,80 (224 wide): Aileron, Elevator, Rudder, Throttle (OpenIL2 lists controls where the original lists
the joystick's bound axes); the chosen control's name at 384,80; its curve as ten vertical sliders at
x 384 + 48·i, y 128 (176 high), each 0–100, with their values in boxes at 384 + 48·i, 320 (48×32);
Dead Band (label right-aligned at 368,364, slider 624,364 208 wide, 0–50) and Filtering (402, 0–1 in
tenths); Symmetrical (label 368,444, switch at 672,460); Back (lamp 56,632) saves and returns to Setup,
Default (264,632) resets every control (docs/behavior/controls.md "Stick response"). Mouse
Sensitivity: its label right-aligned in 416…752 at y 520 (32 high), the number in an edit box at
768,520 (96 wide; 504 + 16 in the original's layout), 0.1–10, 1 by default; an entry outside is
clamped and an unreadable one is 1. It is applied on leaving the box (or Enter) and scales the
mouse's turning of the view, the mouse aim and a gunner's turret. Not ported: the joystick profile
and Load/Save, the live stick positions, force feedback and the control panel button.

## Pilots
The right column's Pilot lamp (664,148) opens `GUIPlayerSelect`, the roster; below it the
current pilot shows as `Name 'Callsign' Surname` in a `GUIPocket` at 424,204 264×32
(`staticelements` 0,0 256×32). The dialog sits at 254,48 528×704: "player.ListPlayers"
centered at 32,32 (464×32); a table at 32,80 464×368 with the columns Name, Callsign and
Surname (`player.Name` etc.; a click on a heading sorts by it, keeping the chosen pilot
chosen); New Player (lamp 56,506, label 96,480), Delete Player (lamp 56,568, label 96,544),
a separator at 32,608 (464 wide) and Select (lamp 56,648, label 96,624). Every cell can be
edited: a click on the chosen cell types into it (at most 32 characters; an empty one becomes a
space). New inserts John 'Mad' Doe (Ivan 'Vanya' Ivanov in the Russian version) after the chosen
row; Delete removes the chosen pilot and its folder, never the last one. Select makes the chosen
pilot current and saves the roster.

The roster is `users/all.ini` under the data folder: `[list]` lines `<id> <name> <callsign>
<surname>`, each name escaped so it stays one token (`UnicodeTo8bit.save`: a space as
`\u0020`, anything outside printable ASCII as `\uXXXX`, a backslash doubled), and `[current]`
with the current pilot's index. A pilot's id is its folder, `users/<id>/`: the surname in lower
case when it is plain ASCII letters and digits (else empty), then that, that + 1, that + 2…
with the first that has no folder yet (`UserCfg.makeId`). Pilots whose folder is missing are
dropped on loading; with none left, the roster starts over with the default pilot.

The original keeps each pilot's controls, difficulty, weapons settings and campaigns in the
folder. OpenIL2 keeps `difficulty.ini`, `controls.ini`, `arming.ini`, `armed.mis`, careers,
DGen rosters and the flight assist there; video and sound settings and recorded tracks are
shared. When the roster is first made, the default pilot takes over these files from the data
folder, where earlier versions kept them. In multiplayer the pilot's callsign is the player's
name unless `--name` gives one.

## View Objects
The right column's View Objects lamp (664,376) opens `GUIView`: a dialog at 334,176 384×480 with
four lamps at x 70 choosing the type (Aircraft 56, Tanks 120, Vehicles 184, Ships 248: `air`,
`tanks`, `vehicle`, `ship`), a separator at 32,368 (320 wide) and Main Menu at 425.

A type opens `GUIObjectInspector` (dialog 0,32 1024×736): "obj.SelectCountry" at 40,40, a
combo at 40,82 (246 wide) choosing Allies or Axis (`i18n/country` `allies`/`axis`), a table at
40,194 246×400 headed "obj.ObjectTypesList", a separator at 40,620 (250 wide), a vertical one
at 320,32 (655 high), "obj.Description" at 360,40 over the chosen object's text in a sunken box
at 360,80 625×514 (shown only when there is text), Back (lamp 64,676) and View (lamp 960,676,
label right-aligned at 730,652 192 wide). The list: for aircraft the `[AIR]` entries of
`com/maddox/il2/objects/air.ini` of the chosen side (the number after the class: 1 Allies, 2
Axis), not those marked `NOINFO`, named by `i18n/plane` and described by `i18n/air` under the
same key; for the others the `[ALL]` lines of `i18n/<type>.ini`, `key model side`, named and
described by `i18n/<type>` `<key>_NAME` and `<key>_INFO`.

View opens `GUIObjectView`: the same side combo, list and buttons (Text back to the
description), and the chosen object in 3D at 360,50 625×540 with the help lines
"obj.Help0"/"obj.Help1" under it at 606 and 622. The view is cleared to (0.39, 0.35, 0.23) and
shows the type's backdrop `3do/GUI/ObjectInspector/<type>/mono.sim` and the model at the
origin, raised so its `Ground_Level` hook is at 0 (aircraft: the class's model; the camouflage
season from `air.ini` when it names one). The camera has a 50° field and looks at the origin
from `SCALE_FACTOR` metres back along `Orient(ROT_X, ROT_Y)` (45° lower for ground objects);
each new object starts at ROT_X 220, ROT_Y 20 and the type's start distance. A left drag turns
it (ROT_X += dx/2, ROT_Y −= dy/2; for ground objects ROT_Y stays within −50…20), a right drag
moves it nearer or farther (SCALE −= dy/2) between the near and far limits. `i18n/Distance`
gives, per type, `near far start gap` (air 30 100 30 4, tanks 10 50 15 −2, ship 100 320 160 6,
vehicle 10 40 15 −2); the near limit comes down to `radius × cos 15° / sin 25° − gap` for
aircraft (`cos 45°` for ground objects) when that is smaller. OpenIL2 also zooms with the wheel,
and draws the propellers still where the original shows their spinning discs. The 3D is drawn by
the renderer after the menu overlay, inside the view's rectangle.

## Credits
The right column's Credits lamp (664,457) opens `GUICredits`: a dialog at 0,32 1024×736 with
the install's `i18n/credits` text (`credits`, localized like the other `i18n` files) in a
sunken box at 32,32 960×576 that scrolls (wheel, arrows, page keys), Back (lamp 56,672, label
at 96,648 in grey) and the two lines `copyright1` and `copyright2` in white at 336,640 and
336,672 (656×32). The original sets the text in `courb10`; OpenIL2 uses the menu font.

## Training
The left column's Training lamp (56,376, the green one) opens `GUITrainingSelect`: a dialog at
64,194 896×412 with a table at 32,32 832×236 (one column, "training.Tracks"; the chosen row in
white on black), a separator at 32,300 (832 wide), Main Menu (lamp 56,356, label at 96,332)
and Play (lamp 840,356, label right-aligned in 512…800 at 332). The tracks are the lines of
`[all]` in the install's `Training/all.ini`, titled from `Training/all[_<lang>].properties`.
Each is a recorded flight in the `InOutStreams` container (docs/formats/ntrk.md) without an
extension, played like a `.ntrk` track. Its instructor (`GUITrainingPlay`) reads
`Training/<name>_<lang>.msg`, else `<name>.msg`: under `[all]`, lines `m:ss text` (or plain
seconds), the text with `\uXXXX` escapes. Each line replaces the last at its time from the
start of playback (an empty one clears it). `HUD.renderTraining` draws it in red with the large
font, from 30 % across and 5 % down, wrapped at half the screen's width and cut at 45 % of its
height. OpenIL2 passes the file to the flight as `--subtitles`.

## Mission menu (Esc in flight)
The original's `GUIMission`: Esc in flight opens a dialog panel at 350,80 352×656 on the 1024×768 grid
(scaled to the window like the main menu) over the frozen picture. Lamp buttons (`buttons2`, 48 px) at
x 56 and y 56, 120, 184, 248, 312 for Video Modes, Video Options, Sound Setup, Controls and Misc Settings
(`miss.VideoModes` … `miss.MiscOptions`), a separator at y 367, Quit Mission (`miss.QuitMiss`, the red lamp,
row 96) at 424, a separator at 480, Return to mission (`miss.Return2Miss`, the green lamp, row 192; also
Esc) at 536, and Start/Stop Recording at 600; labels at x 96. The menu pauses the game when the mission
is single-player (`GUI.activate` sets the pause unless a multiplayer mission is playing); online the
flight runs on behind it.

OpenIL2: Quit Mission ends the flight as leaving it did before (the menus show the debriefing), Return to
mission or Esc closes the dialog. Video Modes, Video Options, Sound Setup and Controls open the menu's pages of
those names over the frozen view (without the hangar background); their Apply/Back returns to the
dialog, and the flight takes up the new key bindings and sound volume at once (video changes apply as in
the menus). Misc Settings opens its page too; the recording button is shown dimmed (every flight started
from the menus is recorded anyway). For tests, `IL2_PAGE=video|sound|controls` with `IL2_PAUSE_AT`
opens a page. Under mouse aim the cursor is set free while the dialog
is open. The window starts full screen (borderless, on the primary monitor), as the original does;
`--windowed` runs the menus and their flights in a window.

## Briefing
Single missions and career missions open the runtime's briefing (`GUIBriefing`) before the flight.
Layout (panel 0,32 1024×736):
- The map in a sunken box at 32,32 528×560; the description (black text, scrolled with the wheel) in
  one at 592,32 400×560.
- Lamps: Back 85,689 (red), Difficulty 298,689 (dimmed), Fly 512,689 (green, framed by separators
  at 457/537,686 30 wide and 457/567,640 47 high) and Arming 768,689 (dimmed). Their labels sit at
  y 633 over 0/170, 194/208, 427/170 and 680/176.
- A separator at 32,624, 924 wide.

The map:
- The picture is one of the map's `[MAP2D]` files (`load.ini`, relative to the map's folder; lines
  starting with `;` are off). The runtime keeps several scales and draws the one nearest the zoom;
  OpenIL2 takes the one nearest 1024 pixels wide and scales it to fit.
- It covers the whole world: the height map's size times 200 m. Map y grows north.
- The wheel zooms and dragging moves it; it opens on the route and the objectives.
- The player's route: the waypoints of the player's wing (`<wing>_Way`), leaving out `TRIGGERS`,
  `TAKEOFF_004` and `TAKEOFF_005`. A black 2-pixel line joins them; each waypoint gets its icon in
  yellow: `icons/normfly.mat`, or `takeoff`, `landing` and `gattack` for `TAKEOFF*`, `LANDING*`
  and `GATTACK*`. The last is numbered (`9.`).
- Objectives (`[Target]`) are drawn in yellow with `icons/<t…>.mat` by kind: 0 `tdestroyair`
  (`tdestroychief` when it names a `[Chiefs]` entry), 1 `tdestroyground`, 2 `tdestroybridge`,
  3 `tinspect`, 4 `tescort`, 5 `tdefence`, 6 `tdefenceground`, 7 `tdefencebridge`.

- The scale is the original camera's `worldScale` (screen pixels per metre for a 1024-wide
  screen); its zoom step `curScale` is the nearest of 0.064, 0.032 … 0.00025 (0 nearest).
- Place names (`Land2DText`): the file named in the `[text]` section of the map's `load.ini`,
  one `x y levels align font color text` line each (levels 1–7, default 7; align and font 0–2,
  default 1; colour 0–19 of a fixed table: black, dark red, dark green, olive, navy, purple,
  teal, silver, 192/220/192, 166/202/240, 255/251/240, 160/160/164, grey, red, green, yellow,
  blue, magenta, cyan, white). Texts go through `i18n/<map folder>`. A name shows at its levels'
  bits: bit 0 below scale 0.01, bit 2 above 0.05, bit 1 between; its point is the text's lower
  left, centre or right by alignment.
- The front line from the mission's `[FrontMarker]`, as on the map pad (docs/behavior/cockpit.md).
- Each leg's number beside its waypoint, offset by the leg's course quadrant (and the previous
  leg's): 0–90° right 15 and down 40, unless the last came from 270–360°, then left 35, up 40;
  90–180° right 15, up 40 (from 180–270°: left 35, down 15); 180–270° left 35, up 40 (from
  90–180°: right 15, up 40); 270–360° left 35, down 40 (from 0–90°: right 15, down 40); scaled
  by 1 − curScale/7, and from curScale 3 lefts and ups halved. Below curScale 2 legs of 0.5 km or
  more add, a line (12 px) each: the waypoint's height (`<z>m`), the course (`<deg>°`) and the
  length cut to a tenth (`12.3 km`).
- With Realistic Navigation Instruments the radio beacons the player's side can use, in its
  colour, with their identifiers 20 px right of and 15 px below the icon once the scale passes
  0.02.
- The objective under the mouse (within half an icon) gets a tooltip above it, kept in the map:
  light yellow (255,255,127 at 81 %), black text, lines `brief.Primary`/`brief.Secondary`, the
  kind (`brief.Destroy`, `DestroyGround`, `DestroyBridge`, `Inspect`, `Escort`, `Defence`,
  `DefenceGround`, `DefenceBridge`), and what it names: a column by its type
  (`i18n/technics` of both halves of `Vehicles.Name`), a flight by its class's
  `iconFar_shortClassName`; bridges name nothing.

- The grid as on the map pad (`drawGrid2D`), after the place names and before the front line.

Square labels (`SquareLabels`), drawn last but for the tooltip: the map is cut into 10 km
squares counted from the world position plus the map's `[MAP2D_BIG]` `ofsX` (0 without; the
original adds `ofsX` to the y as well, and so does OpenIL2). Along the top edge each column's
letter (A for the first; two letters, AA, AB…, when the map's width, `[MAP2D_BIG]` `sizeX` or the
world's, holds more than 26 squares), centred on its square; up the right edge each row's number
(1 for the lowest), right-aligned 2 px from the edge, centred on its square. The first column and
row are those of the square boundary nearest the view's left and bottom edges (so the first
label may sit half outside), and there are as many as the view holds plus two. Black text in the
small font on light grey boxes (C0C0C0) twice the text's width; a label whose box would overlap
the one before it is left out.

## Debriefing
After a flight started from the briefing, the runtime's statistics screen (`GUISingleStat`)
shows the flight report. Layout (panel 144,32 736×736, positions relative to it):
- `singleStat.airKills` and the count at 48,32 (640 wide, centred). Shared kills show as `½`
  (`3½`).
- The air kill marks in a sunken box at 32,80 672×80.
- `singleStat.groundKills` and the count at 48,176; the ground marks in a box at 32,224 672×80.
- Score, friendly kills and difficulty: labels right-aligned at 32,352/400/448 (352 wide),
  values at 400. OpenIL2 has no difficulty settings, so the difficulty is left empty.
- Separators at 32,512 (672 wide) and 416,529 (176 high).
- Lamps: Done at 456,617 (green) back to the mission list (or the careers), Refly at 456,680
  back to the briefing. Their labels are at 496,592 and 496,656. The picture at 48,560
  (`staticelements` 0,112 64×80) is empty in the shipped art.

Kill marks are 48 pixels apart in grid units (`48 + 8`), from 16,16 inside the box, ten to a row.
- Air marks (48×48): for each victim country, one mark per hundred kills, then per ten, per
  kill, and one for a half. The mark set depends on the player's regiment country and the
  victim's branch (`GUIStat.getKillMarkTex`):
  - `ru` players always use set 0 and `ja` players set 6.
  - `de` players: Soviet victims set 1; US, US Navy and US Marines 3; Dutch 11; French 12;
    Polish 13; Finnish 9; other countries 2.
  - `us`, `gb` and `rz` players: Japanese 8; Japanese Navy 7; German 4; Italian 5; Romanian 15;
    Hungarian 10; Slovak 14; other countries 9.
  - Any other player country uses set 9. When a victim's country is unknown, all kills use
    set 9.
  - Where the sets are: 0–3 are rows of `score.tga`, 4–8 rows of `score2.tga`, 10–14 rows of
    `score3.tga`, each holding one, ten, hundred and half at x 0/48/96/144. Sets 9 and 15 are
    the column at x 192 of `score2` and `score3`.
- Ground marks (48×32) come from `score.tga` by score type:
  | Type | Region |
  |---|---|
  | tank | 208,96 |
  | car | 208,64 |
  | artillery | 208,192 |
  | AAA | 208,32 |
  | bridge | 208,224 |
  | train | 208,0 |
  | ship | 208,160 |
  | parked aircraft | 160,224 |
  | radio | 160,192 |

  Other types get no mark.

Only the rows that fit in the boxes are shown; the original scrolls them. The Save Track lamp
is not shown, because OpenIL2 records every flight.

## Dynamic campaign
OpenIL2 writes the sorties itself (`campaign.md`), so the original's DGen screens are rebuilt
around that generator.

Setup (`GUIDGenNew`, panel 144,32 736×736, positions relative to it):
- `dgennew.You` at 96,32 in a frame of separators: 32,48 48 wide, 336,48 368 wide, 32,208
  674 wide, and uprights at 32 and 704 from y 48, 162 high.
- The player's name below it. Then Place of Birth at 96 and Year of Birth at 144: labels
  right-aligned at 64 (306 wide), values in sunken boxes at 384 (288 wide). They are the
  roster's first pilot's, so they cannot be chosen.
- Squadron (`dgennew.Squadron`, label as above at 240, list at 384,240 288×32, `fillSquadrons`):
  the regiments of `DGen/squadrons<country><prefix>.dat` (the campaign's country and file prefix,
  one name per line, any letter case) that `PaintSchemes/regiments.ini` has, shown by
  `i18n/regShort`; the first is chosen at the start. The choice is kept with the campaign's state
  (`squadron <name>`), and the player's flight of each sortie is named after it
  (`<regiment>0<flight>`), so it wears that regiment's markings and country.
- The table at 32,304 674×240, columns Operation and Plane (20:10). It has one row per theater
  of the chosen dynamic campaign (all theaters when none was chosen) and per aircraft of the side
  in that theater that the install has.
- `dgennew.First` with the theater, its first date and the sorties so far at 32,576.
- A separator at 32,624 (674 wide). Lamps Main Menu at 56,682 (red) and Generate at 682,682
  (green), labelled at 96,658 and 400,658 (right-aligned, 240 wide).
- Generate writes the sortie and opens its briefing.

The sortie's briefing is the briefing screen with `brief.MainMenu` (back to setup) and
`brief.Roster` in place of Back and Difficulty (`GUIDGenBriefing`). The description is the
generator's summary. After the flight the debriefing's Done returns to setup, and the roster
takes the flight's results.

Roster (`GUIDGenRoster`, panel 0,32 1024×736):
- The country's campaign icon at 80,32 (64×64), and the theater and country at 160,48.
- The squadron table at 96,112 832×240: Rank, Name, Sorties and `dgenroster.Kills`, in
  proportion 17:17:23:23.
- `dgenroster.Gone` at 112,354, over a table at 96,384 832×160: Rank, Name and To (17:17:46).
  To is the pilot's last event.
- Overall flights and kills, from everyone in both tables: labels right-aligned at 176,560/592
  (384 wide), values at 576.
- A separator at 32,640 (962 wide); Back at 56,680 returns to the briefing.

A click chooses a pilot in either table (one at a time; the squadron's first at the start).
Pilot Profile (`dgenroster.PilotProfile`, label right-aligned at 432,656 498 wide, lamp 968,680)
opens the chosen pilot's profile. Documents (`camps.Docs`, label 560,656, lamp 512,680) shows only
when the roster's folder has `documents.dat`.

Pilot profile (`GUIDGenPilot`, panel 0,32 1024×736): a sheet at 32,32 962×560 (sunken, white),
inside it (positions from the sheet's corner):
- The title `dgenpilot.Title` centred at 400,16 368 wide.
- Labels right-aligned at 272 (128 wide, the small font) at y 112 + 32·i: Name, Surname, Rank,
  Place (of birth), Sorties, Kills, Ground Kills; Year (of birth) right-aligned at 648,176 144 wide.
- Values at 416, y 100 + 32·i (first and last name, rank, place, sorties, kills as the roster
  writes them, ground kills), the birth date at 800,164; brass (99,89,74) rules 1 px under each
  field: 416 at y 128/160/224 480 wide, 416,192 224 wide, 800,192 96 wide, 416 at y 256/288/320 112
  wide.
- The photo at 32,32 (192×256) when the pilot has one (OpenIL2's rosters record none).
- The latest award's picture in a button at 32,304 192×164 (drawn at +3, +5 while pressed,
  186×158); it opens the Awards screen with the pilot's awards. No button without awards.
- The pilot's history (`EVENT:` lines) from 288,352, wrapped at 590; the wheel scrolls it.
- A separator at 32,624 (960 wide); Back (`camps.Back`, label 96,656, lamp 56,680, or Esc)
  returns to the roster; for the player (the roster's first pilot) Detail (`dgenpilot.Detail`,
  label right-aligned at 464,656 460 wide, lamp 968,680) opens the logbook.

Logbook (`GUIDGenPilotDetail`): a table at 32,32 960×560 with Date, Plane (the class's name),
Mission, Flight Time and Notes (`dgendetail.*`), each row as tall as its longest wrapped cell; the
wheel scrolls it. Back (label 96,658, lamp 56,682) returns to the profile. The logbook is
`logbook.dat` in the roster's folder: per flight `DATE:`, `PLANE:` (the class without `air.`),
`MISSION:`, any `EVENT:` lines and `FLIGHT TIME:`, which ends the entry; entries without a date,
plane or mission are skipped. The original's DGen.exe writes it; OpenIL2 adds an entry after each
dynamic campaign flight: the roster's date, the aircraft flown, "theater: operation", the
player's new history lines without their date, and the time flown as `h:mm` (the flight report's
`minutes`).

Documents (`GUIDGenDocs`): the titles in a table at 48,48 928×132 (the chosen one in white on
black), and the chosen document's text in a sheet at 48,212 928×396 (empty lines
dropped, wrapped; the wheel scrolls). A separator at 32,640 (962 wide); Back (label 96,656, lamp
56,680) returns to the roster. `documents.dat` in the roster's folder lists them, a file name
(in the same folder) then the title per line. The original's DGen.exe writes them; OpenIL2 does
not, so the screen shows for rosters that have them.

## Awards
`GUIAwards` (panel 0,32 1024×736): up to eight awards in two rows of four, each its picture at
40 + 240·column, 40 + 288·row, 224×192 in a sunken frame, and its name centred under it at +208
(wrapped to 224, at most four lines). The pictures are `missions/campaign/<country>/award<n>.mat`,
the names `award.properties` there (key `n`). A separator at 32,624 (960 wide); Back
(`awards.Back`, label 96,658, lamp 56,680, or Esc) returns. It opens from the career record's Awards
lamp (label right-aligned at 568,576 200 wide, lamp 808,600 in the record's panel; lit when the
career holds awards, by its best score: `Campaign.getAwards`) and from the dynamic campaign pilot
profile's award.
(The original shows a German or Finnish career's `awardh<n>` pictures when the install allows them;
OpenIL2 shows `award<n>`.)
