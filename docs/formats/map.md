# Maps (`maps/<name>/load*.ini`)

Status: height decoding **verified** from the engine's height lookup; texturing is partial.

A map directory holds a `load.ini` (plus seasonal or online variants) in section-file syntax with `key = value` entries.

- `[MAP]`:
  - `HeightMap` (8-bit grayscale TGA),
  - `TypeMap` (8-bit land type per pixel),
  - `ColorMap`, `SmallMap` (shaded 32-bit overview image, same size as the height map), `FarMap`, `ReflMap`.
- `[WORLDPOS]`: `CAMOUFLAGE` (SUMMER/WINTER/DESERT …), `MONTH`, `DECLIN` (latitude), `PRESSURE`, `TEMPERATURE`.
- `[CUBE]`: sky cube faces. `[WOOD]`, `[FIELDS]`, `[ROADS]`, `[WATER]`, `[APPENDIX]`: land texture sets.
  These paths are relative to `maps/_Tex/` (TODO: confirm).
- `[static]`: static object lists (`*.static`). `[text]`: map labels.

## Grid
One height-map pixel is **200 m** square. Pixel column `c` lies at `x = 200·c`, and pixel row `r` (top row
first) at `y = 200·(rows − 1 − r)`, so north is up in the image.

## Height decoding
A height-map byte `v` maps to metres through a piecewise-linear table:

| `v` | metres |
|-----|--------|
| 0–63 | `v` |
| 64–95 | `2v − 64` |
| 96–127 | `4v − 256` |
| 128–159 | `8v − 768` |
| 160–191 | `16(v − 128)` |
| 192–223 | `32(v − 160)` |
| 224–255 | `64(v − 192)` |

Between pixels the engine interpolates over the two triangles of each cell.

## Land types (`TypeMap`)
One byte per height-map pixel. **Verified** from the runtime's road lookup: land-type pixel `(c, r)` covers
`x ∈ [200c, 200c + 200)` and `(rows − 1) − y/200 ∈ [r, r + 1)`, i.e. the height-map cell between height
pixels `(c, r)` and `(c + 1, r + 1)`; its centre is at `(200(c + ½), 200(rows − 1.5 − r))`. The low 5 bits select one of 32 field slots in the order of `[FIELDS]`:
`LowLand0..3`, `MidLand0..3`, `Mount0..3`, `Country0..3`, `City0..3`, `AirField0..3`, `Wood0..3`, `Water0..3`.
Slots 28–31 are the water group, and all four are water. Some maps put land textures there
(Kurland: `Water2 = land/summer/mount.tga`, Net8Islands: `Water3 = …/fields_proc013.tga`), but these
are seabeds: the open sea along the map borders uses exactly those slots (slot 30 on Kurland's Baltic
coast and Net3Summer, slot 31 all around Net8Islands, slot 28 on CoralSea, Okinawa, Midway and Palau).
OpenIL2 draws a water slot whose texture is not under `water/` with the `[WATER] Water` texture
(else `Water0`'s).

Beyond the map's edges lies open sea: the renderer draws a sea-level quad around the camera with the
water slot most common along the border. Where a map has no water mask (below), OpenIL2's
water test uses the water slots and is true outside the map.
The upper 3 bits are roads (see below).

`[FIELDS]` values are texture paths relative to `maps/_Tex/`, optionally followed by `,N`. The native loader
accepts only `N ∈ {−2, 1, 2, 4, 8}` (others: warning, treated as 1); OpenIL2 treats it as a tiling scale. Slot 0 (`LowLand0`) is required, and other slots may be empty.

## Water mask (`ColorMap` + `<ColorMap>_table`)
The runtime's "is this point water" test (used for seaplane bases when airfields are made, ditching,
and so on) does **not** read the land types. It reads a 50 m water mask built from two files named
after `[MAP] ColorMap` (usually `map_c.tga`). **Verified** from the runtime's water test and loader.

- **`<ColorMap>_table`**: big-endian 32-bit integers. Header: mask width in cells (= 4 × height-map
  width), mask height (= 4 × height-map height), then the table's width and height in blocks of
  32 × 32 cells. Then one integer per block, rows top first: `0` = the whole block is water,
  `1` = all land, otherwise the number of a tile in the atlas. The loader rejects headers whose
  sizes are not 4 × the height map's.
