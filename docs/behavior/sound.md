# Sound

Status: **data layout specified**; the native sound engine (`mg_snd.dll`) is not studied, so the control
curves are interpreted by their names (marked).

## Files
- Samples: `samples/<file>.wav`, in the archives and in the install's loose `samples/` folder.
  - Engine and weapon samples are PCM, mostly mono 16-bit at 22.05 or 44.1 kHz.
  - Speech, the ambient `Sounds` and the radio receiver's samples (`Morse_*`, `Lorenz_*`,
    beacon carriers and static) are MPEG layer 3 inside the WAV (format tag 0x55):
    - mono at 44.1 kHz, the speech at 11 025 Hz (MPEG 2.5);
    - the `fact` chunk's sample count is unreliable, so the decoded stream's length counts.
  - OpenIL2 decodes both.
- Presets: `presets/sounds/<name>.prs` (section-file syntax); `my_presets/sounds/` may override engine presets.
  - `[common]`: `mode`, `type` (`mixer`), `infinite`, EAX settings.
  - `[spl] <dB>`: loudness.
  - `[samples]`: the sample files.
  - `[sample.<file>]`: `infinite` (loop), `env` (listening environments: 0, 2, 8), `controls <names…>`,
    `period`, `usr <variant>`.
  - `[sample.<file>.<control>]`: `minlo minhi maxlo maxhi value pmin pmax` (bounds controls) or
    `gain0 gain1` (`env`).
  - `[emit]` / `[emit.<name>]`: random one-shot emitters (`speed`, `srand`, `vrand`, `prand`, `spl`, `num`,
    `sample<i>`).
- **Controls** (runtime ids): `speed` 64, `angle` 65, `dist` 66, `env` 67, `rpm` 100, `damage` 101,
  `diving` 102, `flatter` 103, `brake` 104, `gear` 105, `start` 106, `load` 107, `motor_ld` 108, `prop_ld`
  109, `door` 110, `relspeed` 111, `motor_stage` 112, `bomb_speed` 200, `bomb_time` 201, `massa` 202.
  Emitters: 500 run, 501 speed.
- **Which preset.**
  - Engine: `motor.<SoundName>`, where `SoundName` comes from the `.emd`. A custom preset named after the
    sub-model or family wins; the default is `db605`. Start/stop: `motor.<StartStopName>.start.begin/end`
    (default `std_p`).
  - Propeller: `propeller.<PropName>`.
  - Guns: the gun's `sound` property (`weapon.mgun_13_800`, …).
  - Bombs: the round's `sound`.

## Playback (OpenIL2 interpretation)
- **Bounds controls.** Gain is 0 below `minlo`, rises to 1 at `minhi`, holds until `maxlo`, and falls to 0
  at `maxhi`. It is multiplied by `value/10`. Pitch goes linearly from `pmin` at `minlo` to `pmax` at
  `maxhi`. The `rpm` control is the engine RPM.
- **What plays.** Looping samples play while their source runs. One-shot presets (explosions) play one
  random sample at `10^((spl − 130)/40)`.
- **Mixing.** Software mixing at 44.1 kHz. Distance attenuates as `1/(1 + d/40)` for the player's aircraft
  and `1/(1 + d/300)` for explosions. Output is ALSA's default device, with `libasound.so.2` loaded at run
  time.

## Music (`CmdMusic`)
Music plays one piece at a time, from the install's `samples/Music` folders. The pieces are
MPEG layer 3 in WAV, like the other samples.

**The player** (`CmdMusic`):
- **Request types:**
  - **A file** (`music FILE <name>`): `<name>.wav` loops.
  - **A folder** (`music PATH`, `music RAND`): its `.wav` files are listed. One file loops.
    Several play in turn, each once, back to the first after the last. No files stops the
    music. With `RAND`, asking again for the folder that is playing changes nothing.
  - Asking again for the piece that is playing changes nothing either.
- **Changing piece:** the old piece fades out by 0.02 each tick (30 ticks a second) while the
  new one starts at full loudness.
