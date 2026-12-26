# Mission objectives and campaigns

## Objectives (`[Target]`)
One objective per line: `type importance timed minutes share x y radius _ object`.

- **type**: 0 destroy (a flight or column), 1 destroy ground (objects in the radius), 2 destroy
  bridge, 3 inspect (fly over the point), 4 and 5 escort, 6 defend ground, 7 defend bridge.
- **importance**: 0 primary, 1 secondary, 2 secret.
- **timed** (1) with **minutes**: a time limit (up to 720).
- **share**: required percentage × 10, plus 1 for "inspect by landing there" (`501` = 50 %, land).
- **radius**: 2–3000 m, default 1000. **object**: the flight (`r0100`), column (`1_Chief`) or
  bridge named.

OpenIL2 judges them when the flight ends (own rules after the runtime's `T*` target classes):
- destroy: at least the share of the named flight or column destroyed;
- destroy ground: at least the share of the destructible objects standing in the radius at the
  start gone;
- inspect: the player came within the radius after having flown, and stopped on the ground there
  if landing is asked;
- escort: at least the share of the named flight still flying;
- defend ground: no more than the remaining share of the objects in the radius gone;
- destroy bridge: some part of the named bridge (`Bridge<index>`, `static.md`) is down; defend
  bridge: none is (runtime: the bridge "dies" with its first destroyed half segment, `damage.md`).

A mission succeeds when every primary objective is met and the player's aircraft was not
destroyed. `openil2 --result FILE` writes `result success|failure`, `player alive|lost` and one
`objective <type> <importance> <met>` line per objective when the flight ends.

## Static campaigns (Pilot Career)
`Missions/Campaign/<country>/<campaign>/campaign.ini` names the campaign class
(`CampaignBlue`, …), its awards class and, under `[list]`, the missions. Each line is a stage
listing one or more alternatives, of which one is flown. `info.properties` (localized) gives
`Name` and `Description`. Campaign folders without `[list]` are DGen dynamic campaigns.

Careers: one per campaign, keyed like the runtime's `campaigns.ini` by country and campaign
folder in lower case (`ru59gshad`). Each is saved as `$XDG_DATA_HOME/openil2/careers/<key>.ini`
(else under `~/.local/share`) with:
- the campaign, the next stage and the counts of missions flown and won;
- the runtime's campaign record (below), starting at the rank chosen for the new career.

A `career.ini` of earlier versions is moved into the folder (renamed `career.ini.old`). A stage
flies one of its alternatives at random; success moves on to the next stage, failure repeats it.

New careers (`GUICampaignNew`):
- Countries: `ru` and `de`, and every `Missions/Campaign` folder whose lower-case name is a key
  of `i18n/country`, sorted by the shown name.
- Ranks: `rank.properties` 0–6 of the country.
- Campaigns: the country's DGen campaigns, then its static ones.
  - DGen campaigns are `DGen/campaigns<Cc><prefix>.dat`, preferring
    `campaigns<Cc><prefix>_<lang>.dat`, with no `_` in the prefix. Line one is the name, line two
    the description, and the following lines name the campaign's theaters (first word).
    - Starting one opens the dynamic campaign setup (`menus.md`, "Dynamic campaign") with the
    campaign's theaters, on the country's side.
- Starting a static campaign that already has a career begins it anew after a second
  confirmation. The campaign folder's `campaign.ini` may be spelled in any letter case
(`CAMPAIGN.INI`, `Campaign.INI`).

## Score
The runtime counts what the player destroys (`ScoreCounter`) and scores the flight when it ends
(`Scores.compute`).

- **Score database**: the class `ScoreRegister` registers, per object class, a score type
  (0 aircraft, 1 tank, 2 car, 3 artillery, 4 anti-aircraft, 5 bridge, 6 train, 7 ship, 8 parked
  aircraft, 9 radio) and the points for destroying one as an enemy and as a friend. A class
  without its own entry takes its nearest registered superclass's (every aircraft at least
  `Aircraft`'s). OpenIL2 reads the registrations from the install's class at run time.
- **Credit**: an object's death counts for the player when the player destroyed it, or when
  the player damaged it before the one who destroyed it did (a shared kill). An enemy (other army,
  not neutral) adds its enemy points, halved when shared; a friend destroyed by the player
  takes its friend points off. The runtime credits the killer and the "initiator" of the damage;
  OpenIL2 tracks, per aircraft, the last two to damage it (bullets, rockets, bombs, blasts) and,
  per ground unit, the last to damage it (ground kills are never shared). Static map objects
  are not scored yet.
- **Objectives**: each met primary or secondary objective adds 50, each met secret one 100.
- **Mission score** = enemy points + objectives, divided by 10 if the pilot was killed, by 2 if the
  pilot bailed out, less the friend points, rounded.

`--result` adds `score <n>`, `kills <aircraft> <ground units>` (shared aircraft count half) and
`friendly <n>` to the flight report. Then one line per enemy destroyed, in order:
`airkill <branch> <1|0.5>` for aircraft, where the branch is the victim regiment's
(`Regiment.branch`, `-` when unknown), and `groundkill <score type>` for anything else. The
debriefing draws its kill marks from these.

## Score, rank and awards (campaign record)
Each campaign career keeps a total score, the score at the last promotion, the best total score,
a rank 0–6 and the destroyed counts (`Campaign`).

- After a **successful** mission the total becomes the old total plus the mission's score. A
  failed mission changes nothing.
- **Rank**: when the total reaches the score at the last promotion + 1200, the rank rises by one
  per full 1200 points over it, and that score moves up by as many steps. Rank 6 is the highest.
  A new career starts at rank 0 (the runtime lets the player choose 0–6 when starting).
- **Awards**: the campaign's `awardsClass` (in `campaign.ini`) answers, for the best total score,
  how many awards the pilot holds (`count`) and which ones (`index`), and OpenIL2 runs the
  install's class to ask. The rank and award names are in the country folder's `rank.properties`
  and `award.properties` (keys `0`…, localized `rank_<lang>.properties`). The pictures are
  `award<i>.mat` there.

OpenIL2's campaign screen shows the rank, score, destroyed counts and awards. A successful
mission's status line also gives the mission score and a promotion.

## Dynamic campaigns (OpenIL2's own generator on DGen data)
The original generates dynamic campaign missions with the Windows program `DGen.exe` from the
data in `DGen/`. OpenIL2 reads the same data and generates sorties itself.

- `DGen/<Theater>.DB` (ISO-8859-1): first line the map folder, then `[Towns]` (weight, name; the
  positions come from the map's `texts.txt`: `x y … name`), `[Schedule]` (days `yMMDD` with year
  `194y`, and the front's movement), `[OOB]` (squadrons), `[Planes]` (count and class in service),
  `[Aces]`, and `[Operations] <<normal.dat easy.dat hard.dat`.
- Pacific operation files (`ops<Theater>.dat`) have two sections:
  - `[Macros]`: lines of `Name start:end:modes LABEL flights… LABEL flights…`. Several lines
    may share a name. `modes` holds `A` (the player flies land-based, as `Y`) and/or `N` (the
    player flies from a carrier, as `N`). The first label is the US side's, the second Japan's.
  - `[Operations]`: lines of `oName {Name}`.

  DGen chooses the operation, then one of its macro's lines at random among those whose
  window contains the day and whose modes include the player's. OpenIL2 accepts both modes
  and takes the player's flight from whichever of `Y` and `N` the line has.
- European operation files: one operation per line,
  `name date:date LABEL flights… LABEL flights…`, e.g. `oRuRecon 10622:50509 VVS 2Y LW 2F`.
  The first label's flights are red's, the second's blue's. A flight is a count and role letters:
  `Y` the player's flight, `F` fighters, `B` bombers (`dB` dive, `fB` fighter-bombers, `hB`
  heavy, `nB` night), `A` attack aircraft, `T` transports, `R` reconnaissance, `P` paratroopers,
  `x` with bombs. This reading of the letters is OpenIL2's interpretation.
- `DGen/<Theater>Red.mis` and `<Theater>Blue.mis`: each side's ground forces (`[Chiefs]` with
  roads, `[NStationary]`).

