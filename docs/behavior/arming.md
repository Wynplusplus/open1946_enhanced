# Arming

The briefing's Arming lamp (`GUISingleBriefing`, right of Fly, lamp at 768,689) opens
`GUIAirArming`. Single missions use its state 0 and careers (and dynamic campaign sorties) its
state 1; online states (2, 3) and the Quick Mission Builder's (4) are not ported yet.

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
  44), Regiment (76/108), Skin (140/172), Pilot (204/236). Number On label right-aligned in
  628…871 at 291, its switch (`GUISwitchBox3`) centred at 916,311.
- Aircraft label at 32,399 over the aircraft field (32,431, 368 wide); Weapon Loadout label at
  410,399 over the loadout list (410,431, 582 wide).
- "Weapon Convergence" centred in 42…618 at 484. Fields 80 wide with the label right-aligned in
  the 160 to their left and the unit after: machine guns 186,537 (m), cannons 495,537 (m),
  rockets 186,590 (m), rocket delay 495,590 (s), bomb delay 822,537 (s). Fuel: label right
  aligned in 607…819 at 590, list at 822,590.
- Separator at 32,640 962 wide; Back lamp at 56,680 with the label "Apply" at 96,656.
- Skin, Pilot and nose art (custom skins) are not ported: the fields show "Default".

## In the flight
- Convergence (`setConvDistance`, player only): see weapons.md "Convergence". Rocket
  convergence is not applied yet (rockets leave along the aircraft axis).
- Rockets of the player burst after the rocket lifetime instead of the rocket's own.
- Bombs of the player with a delay lie where they struck and explode after it (torpedoes and
  guided bombs excepted).
- Number off: the per-plane numbers of the paint scheme are left off the player's aircraft.
