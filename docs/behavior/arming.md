# Arming

The briefing's Arming lamp (`GUISingleBriefing`, right of Fly, lamp at 768,689) opens
`GUIAirArming`. Single missions use its state 0 and careers (and dynamic campaign sorties) its
state 1; the Quick Mission Builder's flight buttons use state 4 and the co-op lobby's Arming
state 3 and a dogfight's briefing state 2 (below).

## Dogfight born place (state 2)
The dogfight briefing's Arming (docs/behavior/multiplayer.md) opens the screen for the born place
picked. The Aircraft list (32,431, 368 wide) holds the aircraft its `[BornPlace<n>]` lists, in
order (those the install knows), or, with no list, every aircraft the player may fly
(`zutiCreateCompleteACList`); with none, "no planes left" and the screen does not open. Picking
one loads its loadouts. Loadout and fuel are the pilot's own (`netarm.ini`, as state 3), the skin,
face and nose art the pilot's choices per type.

Country and Regiment are lists as in state 4, but of every regiment of both sides
(`Regiment.getAll`, the countries sorted by shown name); generic regiments show as `<none>`
(`i18n/regShort`). Without a regiment chosen yet the first is picked and kept. In place of
Number On the state has Number (label 628,295, edit field 704,295, 64 wide, digits, 1–99) and
Squadron (label right-aligned to 923,295, list 928,295, 64 wide, items 1–4). The choices are
the pilot's (`UserCfg` `[net]` `regiment`, `squadron`, `tacticalnumber`); OpenIL2 keeps them in
`netarm.ini` (`regiment=`, `squadron=<0…3>`, `number=<1…99>`).

Fly names the aircraft from them (`GUINetClientDBrief.fly`): the regiment, the squadron digit,
`0` and the number in two digits (`I_JG522007`). OpenIL2 passes the name as `--net-name` once a
regiment has been chosen, also when hosting a dogfight; without one the aircraft is `r010001`
or `g010001`. Not ported: user regiments from the files server (BMP emblems), which the
original sends to the server as the user's regiment message instead of in the name, and the
born place's country filter (`zutiHomeBaseCountries`).