- **PLAY and STOP** say whether music is wanted. It is heard only when wanted and allowed:
  - the Play music switch is on;
  - for the folders `music/takeoff`, `music/inflight` and `music/crash`, that play list's
    switch is on too.
- **Loudness:** master/14 × music/14, times the radio's share (`setCurrentVolume`, below).
- **PUSH and POP:** PUSH saves the request (the list, folder or file) on a stack. POP restores
  the last saved one.

**Menu music** (`Main3D.menuMusicPlay`):
- **What plays:** `music FILE music/menu/<country>`, the country mapped by
  `PaintSchemes/regiments.ini` `[branch]` (UN, UM → US; RA, RN → GB; IN → JA). The install
  has a piece for each of 12 countries.
- **When it changes:**
  - **Startup:** the game starts with the last country, Russian at first.
  - **Single missions:** opening the screen or choosing a country plays that country.
  - **New career:** the same.
  - **Quick mission builder:** our side or the enemy's: Soviet or German, or American or
    Japanese when the map's mission templates have no `r0100` flight (the Pacific maps).
    OpenIL2 looks at the map's first template; the original at the one it picks at random.
  - **Starting a campaign:** its country.
- **Around a mission:** starting it does PUSH and STOP; its end does POP and PLAY.
- **Briefing music** (`GUISingleBriefing`, `GUICampaignBriefing`, `GUIDGenBriefing`): when
  the mission has `[MAIN] briefSound <sample> …`, entering the briefing does PUSH, then
  `music LIST` of those samples (in turn, each once, then from the first again), then PLAY.
  Leaving it does POP and PLAY. Its arming and difficulty screens keep the briefing's music.
  The original pops before the mission starts; OpenIL2 pops when the briefing is left after
  the flight. Both end on the same music. No shipped mission has a `briefSound`.

**In flight** (`RealFlightModel.checkAirborneState`, `World.onActorDied`):
- **The airborne state** starts at 0. On the first check, 40 m or more above the ground makes
  it airborne and asks for `RAND music/inflight`; otherwise it is on the ground and asks for
  `RAND music/takeoff`.
- **Taking off:** on the ground, more than 40 m up and faster than 1.15 × `Vmin` makes it
  airborne, asking for the in-flight music.
- **Landing:** airborne, wheels on the ground and slower than 1 m/s puts it back on the ground,
  asking for the take-off music.
- **No take-off or in-flight music with stations:** when the player's side has a radio
  station among its beacons, these requests are not made, and the music starts at
  `setCurrentVolume(0.001)`.
- **Crash:** the player's aircraft dying asks for `RAND music/crash`.
- **The install's folders are empty:** `Crash`, `InFlight` and `TakeOff` hold nothing, so
  there is no music unless the player adds pieces.

**Radio stations** (`AircraftState.startListeningRadioStation`):
- **The folder:** tuning the receiver to a station asks for `Music/Radio/<station>` (spaces
  as `_`), then PLAY. A dated subfolder comes first when one exists: `YYYYMMDD`, `YYYYMMXX`,
  `YYYYXXDD`, then `YYYYXXXX`, by the mission's date. OpenIL2 takes a dated subfolder only
  when it holds files.
- **Loudness:** while the receiver follows the station, its loudness `v` (radio-navigation.md)
  is the music's share. Without a station in reach it is 0.001.
- **Other channels:** tuning to a beacon, a YG beacon, a Lorenz beam, a carrier or channel 0
  also sets 0.001.
- **The install has no station music:** its station folders hold only a `radiostation.txt`
  telling players where to put pieces.

