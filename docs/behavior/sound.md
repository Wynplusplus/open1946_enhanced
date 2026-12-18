# Sound

Status: **data layout specified**; the native sound engine (`mg_snd.dll`) is not studied, so the control
curves are interpreted by their names (marked).

## Files
- Samples: `samples/<file>.wav` (in `fb_sound*.SFS`), PCM, mostly mono 16-bit 44.1 kHz.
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
  the order's phrases, by the first living aircraft of the flight;
- a flight mate bailing out (`speakBailOut`): "I'm bailing out" or a variant, by its own voice;
- enemies sighted (`speakEnemyDetected`): when the flight is led by the AI, the leader's
  "Attention" + "Fighters"/"Bombers"/"bandits" + the clock position (`n_o_clock`, `_high`/`_low`
  more than 14° up or down) of the nearest enemy aircraft within 3 km, at most every 40 s.
- replies to the player's radio orders and ground control's answers (docs/behavior/controls.md
  "Radio orders"); on the enemy frequency none of these is heard.
The original's other calls (bombing runs, damage, mission accomplished…) and its "this is …"
callsigns are not ported.