## Co-op place (state 3)
The lobby's Arming lamp (lit once a free place is picked) opens the screen for that place:
Country, Regiment and Aircraft are the place's own, shown and not changed. Loadout and fuel are
the pilot's own (`UserCfg`: a loadout per aircraft type, one fuel for all), not the mission's;
OpenIL2 keeps them in `netarm.ini` of the pilot's folder (`fuel=<10…100>` and `<air.ini
key>=<loadout>` lines; fuel 100 and the type's first loadout until chosen). The convergence
fields, skin and number on are as in the other states. Apply returns to the lobby. Fly then
starts the flight with the pilot's loadout for the type (`--loadout`) and fuel (`--fuel`), unless
the mission has `[MAIN] WEAPONSCONSTANT 1`, which keeps the mission's (`GUINetAircraft.doFly`).

## Quick Mission Builder (state 4)
The screen works on one flight of the builder and hands its choices back on Apply
(`toAirArming` / `fromAirArming`):
- Country and Regiment are lists: the countries (`i18n/country` by branch, sorted by shown name)
  of the flight's side (flights 0–7 the player's side, 8–15 the other), and the country's
  regiments in `regiments.ini` order, shown by `i18n/regShort`. A flight without a regiment of
  its own gets the first.
- Aircraft (32,431, 298 wide) lists what the builder offers that flight (flight 0: only types
  with a cockpit); a new type takes its first loadout and default skins. Beside it (340,431, 60
  wide) the aircraft of the flight shown, 1…planes: Skin and Number On belong to that aircraft.
- Loadout and fuel belong to the flight.
- The convergence and delay fields show only for the player's own aircraft (flight 0 at the
  position in flight); its skin and number also become the pilot's choice for the type.
In the mission each aircraft's skin is written as `skin<k>`, and AI aircraft wear it: OpenIL2 keeps
one model per class, regiment and skin.

## What it changes
- **Loadout and fuel** belong to the mission: the player's wing section gets `weapons <name>`
  and `Fuel <10…100>`. They can be changed unless `[MAIN] WEAPONSCONSTANT 1`; in a career only
  the flight leader (`playerNum 0`) may change them. The fuel list offers 10 to 100 in steps of
  10; a mission's value shows as the step it falls in (≤10 → 10, 11–20 → 20, …). OpenIL2 writes
  the changed mission to `armed.mis` in the user data directory and flies that; the career and
  debriefing still refer to the original mission.
- **The pilot's settings** (`UserCfg`, saved with the pilot): convergence of machine guns,
  cannons and rockets (100–1000 m, default 500), rocket lifetime (1–60 s, default 10), bomb
  delay (0–10 s on the screen, default 0), and number on (default on). OpenIL2 keeps them in
  `arming.ini` of the user data directory (`[cover] mashinegun cannon rocket rocketdelay
  bombdelay`, `[net] numberOn`) and passes them to the flight as `--arming
  mg,cannon,rocket,rocketdelay,bombdelay,numberon`. A value typed out of range is clamped.

## Layout (1024×768 units, dialog at 0,32 1024×736)
- Preview box at 32,32 564×367 (the original shows the aircraft in 3D with its loadout and lets
  the stick turn it; OpenIL2 lists what the loadout carries instead).
- Right column, labels centred over 344 wide fields of 364 at x 628: Country (label 12, field
  44), Regiment (76/108, its `i18n/regShort` name), Skin (140/172), Pilot (204/236). Number On label right-aligned in
  628…871 at 291, its switch (`GUISwitchBox3`) centred at 916,311.
- Aircraft label at 32,399 over the aircraft field (32,431, 368 wide); Weapon Loadout label at
  410,399 over the loadout list (410,431, 582 wide).
- "Weapon Convergence" centred in 42…618 at 484. Fields 80 wide with the label right-aligned in
  the 160 to their left and the unit after: machine guns 186,537 (m), cannons 495,537 (m),
  rockets 186,590 (m), rocket delay 495,590 (s), bomb delay 822,537 (s). Fuel: label right
  aligned in 607…819 at 590, list at 822,590.
- Separator at 32,640 962 wide; Back lamp at 56,680 with the label "Apply" at 96,656.
- Skin (`fillSkins`, `UserCfg.getSkin`): "Default" and the `.bmp` files of the install's
  `PaintSchemes/Skins/<aircraft>/` (the folder is the aircraft's `air.ini` key, any letter case, with
  `\`, `/` and `?` read as `_`) that are 512 or 1024 pixels square, by name. The choice is kept per
  pilot and aircraft type (OpenIL2: `skins.ini` in the pilot's folder, `key=file`); the field is dim
  when the type has no skins. In flight the player's aircraft (and the parts of it its cockpit shows)
  takes the skin's colours in place of the default `skin1o.tga`, `skin1p.tga` and `skin1q.tga`, keeping
  the default's alpha, its shine (`BMPLoader.bmp24PalTo4TGA4`); markings are drawn over it as usual.
- Pilot (label 204, list 236): "Default" and the faces, the uncompressed 8-bit palette 256×256
  `.bmp` files of the install's `PaintSchemes/Pilots` (names of at most 122 characters), by
  name. One face for every aircraft (`UserCfg.netPilot`). In flight the player's aircraft's
  `Pilot1` material shows it: the material as it is, its first layer's texture replaced by the
  picture's colours (`prepareMeshPilot`, `BMP8PalToTGA3`).
- Noseart (label 329, list 359, both 364 wide; shown only for aircraft whose class sets
  `noseart 1` and whose regiment's country is the US): "None" and the 8-bit palette 256×512
  pictures of `PaintSchemes/Noseart`. The choice is per aircraft type (`UserCfg.getNoseart`). In
  flight the top half of the picture replaces the first layer's texture of `Overlay9`, the
  bottom half that of `OverlayA` (`prepareMeshNoseart`, `BMP8PalTo2TGA4`); pixels of the palette
  index found at the first column of the second row from the bottom are see-through, all others
  opaque.
- OpenIL2 keeps both in `looks.ini` of the pilot's folder (`pilot=<file>`,
  `noseart.<air.ini key>=<file>`). In the Quick Mission Builder (state 4) only the player's own
  aircraft has them (the original also keeps a face and nose art per builder aircraft, not
  ported).

## In the flight
- Convergence (`setConvDistance`, player only): see weapons.md "Convergence". Rocket
  convergence is not applied yet (rockets leave along the aircraft axis).
- Rockets of the player burst after the rocket lifetime instead of the rocket's own.
- Bombs of the player with a delay lie where they struck and explode after it (torpedoes and
  guided bombs excepted).
- Number off: the per-plane numbers of the paint scheme are left off the player's aircraft.
