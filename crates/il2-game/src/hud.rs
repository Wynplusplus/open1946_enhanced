//! Heads-up display: speed bar, messages and a simple gunsight, as screen-space overlay quads. Text
//! is rasterised from a TrueType font of the user's install (`lib/fonts/LucidaSansRegular.ttf`).

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use il2_render::{Image, OverlayVertex};
use std::collections::HashMap;

const ATLAS: u32 = 512;
const PX: f32 = 22.0;

struct Glyph {
    uv: [f32; 4],
    size: [f32; 2],
    offset: [f32; 2],
    advance: f32,
}

pub struct Hud {
    glyphs: HashMap<char, Glyph>,
    /// Pictures added to the atlas (`add_images`): their texel rectangles in it.
    images: HashMap<String, [u32; 4]>,
    /// How much the atlas has grown since the glyphs were placed (solid texel coordinates).
    solid_scale: [f32; 2],
    line: f32,
    /// Timed messages (text, seconds left).
    messages: Vec<(String, f64)>,
    pub atlas: Option<Image>,
    verts: Vec<OverlayVertex>,
}

impl Hud {
    pub fn new(font_path: &std::path::Path) -> Self {
        let mut hud = Hud {
            glyphs: HashMap::new(),
            images: HashMap::new(),
            solid_scale: [1.0, 1.0],
            line: PX,
            messages: Vec::new(),
            atlas: None,
            verts: Vec::new(),
        };
        let Some(font) = std::fs::read(font_path)
            .ok()
            .and_then(|d| FontVec::try_from_vec(d).ok())
        else {
            eprintln!("hud: no font at {}", font_path.display());
            return hud;
        };
        let scaled = font.as_scaled(PxScale::from(PX));
        hud.line = scaled.height() + scaled.line_gap();
        let mut rgba = vec![0u8; (ATLAS * ATLAS * 4) as usize];
        // A white block at the corner for solid shapes.
        for y in 0..4 {
            for x in 0..4 {
                rgba[((y * ATLAS + x) * 4) as usize..][..4].copy_from_slice(&[255; 4]);
            }
        }
        let (mut x, mut y, mut row) = (8u32, 0u32, 0u32);
        // ASCII, Latin-1 and Latin Extended-A: the install's English, German, French and Polish texts.
        for c in (32u32..127).chain(160..384).filter_map(char::from_u32) {
            let g = scaled.scaled_glyph(c);
            let advance = scaled.h_advance(g.id);
            let Some(outlined) = font.outline_glyph(g) else {
                hud.glyphs.insert(
                    c,
                    Glyph {
                        uv: [0.0; 4],
                        size: [0.0; 2],
                        offset: [0.0; 2],
                        advance,
                    },
                );
                continue;
            };
            let b = outlined.px_bounds();
            let (w, h) = (b.width().ceil() as u32 + 1, b.height().ceil() as u32 + 1);
            if x + w >= ATLAS {
                x = 0;
                y += row + 1;
                row = 0;
            }
            outlined.draw(|gx, gy, cov| {
                let (px, py) = (x + gx, y + gy);
                if px < ATLAS && py < ATLAS {
                    let i = ((py * ATLAS + px) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[255, 255, 255, (cov * 255.0) as u8]);
                }
            });
            let a = ATLAS as f32;
            hud.glyphs.insert(
                c,
                Glyph {
                    uv: [
                        x as f32 / a,
                        y as f32 / a,
                        (x + w) as f32 / a,
                        (y + h) as f32 / a,
                    ],
                    size: [w as f32, h as f32],
                    offset: [b.min.x, b.min.y + scaled.ascent()],
                    advance,
                },
            );
            x += w + 1;
            row = row.max(h);
        }
        hud.atlas = Some(Image {
            width: ATLAS,
            height: ATLAS,
            rgba,
        });
        hud
    }

    /// Shows a message for a few seconds (newest last).
    pub fn message(&mut self, text: impl Into<String>) {
        self.messages.push((text.into(), 5.0));
        if self.messages.len() > 6 {
            self.messages.remove(0);
        }
    }

    fn quad(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, uv: [f32; 4], color: [f32; 4]) {
        let v = |x, y, u, w| OverlayVertex {
            pos: [x, y],
            uv: [u, w],
            color,
        };
        self.verts.extend([
            v(x0, y0, uv[0], uv[1]),
            v(x1, y0, uv[2], uv[1]),
            v(x1, y1, uv[2], uv[3]),
            v(x0, y0, uv[0], uv[1]),
            v(x1, y1, uv[2], uv[3]),
            v(x0, y1, uv[0], uv[3]),
        ]);
    }

