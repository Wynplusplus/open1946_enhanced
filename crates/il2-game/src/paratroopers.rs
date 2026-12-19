//! Crews who bailed out (docs/behavior/damage.md, "Paratroopers"): free fall, the canopy, the
//! landing, running and lying, drawn with the install's vertex-animated meshes.

use glam::{DQuat, DVec3, Mat4};
use il2_render::scene::Loader;
use il2_render::{GpuMesh, InstanceRaw, InstancedDraw, MeshData, Renderer};
use il2_vfs::Vfs;
use std::ops::Range;

/// The meshes: blue troopers, red troopers, canopies.
const MESHES: [&str; 3] = [
    "3do/humans/Paratroopers/Germany/mono.sim",
    "3do/humans/Paratroopers/Russia/mono.sim",
    "3do/humans/Paratroopers/Chute/mono.sim",
];

/// Frames loaded per mesh (the last frame of each mesh repeats past its end).
const TROOPER_FRAMES: usize = 135;
const CHUTE_FRAMES: usize = 123;

pub struct Paratroopers {
    data: Option<MeshData>,
    gpu: Option<GpuMesh>,
    /// Per mesh, per frame: its batches in the mesh data.
    frames: [Vec<Range<usize>>; 3],
    pub list: Vec<Trooper>,
    /// Crew members out this tick, placed at the next step: position, orientation, velocity,
    /// side.
    pending: Vec<(u64, DVec3, DQuat, DVec3, u8)>,
    next_id: u64,
    rng: u64,
}

#[derive(Clone, Debug)]
pub struct Trooper {
    pub id: u64,
    pub pos: DVec3,
    pub vel: DVec3,
    /// 0 blue (the German mesh), 1 red.
    kind: usize,
    state: u8,
    /// Seconds into the current state.
    t: f64,
    /// Seconds since the bail-out.
    age: f64,
    start: DQuat,
    /// Upright, facing the aircraft's heading.
    face: DQuat,
    open_h: f64,
    run_cycles: u32,
    dead_pose: u8,
    /// Seconds left before he is gone (once on the ground).
    gone_in: Option<f64>,
    /// The canopy: its state (0 opening, 1 collapsing) and time, once out.
    chute: Option<(u8, f64)>,
}

fn range(a: usize, b: usize, t: f64) -> usize {
    a + ((b - a) as f64 * t.clamp(0.0, 1.0)).round() as usize
}

impl Trooper {
    /// The trooper's frame now.
    fn frame(&self) -> usize {
        let p = |len: f64| self.t / len;
        match self.state {
            0 => range(0, 19, p(0.633)),
            1 => range(19, 34, p(0.5)),
            2 | 3 => range(34, 54, p(0.666)),
            4 => range(55, 77, (self.t % 0.733) / 0.733),
            5 => range(77, 109, p(1.066)),
            6 => range(109, 128, p(0.633)),
            _ => 129 + self.dead_pose as usize,
        }
    }

    fn chute_frame(&self) -> Option<usize> {
        let (st, t) = self.chute?;
        Some(match st {
            0 => range(0, 35, t / 1.166),
            _ => range(35, 76, t / 1.366),
        })
    }

    fn orientation(&self) -> DQuat {
        if self.state == 0 && self.age < 2.5 {
            self.start.slerp(self.face, self.age / 2.5)
        } else {
            self.face
        }
    }

