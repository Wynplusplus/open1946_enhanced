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
    /// The bottom lines' colour: the speed bar's red (`HUD.renderSpeed`), or OpenIL2's status
    /// panel's white when `None`.
    pub lines_color: Option<[f32; 4]>,
    glyphs: HashMap<char, Glyph>,
    /// Pictures added to the atlas (`add_images`): their texel rectangles in it.
    images: HashMap<String, [u32; 4]>,
    /// How much the atlas has grown since the glyphs were placed (solid texel coordinates).
    solid_scale: [f32; 2],
    line: f32,
    /// Timed messages (text, seconds left).
    messages: Vec<(String, f64)>,
    /// The control log (`HUD.log`): at most 3 lines (id, text, age in seconds), oldest first.
    log: Vec<(u32, String, f64)>,
    /// The log in the lower right corner (Misc Settings' Low Info HUD).
    pub log_low: bool,
    /// A line being typed (multiplayer chat), shown under the messages.
    pub prompt: Option<String>,
    pub atlas: Option<Image>,
    verts: Vec<OverlayVertex>,
}

impl Hud {
    pub fn new(font_path: &std::path::Path) -> Self {
        let mut hud = Hud {
            lines_color: None,
            glyphs: HashMap::new(),
            images: HashMap::new(),
            solid_scale: [1.0, 1.0],
            line: PX,
            messages: Vec::new(),
            log: Vec::new(),
            log_low: false,
            prompt: None,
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

    /// `HUD.log`: a control's message. A non-zero `id` replaces the newest line when that came
    /// from the same id; with three lines the oldest goes.
    pub fn log(&mut self, id: u32, text: impl Into<String>) {
        let text = text.into();
        if id != 0 {
            if let Some(last) = self.log.last_mut().filter(|l| l.0 == id) {
                *last = (id, text, 0.0);
                return;
            }
        }
        if self.log.len() >= 3 {
            self.log.remove(0);
        }
        self.log.push((id, text, 0.0));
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

    /// The blackout and redout views (`OverLoad`, docs/behavior/difficulty.md): `deep` above 0
    /// darkens from the edges inward (a fan from the centre to a ring 1.48 half-screens out,
    /// 16 segments, the darkening per vertex), below 0 reds the view out; `hurt` (1 − the
    /// pilot's health) reds it as well.
    pub fn overload(&mut self, w: f32, h: f32, deep: f32, hurt: f32) {
        let minus = |hud: &mut Hud, x: f32| {
            let x = x.clamp(0.0, 1.0);
            if x > 0.0 {
                hud.rect(0.0, 0.0, w, h, [1.0 - x, 0.0, 0.0, x]);
            }
        };
        if deep >= 0.02 {
            // The multiply blend of the original with its pattern taken at half: what is left
            // of the picture at the centre and at the ring.
            let v = deep.min(0.97) * 3.0;
            let (kc, ke) = if v <= 1.0 {
                (1.0, 1.0 - 0.5 * v)
            } else if v <= 2.0 {
                (1.0, 0.5 * (2.0 - v))
            } else {
                ((3.0 - v).max(0.0), 0.0)
            };
            let (cx, cy) = (w * 0.5, h * 0.5);
            let a = ATLAS as f32;
            let [sx, sy] = self.solid_scale;
            let uv = [1.0 / a * sx, 1.0 / a * sy];
            let vert = |x: f32, y: f32, k: f32| OverlayVertex {
                pos: [x, y],
                uv,
                color: [0.0, 0.0, 0.0, 1.0 - k],
            };
            for i in 0..16 {
                let t0 = i as f32 * std::f32::consts::TAU / 16.0;
                let t1 = (i + 1) as f32 * std::f32::consts::TAU / 16.0;
                let p = |t: f32| (cx + t.cos() * 1.48 * cx, cy + t.sin() * 1.48 * cy);
                let (x0, y0) = p(t0);
                let (x1, y1) = p(t1);
                self.verts
                    .extend([vert(cx, cy, kc), vert(x0, y0, ke), vert(x1, y1, ke)]);
            }
            if hurt >= 0.02 {
                minus(self, hurt);
            }
        } else if deep <= -0.01 {
            minus(self, -deep * 1.2 + hurt);
        } else {
            minus(self, hurt);
        }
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

    /// A whole picture `size` pixels square, centred on (x, y).
    pub fn icon(&mut self, name: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
        let h = size / 2.0;
        self.image(
            name,
            [0.0, 0.0, 1e4, 1e4],
            x - h,
            y - h,
            x + h,
            y + h,
            color,
        );
    }

    /// A whole picture `size` pixels square centred on `at`, turned clockwise by `heading`
    /// degrees (its top pointing that way, 0 up).
    pub fn rotated_image(
        &mut self,
        name: &str,
        at: [f32; 2],
        size: f32,
        heading: f64,
        color: [f32; 4],
    ) {
        let (Some(r), Some(a)) = (self.images.get(name).copied(), self.atlas.as_ref()) else {
            return;
        };
        let (w, h) = (a.width as f32, a.height as f32);
        let (u0, v0) = (r[0] as f32 / w, r[1] as f32 / h);
        let (u1, v1) = ((r[0] + r[2]) as f32 / w, (r[1] + r[3]) as f32 / h);
        let (s, c) = (heading.to_radians() as f32).sin_cos();
        let hs = size / 2.0;
        let p = |dx: f32, dy: f32| [at[0] + dx * c - dy * s, at[1] + dx * s + dy * c];
        let v = |q: [f32; 2], u: f32, t: f32| OverlayVertex {
            pos: q,
            uv: [u, t],
            color,
        };
        let (a0, b0, c0, d0) = (p(-hs, -hs), p(hs, -hs), p(hs, hs), p(-hs, hs));
        self.verts.extend([
            v(a0, u0, v0),
            v(b0, u1, v0),
            v(c0, u1, v1),
            v(a0, u0, v0),
            v(c0, u1, v1),
            v(d0, u0, v1),
        ]);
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

    /// A circle outline of radius `r` pixels.
    pub fn circle(&mut self, c: [f32; 2], r: f32, width: f32, color: [f32; 4]) {
        let n = 28;
        for i in 0..n {
            let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU;
            self.line(
                [c[0] + r * a0.cos(), c[1] + r * a0.sin()],
                [c[0] + r * a1.cos(), c[1] + r * a1.sin()],
                width,
                color,
            );
        }
    }

    /// The mouse-aim overlay, drawn over `build`'s, in the manner of War Thunder: the target
    /// marker (a circle where the mouse points), the nose marker (a cross where the guns point),
    /// a compact flight panel at the top left and warnings at the top centre.
    pub fn aim_overlay(
        &mut self,
        w: f32,
        aim: Option<[f32; 2]>,
        nose: Option<[f32; 2]>,
        nose_dir: Option<[f32; 2]>,
        panel: &[(String, String)],
        warnings: &[String],
    ) {
        let shadow = [0.0, 0.0, 0.0, 0.55];
        let white = [1.0, 1.0, 1.0, 0.95];
        if let Some(c) = aim {
            self.circle(c, 11.0, 3.5, shadow);
            self.circle(c, 11.0, 1.6, white);
        }
        if let Some([x, y]) = nose {
            // A cross with an open centre and a dot.
            let green = [0.55, 1.0, 0.45, 0.95];
            for (a, b) in [
                ([x - 16.0, y], [x - 6.0, y]),
                ([x + 6.0, y], [x + 16.0, y]),
                ([x, y - 16.0], [x, y - 6.0]),
                ([x, y + 6.0], [x, y + 16.0]),
            ] {
                self.line(a, b, 4.0, shadow);
                self.line(a, b, 2.0, green);
            }
            self.rect(x - 1.5, y - 1.5, x + 1.5, y + 1.5, green);
        }
        // The nose is off screen: a chevron towards it, on a ring around the centre.
        if let (Some([dx, dy]), Some([cx, cy])) = (nose_dir, aim) {
            let green = [0.55, 1.0, 0.45, 0.95];
            let r = 0.4 * cy.min(cx);
            let tip = [cx + dx * (r + 14.0), cy + dy * (r + 14.0)];
            let (px, py) = (-dy, dx);
            let back = |s: f32| [cx + dx * r + px * s, cy + dy * r + py * s];
            for s in [-10.0, 10.0] {
                self.line(back(s), tip, 5.0, shadow);
                self.line(back(s), tip, 2.5, green);
            }
        }
        if !panel.is_empty() {
            let lw = panel
                .iter()
                .map(|(l, _)| self.text_width(l))
                .fold(0.0, f32::max);
            let vw = panel
                .iter()
                .map(|(_, v)| self.text_width(v))
                .fold(0.0, f32::max);
            let (x0, y0) = (14.0, 14.0);
            let h = self.line * panel.len() as f32 + 12.0;
            self.rect(x0, y0, x0 + lw + vw + 40.0, y0 + h, [0.0, 0.0, 0.0, 0.35]);
            let mut y = y0 + 6.0;
            for (l, v) in panel {
                self.text(x0 + 10.0, y, l, [0.75, 0.85, 0.75, 0.95]);
                let vx = x0 + lw + 30.0 + vw - self.text_width(v);
                self.text(vx, y, v, white);
                y += self.line;
            }
        }
        let mut y = 60.0;
        for m in warnings {
            let tw = self.text_width(m);
            self.text(w * 0.5 - tw * 0.5, y, m, [1.0, 0.3, 0.2, 1.0]);
            y += self.line;
        }
    }

    /// Enemy markers (OpenIL2, the dogfight mission): a red box around each enemy on screen with
    /// its distance beneath, or a red arrow on a ring around the centre pointing towards one off
    /// screen. `marks` are the screen point (on screen) or the direction (off screen) and the
    /// distance label.
    pub fn enemy_markers(
        &mut self,
        w: f32,
        h: f32,
        marks: &[(Result<[f32; 2], [f32; 2]>, String)],
    ) {
        let shadow = [0.0, 0.0, 0.0, 0.55];
        let red = [1.0, 0.25, 0.2, 0.95];
        for (at, label) in marks {
            match at {
                Ok([x, y]) => {
                    let r = 14.0;
                    // Corner brackets.
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let c = [x + sx * r, y + sy * r];
                        for (a, b) in [(c, [c[0] - sx * 7.0, c[1]]), (c, [c[0], c[1] - sy * 7.0])] {
                            self.line(a, b, 4.0, shadow);
                            self.line(a, b, 2.0, red);
                        }
                    }
                    let tw = self.text_width(label);
                    self.text(x - tw * 0.5 + 1.0, y + r + 5.0, label, shadow);
                    self.text(x - tw * 0.5, y + r + 4.0, label, red);
                }
                Err([dx, dy]) => {
                    let (cx, cy) = (w * 0.5, h * 0.5);
                    let r = 0.42 * cx.min(cy);
                    let tip = [cx + dx * (r + 16.0), cy + dy * (r + 16.0)];
                    let (px, py) = (-dy, dx);
                    let back = |s: f32| [cx + dx * r + px * s, cy + dy * r + py * s];
                    for s in [-11.0, 11.0] {
                        self.line(back(s), tip, 5.0, shadow);
                        self.line(back(s), tip, 2.5, red);
                    }
                    let tw = self.text_width(label);
                    let lx = cx + dx * (r - 18.0) - tw * 0.5;
                    let ly = cy + dy * (r - 18.0) - self.line * 0.5;
                    self.text(lx, ly, label, red);
                }
            }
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

    /// The network statistics (`HUD.renderNetStat`): one row per pilot from 740/768 of the
    /// height down (number, ping, name, score but in co-op, army, aircraft name and type, in
    /// the army's colour), a page at a time; the team scores at 800/1024 in a dogfight.
    /// Returns the page shown (back to the first past the last).
    #[allow(clippy::type_complexity)]
    pub fn net_stat(
        &mut self,
        w: f32,
        h: f32,
        rows: &[(String, String, String, String, String, String, String, u8)],
        page: usize,
        coop: bool,
        team_label: &str,
    ) -> usize {
        let line = self.line;
        let top = h - h * 740.0 / 768.0;
        let size = (((h * 740.0 / 768.0) - 2.0 * line) / line).max(1.0) as usize;
        let page = if size * page >= rows.len().max(1) {
            0
        } else {
            page
        };
        let shown = &rows[(size * page).min(rows.len())..(size * (page + 1)).min(rows.len())];
        let wid = |s: &Self,
                   f: fn(
            &(String, String, String, String, String, String, String, u8),
        ) -> &String| {
            shown
                .iter()
                .map(|r| s.text_width(f(r)))
                .fold(0.0f32, f32::max)
        };
        let gap = w * 16.0 / 1024.0;
        let x_num = w * 40.0 / 1024.0 + wid(self, |r| &r.0);
        let x_name = x_num + wid(self, |r| &r.1) + gap;
        let x_score = x_name + wid(self, |r| &r.2) + gap;
        let x_army = if coop {
            x_score
        } else {
            x_score + wid(self, |r| &r.3) + gap
        };
        let x_ac = x_army + wid(self, |r| &r.4) + gap;
        let x_type = x_ac + wid(self, |r| &r.5) + gap;
        let color = |a: u8| match a {
            1 => [0.75, 0.0, 0.0, 1.0],
            2 => [0.0, 0.0, 0.75, 1.0],
            _ => [1.0, 1.0, 1.0, 1.0],
        };
        let mut y = top;
        for r in shown {
            let c = color(r.7);
            let tw = self.text_width(&r.0);
            self.text(x_num - tw, y, &r.0, c);
            let tw = self.text_width(&r.1);
            self.text(x_name - tw - w * 4.0 / 1024.0, y, &r.1, [1.0; 4]);
            self.text(x_name, y, &r.2, c);
            if !coop {
                self.text(x_score, y, &r.3, c);
            }
            self.text(x_army, y, &r.4, c);
            self.text(x_ac, y, &r.5, c);
            self.text(x_type, y, &r.6, c);
            y += line;
        }
        if !coop {
            let x = w * 800.0 / 1024.0;
            let mut y = top;
            self.text(x, y, team_label, [1.0; 4]);
            y += line;
            for army in [1u8, 2] {
                let Some(name) = rows
                    .iter()
                    .find(|r| r.7 == army)
                    .map(|r| r.4.split(')').nth(1).unwrap_or("").to_owned())
                else {
                    continue;
                };
                let total: i64 = rows
                    .iter()
                    .filter(|r| r.7 == army)
                    .map(|r| r.3.parse::<i64>().unwrap_or(0))
                    .sum();
                y += line;
                self.text(x, y, &format!("{name}: {total}"), color(army));
            }
        }
        page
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
        let white = self.lines_color.unwrap_or([0.95, 0.95, 0.85, 1.0]);
        let (lx, bottom) = if self.lines_color.is_some() {
            (5.0, 5.0)
        } else {
            (12.0, 12.0)
        };
        let mut y = h - bottom - self.line * lines.len() as f32;
        for l in lines {
            self.text(lx, y, l, white);
            y += self.line;
        }
        let extra = self.prompt.is_some() as usize;
        let mut y = h - 24.0 - self.line * (lines.len() + self.messages.len() + extra) as f32;
        let msgs: Vec<(String, f64)> = self.messages.clone();
        for (m, t) in msgs {
            self.text(12.0, y, &m, [1.0, 0.85, 0.4, t.min(1.0) as f32]);
            y += self.line;
        }
        if let Some(p) = self.prompt.clone() {
            self.text(12.0, y, &format!("Say: {p}_"), [0.6, 0.9, 1.0, 1.0]);
        }
        // The log: right-aligned at 95 % of the width, the newest line lowest, the slots from
        // 55 % of the height down; each lives 10 s, white fading to blue over its first 5.
        for l in &mut self.log {
            l.2 += dt;
        }
        self.log.retain(|l| l.2 < 10.0);
        let n = self.log.len();
        let log: Vec<(String, f64)> = self.log.iter().map(|l| (l.1.clone(), l.2)).collect();
        for (i, (t, age)) in log.into_iter().enumerate() {
            // Low Info HUD: the corner instead (`lowInfoHud`: 99.5 % across, 6 % up).
            let (y, x) = if self.log_low {
                (
                    h * 0.94 + (3 + i - n) as f32 * self.line - 3.0 * self.line,
                    w * 0.995 - self.text_width(&t),
                )
            } else {
                (
                    h * 0.55 + (3 + i - n) as f32 * self.line,
                    w * 0.95 - self.text_width(&t),
                )
            };
            let k = ((5.0 - age) / 5.0).clamp(0.0, 1.0) as f32;
            self.text(x, y, &t, [k, k, 1.0, 1.0]);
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
