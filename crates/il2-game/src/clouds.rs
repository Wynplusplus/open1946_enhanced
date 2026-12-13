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

pub struct Clouds {
    field: Vec<Placement>,
    /// Per cloud shape: its puffs (x, y, z, radius) in metres.
    shapes: Vec<Vec<(f64, f64, f64, f64)>>,
    pub data: Option<MeshData>,
    batch: usize,
    gpu: Option<GpuMesh>,
    /// Cloud base (m), how many of the field's clouds form, their shade.
    base: f64,
    count: usize,
    shade: f32,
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
        Some(Clouds {
            field,
            shapes,
            data: Some(mesh),
            batch,
            gpu: None,
            base: height,
            count,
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
        let (cx, cy) = (
            (eye.x / SQUARE).floor() as i64,
            (eye.y / SQUARE).floor() as i64,
        );
        // The lit sprite comes out darker than the sky: brightened, capped at white.
        let v = (self.shade * 1.3).min(1.0);
        let c = [v, v, v, 0.9];
        for gy in cy - RANGE..=cy + RANGE {
            for gx in cx - RANGE..=cx + RANGE {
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
                        let rel = (pos - eye).as_vec3();
                        if rel.length_squared() > (RANGE as f32 * SQUARE as f32).powi(2) {
                            continue;
                        }
                        let to_cam = (-rel).normalize_or(Vec3::Z);
                        let rot = Quat::from_rotation_arc(Vec3::X, to_cam);
                        // Puffs overlap into one mass (OpenIL2's look; the original's sprite
                        // sizes are native).
                        let size = (3.2 * r * p.scale) as f32;
                        let m = Mat4::from_scale_rotation_translation(Vec3::splat(size), rot, rel);
                        out.push(InstanceRaw::colored(m, c));
                    }
                }
            }
        }
        Some(InstancedDraw {
            mesh,
            batches: self.batch..self.batch + 1,
            level: 0,
            instances: start..out.len() as u32,
        })
    }
}