## Radio chatter (`Voice`, `VoiceFX`)
With Misc Settings' Chatter on, the player's flight speaks on the radio: a phrase is a list of words,
each a recording `samples/Speech/<country>/Actor<n>/<word>.wav`, played one after another as one
voice, with the words shown as a message; one phrase at a time, then a pause of 1.5–5 s
(`VoiceFX`). The country folder is the regiment's (`Regiment.speech`: GB, US, JA, FI, HU, RO, PL, SK,
AU, DU, Fr, IT by the regiment's country, else RU for the Allies and DE for the Axis). The actors:
1 is the flight leader's voice; a pilot's own voice is one of 6–9, by its wing's place in the squadron
and its place in the wing (`pilotVoice`: 6 9 8 7 / 7 9 8 6 / 8 9 7 6 / 9 8 7 6, one row per wing).
OpenIL2 says, as the original:
- the flight's acknowledgement of a radio order (`speakCoverMe`, `speakTargetAll`,
  `speakAttackFighters`, `speakAttackBombers`, `speakBreak`, `speakRejoin`, `speakToReturn`): one of
  the order's phrases, by the first living aircraft of the flight. Cover Me, Target All, Attack
  Fighters and Attack Bombers open with its callsign, "This is <n>" (`speakThisIs`: `This_is_One` …
  `This_is_Sixteen` for 4 × the wing's place in the squadron + its place in the wing; none past
  16). Break and Rejoin open with `speakIAm`: the same, except that a wing's leader names its unit by
  the wing's place, the Allies' "Para" when the wing has two aircraft and "Wing" when more, the Axis'
  "Rotte" and "Swarm" (`This_is_Second_Para`, `This_is_First_Swarm`…);
- a flight mate bailing out (`speakBailOut`): "I'm bailing out" or a variant, by its own voice;
- enemies sighted (`speakEnemyDetected`): when the flight is led by the AI, the leader's
  "Attention" + "Fighters"/"Bombers"/"bandits" + the clock position (`n_o_clock`, `_high`/`_low`
  more than 14° up or down) of the nearest enemy aircraft within 3 km, at most every 40 s.
- replies to the player's radio orders and ground control's answers (docs/behavior/controls.md
  "Radio orders"); on the enemy frequency none of these is heard.
- kills (`speakNiceKill`): when an enemy aircraft is shot down by an aircraft of our side, two times
  in three, at most every 5 s per shooter. Either the shooter itself, "This is <n>" + "I got one" or
  "He's going down", or its nearest friend (the voice of the aircraft nearest to it, never the
  player's) naming it, its place word (`First` … `Sixteenth`) + "Good shooting", "Good kill" or
  "Nice shot". The player's own kills are always praised by the friend; an AI shooter with no
  friend to praise it speaks itself, otherwise it is even odds;
- ground units destroyed by an AI aircraft of our side (`speakTargetDestroyed`): "This is <n>" +
  "Target destroyed", "Direct hit, target destroyed" or "Target in fire, direct hit", at most every
  60 s per aircraft;
- out of ammunition (`speakEndOfAmmo`): an AI fighter or attack aircraft attacking the ground stops
  when its first gun has no cannon rounds (over 50 g) left and under 15 kg of weapons remains, or
  under 1 kg in any case; it goes on along its route past the attack waypoint (not past a landing)
  and says "This is <n>" + "I've gone my guns" or "I'm out of ammo", at most every 5 minutes;
- check fire (`speakCheckFire`, from `setAsDanger`): an AI aircraft of our side shot at by a friend
  (another AI aircraft or the player) names the shooter by its place word + "Cease fire, shooting
  at friendly" or "Watch it, you're shooting at one of ours", at most every 15 s;
- clear my tail (`speakDanger` → `speakClearTail`): an AI aircraft of our side that notices an
  enemy fighter shooting at it (`setAsDanger`, after its skill's chance to notice; the player's
  aircraft counts as a fighter) says "This is <n>" + "Damn", "Anybody" or "Somebody" + "get him off
  me" or "Clear my tail", at most every 27 s (and 37 s for the words). When the attacker is new to
  the player's own aircraft and the AI mans its first turret (`actorVoice` 4), the gunner
  (actor 5) says "Maneuver immediately, enemy on our tail", "Break right" or "Break left" instead,
  on the same 27 s clock, while the seat after the last turret's (`astatePilotStates[turrets]`) is
  hurt under 90;
- turning to defend (`Pilot.setPriorities`, docs/behavior/ai.md): an AI aircraft of our side
  that turns to defend against a pressing fighter or attack aircraft asks for the same "clear
  my tail" call (`speakClearTail` directly, on its 37 s clock only). A timid pilot (courage
  0 or 1) bails out instead with a chance of 2 − courage in 30001 on each such pass, leaving
  its flight (docs/behavior/ai.md). An attack aircraft (`TypeStormovik`) without bombs that
  turns to defend, with two or more aircraft after it in its flight and an attacker whose own
  place in its flight is below this flight's size, has the next of its flight take the
  attacker on (that one covers it with the attacker as its target) and itself turns to attack
  (task attack, `ATTACK`, busy); "Check your six" and the helper's answer follow as for the
  leader's call below;
