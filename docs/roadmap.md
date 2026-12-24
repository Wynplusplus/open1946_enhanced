# Roadmap

## M1: archives and asset viewer (done, see README)
Open items carried forward:

- Name recovery for the remaining ~17% of entries: mostly whole model folders under `3do/`
  (about 1,300 aircraft and cockpit folders) that no named file or class refers to. Their
  materials and textures are found once the folder is known.


## M2: world (done)
Done: land-type texturing, water, sky gradient and fog, map objects (`*.static` houses, tree lines, plates),
mission start positions.
Done since: forest canopy, roads and rails, bridges, mission `[NStationary]` and `[Buildings]` objects.
Also done: sun and sky colours from time, date and latitude; chase and free orbit cameras.
Not shipped: the `[CUBE]` sky textures named in `load.ini` are not in the install.
Moved on: bridge ramps (M4, with damage), smoke/fire effects (M4, with the effects system). Gear animation
is not decoded for some classes (e.g. La-5FN): M3.

## M3: flight (done)
Flight model, engines of every type (piston, jet, rocket, booster, pulse jet, tow), emergency boost, fuel,
wave drag, controls (`controls.md`), engine management, landing gear (`gear.md`), joystick, part animation.
All 404 aircraft fly (`validation.md`). Not modelled yet: mixture and magnetos, negative-g cut-out, water
landings and carrier decks (with M5), structural failure (with damage, M4).

## M4: aircraft depth (done)
Cockpits with every instrument (`cockpit.md`), HUD, weapons and ballistics (`weapons.md`), house and aircraft
damage (`damage.md`), particle effects (`effects.md`), sound (`sound.md`).
Moved on to M5, which brings something to shoot at: bullet and blast hits on aircraft (the per-class
detailed damage bones `xx…` and the generic chunk damage), smoke and fire from damaged engines and wrecks,
bridge ramps.

## M5: simulation (done)
AI flights from missions on the simplified AI flight model: takeoff, waypoint autopilot, formation,
air combat with gunnery, evasion, level bombing, landing (`ai.md`). Also gunners in turret arcs from
the classes' code, bullet and blast hits on aircraft, anti-aircraft guns, and moving ground and naval
columns from `[Chiefs]` (`ground.md`). Menus with single missions and briefings, and a Quick Mission
Builder on the install's templates (`menus.md`).
Interim designs to be replaced by ports of the runtime: air combat and ground-attack maneuvers
(`Maneuver`), formations (`AirGroup`), `ChiefGround` road movement with bridges and collisions,
armed ground units and ships, mission objectives and results.
Carrier operations and water landings came later (`carrier.md`, `gear.md`); the original GUI
screens too (`menus.md`).

## M6: everything else (done)
DeviceLink per the install's `DeviceLink.txt` (`devicelink.md`). Track recording and playback in
OpenIL2's own state format (`formats/track.md`). Mission objectives and results, Pilot Career
through the static campaigns, and dynamic campaigns from OpenIL2's own generator on the DGen data
(`campaign.md`). Multiplayer over OpenIL2's own UDP protocol (`multiplayer.md`).

## M7: multiplayer over the original protocol (done)
Dogfights with the original game's clients and servers (`network/`): OpenIL2 serves
(`--serve`), hosts while flying (`--host` with a dogfight mission) and joins (`--join …
--original`), with born places and parking spots, replicated aircraft and their updates, hits,
system damage, torn-off parts, deaths and kill notices both ways, refly, translated chat and
chat input, and password-protected servers. Checked against the original 4.13.4m client under
Wine and against a server hosted from its menus (`network/original-server.md`).

## M8: mission editor (done)
A mission editor where the original has its Full Mission Builder (`behavior/editor.md`): flights
and their routes with targets, ground and naval columns, static objects, objectives, time,
date, weather and the briefing, on the map's picture. It opens every mission of the install and
writes `.mis` files the way the original builder does (`formats/mission.md`, "Writing
missions"); the original lists, briefs and flies them. Columns follow the map's roads (an
OpenIL2 search, `behavior/editor.md`). Waypoint subtypes with their `TRIGGERS` numbers and
static cameras are edited. Born places with their aircraft
lists, `[RespawnTime]` and front markers are edited. Born places are edited, so dogfights for multiplayer are made
in it.

## Open: fidelity to the original
What works today through OpenIL2's own designs, and would be replaced by ports of the runtime:
- the original network protocol: `records/*.ntrk` tracks play (flight paths, gunfire and
  bombs, damage, smoke and fire, bail-outs, kills, ships and columns on their routes, the
  ground units the recording destroyed) and `*.TRK` batches play their tracks in turn
  (`formats/ntrk.md`). Dogfight and co-op multiplayer over the protocol are done (M7 below,
  `network/coop.md`); columns' moves and deaths are shared (`network/relay.md`, "Columns";
  not yet tried against the original client); small ships' and trains' deaths are shared, and big ships' parts, settling and sinking (`relay.md`, "Big ships"); gunner places work in the host's AI
  aircraft and pilots' aircraft, for original and OpenIL2 clients (`coop.md`, "Gunners"); a client
  follows a server to its next mission on the same connection, and `--serve` cycles missions
  (`original-server.md`, "The next mission");
- AI: `Maneuver` (with the Hs 293, Fritz X and ToKG attacks), `AirGroup`, `ChiefGround`
  formations, bridges and making way, armed vehicles and ships, and the ships' damage model
  are ported;
- campaigns: the mission score (`ScoreRegister`), career ranks and awards (the install's
  `awardsClass`), DGen's front movement from the schedule, and a squadron roster in DGen's file
  format are in (`campaign.md`); DGen's sorties of the pilots who stay behind, its awards and its
  promotions (with transfers) are ported; as are the player flight's killed, missing and wounded and the
  player's hospital stay. DGen's draw over (operation, target) pairs and its date windows
  are in. DGen's choice of operation and target is ported for both the Pacific and Europe
  (`campaign.md`), with approximate roles; DGen's special cases are possible in no shipped
  theater. Bridges, ship groups, the airfields, the statics and the random flights of DGen's
  mission building are in (random flights simplified; the Pacific's own random flights are
  ported with DGen's route finishing, but without seaplane and anti-submarine routes, the decoy
  ship, and with simpler airfield routes). Still OpenIL2's own: the rest of the
  mission building (the flights' routes and times),
  and the campaign's dates. The Pacific theaters read their macro operation files, and naval
  flights fly from carriers;
- the original GUI screens: the main menu, Single Missions, the Quick Mission Builder (with
  the runtime's mission writing), Play Track, Pilot Career (saved careers and new careers) and
  the look, the briefing map, the debriefing and the dynamic campaign screens are in
  (`menus.md`).