A sortie (own design except where marked DGen):
1. The operations: those where the player's side has a `Y` flight and whose `start:end`
   window (if given) contains the day; DGen drops the other lines when it reads the file.
   `oRu…` (and `oUs`, `oGb`) operations are started by red, the rest by blue.
   Choosing the operation (DGen): DGen weighs each place on the map by the number of
   operations possible there. It picks a place by that weight, then one of its operations at
   random. If the previous sortie's operation is among them, it is left out and the place
   weighs one less. Every possible (operation, target) pair is therefore equally likely,
   except that the previous operation does not come twice running unless nothing else is
   possible. OpenIL2 applies this to its own targets from step 2: each operation counts as
   many times as it has targets. The previous operation is kept in `dynamic.ini` (`op`).
      DGen decides what is possible at a place from the player aircraft's roles and the targets
   within 20 km. This is ported for both: see "Pacific operations" and "European
   operations".
2. The target is over the defender's ground for attacks, bombing, reconnaissance, verification,
   free hunts, intercepts and rescues, otherwise over the starter's own ground. The name's ending
   picks it: `AF` the side's airfield (the runway nearest its forces), `Armor`/`Soft`/`Cluster`
   a column (`Armor.` columns for armor) among the five nearest the front, otherwise one of the
      four towns that side holds (see "Front" below) nearest the other side's forces. If it holds
   none with a known position, any town on its side of the two forces' centres is used. The
   target is one of these candidates, as step 1 drew it.