- the player's gunners pick up an enemy with none in sight before (`speakRearGunEA`, docs/
  behavior/ai.md "Gunners"): actor 1 says "Attention", "Fighters" (fighters), "Bombers" (bombers
  and dive bombers) or "bandits", and its clock place (`speakTarget_O_Clock`), at most every 60 s,
  while that seat is hurt under 60 and the AI mans the turret;
- check your six (`COVER`, `COVER_AGRESSIVE` turning on the leader's attacker): the leader's nearest
  friend other than the player names the leader by its place word + "Check" + where the attacker
  is from the leader (`target_O_Clock`: in the leader's axes the hour ((⌊atan2(y, −x)⌋ + 180) mod
  360 + 15) / 30, 0 read as 12, `your_<h>_o_clock`, with `_high`/`_low` when the height difference
  over the distance passes ±0.4), at most every 2 minutes per leader (`speakCheckYour6`); and the
  wingman says "This is <n>" + "I'll be right there" (two times in three) or "I got it, hold on",
  at most every 45 s (`speakHelpFromAir`). The original's player aircraft has a threat of its own
  (its flight model is a pilot's), so its wingmen cover it too; OpenIL2 does not keep one for the
  player yet;
- mayday (`speakMayday`): an AI aircraft of our side giving up (`setReadyToDie`, three times in
  four; the original also calls it, a time in four, when an aircraft can no longer maneuver hard,
  and when a tank catches fire) says a second later "This is <n>" + "I'm hit, I'm hit", "Damn, I'm
  hit" or "Mayday, mayday, I'm going down", at most once a minute per aircraft;
- the AI wing leaders of the player's regiment, flying their route (`Maneuver`), in the squadron's
  first voice (Actor1), at most every 40 s per side: "Attention" + "5 minutes to target" (or
  "Approaching our target, 5 minutes out") between 22 and 30 km from an attack waypoint, the
  current or the next one, and "Attention" + "1 minute to target" (or "…1 minute out") within
  10 km, once each. Once the wing has fought (attacked aircraft or the ground) and flown its route
  for 5 s with no attack waypoint or waypoint with a target left: "Attention" + "Mission
  accomplished" ("Mission accomplished, excellent, just like the movies" when the regiment has lost
  no aircraft) + "Return to base", "Everyone, let's go home" or "We are heading home"; then
  "Vector" + the heading word, which in the original is the wing's track turned through 180°, and
  "Height" + the height word (hundreds of metres in 500 m steps: `01` under 500 m, `05`, `10` …
  `100`), each at most every 20 s; and a bomber leader with a friendly fighter within 50 km thanks
  the escort once: "Fighters" + "Thanks for the support, have a good trip home" when the regiment
  has lost no bombers, "Thanks for the cover, see you back at home base" for one, "Thanks for the
  cover" for more. With attack waypoints still ahead after a fight the distance calls may come
  again.
