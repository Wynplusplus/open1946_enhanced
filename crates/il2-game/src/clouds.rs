//! Clouds (docs/behavior/weather.md "Clouds"). The original's cloud engine is native; OpenIL2
//! draws its own layer from the install's data: `effects/clouds/cloudata.cld` gives a field of
//! cloud placements and the clouds' puffs, `effects/clouds/Cloud.mat` the puff picture. The
//! field repeats in 4000 m squares (as the native engine's grid) at the mission's CloudHeight;
//! the mission's CloudType decides how many of the field's clouds form and how dark they are.

use glam::{DVec3, Mat4, Quat, Vec3};
use il2_render::scene::Loader;
use il2_render::{GpuMesh, InstanceRaw, InstancedDraw, MeshData};

/// One cloud of the field: where in its square (m), its turn (unit vector), its scale.
struct Placement {
    at: (f64, f64, f64),
    dir: (f64, f64),
    scale: f64,
}

/// The cloud field itself: where the puffs are, for drawing and for sight.
pub struct Sky {
    field: Vec<Placement>,
    /// Per cloud shape: its puffs (x, y, z, radius) in metres.
    shapes: Vec<Vec<(f64, f64, f64, f64)>>,
    /// Cloud base (m), how many of the field's clouds form.
    base: f64,
    count: usize,
    /// The heights (m) the puffs can reach, their size included.
    band: (f64, f64),
}

pub struct Clouds {
    pub sky: std::sync::Arc<Sky>,
    pub data: Option<MeshData>,
    batch: usize,
    gpu: Option<GpuMesh>,
    shade: f32,
}

/// A puff's radius for sight: half the drawn quad (`gather`).
const PUFF: f64 = 1.6;
/// How far sight carries through cloud (m): visibility falls to 1/e over this much puff.
const THROUGH: f64 = 150.0;

impl Sky {
    /// Every puff (centre, radius) in the squares that the box `lo`…`hi` (x, y) touches.
    fn puffs(&self, lo: (f64, f64), hi: (f64, f64), mut f: impl FnMut(DVec3, f64)) {
        let sq = |v: f64| (v / SQUARE).floor() as i64;
        for gy in sq(lo.1)..=sq(hi.1) {
            for gx in sq(lo.0)..=sq(hi.0) {
                let ox = (gx as f64 + 0.5) * SQUARE;
                let oy = (gy as f64 + 0.5) * SQUARE;
                // Which of the field's clouds form here, and in which shape, varies by square.
                let h = (gx.wrapping_mul(73856093) ^ gy.wrapping_mul(19349663)) as u64;
                for k in 0..self.count {
                    let p = &self.field[(k + h as usize) % self.field.len()];
                    let shape = &self.shapes[(k + (h >> 8) as usize) % self.shapes.len()];
                    let (dx, dy) = p.dir;
                    for &(x, y, z, r) in shape {
                        let (x, y) = (x * p.scale, y * p.scale);
                        let pos = DVec3::new(
                            ox + p.at.0 + x * dx - y * dy,
                            oy + p.at.1 + x * dy + y * dx,
                            self.base + p.at.2 + z * p.scale,
                        );
                        f(pos, r * p.scale);
                    }
                }
            }
        }
    }