- **`<ColorMap>`**: an 8-bit greyscale TGA atlas of 32 × 32 texel tiles, laid out left to right,
  then top to bottom (rows as the TGA's origin gives them, top first). Tile `n` sits at column
  `n mod (atlas width / 32)`, row `n div (atlas width / 32)`. A texel below 128 is water.

The test for world point `(x, y)`:
1. Mask coordinates: `fx = 4 · x / 200` and `fy = 4 · ((rows − 1) − y / 200)`, with `rows` the
   height map's height (row 0 at the top, as for the land types).
2. Cell: `ix`, `iy` = the coordinates truncated after adding 0.0001 (or −0.9999 when negative, so
   negative values round down), clamped to the mask.
3. The block `(ix div 32, iy div 32)` gives `0` (water) or `1` (land) at once.
4. Otherwise, within the tile: `u = fx − 32 · (ix div 32)`, `v` likewise. When step 2 clamped,
   `u = fx mod 32` (plus 32 when negative) instead. Both are scaled by 30/31 and turned into
   texel coordinates with 8 fractional bits: `X = ⌊256 · (u · 30/31 + tile column · 32)⌋`, `Y` likewise.
5. The four texels at `(X >> 8, Y >> 8)` and its right, lower and lower-right neighbours. If all four
   are equal, water when that value is below 128. Otherwise interpolate in integers: per row
   `a + (b − a) · (X & 255) / 255` (kept times 255), then between the rows by `Y & 255`, shift right
   16 and keep the low byte; water when that byte is below 128.

On FinsGulf this mask makes seven airfields seaplane bases where the water land types give two.
OpenIL2 uses the mask for every water test (seaplane bases, landing on water, ditching).
This matters for network ids: the clients number airfields in creation order (`docs/network/coop.md`).

## OpenIL2 terrain rendering (own design, not a port)
- Each fragment blends the textures of the four nearest cells bilinearly.
- Textures repeat every `400 m × N`.
- Water slots reflect the sky colour with a Fresnel term.
- Exponential distance fog towards the horizon colour, and a sky gradient.

## Forests (`[WOOD]`)
Keys: `Wood0`..`Wood4` (canopy layers: `Wood0` dense crowns down to `Wood4` sparse treetops, RGBA with
alpha cut-outs), `WoodMask2`, `WoodMask3`, `WoodMiniMasks` (8-bit edge masks), `SideWood` (a tree
silhouette for forest edges). Paths are relative to `maps/_Tex/`. Wood cells are land-type slots 24–27.

The native landscape renderer that draws forests has not been studied. OpenIL2's own design:
- Within 3 km of the camera, wood cells get five terrain-following canopy shells (7–20 m above ground,
  `Wood0` lowest), alpha-tested, each texture repeating every 160 m.
- Edges are resolved on a 50 m sub-grid from the blended wood indicator plus per-sub-cell noise, so forest
  outlines are not square. Outer sub-cell edges get 20 m high `SideWood` strips.
- Beyond that, the terrain's `Wood*` field texture stands in.

## Roads (`TypeMap` bits 5–7, `[ROADS]`)
**Verified** from the runtime's `HQRoadTypeHere` and its users:
- Bit `0x20`: road, runtime type 1 (wheel friction 0.8, bombs hit it).
- Bit `0x80`: highway, type 2 (friction 0.0).
- Bit `0x40`: railway, type 3 (friction 5.0).
- A road runs from a pixel's centre towards each of its 8 neighbours that has the same bit. The lookup takes
  the point's direction from the pixel centre (octants, with a small dead zone on the boundaries) and
  checks the neighbour in that direction.

`[ROADS]` gives `Road`, `Highway` and `Rail` as texture paths without extension, relative to `maps/_Tex/`
(`+ ".tga"`). Each is a 256×128 atlas: curve and junction pieces on the left, a straight vertical piece in the
right quarter. The native renderer also loads `Roads/RoadMask256.tga` and `Roads/RoadTreeMask.tga`.

OpenIL2 (own design): textured strips between connected pixel centres (a diagonal is skipped when both
orthogonal links around it exist), 7 / 10 / 6 m wide, draped 0.3 m above the terrain within 8 km.
