# National markings and numbers

Status: **runs the install's own paint-scheme code** for insignia, regiment emblems and plane
numbers; colours and two-layer numbers are composited into one texture.

## Regiments

`PaintSchemes/regiments.ini` lists the regiments by army: `[Red]` (army 1), `[Blue]` (army 2),
`[NoNe]` (0). `[branch]` maps service branches to countries (`UN`/`UM` US, `RA`/`RN` GB,
`IN` JA). Each regiment has a properties file `PaintSchemes/<Army>/<name>` (`NoNe` without the
army directory) with `country` (the branch, lower-cased; the country is its mapping),
`id`, `gruppeNumber` (1..5), `short` and `info`. Its emblem is `fileNameTga()` =
`../<Army>/<name>.tga`, relative to `PaintSchemes/Cache/`.

A mission wing's name is the regiment plus two digits, squadron and flight
(`USN_VT_9A02`: regiment `USN_VT_9A`, squadron 0, flight 2). Plane *i* of the flight
gets number `flight·4 + i + 1`.

## Paint schemes

An aircraft class registers its scheme in its static initializer:
`Property.set(cls, "PaintScheme", new PaintSchemeFMPar02())`, optionally per country
(`PaintScheme_fi`, `PaintScheme_gb`, …). The class or its superclasses look it up for the
regiment's country first, then fall back to the plain key. The scheme's
`prepareNum(Class, HierMesh, Regiment, squadron, flight, number)` first blanks
`Overlay1..8` and `Overlay7a` with `null.tga` (and puts the regiment emblem on `Overlay5`,
except for US, Royal Navy and Japanese regiments). Then, by country, it sets:

- insignia on `Overlay6`/`Overlay7`/`Overlay8` (`States/whitestar1.tga`, `Japanese/JAR.tga`,
  `German/balken0/1.tga`, `Russian/redstar*.tga`, roundels, crosses, …); `Overlay7` also
  sets `Overlay10` where the mesh has it;
- numbers and unit codes on `Overlay1..4`. Two-digit numbers use two layers, the second
  drawn over the first, each tinted by its colour scale (Japanese numbers are red,
  `0.718 0.176 0.102`).

Each `changeMat(…, material, name, texture(s), colour scales)` replaces that mesh material
with one generated from `PaintSchemes/base1.mat` (one layer) or `base2.mat` (two). The
generated material's layer takes `TextureName ../Decals/<texture>` (relative to
`PaintSchemes/Cache/`, so `PaintSchemes/Decals/…`) and the colour scale. The base
materials alpha-test at 0.5, pull towards the camera (`tfDepthOffset`) and do not wrap
(`tfWrapX 0`, `tfWrapY 0`): decals clamp to their edges, which is what keeps one star from
tiling across a whole fuselage panel.

OpenIL2 runs the scheme class from the install in its bytecode interpreter
(`il2_data::anim::run_paint_scheme`). The host answers the regiment's `country()`,
`branch()`, `name()`, `id()`, `fileNameTga()` and `gruppeNumber()`, and records every
`changeMat` (`il2_data::markings`). `World.cur().isHakenAllowed()` is false, so the
runtime's substitute tail marking is shown.

The player's aircraft gets its own number. AI aircraft of one class and regiment share a
model, so they carry the insignia and emblem without numbers.

## Written numbers

A scheme's `typedName(Class, Regiment, squadron, flight, index)` gives the aircraft's number as
text, for lists such as the multiplayer lobby: `typedNameNum` with number `flight·4 + index + 1`,
which each scheme writes its own way (German fighters `<colour> <n> + <gruppe mark>` and the
leader's chevron, US `07*`, British unit codes). The colour and code tables are filled by
`PaintScheme.init()`, which the game calls at start-up; OpenIL2 runs it first, and answers
`I18N` look-ups with their key (the English colour names).