    /// How much of the view from `a` to `b` gets through the clouds, 0…1 (OpenIL2's own stand-in
    /// for `EffClouds.getVisibility`, which reads the renderer's screen grid): e^(−d/150 m) for
    /// the length `d` of the line inside puffs.
    pub fn visibility(&self, a: DVec3, b: DVec3) -> f64 {
        let (lo, hi) = self.band;
        if (a.z < lo && b.z < lo) || (a.z > hi && b.z > hi) {
            return 1.0;
        }
        // Only the part of the line within the band can meet a puff.
        let clip = |t: f64| a.lerp(b, t.clamp(0.0, 1.0));
        let dz = b.z - a.z;
        let (t0, t1) = if dz.abs() < 1e-9 {
            (0.0, 1.0)
        } else {
            let (u, v) = ((lo - a.z) / dz, (hi - a.z) / dz);
            (u.min(v).max(0.0), u.max(v).min(1.0))
        };
        let (p, q) = (clip(t0), clip(t1));
        let seg = q - p;
        let len2 = seg.length_squared();
        let mut inside = 0.0;
        self.puffs(
            (p.x.min(q.x) - 400.0, p.y.min(q.y) - 400.0),
            (p.x.max(q.x) + 400.0, p.y.max(q.y) + 400.0),
            |c, r| {
                let r = r * PUFF;
                // The chord of the line through the ball.
                let t = if len2 > 0.0 {
                    ((c - p).dot(seg) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let d2 = (p + seg * t - c).length_squared();
                if d2 < r * r {
                    let half = (r * r - d2).sqrt();
                    let len = len2.sqrt();
                    let (s0, s1) = (t * len - half, t * len + half);
                    inside += s1.min(len) - s0.max(0.0);
                }
            },
        );
        (-inside.max(0.0) / THROUGH).exp()
    }
}

/// The square the field repeats in (m), and how far squares are drawn.
const SQUARE: f64 = 4000.0;
const RANGE: i64 = 5;

impl Clouds {
    /// The clouds of `cloud_type` (0 clear … 6 thunderstorm) at `height`, or `None` when clear or
    /// the data is missing.
    pub fn load(vfs: &il2_vfs::Vfs, cloud_type: i32, height: f64) -> Option<Clouds> {
        if cloud_type <= 0 {
            return None;
        }
        let text: String = vfs
            .read("effects/clouds/cloudata.cld")
            .ok()?
            .iter()
            .map(|&b| b as char)
            .collect();
        let (mut field, mut shapes) = (Vec::new(), Vec::new());
        let mut section = String::new();
        for line in text.lines() {
            let t = line.split("//").next().unwrap_or("").trim();
            if t.starts_with('[') {
                section = t.trim_matches(['[', ']']).to_ascii_lowercase();
                if section.starts_with("clou") {
                    shapes.push(Vec::new());
                }
                continue;
            }
            let v: Vec<f64> = t
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            if section.starts_with("field") && v.len() >= 7 {
                field.push(Placement {
                    // The field's coordinates are in tens of metres.
                    at: (v[0] * 10.0, v[1] * 10.0, v[2] * 10.0),
                    dir: (v[3], v[4]),
                    scale: v[6],
                });
            } else if section.starts_with("clou") && v.len() >= 4 {
                if let Some(s) = shapes.last_mut() {
                    s.push((v[0], v[1], v[2], v[3]));
                }
            }
        }
        if field.is_empty() || shapes.is_empty() {
            return None;
        }
        let mut loader = Loader::new(vfs);
        let mut mesh = MeshData::default();
        let batch = loader.append_quad(&mut mesh, "effects/clouds/Cloud.mat")?;
        mesh.textures = loader.take_images();
        mesh.node_count = mesh.node_count.max(1);
        let t = cloud_type.clamp(1, 6) as usize;
        // Good, hazy, poor, blind, rain, thunder: more of the field and darker.
        let count = [0, 3, 6, 9, 13, 13, 13][t].min(field.len());
        let shade = [1.0, 1.0, 0.95, 0.85, 0.75, 0.6, 0.5][t];
        let reach = |f: fn(f64, f64) -> f64, init: f64| {
            field.iter().fold(init, |acc, p| {
                shapes.iter().flatten().fold(acc, |acc, &(_, _, z, r)| {
                    f(
                        acc,
                        p.at.2
                            + z * p.scale
                            + if init < 0.0 { 1.0 } else { -1.0 } * r * p.scale * PUFF,
                    )
                })
            })
        };
        let band = (
            height + reach(f64::min, f64::MAX),
            height + reach(f64::max, f64::MIN),
        );
        Some(Clouds {
            sky: std::sync::Arc::new(Sky {
                field,
                shapes,
                base: height,
                count,
                band,
            }),
            data: Some(mesh),
            batch,
            gpu: None,
            shade,
        })
    }

    pub fn upload(&mut self, r: &il2_render::Renderer) {
        if let Some(d) = self.data.take() {
            self.gpu = Some(r.upload(&d));
        }
    }

    /// The puffs around `eye` as camera-facing quads.
    pub fn gather(&self, eye: DVec3, out: &mut Vec<InstanceRaw>) -> Option<InstancedDraw<'_>> {
        let mesh = self.gpu.as_ref()?;
        let start = out.len() as u32;
        let reach = RANGE as f64 * SQUARE;
        // The lit sprite comes out darker than the sky: brightened, capped at white.
        let v = (self.shade * 1.3).min(1.0);
        let c = [v, v, v, 0.9];
        self.sky.puffs(
            (eye.x - reach, eye.y - reach),
            (eye.x + reach, eye.y + reach),
            |pos, r| {
                let rel = (pos - eye).as_vec3();
                if rel.length_squared() > (reach as f32).powi(2) {
                    return;
                }
                let to_cam = (-rel).normalize_or(Vec3::Z);
                let rot = Quat::from_rotation_arc(Vec3::X, to_cam);
                // Puffs overlap into one mass (OpenIL2's look; the original's sprite sizes are
                // native).
                let size = (2.0 * PUFF * r) as f32;
                let m = Mat4::from_scale_rotation_translation(Vec3::splat(size), rot, rel);
                out.push(InstanceRaw::colored(m, c));
            },
        );
        Some(InstancedDraw {
            mesh,
            batches: self.batch..self.batch + 1,
            level: 0,
            instances: start..out.len() as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sight_through_puffs() {
        let sky = Sky {
            field: vec![Placement {
                at: (0.0, 0.0, 0.0),
                dir: (1.0, 0.0),
                scale: 1.0,
            }],
            shapes: vec![vec![(0.0, 0.0, 0.0, 100.0)]],
            base: 1000.0,
            count: 1,
            band: (840.0, 1160.0),
        };
        // The puff sits at the middle of square (0, 0): (2000, 2000, 1000), 160 m across.
        let c = DVec3::new(2000.0, 2000.0, 1000.0);
        let through = sky.visibility(c - DVec3::X * 1000.0, c + DVec3::X * 1000.0);
        assert!((through - (-320.0f64 / THROUGH).exp()).abs() < 1e-6);
        // Beside it, and above the band: clear.
        let beside = c + DVec3::Y * 500.0;
        assert_eq!(
            sky.visibility(beside - DVec3::X * 1000.0, beside + DVec3::X * 1000.0),
            1.0
        );
        assert_eq!(
            sky.visibility(c + DVec3::Z * 500.0, c + DVec3::new(900.0, 0.0, 600.0)),
            1.0
        );
    }
}