- bombers (`AIFlightModel`, every 44 ticks, a time in four, for an AI bomber or other aircraft that
  is not a fighter leading its wing), in the second voice (Actor2): with an enemy fighter or attack
  aircraft within 6 km, "We are coming under attack, request assistance, over" when within 20 km
  of its attack waypoint, else "We are under attack, requesting immediate assistance", at most
  every 25 minutes per side (`speakBombersUnderAttack`); with a friendly fighter within 4 km, "Hello
  guys" "Nice to see you" "Thanks for joining us" "Over", once in 300 minutes per side
  (`speakNearBombers`). When a fighter (or the player) shoots down an aircraft that is not a
  fighter and a friend of it other than the player is about (`testTargDestr`), its side says "We
  are under attack, requesting immediate assistance" (on its way to the target) or "Where are you,
  fighters? We need immediate assistance", at most every 25 minutes. (The original's further
  "Hell" + assistance branch can never run as written.)
The speakers must be fit to speak (`actorVoice`): flying, not the player, the pilot not badly
wounded and at least two aircraft of its squadron about.
- ground attacks: a flight of two or more starting its attack at an attack waypoint (`AirGroup`,
  task 4) has the squadron's first voice say "Attention" + "We are on target, starting our attack
  run" + the target, by its kind (`Transport column` for vehicles, `Tanks`, `Flak`, `Train`,
  `Enemy ships`, in that order), + "Attack" (`speakBeginGattack`); a pilot releasing bombs in a
  ground attack says "This is <n>" + "Bombs away" and one firing rockets "This is <n>" + one of
  "Firing rockets", "Attacking with rockets", "Rockets gone", each at most once a minute per side
  and place in the flight (`speakAttackByBombs`, `speakAttackByRockets`); when a flight leader's
  pass ends (pulling out of its gun run, or its bombs gone in a level pass), a leader of a flight
  of two or more that is not a bomber has the first voice say, 10 s later, "Attention" +
  "Target destroyed" (its target gone) or "Repeat attack" + "Over", at most once a minute per
  side (`speakEndGattack`). Paratrooper and supply drops (`BombGunPara`) are not told apart
  from bombs.
- cover requests (`Pilot.requestCoverFor`, below in `ai.md`): the pilot asked answers "This is <n>"
  + "Negative", "Unable" or "Unable to comply" when its own attacker keeps it busy; "I'll be right
  there" or "I got it, hold on", or (half the time) "Roger, I've got you covered", "Roger, I'm
  right with you" or "Copy, I'll cover you" (half of those after the asking pilot's place word)
  when it goes; "You're all clear" or "Your six is clear" when the attacker is gone or far. One
  clock per pilot: 45 s after the first kinds, 30 s after the cover-provided words.
- the player straggling (`RealFlightModel`, `speakDeviateSmall`/`Big`, see `ai.md`): the squadron's
  first voice says "What the hell" or "Stay on leader's course" beyond 1.7 km (at most once in
  4 minutes per side) or "Damn"/"What the hell" (either recording) and "Where are you" or
  "Stay on course" beyond 3 km (once in 10 minutes), then "Vector" + the leader's track word
  (turned through 180° as `speakHeading` does) and "Height" + its height word (each at most every
  20 s), and after the first "Over";
- pulling up (`speakPullUp`): an AI aircraft entering the pull-up maneuver (2) below 80 m, one
  time in ten: the nearest friend (not the player) says its place word and "Pull up, pull up",
  "You're getting too close, pull up" or "Watch the ground, pull up", at most every 30 s;
- the player's gunner (actor 5), when it is fit: in the IL-2 family (`IL_2` and subclasses)
  above 7 g or below −0.7 g, "Damn, what are you doing" or "Look out! Stop that! Or no!" at most
  every 20 s (`speakRearGunShake`); 5.5 s after the player destroys a ground unit, "Target
  destroyed", "Direct hit, target destroyed" or "Target in fire, direct hit" and "Good job" or
  "Well done", at most once a minute (`speakRearGunTargetDestroyed`).
The original's voice class has two more calls, `speakBombing` ("Bombs away" for a side) and
`speakRearGunKill` (the gunner's "Got him"), but nothing in the game calls them.
