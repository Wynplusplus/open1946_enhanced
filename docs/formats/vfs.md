# Virtual file system (mounting and lookup)

Status: **verified** from the runtime's mount and open logic (v4.13.4).

## Mount order
1. The launcher mounts `files.SFS` before anything else.
2. During startup the game runs the command script `.rc`, which is read from the mounted archives. Its lines of the form
   `@sfs MOUNT <archive> [<as path>]` (an `@` prefix is optional) mount the remaining archives in order.
   File names are case-insensitive; the stock script uses lower case (`fb_3do.sfs`).
   `filesserver.SFS` and the `*server.SFS` archives are not mounted by the client script.

## Lookup
Every mounted entry goes into one global table keyed by the 64-bit path hash (see `sfs.md`).
If an entry with the same hash already exists, the **later mount takes precedence**.
This is how the `…p.sfs` patch archives override their base archives.

`open(path)`:
1. Look up `hash(path)` in the archive table. If found, use it.
2. If not found, fall back to the real file system, relative to the game directory, **unless**:
   - the first path component is a protected top-level directory. They are `3do`, `maps`, `gui`, `cod`,
     `com`, `effects`, `presets` and `font`, compared via the `LongFN` hash of the path up to
     the first separator, case-insensitively.
   - the path has no directory component and starts with `.rc`.

So, unlike most games, loose files **cannot override** archived assets in the stock runtime.
OpenIL2 follows these rules by default and may offer an explicit override directory for modding.

Paths containing a character `>= 0x80` bypass the archives entirely and go straight to the file system.

## Recovering names (`il2 names`)
Archives store only path hashes, so the tool finds names by guessing candidates and keeping
those whose hash an archive holds:
- It starts from `.rc` and a few files every install has: the object lists (`air.ini`,
  `static.ini`, `chief.ini`, `ships.ini`, `technics.ini`), `maps/all.ini`, the main
  `i18n` bundles, `regiments.ini` and `conf.ini`.
- It reads every file it names and tries each path-like token next to it. Tokens in map
  files are also tried under `maps/_Tex/` (the maps' shared textures), and tokens in
  `presets/` under `samples/`. Bare words are tried with the usual extensions.
- It tries file names seen anywhere in every directory found.
- For each name found, it also tries language, season and online variants (`_ru`,
  `_winter`, `_online`, …).
- Classes: it crawls from the game's main classes and the classes in the object lists. Each
  class it can decrypt names its entry (`cod/<n>`, see `krypto.md`). Its constant pool adds
  the classes it refers to (class entries, descriptor types, `com.maddox…` strings, dotted
  names relative to `com.maddox.il2.objects`). Its path strings are tried as files. Each
  identifier among its strings is also tried as a class in every package found so far.
- Regiments: each name in a side's section of `regiments.ini` (`[Red]`, `[Blue]`, and
  `[NoNe]` for side `None`) is tried as `PaintSchemes/<side>/<name>`, the regiment's
  definition, and as `PaintSchemes/<side>/<name>.tga`, its emblem. This is how the game
  forms the path.
- Aircraft skins: next to each `hier.him` found, it tries the camouflage folders the game
  looks in, `<prefix><season>/skin1o.tga` (and `skin1p`, `skin1q`). The seasons are summer,
  winter, desert, pacific, eto, mto and cbi. The prefixes (`fi_`, `41_`, …) are learned from
  the season folders found.
- Last, once: unnamed text files are read too. Each `../X/file` path in them is tried under
  every folder found, since the unnamed file's own folder is unknown but its parent is
  likely known.

On the shipped install this names about 83% of the entries. Most of what stays unnamed is
classes whose names the game builds at run time, and model files that no other file names.