    /// A solid rectangle.
    pub fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: [f32; 4]) {
        let [sx, sy] = self.solid_scale;
        let a = ATLAS as f32;
        self.quad(
            x0,
            y0,
            x1,
            y1,
            [0.5 / a * sx, 0.5 / a * sy, 2.0 / a * sx, 2.0 / a * sy],
            color,
        );
    }

    /// A solid line `width` pixels wide.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [f32; 4]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-3 {
            return;
        }
        let (nx, ny) = (-dy / len * width * 0.5, dx / len * width * 0.5);
        let [sx, sy] = self.solid_scale;
        let at = ATLAS as f32;
        let (u, v) = (1.0 / at * sx, 1.0 / at * sy);
        let p = |x: f32, y: f32| OverlayVertex {
            pos: [x, y],
            uv: [u, v],
            color,
        };
        self.verts.extend([
            p(a[0] + nx, a[1] + ny),
            p(b[0] + nx, b[1] + ny),
            p(b[0] - nx, b[1] - ny),
            p(a[0] + nx, a[1] + ny),
            p(b[0] - nx, b[1] - ny),
            p(a[0] - nx, a[1] - ny),
        ]);
    }

    /// Text with a dark shadow, top-left at (x, y).
    pub fn text(&mut self, x: f32, y: f32, s: &str, color: [f32; 4]) {
        for (dx, dy, c) in [
            (1.5, 1.5, [0.0, 0.0, 0.0, color[3] * 0.8]),
            (0.0, 0.0, color),
        ] {
            let mut pen = x + dx;
            for ch in s.chars() {
                let Some(g) = self.glyphs.get(&ch) else {
                    continue;
                };
                let (uv, size, off, adv) = (g.uv, g.size, g.offset, g.advance);
                if size[0] > 0.0 {
                    self.quad(
                        pen + off[0],
                        y + dy + off[1],
                        pen + off[0] + size[0],
                        y + dy + off[1] + size[1],
                        uv,
                        c,
                    );
                }
                pen += adv;
            }
        }
    }

    /// Starts a new overlay (menus draw with `rect` and `text`, then `finish`).
    pub fn begin(&mut self) {
        self.verts.clear();
    }

    /// Adds pictures to the atlas (the menus' art), growing it; the atlas must be uploaded
    /// again afterwards. Pictures are stacked below the glyphs.
    pub fn add_images(&mut self, images: &[(String, Image)]) {
        let Some(old) = self.atlas.take() else { return };
        let width = images
            .iter()
            .map(|i| i.1.width)
            .max()
            .unwrap_or(0)
            .max(old.width);
        // Shelf packing below the existing content.
        let (mut x, mut y, mut row) = (0u32, old.height, 0u32);
        let mut placed = Vec::new();
        for (name, img) in images {
            if x + img.width > width {
                x = 0;
                y += row;
                row = 0;
            }
            placed.push((name.clone(), [x, y, img.width, img.height]));
            x += img.width;
            row = row.max(img.height);
        }
        let height = (y + row).max(old.height);
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for r in 0..old.height {
            let src = &old.rgba[(r * old.width * 4) as usize..][..(old.width * 4) as usize];
            rgba[(r * width * 4) as usize..][..(old.width * 4) as usize].copy_from_slice(src);
        }
        for ((_, img), (_, at)) in images.iter().zip(&placed) {
            for r in 0..img.height {
                let src = &img.rgba[(r * img.width * 4) as usize..][..(img.width * 4) as usize];
                let o = (((at[1] + r) * width + at[0]) * 4) as usize;
                rgba[o..o + (img.width * 4) as usize].copy_from_slice(src);
            }
        }
        // Normalised coordinates of what was there shrink with the atlas.
        let (sx, sy) = (
            old.width as f32 / width as f32,
            old.height as f32 / height as f32,
        );
        for g in self.glyphs.values_mut() {
            g.uv = [g.uv[0] * sx, g.uv[1] * sy, g.uv[2] * sx, g.uv[3] * sy];
        }
        self.solid_scale = [self.solid_scale[0] * sx, self.solid_scale[1] * sy];
        self.images.extend(placed);
        self.atlas = Some(Image {
            width,
            height,
            rgba,
        });
    }

    /// Overwrites the top-left part of picture `name`'s place with `img` (clipped to the place);
    /// the atlas must be uploaded again afterwards.
    pub fn blit_image(&mut self, name: &str, img: &Image) {
        let (Some(at), Some(a)) = (self.images.get(name).copied(), self.atlas.as_mut()) else {
            return;
        };
        let w = img.width.min(at[2]);
        for r in 0..img.height.min(at[3]) {
            let src = &img.rgba[(r * img.width * 4) as usize..][..(w * 4) as usize];
            let o = (((at[1] + r) * a.width + at[0]) * 4) as usize;
            a.rgba[o..o + (w * 4) as usize].copy_from_slice(src);
        }
    }

    /// Whether picture `name` is in the atlas.
    pub fn has_image(&self, name: &str) -> bool {
        self.images.contains_key(name)
    }

    /// Draws the texel rectangle `src` (x, y, width, height) of picture `name` into the screen
    /// rectangle `x0,y0`–`x1,y1`, tinted by `color`.
    #[allow(clippy::too_many_arguments)]
    pub fn image(
        &mut self,
        name: &str,
        src: [f32; 4],
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: [f32; 4],
    ) {
        let (Some(at), Some(a)) = (self.images.get(name).copied(), self.atlas.as_ref()) else {
            return;
        };
        let (w, h) = (a.width as f32, a.height as f32);
        let u0 = (at[0] as f32 + src[0].clamp(0.0, at[2] as f32)) / w;
        let v0 = (at[1] as f32 + src[1].clamp(0.0, at[3] as f32)) / h;
        let u1 = (at[0] as f32 + (src[0] + src[2]).clamp(0.0, at[2] as f32)) / w;
        let v1 = (at[1] as f32 + (src[1] + src[3]).clamp(0.0, at[3] as f32)) / h;
        self.quad(x0, y0, x1, y1, [u0, v0, u1, v1], color);
    }

    /// Text at `scale` times the normal size, without a shadow.
    pub fn text_sized(&mut self, x: f32, y: f32, s: &str, scale: f32, color: [f32; 4]) {
        let mut pen = x;
        for ch in s.chars() {
            let Some(g) = self.glyphs.get(&ch) else {
                continue;
            };
            let (uv, size, off, adv) = (g.uv, g.size, g.offset, g.advance);
            if size[0] > 0.0 {
                self.quad(
                    pen + off[0] * scale,
                    y + off[1] * scale,
                    pen + (off[0] + size[0]) * scale,
                    y + (off[1] + size[1]) * scale,
                    uv,
                    color,
                );
            }
            pen += adv * scale;
        }
    }

    pub fn finish(&self) -> &[OverlayVertex] {
        &self.verts
    }

    /// Width of `s` in pixels.
    pub fn text_width(&self, s: &str) -> f32 {
        s.chars()
            .filter_map(|c| self.glyphs.get(&c))
            .map(|g| g.advance)
            .sum()
    }

    pub fn line_height(&self) -> f32 {
        self.line
    }

    /// Builds this frame's overlay: `lines` in the bottom-left speed bar, messages above, and the
    /// gunsight when `sight` is set.
    pub fn build(
        &mut self,
        w: f32,
        h: f32,
        lines: &[String],
        sight: bool,
        dt: f64,
    ) -> &[OverlayVertex] {
        self.verts.clear();
        for m in &mut self.messages {
            m.1 -= dt;
        }
        self.messages.retain(|m| m.1 > 0.0);
        let white = [0.95, 0.95, 0.85, 1.0];
        let mut y = h - 12.0 - self.line * lines.len() as f32;
        for l in lines {
            self.text(12.0, y, l, white);
            y += self.line;
        }
        let mut y = h - 24.0 - self.line * (lines.len() + self.messages.len()) as f32;
        let msgs: Vec<(String, f64)> = self.messages.clone();
        for (m, t) in msgs {
            self.text(12.0, y, &m, [1.0, 0.85, 0.4, t.min(1.0) as f32]);
            y += self.line;
        }
        if sight {
            let (cx, cy) = (w * 0.5, h * 0.5);
            let c = [1.0, 0.55, 0.2, 0.85];
            self.rect(cx - 30.0, cy - 0.75, cx - 6.0, cy + 0.75, c);
            self.rect(cx + 6.0, cy - 0.75, cx + 30.0, cy + 0.75, c);
            self.rect(cx - 0.75, cy + 6.0, cx + 0.75, cy + 30.0, c);
            self.rect(cx - 1.5, cy - 1.5, cx + 1.5, cy + 1.5, c);
        }
        &self.verts
    }
}
