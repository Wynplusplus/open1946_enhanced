# Materials (`.mat`)

Status: **verified** syntax (parses all 43464 shipped files). Rendering semantics are partly inferred.

A section file read by the engine's native reader (case-insensitive keys).

- `[ClassInfo]`:
  - `ClassName TMaterial`,
  - `BasedOn <file.mat>`: inherit every key not given here. The path is relative to this material's directory.
- `[General]`: `tfDoubleSide`, `tfShouldSort` (needs depth sorting / translucent), `tfDropShadow`, `tfGameTimer`.
- `[LightParams]`: `Ambient`, `Diffuse`, `Specular`, `SpecularPow`, `Shine`.
- `[Layer<N>]`, with `N` from 0 and contiguous:
  - `TextureName <file>`: relative to the directory of the material file that contains the key (for an inherited key, the base material's directory; confirmed empirically: shipped files only resolve this way), usually `.tga`.
  - `PaletteName`, `Frame`, `VisibleDistanceNear/Far`.
  - `TextureCoordScale u0 v0 su sv`.
  - `ColorScale r g b a`.
  - `AlphaTestVal` (used when `tfTestA 1`).
  - flags: `tfWrapX/Y`, `tfMinLinear`, `tfMagLinear`, `tfMipMap`, `tfBlend`, `tfBlendAdd`, `tfTestA`, `tfTestZ`,
    `tfModulate`, `tfNoTexture`, `tfNoWriteZ`, `tfDepthOffset`, `tfTranspBorder`, `tfTestZEqual`, `tfNoCompress16Bit`,
    `tfCompressMajorAlpha`, `tfNoDegradation`, `tfAnimatePalette`, `tfAnimateSkippedFrames`, `tfUpDateClear`.
- Sections with a leading underscore (`[_Layer1]`) are disabled.
- A second layer is drawn over the first on the same faces. About 3,200 of the 43,000 materials
  have one. Most are the damaged-skin materials of aircraft (`Gloss1D1o.mat`…): the skin, then
  `damage<n>.tga` alpha-blended over it without writing depth, so the hole rims show around the
  skin's own cut-outs. Cockpits add a grain texture (`Shum.tga`) additively, with its own
  `TextureCoordScale`.
- `TextureCoordScale u0 v0 su sv` maps a vertex's texture coordinates `(u, v)` to
  `(u0 + su·u, v0 + sv·v)`.
- OpenIL2 draws the second and third layers as extra passes over the same faces, each with its
  own texture transform and blend (below). It draws an opaque upper layer as a blend, since it
  would otherwise hide the first. Third layers are rare: none turned up in a sample of 1,500
  materials.
- The cockpit grain (`Shum.tga`, mean ≈ 130/255) is a layer with `tfBlendAdd 1` but `tfBlend 0`.
  The runtime draws that as `DST_COLOR, SRC_COLOR`: twice the product of layer and surface, so
  mid-grey leaves the surface unchanged and the grain only adds texture. The layer is lit like
  any `tfModulate` layer.

## Texture channels
The engine chooses the GPU format from the image's bytes per pixel:

| bytes/pixel | format |
|-----:|--------|
| 1 (grayscale TGA) | **alpha only**: color comes from the material/lighting, and the gray value is alpha |
| 2 | luminance + alpha |
| 3 | RGB |
| 4 | RGBA |
| palettized | color index |

So a black-on-white grayscale decal combined with `tfTestA` cuts out its black parts.

## Render state (inferred)
- Blending, from the runtime's state setter (flag bits `tfBlend` 0x20, `tfBlendAdd` 0x40):
  - `tfBlend 1` alone: standard alpha blending (`SRC_ALPHA, ONE_MINUS_SRC_ALPHA`), drawn after
    opaque geometry;
  - `tfBlend 1` with `tfBlendAdd 1`: additive (`SRC_ALPHA, ONE`), as fire and flash sprites use;
  - `tfBlendAdd 1` alone: modulate ×2 (`DST_COLOR, SRC_COLOR`).
- `tfModulate 1`: the texture is multiplied by the lit colour (`GL_MODULATE`), else applied as a
  decal (`GL_DECAL`).
- `tfTestA 1`: discard fragments with alpha below `AlphaTestVal` (default 0.5).
- `tfDepthOffset 1`, in `[General]` or in a layer: polygon offset so decals win over the coplanar skin.
- `tfNoTexture 1`: the layer ignores `TextureName` and draws its `ColorScale` colour, alpha included (cockpit `Mask`: zero alpha with `tfBlend 1`, so it's invisible).
- `ColorScale` on a textured layer multiplies the texture's colour and alpha, before the alpha test. Cockpit
  glass gives an opaque glass picture `ColorScale 1 1 1 0.1` with `tfBlend 1`: drawn at a tenth of its
  opacity (the BI-1's canopy). Unused marking slots (`ColorScale 0 0 0 0`, alpha-tested) draw nothing.
- `tfDoubleSide 0` (the default): faces show from the front only. OpenIL2 culls back faces only for the own
  aircraft seen from its cockpit (so the inside of its skin around the pilot does not show); elsewhere it
  draws both sides.
  `il2setup.ini` defaults are `PolygonOffsetFactor=-0.0625`, `PolygonOffsetUnits=-1`.