    /// One step of `dt` seconds over ground heights `ground`, water `water`; `rnd` gives
    /// uniform draws in 0…1. False once he is gone.
    fn step(
        &mut self,
        dt: f64,
        ground: &dyn Fn(f64, f64) -> f64,
        water: &dyn Fn(f64, f64) -> bool,
        rnd: &mut dyn FnMut() -> f64,
    ) -> bool {
        self.t += dt;
        self.age += dt;
        if let Some((st, t)) = self.chute.as_mut() {
            *t += dt;
            if *st == 1 && *t >= 1.366 {
                self.chute = None;
            }
        }
        if let Some(g) = self.gone_in.as_mut() {
            *g -= dt;
            if *g <= 0.0 {
                return false;
            }
        }
        let g = ground(self.pos.x, self.pos.y);
        match self.state {
            0..=3 => {
                if self.state == 0
                    && self.age >= 2.5
                    && self.pos.z - g <= self.open_h
                    && self.vel.z < -5.0
                {
                    self.state = 1;
                    self.t = 0.0;
                    self.chute = Some((0, 0.0));
                }
                if self.state == 1 && self.t >= 0.5 {
                    self.state = 2;
                    self.t = 0.0;
                }
                self.pos += self.vel * dt;
                self.vel.z -= 9.81 * dt;
                let k = if self.state == 2 { 0.01 } else { 0.001 };
                self.vel.x -= self.vel.x.signum() * k * self.vel.x * self.vel.x * dt;
                self.vel.y -= self.vel.y.signum() * k * self.vel.y * self.vel.y * dt;
                let limit = if self.state == 2 { 5.0 } else { 50.0 };
                if -self.vel.z > limit {
                    self.vel.z += (-self.vel.z - limit).min(20.0 * dt);
                }
                if self.pos.z <= g {
                    let hard = self.vel.length() > 10.5;
                    let f = self.face * DVec3::X;
                    self.vel = DVec3::new(f.x, f.y, 0.0).normalize_or_zero() * 6.545_454_5;
                    self.pos.z = g;
                    self.t = 0.0;
                    if hard {
                        self.state = 7;
                        self.dead_pose = (rnd() * 4.0).min(3.0) as u8;
                        self.gone_in = Some(25.0 + rnd() * 10.0);
                    } else {
                        self.state = 4;
                    }
                    if let Some(c) = self.chute.as_mut() {
                        *c = (1, 0.0);
                    }
                }
            }
            4 | 5 => {
                self.pos += self.vel * dt;
                self.pos.z = ground(self.pos.x, self.pos.y);
                if water(self.pos.x, self.pos.y) {
                    self.pos.z -= 0.5 * dt;
                }
                if self.state == 4 && self.t >= 0.733 * self.run_cycles as f64 {
                    self.state = 5;
                    self.t = 0.0;
                } else if self.state == 5 && self.t >= 1.066 {
                    self.state = 6;
                    self.t = 0.0;
                    self.gone_in = Some(25.0 + rnd() * 10.0);
                }
            }
            _ => {
                self.pos.z = g - if water(self.pos.x, self.pos.y) {
                    3.0
                } else {
                    0.0
                };
            }
        }
        true
    }
}

impl Paratroopers {
    /// Loads every frame of the trooper and canopy meshes.
    pub fn load(vfs: &Vfs) -> Self {
        let mut loader = Loader::new(vfs);
        let mut data = MeshData::default();
        let mut frames: [Vec<Range<usize>>; 3] = Default::default();
        for (m, path) in MESHES.iter().enumerate() {
            let n = if m == 2 { CHUTE_FRAMES } else { TROOPER_FRAMES };
            for f in 0..n {
                loader.frame = f;
                match loader.append_hier(&mut data, path, false) {
                    Ok(b) => frames[m].push(b),
                    Err(_) => break,
                }
            }
        }
        data.textures = loader.take_images();
        Paratroopers {
            data: Some(data),
            gpu: None,
            frames,
            list: Vec::new(),
            pending: Vec::new(),
            next_id: 1,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }

    pub fn upload(&mut self, r: &Renderer) {
        if let Some(d) = self.data.take() {
            if !d.vertices.is_empty() {
                self.gpu = Some(r.upload(&d));
            }
        }
    }

    /// A crew member leaves the aircraft at `pos` turned as `ori`, with `vel`, of side `army`
    /// (1 red, 2 blue); he appears at the next step. Returns his id.
    pub fn add(&mut self, pos: DVec3, ori: DQuat, vel: DVec3, army: u8) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.push((id, pos, ori, vel, army));
        id
    }

    /// Where trooper `id` is, while he is about.
    pub fn position(&self, id: u64) -> Option<DVec3> {
        if let Some(p) = self.pending.iter().find(|p| p.0 == id) {
            return Some(p.1);
        }
        self.list.iter().find(|p| p.id == id).map(|p| p.pos)
    }