3. Flights take off from their side's airfield; an operation's flight becomes one to six flights
   of up to four aircraft (see "Flight sizes"), the player's in the first. Naval flights
   (`n…`, and the Pacific player's `N`) instead take off from and land on their side's carrier
   if it has one: the first of its ships whose `ships.ini` class has `IsAirport`
   (`TAKEOFF … <chief> 0`). The player's flight
   flies the chosen aircraft; others take aircraft from the theater's `[Planes]` of their side,
   fighters for fighter roles and others otherwise. Bombing roles take the class's first loadout
   with bombs and attack the target (`GATTACK`). The routes follow "Operation routes" below.
   Hour 7–16.
   The date follows the schedule, one day every two sorties (in the Pacific, see "Pacific days").
4. Both sides' ground forces are included. The player's objective: destroy half the target column
   or the objects around the target when attacking, defend them when defending, otherwise fly
   over it.

### Target clusters and paradrop zones
DGen groups the statics of a theater's `Red`, `Blue` and `Topo` files into clusters. It goes
through the statics in file order, and each one may start a cluster:
- **Distance:** it must be at least 3 km from every airfield and 2 km from every cluster
  already made.
- **Size:** at least 10 statics of its side must stand within 1 km. The count includes the
  starting static twice, as DGen counts it once on its own and once in the search.

The cluster's type depends on what those statics include, checked in this order:
1. **port:** any ship;
2. **rail station:** any wagon;
3. **HQ:** any radio;
4. **artillery:** at least four guns;
5. **depot:** at least five `vehicles.stationary.Stationary` objects;
6. **troops:** otherwise.

A gun is a `vehicles.artillery.Artillery` class that is not anti-aircraft (`Zenit` or `Flak`
in its name) and not a tank. OpenIL2 takes a class whose `technics.ini` section has
`PanzerType Tank` as a tank. DGen keeps a list of tank classes instead. On the Normandy map
DGen also has a convoy type for a few fixed places; OpenIL2 does not make these. At most 400
clusters are made.

A paradrop zone is a `Campfire` static with no other kind of static within 5 km and no zone
within 2 km. It belongs to the side whose front marker is nearest. Zones are both the
paradrop sites and the places where downed pilots wait for rescue.

The Pacific rules count these too. Stations, ports, depots, HQs, batteries and troops are
cluster types.

### European operations
In the European theaters (operations `oRu…` and `oDe…`) DGen first chooses a place, then an
operation there.

**The place.**
1. Distances are measured from the player's home airfield. The preferred distance D is 60 km
   ("Any", 60 001 m), or `MissionDistance` (below).
2. DGen takes the places nearer than D and farther than D − V, where V is D for "Any" (so no
   lower limit) and 0.3 D otherwise. While there are fewer than 7, it widens the outer limit by
   1 km at a time, up to D + V.
3. If there are still none, it starts again from D, without the lower limit, and widens up to
   400 km. This time it stops at 7 places, or as soon as there is one and the distance passes
   2 D.
4. A place counts when one of these holds:
   - the aircraft has role bit 2 and a draw allows any place (two times in three);
   - the enemy holds the place, and either the aircraft has role bit 2 or the holder has
     targets within 20 km. Targets here are clusters, trains, other columns and airfields.
5. DGen picks one of the places at random.

**The operation.** DGen draws one of 34 slots at random, or 35 when red holds the place, and
draws again until one fits. Each slot has an acting side and the other side:
- **Acting side:** the Russians when the place is not red, the Germans when it is.
- **Other side:** the one defending.

The player flies the slot's operation for their own side: `o{Ru|De}{action}`. A slot fits
when:
- that side has a part in it;
- the aircraft has the role bit;
- the operation is in the theater's operation list;
- the needed target, if any, belongs to the place's holder and is near enough.

The target is one of those found, at random. Slots without a target use the place itself.

| Need (holder's, within 20 km) | Acting side (bit) | Other side (bit) |
|---|---|---|
| column | AttackSoft (4) | DefendSoft (2) |
| train | AttackSoft (4) | DefendSoft (2) |
| column | BombSoft (2) | PatrolSoft (2) |
| train | BombSoft (2) | PatrolSoft (2) |
| — | BombTown (2) | PatrolTown (2) |
| armour column | AttackArmor (8) | — |
| armour column | BombArmor (2) | PatrolArmor (2) |
| airfield | AttackAF (4) | DefendAF (2) |
| airfield | BombAF (2) | PatrolAF (2) |
| bridge | BombBridge (2) | PatrolBridge (2) |
| bridge | AttackBridge (16) | — |
| — | FreeHunt (2) | Patrol (2) |
| — | ReconEscort (2) | ReconIntercept (2) |
| ships | AttackShips (16) | — |
| ships | BombShips (2) | PatrolShips (2) |
| paradrop zone | ParadropEscort (2) | ParadropIntercept (2) |
| each cluster type: artillery, rail, depot, port, HQ, troops | AttackCluster (4; troops 8) | DefendCluster (2) |
| the same | BombCluster (2) | PatrolCluster (2) |
| HQ within 10 km | Recon (1) | — |
| artillery within 10 km | Recon (1) | — |
| depot within 10 km | Recon (1) | — |
| paradrop zone within 10 km | Rescue (1) | Verify (1) |
| airfield | ReconAF (1) | — |

When the Germans act there is one more slot, TranIntercept (2) at an airfield, for them only.
When the Russians act, one slot is empty. The paradrop slot is the 16th or the 17th.

Because DGen draws again until a slot fits, every fitting slot is equally likely. OpenIL2
draws once among the fitting slots.

Bridges are the map's bridges (`formats/static.md`, "Bridges"), each at its middle and held
by the side holding the nearest town. A bridge operation's objective is to destroy (type 2) or
defend (type 7) that bridge, named `Bridge<index>`; the flights' attack waypoint names no
target. DGen's recon, rescue and verify slots also need a value above
3 that is not decoded. DGen has special cases before the draw:
- scramble (`oRuScram`, `oDeScram`) at the player's airfield: in one of 25 sorties for an
  aircraft with role bit 1, and always on the first day for the red side (22 June 1941) or on
  25 June 1941 for blue under a condition not decoded. In the Berlin theater a blue aircraft
  with a role bit not decoded (32) always scrambles, without the list check below; no role
  table in v4.13.4 gives that bit, so it does not happen either;
- balloons (`oRuBalloon`, `oDeBalloon`): in one of 25 sorties, a random observation balloon of
  the theater within 100 km of the player's airfield, with role bit 2;
- Lake Ladoga (`oRuLadoga`, `oDeLadoga`, and `oRuIceRoad`, `oDeIceRoad` in winter) in one
  theater, with forces from `LadogaSummer.mis` or `LadogaWinter.mis`, in one of 25 sorties;
- D-Day, with forces from `DDay.mis`, `DDayLow.mis` or `DDayHigh.mis`, on two dates in one
  theater.

Otherwise each needs its operation in the theater's list, as every operation does. No shipped theater
lists any of these operations, and the D-Day files are not shipped, so they never happen in
v4.13.4; OpenIL2 leaves them out.

When the draw finds nothing, OpenIL2 falls back to its own target lists.

Role bits come from the aircraft's roles in `EuroPlanes.txt` and `PacificPlanes.txt`:

| Roles in the file | Bits |
|---|---|
| fighters | 1, 2 |
| reconnaissance | 1 |
| fighter-bombers | 1, 2, 4 |
| `aSoft` | 4 |
| `FAttack`, `aTank` | 4, 8 |
| `Attack` | 4, 8, 16 |
| bombers, `aShip`, `aHeavy` | 16 |

These approximate DGen's own classes, which give a fighter 1 and 2, a light attack aircraft 1,
2 and 4, a tank buster 4 and 8, a ground attacker 4, 8 and 16, and a fighter-bomber
(`JABO`) 1, 4, 8 and 16.

### Flight sizes
**Verified** from DGen. DGen splits an operation flight's count into flights of up to four, by
the `AirIntensity` option (Low, Medium, High; Medium by default):
- Up to 12 aircraft, at Medium: 1–4 one flight, 5 → 3 + 2, 6 → 3 + 3, 7 → 4 + 3, 8 → 4 + 4,
  9 → 3 + 3 + 3, 12 → 4 + 4 + 4. DGen leaves 10 and 11 unset; OpenIL2 splits them as 9.
- At Low, 4 → 2, 6 → 4, and 8, 9 and 12 split as 6. At High, 2 and 3 → 4, 4 → 4 + 4,
  6 → 3 + 3 + 3. Other counts as at Medium.
- For some aircraft kinds DGen splits 6 as 4 + 2 instead of 3 + 3 (blue's, or from 1942); the
  kinds are not decoded and OpenIL2 always uses 3 + 3.
- More than 12: at Low half (26 → 13), at High 26 → 39. Then 13 or fewer as above, except
  12 and 13 → three of 4; 14–15 → five of 3; 16 → four of 4; 17–19 → six of 3;
  20 → 2, 4, 4, 2, 4, 4; 21–22 → five of 4; more → six of 4.

The flights of one operation flight share its aircraft, loadout and route. OpenIL2 names a
side's flights in order (`r0100`, `r0101`, …, at most 16 per side).

### Map, time and weather
A theater's `.DB` starts with `map` or `map:files`. `map` is the map folder; `files` is the
prefix of the forces files (`<files>Red.mis`, `<files>Blue.mis`, `<files>Topo.mis`) and
defaults to the theater's name (`Finland41` uses `Leningrad:Leningrad41`).

DGen picks the map's season by the sortie's month. Moscow uses `sload.ini` from March to October
and `load.ini` otherwise; Balaton uses `load.ini` from March to October and `load_w.ini`
otherwise. Other maps of shipped theaters use `load.ini`. Only the two winter maps count as
winter below.

The time (hours) is `5 + w + a + q`, with `w` 2 in winter and 0 otherwise, `a` a whole
number from 0 below `2·(6 − w)`, and `q` a quarter hour from 0 to 0.75. So summer sorties start
between 5:00 and 16:45, winter ones between 7:00 and 14:45. A night sortie starts at `a + q`
with `a` from 0 to 4. Sorties are at night for the player's aircraft classes `TB_3`, and
`HE_111` from 1943 on, or half the time before, and `JU_87D5` on the Ardennes and Normandy maps.
In the Pacific day mode the day's last sortie is at night for a player in `G4M1_11`; that sortie
keeps the night time (not the day mode's), and the player's flight has at most three aircraft.
At night the random flights' kinds 2 to 6 add no flight.

The cloud type (0 clear to 6 thunderstorm) is drawn from a table of 40 for the map:

| Map | 0 | 1 | 2 | 3 | 4 | 5 | 6 |
|---|---|---|---|---|---|---|---|
| any other, summer | 12 | 15 | 8 | 2 | 1 | 1 | 1 |
| any other, winter | 12 | 15 | 8 | 2 | 1 | 2 | 0 |
| Crimea, Kuban | 12 | 16 | 8 | 1 | 1 | 1 | 1 |
| Kurland | 6 | 7 | 6 | 12 | 5 | 3 | 1 |
| Moscow, Berlin, Smolensk, winter | 12 | 14 | 8 | 2 | 2 | 2 | 0 |
| Moscow, Berlin, Smolensk, summer | 12 | 14 | 8 | 2 | 2 | 1 | 1 |

The cloud height is 500 to 1500 m in steps of 100. On Hawaii the sky is clear, with the cloud
height at 1500 m. With the `NoBadWeather` option (below) cloud types above 3 become 3.

### Pacific days
DGen has a day mode for the Pacific: theaters whose name contains `Hawaii`, `Wake`,
`Singapore`, `CoralSea`, `Midway`, `NewGuinea`, `Guadal`, `SantaCruz`, `Tarawa`, `Palau`,
`Marianas`, `Iwo`, `Chichi`, `Okinawa` or `Japan1`. A `[Schedule]` line there has a third number,
the sorties flown on that date (`20807 155 3`; missing or below 1 counts as 1). The campaign
stays on a date for that many sorties, then moves to the next date.

DGen first draws the time and weather as above, then replaces them:
- The time (hours) is `7 + ⌊10·f / n⌋ + r + q`, with `n` the date's sorties, `f` the sorties
  already flown on it (0 to `n − 1`), `r` a whole number below `⌊10 / n⌋` (0 when that is 0 or
  1), and `q` a quarter hour from 0 to 0.75. So the day's sorties spread from 7:00 to the
  afternoon.
- Operations `oJpAttackPearlHarbor` and `oJpBombPearlHarbor` start at 5.9 (5:54),
  `oUsScramblePearlHarbor` at 8:00.
- Cloud types above 2 become 2.

### Airfields
The player's side flies from the player's base. The other side flies from its airfield
nearest the target, among those within 300 km. With none there, OpenIL2 uses that side's
airfield nearest its forces. DGen has an option for a side with several airfields: a second
group may fly from another field within 40 km of the first. OpenIL2 does not use it.

### Columns in the mission
DGen does not write all the theater's columns into the mission, only:
- the operation's target column, and the columns the flights refer to (the carriers they fly
  from);
- the columns of the target's side whose route ends within 2.5 km of the target;
- columns whose name has `_ChiefS`;
- columns whose route ends within 2.5 km of their side's airfield in the sortie;
- columns with the 15 km mark: unless `GroundIntensity` is Low, the columns whose route ends
  within 15 km of the player's route from base to target. At High all of them are marked;
  otherwise only the other side's, at most five, in the order of the forces files.

- in the Pacific, a carrier's escort: when a flight takes off from or lands on a carrier, the
  columns of the carrier's side whose route starts within 15 km of the carrier's start.

The last three kinds are kept only while the mission has fewer than six columns (the columns
kept so far of both sides, red first, in the order of the forces files).

DGen checks both of each side's airfields there; OpenIL2 the one the side flies from. With
`GroundIntensity` High there is no limit of six.

DGen finds the escorts through its carrier groups: a ship column not within 5 km of an earlier
group's lead ship leads a group of the ship columns of its side starting within 15 km of it.
Only groups of three or more count; those with a carrier (classes `IJNAkagiCV`,
`IJNShokakuCV`, `IJNZuikakuCV`, `IJNCVGeneric`, `HMSIllustriousCV`, `USSLexingtonCV2`,
`USSEssexCV9`, `USSIntrepidCV11`, `USSSaratogaCV3`, `USSCVGeneric`, `USSCasablancaCVE55`,
`USSKitkunBayCVE71`, `USSShamrockBayCVE84`) and at most four landing craft (`LVT_2WAT`,
`LCVP`, `DUKW_WAT`, `DaihatsuLC`) are carrier groups. DGen draws one carrier group per side and
marks the escorts when a flight's route point lies on one of its first two carriers. OpenIL2
uses the carriers the flights fly from instead of a drawn group.

### Statics in the mission
DGen does not put all of a theater's statics into the mission. The light anti-aircraft guns
`Artillery$Flak30_20mm` and `Artillery$Zenit25mm_1940` are left out. Of the others, only
those within 15 km of the player's route from base to target are kept. The enemy's heavy
anti-aircraft guns (`Flak18_88mm`, `Zenit85mm_1939`, `Wirbelwind`) count against a limit.
This is the `MaxFLAK` option (DGen options below), 10 by default; once it is reached, the
rest are left out too.

The airfield highlight: unless `NoAirfieldHighlight` is set, DGen keeps the light guns that
stand within 2.5 km of an airfield held by their own side, wherever the route runs. DGen keeps
each airfield's side itself. OpenIL2 gives an airfield to the side whose forces are nearer,
as it does for the bases.

This is at DGen's `GroundIntensity` Medium (the default) and High. At Low, and with
`NoActiveFrontline`, DGen does not read the sides' `[NStationary]` at all, so the mission has
none of these statics (OpenIL2 does the same; its target clusters still come from them). At
High, DGen adds back some of the light guns near the front; OpenIL2 keeps the Medium rule there.
For the columns see "Columns in the mission".

### Random flights
After the operation's flights, DGen adds `RandomFlights` background flights (DGen options
below), 2 by default.
For each one it draws one of 11 kinds at random. A kind marked "first" is only possible for
the first random flight; otherwise that flight is not added.

Each side has the airfield it flies from in this sortie (see Airfields) and a second one, its
other airfield nearest the first. A flight takes off and flies the airfield route of "Operation
routes": a point 9 km out along its runway past the field (400 m further for every flight
before it, the operation's included, that took off from an airfield), the turns towards the
destination, then the destination (attacked by flights with bombs), the approach point 3 km
behind the home runway's start and landing at home. A transfer instead lands at its
destination (approach point behind that runway's start, then landing). An escort flies 500 m
above the flight it escorts.

Kinds 0 and 5 are DGen's sweep over the player's airfield: two enemy fighters start in the air
11 to 16 km past the player's airfield along its runway (a random whole number of metres),
fly over it and home to land at their own airfield, at 500 to 2500 m in 500 m steps.

| Draw | Side | Aircraft (DGen roles) | Destination |
|---|---|---|---|
| 0, 5 (first) | enemy | fighters, two | over the player's airfield (air start, see above) |
| 1 | player's | transport (transfer) | lands at its second field |
| 2 | enemy | reconnaissance | over the player's airfield |
| 3 | player's | reconnaissance | over the enemy's airfield |
| 4 | player's | staff plane, alone | lands at its second field |
| 6 (first, the player's side has fewer aircraft) | enemy | fighters | halfway between the two airfields |
| 7 | player's | attack or bombers, with fighter escort | attack on the enemy's airfield |
| 8 | enemy | light and dive bombers, with fighter escort | attack on the player's airfield |
| 9, 10 | player's | attack or bombers | attack on the enemy's airfield |

The classes are drawn among the side's aircraft in the theater with one of the roles in
`EuroPlanes.txt` or `PacificPlanes.txt`; if there is none, the flight is not added. A flight
has 2 to 4 aircraft (the staff plane 1), at 1000 to 3000 m in 500 m steps; an escort flies
500 m higher.

Before the 11 kinds, for the first random flight only:
- **Meeting the player:** when the player's side has more aircraft in the mission than the
  enemy, half the time: the first enemy airfield found within 10 km of the player's way from
  its airfield to the target sends 2 or 4 fighters (a class of the enemy's fighters). They take
  off, fly to the point halfway between the player's airfield and theirs, and land back home.
  Their `StartTime` is the distance from the player's airfield to theirs in whole km × 60 ÷
  the class's speed (km/h), in whole minutes. With no such airfield the draw goes on as below.
- In one of five sorties DGen also tries a kind of its own on two particular theaters; it is
  not ported.

At night (see "Map, time and weather") kinds 2 to 6 add no flight. Kind 0 also needs a flag of
DGen's that is not decoded; OpenIL2 allows it always. DGen's legs here go around turns of at
most 120° per 4 or 5 km step and loiter rules OpenIL2 does not have; it flies them straight.

### Pacific random flights
In a Pacific theater (one with Pacific operations) the random flights above are replaced. On
maps whose name starts with `Hawaii` DGen uses a third generator ("Hawaii random flight"
below).

DGen adds flights until the mission has 6, 9 or 12 wings in all (`AirIntensity` Low, Medium,
High), with at most 20 tries. Each try:

- **Side:** the side with fewer aircraft in the mission so far; on a tie, blue.
- **Destination:** a random static object of the other side that the mission includes
  (Statics in the mission), but for smoke, campfires and sirens. When the other side has none,
  DGen adds a **decoy ship** of that side: the decoy points are the theater's `Topo.mis`
  `[NStationary]` entries whose class has `Ship`; among those within 40 km of the operation's
  target one is drawn at random, and the ship stands up to 10 km (a random whole number of
  metres) from it in a random direction, with a random heading (−180° to 179°). Red's is a
  tramp, tanker or destroyer (`ships.Ship$Tramp`, `$Tanker`, `$Destroyer_USSR_Type7_44`), blue's
  a tramp, tanker or motor boat (`$MBoat`), each a time in three. With no decoy point that
  near, the destination is the target, and kinds that need a destination (marked "dest" below)
  are not possible. OpenIL2 adds the decoy before the random flights, for each side without
  statics.
- **Aircraft:** a flight reuses a class the operation's own flights of that side use: the
  land-based fighter, land-based bomber, carrier fighter or carrier bomber (the last flight of
  each kind wins). A kind whose class the side has none of is not possible.
- **Carrier:** the side's first carrier, but its second when the side is the player's.
- **Start:** `StartTime` 5 to 12 minutes, at random.

The kind is drawn from 0 to 7. When it is not possible, the next one in the chain is tried:

| Kind | Name | Needs | Aircraft | Else |
|---|---|---|---|---|
| 0 | Hydro | a seaplane class and the theater's seaplane routes | 1 | 1 |
| 1 | CV fighter | carrier, carrier fighter | 2 | 3 without a carrier, else 2 |
| 2 | CV bomber | carrier, carrier bomber, dest | 3 | 3 |
| 3 | AF fighter | airfield, land fighter | 2 | 4 without a fighter; without an airfield the a/s bomber |
| 4 | AF bomber | airfield, land bomber, dest | 3 | the a/s bomber |
| a/s | a/s bomber | the theater's anti-submarine patrol routes, land bomber | 3 | 5 |
| 5 | CV bomber (re) | carrier, carrier bomber | 2 | 7 without a carrier, else 6 |
| 6 | CV interceptor | carrier, carrier fighter | 2 | 7 |
| 7 | AF interceptor | airfield, land fighter | 1 | none |

The airfield is the side's airfield in this sortie.

**Route marks.** The forces files (`<files>Red.mis`, `<files>Blue.mis`) hold wings that only
mark routes. Of each such wing DGen reads the first two waypoints: a take-off followed by a
landing less than 10 km away is a seaplane route; any other pair (a take-off without such a
landing excepted) is an anti-submarine patrol line. A mark belongs to the side that holds the
nearest front point; OpenIL2 takes the nearest town and its holder on the sortie's date.

**The seaplane class** is the class of the operation's seaplane recon flight (`Hr`) of that
side; without one, Hydro is not possible. OpenIL2 gives an `Hr` flight a class with the DGen
role `HyRecon` or `Hydroplane` when the side has one.

- **Hydro:** one seaplane and a seaplane route of the side drawn at random. The direction is
  from the operation's target P towards the route's landing point, turned by a random angle
  (−180° to 179°). The flight starts in the air 40 km plus 1 km for every Hydro flight before it
  from P in that direction, flies over P (the route's special point), on to the route's take-off
  point, and lands at its landing point. Height: the class's height plus 300 m for every Hydro
  flight before it.
- **a/s bomber:** three aircraft of the land bomber class and a patrol line of the side drawn at
  random, from its first point X to its second Y. The flight starts in the air at X, flies a
  point 10 km short of the destination D on the way from X (halfway when X is less than 15 km
  from D), attacks D, flies to Y and on 100 km beyond Y away from D. DGen bends the leg from D
  to Y around threats in 5 km steps; OpenIL2 flies it straight.

Routes (distances in metres; "dir" a unit vector):

- **CV fighter and CV bomber:** takeoff from the carrier deck. When the destination is more
  than 15 km away, three points follow: the first 5 km from the carrier in the direction of
  the carrier's later position L, turned 120°, each next one 5 km further, turned another 120°.
  A bomber then has a point 10 km short of the destination. Then the destination (the bomber
  attacks it), the midpoint of the destination and L, and landing on the carrier at L. L is
  a later point of the carrier's route (OpenIL2 takes its second point).
- **CV bomber (re) and CV interceptor:** air start. The direction is from the destination D
  towards L, turned 200°. The flight starts 22 km (re) or 20 km (interceptor) from D in that
  direction, then flies a point 10 km from D, then D, and lands at L. The interceptor's D is
  the midpoint of the destination and the player's start. Height: the class's height, plus
  300 m for the re flight (25 m when that height is 300 m or less).
- **AF fighter and AF bomber:** from the airfield to the destination and back. DGen's path
  here bends around threats and turns at most 120° per 4 km step from the runway heading;
  OpenIL2 flies a point 9 km out (400 m further for each such flight before), the destination
  (the bomber attacks it), and lands at the airfield.
- **AF interceptor:** P is the point two thirds of the way from the player's start to the
  destination. The direction from P towards the airfield, turned by a random angle (-180° to
  179°). Air start that far from P: the distance from P to the destination, but 15 to 20 km
  when that is less than 15 km. Then a point 10 km from P, then P, and landing at the airfield.
  Height 1500 to 3500 m in 500 m steps.

Every route is then finished the same way:

1. **Height**, when not given: the class's cruise height H from `PacificPlanes.txt` (the
   columns are side, country, role, class, speed, height, attack height, loadout, flag). H up
   to 1000: H. Up to 2000: 1000 m plus 0 to `trunc(H / 1000)` steps of 500 m. Above: H / 2
   plus 0 to `trunc(H / 1000)` steps of 500 m.
2. A point at the same place as the one before it is dropped.
3. **Long legs:** a leg over 10 km gets `trunc(length / 10 km)` points spread evenly along it.
   Only the new points among the first three of the route, the last three, or within two of
   the destination are kept.
4. **Speeds and heights:** every point has the class's speed and the height, the destination
   included. An air start begins at (height - 1000) / 2 + 1000 when the height is over
   1000 m, else at the height, at least 300 m. The last point lands.
5. **Climb and descent:** going forward, a climb steeper than 8 % is limited to
   `floor(length × 0.08 / 100) × 100` m above the point before. Going backward from the end, a
   descent steeper than 20 % is limited the same way with 0.2. A point below 25 m is raised to
   100 m.

### Hawaii random flight
On maps whose name starts with `Hawaii` DGen adds one random flight: four US heavy bombers
arriving at red's airfield. The class is drawn among the theater's `[Planes]` by their number,
from those with a `PacificPlanes.txt` line of side `Allies`, country `USA` and role `HBomber`
(on the shipped Hawaii theater, B-17D and B-17E); with none, or no red airfield, there is no
flight. The route has three points:
1. an air start at the class's height and speed, 30 km out from the approach point, in the
   direction from the approach point away from the field turned by 0 to 9° (whole degrees);
2. the approach point, at 100 m and the class's speed;
3. landing at the airfield.

DGen takes the approach and landing points from its airfield data. OpenIL2 lands at red's
airfield (its take-off spot) and puts the approach point 3 km before it along the runway.

### Operation routes
The side whose target it is not goes to it (the starter in attack operations, the other side
when the starter defends its own ground); its flights with bombs attack it. The other side
defends. Every route is finished as the Pacific random flights' are (heights from the class's
cruise height, long legs split, speeds, climb and descent limits), with the class's
`*Planes.txt` speed and height.

- **Going, from the airfield** (DGen's airfield bomber route): take-off, a point 9 km out along
  the runway's heading past the field (400 m further for each flight of the side before it
  from the airfield), the target (attacked with bombs), an approach point 3 km behind the
  runway's start, landing.
- **Escorts:** the going side's fighters fly the same way at the height of the side's first
  bombing flight plus 500 m. When, at its speed relative to the bombers', the escort would cover
  the bombers' way to the target before its own, it first flies a meeting point a third of the
  way from the bombers' start to its own (DGen: two thirds of the bombers' start plus a third of
  its own).
- **Going, from a carrier:** the carrier route of "Pacific random flights" (three turning points
  out when the target is over 15 km away, a point 10 km short for bombers, the target, the
  midpoint to the carrier's later position, landing on the carrier there).
- **Defending fighters, from the airfield:** an air start 15 to 20 km from the target in the
  direction from the target to the airfield turned by a random angle (−180° to 179°), a point
  10 km out on that line, the target, the approach and landing at the airfield, at 1500 to
  3500 m in 500 m steps.
- **Defending fighters, from a carrier:** the CV interceptor route (air start 20 km from the
  target, away from the carrier's later position turned 200°, a point 10 km out, the target,
  landing on the carrier).
- Defending flights with bombs fly the going route without attacking.

On the way out, from the point past the field: while the target lies more than 120° off the
heading (at first the runway's), the heading turns 120° towards it (the side that leaves the
smaller angle) and the flight flies 4 km.

The legs to the target and back to the approach point go around threats. The **dangerous
areas** come from the forces files' statics: a static whose class has `Zenit`, `Flak` or
`ships.Ship` marks an area of its side when at least three such statics of its side stand within
1 km of it (itself included) and no area lies within 3 km yet; at most 100 areas. A leg
marches from its start towards its end in 1 km steps until within 7.5 km of the target (10 km
of the approach point on the way back). A step within 5 km of an area of the other side moves
10 km aside, to one side drawn once per leg, when that point is clear; the flight turns there
and marches on, at most twice per leg. When the last such point (or the start) is still over
20 km from the end, a point 10 km short of the end follows.

The way back comes in along the runway: built backwards from the approach point, heading away
from the runway (opposite to its heading), while the target lies more than 120° off, the heading
turns 120° towards it and a point follows 5 km on. The flight goes around threats from the target
to the last of these points (within 10 km), then flies them in reverse to the approach point and
lands. DGen takes the airfield's runway
points from its own airfield data; OpenIL2 uses the map's runway at the airfield (its take-off
spot and heading).
DGen also has routes for flights without a base (a patrol line, as the anti-submarine bomber)
and for seaplanes (as Hydro); OpenIL2 gives every flight a base.

### Linked operations
A theater's `.DB` may have a `[Links]` section. Its lines are
`previous success flag failure flag`: three operation names and two flags (0 or 1). `oNone`
stands for no operation. After a sortie DGen looks for the links of the operation just flown.
If there are any, it draws one at random. The next operation is that link's second column
when the primary target was completed (`Target 0 Complete` in the log), and its fourth column
otherwise. DGen then looks for a place where that operation is possible, starting from a
random place. When it is possible nowhere, or the column is `oNone`, the normal choice is made.

The flags choose how DGen sets up the next sortie. With 0, the player's side flies it at once.
With 1, the side flies it, or under a condition not yet decoded the other side's generator
does. OpenIL2 ignores the flags. It counts the flight as a success, as everywhere else,
when the mission's result is a success.

Only the Pacific theaters in v4.13.4 have links: Coral Sea, Midway, Santa Cruz and Wake.

### Pacific operations
DGen decides which Pacific operations are possible at each place. Names have the form
`o{Us|Jp}{Action}{Target}`: Us is red (1) and Japan blue (2). An operation is possible at a
place when all of these hold:
- **The place's holder fits.** Attack, Bomb, Recon (except of submarines), the paradrop
  operations and the kamikaze escort need a place the enemy holds. Defend, Patrol, Intercept,
  Recon intercept, kamikaze intercept and Scramble need a place the side holds. Rescue,
  submarine operations and Reinforce can use any place.
- **The player's aircraft has the role bit.** Attack needs 4, or 16 against armor, bridges,
  ships, carriers, convoys, amphibious groups and submarines. Bomb, Defend, Patrol, the
  intercepts, the escorts and Reinforce need 2. Recon, Rescue and Scramble need 1.
- **A target of the operation's kind is near.** It must be within 20 km of the place and
  belong to the place's holder. Rescue and submarine operations instead use points of pilots
  in the water within 40 km. The intercepts, Scramble (without a target) and Reinforce need
  no target. `PearlHarbor` operations count as port attacks.

DGen's role bits come from its own aircraft classes. In those, a fighter has 1 and 2, a light
attack aircraft 1, 2 and 4, a ground attacker 4, 8 and 16, and naval types add 64. OpenIL2
derives them from the roles each aircraft has in `DGen/PacificPlanes.txt` and
`EuroPlanes.txt`:

| Roles in the file | Bits |
|---|---|
| fighters | 1 and 2 |
| reconnaissance | 1 |
| attack and fighter-bomber roles | 4 |
| bombers, torpedo and anti-ship roles | 16 |

How OpenIL2 recognises the targets:
- carrier groups, convoys and amphibious groups: DGen's ship groups (below);
- Armor, cars and trains: columns by class;
- airfields: the runways, held by the side whose forces are nearer;
- stations, ports, depots, HQs, batteries and troops: the target clusters of those types;
- paradrop zones: see "Target clusters and paradrop zones";
- points of pilots in the water: the `PilotWater` statics of `<Theater>Topo.mis`.

Bridges count as in Europe. No shipped theater lists an amphibious operation. The places are the theater's towns. DGen's own list of places is not
decoded and may hold more. The target is the nearest one of its kind to the place.

#### Ship groups
DGen groups the ship columns (`Ships.` classes) in file order. A column starts a group when no
group's leader lies within 5 km of it. Its group is every ship column of the same side within
15 km, itself included; with fewer than three it is no group. A group with more than four
landing craft (`LVT_2WAT`, `LCVP`, `DUKW_WAT`, `DaihatsuLC`) is an amphibious group; otherwise
one with a carrier is a carrier group, and any other is a convoy. There are at most 20 groups.
The target is the leader. DGen tells carriers by its own class list; OpenIL2 takes the ships
whose class `IsAirport`. Single ships remain targets of the "ships" kind.

The dynamic campaign setup offers each theater's aircraft of the side, and the sorties flown and won
are counted in `$XDG_DATA_HOME/openil2/dynamic.ini`.

## DGen options
DGen reads its options from the install's `conf.ini`: every line not starting with `;`, in any
section, is searched for each option's name as plain text (so `NoBadWeather=0` turns that one
on). The install's `[DGen]` section has `HistoricalRanks=1` and `CampaignLength=Medium`.
- `CampaignLength`: with `=Long`, `=Medium`, `=Short` or `=VeryShort` in the line (exactly
  so), DGen writes a condensed copy of the theater's `.DB` (`<Theater>Condensed.DB`) whose
  `[Schedule]` keeps every second, third, sixth or tenth date (dates 0, n + 1, 2(n + 1)… for
  n = 1, 2, 5, 9). Each kept date carries the points of the dates since the last one kept, its
  own included, and what is left after the last kept date goes on the theater's last date, so
  the front still moves the whole way in fewer dates. Another value keeps the schedule. DGen's
  Pacific branches (Japanese, US and British navy, and the US, RAF and Dutch pilots of a Pacific
  theater) do not condense; OpenIL2 skips it for theaters whose operations follow the Pacific
  rules.
- `NoBadWeather`: cloud types above 3 become 3.
- `RandomFlights=<n>` and `MaxFLAK=<n>` (read as `sscanf(line, "Key=%ld")`, so only at a line's
  start): the number of random flights, 0 to 5 (a negative number gives 1; 2 by default), and
  the limit on the enemy's heavy anti-aircraft guns, 0 to 100 (10 by default).
- `MaxBomberSkill=<n>` (0 to 3, 3 by default) caps the skill of bomber flights; OpenIL2's flights
  are of skill 1 or 2, so the default changes nothing and the option is not read.
- `AirIntensity=Low|Medium|High`: the flight sizes ("Flight sizes" above). `GroundIntensity`
  at Low leaves the sides' statics out (see "Statics in the mission"); not read by OpenIL2.
- `UseParachutes` (the key anywhere on a line): without it DGen writes `Parachute 0` into the
  blue side's wings in missions dated before 1 July 1942 (date number 20701), so those crews
  cannot bail out (docs/behavior/damage.md, "Bailing out").
- `CampaignDifficulty` and `CampaignAI` (`Easy`, `Normal`, `Hard` on the key's line, `Hard`
  looked for first; the later line wins): DGen's AI part. Easy gives each aircraft of the
  player's side one skill level more and the enemy's one less, hard the reverse, within 0–3.
  DGen reads the mission part (`CampaignDifficulty`, `CampaignMissions`) but nothing uses it.
- `MissionDistance=<km>`: the preferred distance D of European places (above, "The place").
- Read but not used: DGen parses `PromotionRate` (clamped to 0–100), `SlowFire` (0.5–100),
  `OperationVictory`, `OperationDefeat`, `WarVictory` and `WarDefeat`. It writes `SlowFire` and
  `PromotionRate` back when it rewrites its options, but nothing in DGen or the game reads any
  of them, so they change nothing; `CampaignMissions` likewise.
- `NoAirfieldHighlight` (the key anywhere on a line): the light anti-aircraft guns by the
  airfields are left out like the others ("Statics in the mission").
- Not ported: `UseParkedPlanes`. It makes DGen pick a flight's airfield through its
  airfield-with-a-given-entry search, the one it always uses on the Murmansk and Kurland
  maps, instead of its plain nearest-airfield search. OpenIL2's airfield choice is its own
  ("Airfields").
  `GroundIntensity` and `NoActiveFrontline` act on the statics ("Statics in the mission").
- `HistoricalRanks` (the key anywhere on a line, whatever its value): the ranks of replacements
  ("Roster" below).

## Front (dynamic campaigns)
DGen moves the front by the theater's `[Schedule]`. Each line is a date and the day's points
(−2000…2000). The first date's points set the start.

On a date, DGen sums the points of every schedule date up to it. It then walks the towns in their
`[Towns]` order (each line a weight and a name). Each town goes to blue while the points left
cover its weight, and the weight is taken off. The first town they cannot cover, and every town
after it, is red's. The town lists run from the blue side of the theater to the red side, so
positive points push the front toward red and negative points push it back.

DGen's situation report compares the towns' owners with the day before and names a town taken or
lost (`TOWNLIB`, `TOWNLOST`).

OpenIL2 applies the same rule:
- it picks town targets from the towns the target side holds;
- it writes a `[FrontMarker]` section with a marker on every town of known position, with its
  owner's army (`FrontMarker<i> x y army`);
- it adds the towns that changed hands since the previous schedule date to the sortie's summary.

DGen also adds a counter from its saved state to the points (the same for both dates of
the situation report). Its debriefing moves the counter after every sortie, won or lost, one
point toward the side the sortie favoured: the balance from blue's side is the ground kills
by blue less those by red, less blue's crew and aircraft losses, plus red's crew and aircraft
losses; a positive balance adds one, a negative one takes one off. With town weights of about
10, a run of sorties can move a town.

OpenIL2 writes the sides' losses into the flight's result (`sides <aircraft red> <aircraft
blue> <pilots red> <pilots blue> <ground red> <ground blue>`: aircraft lost and pilots killed,
the player's among them, and ground units of the columns destroyed, counted by the side that
lost them) and keeps the counter in `dynamic.ini` (`front <n>`). DGen's own counts come from
its event log; which kinds of crew and ground losses it counts is not decoded.

## Roster (dynamic campaigns)
DGen keeps the player's squadron of 16 pilots in the campaign folder's `squadron.dat`, and the
pilots who left it in `archive.dat`. The game's roster screen reads both files: per pilot, lines
`FIRST NAME:`, `LAST NAME:`, `DATE OF BIRTH:`, `PLACE OF BIRTH:`, `PHOTO:`, `RANK:` (0–6),
`SORTIES:`, `KILLS:` (decimal, shared kills count half), `GROUND:`, `NMEDALS:`, `MEDALS:`
(award indices) and any number of `EVENT:` lines, ended by a line starting with eight dashes. The
player is the first pilot. A block without both names is skipped. The texts are 8-bit.

The names come from the DGen folder's lists:
- people files (`Russians.dat`, `Germans.dat`, `British.dat`, `Americans.dat`, `Japanese.dat`,
  `Finns.dat`, `Hungarians.dat`, `Romanians.dat`, `slovaks.dat`, `French.dat`, `Dutch.dat`,
  `PolesWP.dat`): a weight and `Last,First` per line;
- birthplace files (`USSR.dat`, `Germany.dat`, `England.dat`, `USA.dat`, `Japan.dat`, …):
  weights, then the place.

A theater's country for a side is the first `campaigns<Cc>…dat` listing the theater (first word
of a line) whose country prefix belongs to that side (`Ru`, `GB`, `RA`, `RZ`, `RN`, `US`, `UM`,
`UN`, `Fr`, `DU`, `Pl`: red; the rest blue).

DGen itself decides losses from the flight's event log. Its debrief report lists killed,
wounded and missing pilots (`repKIA`, `repWIA`, `repMIA`), promotions and awards, and sends the
wounded to hospital. For the player's flight OpenIL2 follows it as far as its own report
allows:
- `openil2 --result` writes one line per member of the player's flight:
  `flight <place> <lost> <dead> <bailed> <aircraft kills> <ground kills> <wounded>
  <enemy ground>`, the player's marked `player`. AI aircraft are credited with their own
  kills, without shared kills.
- Enemy ground: the nearest of the mission's `[FrontMarker]`s belongs to the other side, as
  the runtime divides the map between the markers.
- The player flies as roster pilot 0. The flight's other places go to the next pilots in roster
  order.
- Each member gets a sortie and its kills. A pilot whose aircraft was lost without bailing out,
  or who was killed, is killed in action: they move to `archive.dat`, and a new pilot from
    the lists joins (see "Replacements" below for the rank). One who bailed out returns, unless DGen's rules below say otherwise.
- As in DGen, a survivor whose aircraft was lost over enemy ground is missing in action, and
  a wounded pilot goes to hospital. Both leave the squadron for `archive.dat`; the player
  keeps their place and only gets the event. DGen's extra rule, which sends every third
  surviving wingman to hospital by place, is not taken over.
- Each change adds an `EVENT:` line with the sortie's date.

The rest is DGen's (`DGen.exe`):
- Pilots 1–15 who did not fly with the player fly a sortie of their own. Draw `r` from
  500–999; experience = 5 × aircraft kills + 2 × ground kills + sorties.

  | experience | aircraft kill (fighters) | ground kill (others) | killed | missing |
  |---|---|---|---|---|
  | < 3 | r ≥ 981 | r > 800 | r < 510 | 510 ≤ r < 525 |
  | < 10 | r ≥ 951 | r > 750 | r < 505 | 505 ≤ r < 510 |
  | < 31 | r ≥ 901 | always | r < 503 | 503 ≤ r < 505 |
  | more | r ≥ 801 | always | r < 501 | r = 501 |

  A fighter campaign is one where the player flies a fighter. The sortie counts either way, and
  killed or missing pilots leave the squadron.
- When the player goes to hospital, DGen skips that sortie table. Instead the squadron flies
  on without the player for 1–30 missions (drawn). On each mission every pilot 1–15 draws
  `r` from 0–999 and flies when `r` ≥ 500, by the same table. The stay ends early once more
  than two pilots have been lost. OpenIL2 counts each of these missions as a day: the date
  model moves one day per two sorties. DGen instead spreads the missions over the time to a
  date it keeps itself.
- Awards follow, at most one per pilot and flight; `MEDALS:` lists the award numbers in order
  (1, 2, …). A pilot is due as many awards as thresholds passed:
  - Not a fighter campaign: on ground kills / 2 + aircraft kills + sorties, thresholds 5, 10,
    15, 45, 90, 120, 150 and 200.
  - Fighter campaign: on ground kills / 10 + aircraft kills, thresholds 2, 5, 15, 30, 40, 50, 60
    and 75.
  - German fighter pilots: past 15 the count is 3 plus one for each yearly limit exceeded.
    The limits are 30/60/100/150 in 1941, 60/90/150/200 in 1942, 90/120/180/250 in 1943,
    120/150/200/300 in 1944, and 120/150/200/360 otherwise.
  - Polish campaigns give one award at most, once the measure passes 4.
  - The count is capped at 8 on the Soviet and German ladders and at 7 elsewhere.
- Promotions follow, at most one rank each. Merit = ground kills / 3 (whole) + 3 × aircraft
  kills + sorties. A pilot is due one past merit 15, 50, 100, 200, 300 and 400 for ranks 0
  to 5.
- Promotion needs room above, counted over the active pilots per rank. Outside Pacific
  campaigns the room is there when any of these holds:
  - rank < 2;
  - rank < 3 and fewer than 4 of rank 3;
  - rank < 4 and fewer than 3 of rank 4;
  - rank < 5 and fewer than 2 of rank 5;
  - rank < 6 and none of rank 6.

  In Pacific campaigns (DGen's flag: the country is Japan, the US Navy or Marines, the Royal
  Navy, the Dutch, India or New Zealand, or the theater is a Pacific one; OpenIL2 takes a
  theater with Pacific operations):
  - rank < 1;
  - rank < 2 and fewer than 4 of rank 2;
  - rank < 3 and none of rank 3;
  - none of ranks 4–6.
- A due pilot without room is transferred out. OpenIL2 never transfers the player, who simply
  stays at the rank.
- Replacements fill the squadron to 16 one at a time, the ranks counted again over all its
  pilots (the player too) before each:
  - Once, when the squadron lacks a senior pilot, a rank-5 commander. With `HistoricalRanks`,
    or in a Pacific campaign, it lacks one with nobody of ranks 3–6. Otherwise
    with nobody of ranks 4–6, or when the player is the only one, at rank 5 of ranks 5–6 or at
    rank 4 of ranks 4–6.
  - Then rank 4 while there are fewer than three leaders: ranks 2–6 with `HistoricalRanks` or
    in a Pacific campaign, ranks 3–6 otherwise.
  - Then rank 0.

  Until one has come back this way, each place first goes to a pilot back from hospital:
  among the first 16 of `archive.dat` whose last event is the hospital stay (DGen's event text
  ends in three spaces, which it looks for), the first of rank 6, else 5, else 4 for the
  commander; of rank 4, else 3 for a leader; under 3 for a pilot. None comes when the squadron
  already has a pilot of that name. The pilot leaves `archive.dat` and rejoins with their
  record. OpenIL2 marks the stay with the event `hospitalized` and the return with
  `returned from hospital`.

OpenIL2 keeps each theater-and-side roster in `$XDG_DATA_HOME/openil2/dgen/<theater>_<red|blue>/`.
The Roster screen lists it, with rank names from the country's `rank.properties`, and the pilots
gone (`archive.dat`).


## Saved damage
**Verified** from the runtime (`Campaign.saveStatics`, `copySavedStatics`, `GUIDGenDeBriefing`,
`GUICampaignStat`). After a completed sortie (the debriefing offers Next: the player neither
dead nor captured, and the objectives met, or 20 minutes flown, or No Instant Success off) of a
campaign or the dynamic campaign, the bridges with a part down and the house blocks with a house down are saved with the map's
name;
a completed campaign clears them, as does starting a new one. The next sortie whose mission
is on the same map gets them as `[AddBridge]` and `[AddHouse]` (`formats/mission.md`, "Saved
damage").

OpenIL2 writes them into the flight's result (`bridge <index> <state>`, `house <block>
<state>`), keeps them in
the pilot's folder as `damage_<campaign>.ini` (`damage_dgen.ini` for the dynamic campaign), and
hands that file to the flight with `--statics`. It saves on the result's success, which is
OpenIL2's form of the same test.
