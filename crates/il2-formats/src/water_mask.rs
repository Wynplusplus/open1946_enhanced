//! The 50 m water mask of a map: `docs/formats/map.md`, "Water mask".

/// The mask from `<ColorMap>_table` and the `<ColorMap>` atlas.
pub struct WaterMask {
    /// Mask size in cells (4 per height-map pixel).
    cells_w: i32,
    cells_h: i32,
    /// Blocks of 32 × 32 cells per table row.
    blocks_w: usize,
    /// One entry per block: 0 water, 1 land, else an atlas tile.
    blocks: Vec<u32>,
    /// The greyscale atlas, rows top first.
    atlas_w: usize,
    atlas: Vec<u8>,
    /// Height-map rows.
    rows: f32,
}

impl WaterMask {
    /// From the table file, the decoded atlas (`atlas_w` texels per row, top row first) and the
    /// height map's size in pixels. `None` when the table is short or doesn't fit the height map.
    pub fn new(
        table: &[u8],
        atlas_w: usize,
        atlas: Vec<u8>,
        map_w: usize,
        map_h: usize,
    ) -> Option<WaterMask> {
        let int = |i: usize| -> Option<u32> {
            Some(u32::from_be_bytes(
                table.get(i * 4..i * 4 + 4)?.try_into().ok()?,
            ))
        };
        let (cw, ch, bw, bh) = (int(0)?, int(1)?, int(2)? as usize, int(3)? as usize);
        if cw as usize != map_w * 4 || ch as usize != map_h * 4 || atlas_w < 32 {
            return None;
        }
        let blocks = (0..bw * bh)
            .map(|i| int(4 + i))
            .collect::<Option<Vec<_>>>()?;
        Some(WaterMask {
            cells_w: cw as i32,
            cells_h: ch as i32,
            blocks_w: bw,
            blocks,
            atlas_w,
            atlas,
            rows: map_h as f32,
        })
    }

    /// Whether world point `(x, y)` (metres) is water.
    pub fn is_water(&self, x: f64, y: f64) -> bool {
        let fx = (x as f32 / 200.0) * 4.0;
        let fy = ((self.rows - 1.0) - y as f32 / 200.0) * 4.0;
        let cell = |f: f32| (f + if f < 0.0 { -0.9999 } else { 0.0001 }) as i32;
        let (ix0, iy0) = (cell(fx), cell(fy));
        let ix = ix0.clamp(0, self.cells_w - 1);
        let iy = iy0.clamp(0, self.cells_h - 1);
        let clamped = ix != ix0 || iy != iy0;
        let Some(&tile) = self
            .blocks
            .get((iy >> 5) as usize * self.blocks_w + (ix >> 5) as usize)
        else {
            return false;
        };
        match tile {
            0 => return true,
            1 => return false,
            _ => {}
        }
        let per_row = self.atlas_w / 32;
        let (tx, ty) = (
            (tile as usize % per_row * 32) as f32,
            (tile as usize / per_row * 32) as f32,
        );
        let within = |f: f32, i: i32| {
            if clamped {
                let m = f % 32.0;
                if m < 0.0 {
                    m + 32.0
                } else {
                    m
                }
            } else {
                f - (i & !31) as f32
            }
        };
        let (u, v) = (within(fx, ix), within(fy, iy));
        let sx = ((u * (30.0 / 31.0) + tx) * 256.0) as i32;
        let sy = ((v * (30.0 / 31.0) + ty) * 256.0) as i32;
        let (cx, cy) = ((sx >> 8) as usize, (sy >> 8) as usize);
        let at = |c: usize, r: usize| self.atlas.get(r * self.atlas_w + c).copied().unwrap_or(255);
        let (a, b) = (at(cx, cy), at(cx + 1, cy));
        let (c, d) = (at(cx, cy + 1), at(cx + 1, cy + 1));
        if a == b && a == c && a == d {
            return a < 128;
        }
        let (fu, fv) = ((sx & 255) as i64, (sy & 255) as i64);
        let top = (b as i64 - a as i64) * fu + a as i64 * 255;
        let bottom = (d as i64 - c as i64) * fu + c as i64 * 255;
        // The runtime keeps the low byte of the result.
        ((((bottom - top) * fv + top * 255) >> 16) as u8) < 128
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(cw: u32, ch: u32, blocks: &[u32]) -> Vec<u8> {
        let mut t = Vec::new();
        for v in [cw, ch, 1, 1].iter().chain(blocks) {
            t.extend(v.to_be_bytes());
        }
        t
    }

    #[test]
    fn whole_blocks_and_tiles() {
        // An 8 × 8 pixel map: one block of 32 × 32 cells.
        let water = WaterMask::new(&table(32, 32, &[0]), 64, vec![255; 64 * 32], 8, 8).unwrap();
        assert!(water.is_water(100.0, 100.0));
        let land = WaterMask::new(&table(32, 32, &[1]), 64, vec![0; 64 * 32], 8, 8).unwrap();
        assert!(!land.is_water(100.0, 100.0));
        // Tile 1 of the atlas is never used for "1"; tile 2 needs a 3-tile-wide atlas row.
        let mut atlas = vec![255u8; 96 * 32];
        // Tile 2 (columns 64..96): water in its left half.
        for r in 0..32 {
            for c in 64..80 {
                atlas[r * 96 + c] = 0;
            }
        }
        let m = WaterMask::new(&table(32, 32, &[2]), 96, atlas, 8, 8).unwrap();
        // x = 100 m is cell 2 of 32: left half.
        assert!(m.is_water(100.0, 800.0));
        // x = 1500 m is cell 30: right half.
        assert!(!m.is_water(1500.0, 800.0));
    }

    #[test]
    fn sizes_must_match_the_height_map() {
        assert!(WaterMask::new(&table(32, 32, &[0]), 64, vec![0; 64 * 32], 9, 8).is_none());
    }
}