    /// Places a trooper; `ground` is the height under him.
    fn spawn(&mut self, id: u64, pos: DVec3, ori: DQuat, vel: DVec3, army: u8, ground: f64) {
        let mut rnd = || self.uniform();
        let h = pos.z - ground;
        let open_h = if h <= 500.0 {
            500.0
        } else if h >= 4000.0 {
            2000.0
        } else {
            500.0 + 1500.0 * (h - 500.0) / 3500.0
        } * (1.0 + 0.2 * rnd());
        let run_cycles = 6 + (rnd() * 7.0).min(6.0) as u32;
        let f = ori * DVec3::X;
        let yaw = f.y.atan2(f.x);
        self.list.push(Trooper {
            id,
            pos,
            vel,
            kind: if army == 2 { 0 } else { 1 },
            state: 0,
            t: 0.0,
            age: 0.0,
            start: ori,
            face: DQuat::from_rotation_z(yaw),
            open_h,
            run_cycles,
            dead_pose: 0,
            gone_in: None,
            chute: None,
        });
    }

    fn uniform(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn step(
        &mut self,
        dt: f64,
        ground: &dyn Fn(f64, f64) -> f64,
        water: &dyn Fn(f64, f64) -> bool,
    ) {
        for (id, pos, ori, vel, army) in std::mem::take(&mut self.pending) {
            self.spawn(id, pos, ori, vel, army, ground(pos.x, pos.y));
        }
        let mut list = std::mem::take(&mut self.list);
        list.retain_mut(|p| {
            let mut rnd = || self.uniform();
            p.step(dt, ground, water, &mut rnd)
        });
        self.list = list;
    }

    /// Appends the troopers' and canopies' instances (relative to `eye`) and their draws.
    pub fn gather<'a>(&'a self, eye: DVec3, out: &mut Vec<InstanceRaw>) -> Vec<InstancedDraw<'a>> {
        let Some(mesh) = &self.gpu else {
            return Vec::new();
        };
        let mut draws = Vec::new();
        let mut push = |m: usize, frame: usize, xf: Mat4, out: &mut Vec<InstanceRaw>| {
            let Some(b) = self.frames[m]
                .get(frame)
                .or_else(|| self.frames[m].last())
                .cloned()
            else {
                return;
            };
            let start = out.len() as u32;
            out.push(InstanceRaw::from_mat4(xf));
            draws.push(InstancedDraw {
                mesh,
                batches: b,
                level: 0,
                instances: start..out.len() as u32,
            });
        };
        for p in &self.list {
            if p.pos.distance_squared(eye) > 6000.0 * 6000.0 {
                continue;
            }
            let xf =
                Mat4::from_rotation_translation(p.orientation().as_quat(), (p.pos - eye).as_vec3());
            push(p.kind, p.frame(), xf, out);
            if let Some(f) = p.chute_frame() {
                push(2, f, xf, out);
            }
        }
        draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fall(from: f64, vel: DVec3) -> (Trooper, f64, bool) {
        let mut ps = Paratroopers {
            data: None,
            gpu: None,
            frames: Default::default(),
            list: Vec::new(),
            pending: Vec::new(),
            next_id: 1,
            rng: 7,
        };
        ps.spawn(1, DVec3::new(0.0, 0.0, from), DQuat::IDENTITY, vel, 1, 0.0);
        let mut t = 0.0;
        let mut opened = false;
        while ps.list[0].state < 4 && ps.list[0].state != 7 && t < 2000.0 {
            ps.step(0.03, &|_, _| 0.0, &|_, _| false);
            opened |= ps.list[0].chute.is_some();
            t += 0.03;
        }
        (ps.list[0].clone(), t, opened)
    }

    /// From 3000 m the canopy opens around 1570–1890 m and he lands at 5 m/s, alive.
    #[test]
    fn bail_out_and_land() {
        let (p, t, opened) = fall(3000.0, DVec3::new(100.0, 0.0, 0.0));
        assert!(opened);
        assert_eq!(p.state, 4, "landed running");
        assert!((1571.0..=1886.0).contains(&p.open_h), "{}", p.open_h);
        // Free fall to the opening height, then ~5 m/s.
        assert!(t > p.open_h / 5.0 && t < p.open_h / 5.0 + 60.0, "{t}");
        // The horizontal speed has bled away.
        assert!(p.pos.x > 100.0 && p.pos.x < 2000.0, "{}", p.pos.x);
    }

    /// Too low for the canopy to open in time: he hits the ground hard.
    #[test]
    fn too_low() {
        let (p, _, _) = fall(30.0, DVec3::ZERO);
        assert_eq!(p.state, 7);
    }
}
