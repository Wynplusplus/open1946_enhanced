//! The pilot's cockpit: mesh, eye point and instruments driven by the cockpit's own code
//! (`docs/behavior/cockpit.md`).

use glam::{DVec3, Mat4, Vec3, Vec4};
use il2_data::anim::Instruments;
use il2_fm::Sim;
use il2_render::scene::{Loader, NodeMotion, Rig};
use il2_render::MeshData;
use il2_vfs::Vfs;
use std::collections::HashMap;

/// What the cockpit can see of one gun.
pub struct GunReading<'a> {
    pub hook: &'a str,
    pub ammo: i32,
    pub firing: bool,
    pub trigger: i32,
}

pub struct Cockpit {
    /// The mesh with every node, hidden ones included (taken when uploading).
    pub mesh: Option<MeshData>,
    /// The pilot's eye (`CAMERA` hook) in body coordinates.
    pub eye: Vec3,
    rig: Rig,
    /// Node visibility, starting from the hierarchy's `Hidden` flags.
    visible: Vec<bool>,
    instruments: Option<Instruments>,
    acc: f64,
    prev_vel: Option<DVec3>,
    accel: DVec3,
    /// The rear-view mirror's surface, if the cockpit has one.
    pub mirror: Option<Mirror>,
    /// Which of the aircraft's parts show (`hierMesh().isChunkVisible`): the cockpit code shows
    /// its own copies of wings and other parts at the aircraft's damage level.
    pub chunks: Vec<(String, bool)>,
    /// The `CAMERA` hook: its node and its frame in that node.
    camera: Option<(usize, Mat4)>,
    /// The `CAMERAAIM` hook (a bomb sight's eyepiece) in body coordinates, the cockpit at
    /// rest (the original takes it in the constructor, before anything moves).
    sight: Option<Mat4>,
    /// The `CAMERAUP` hook (the head raised over an open canopy, `cockpitUp`) in body
    /// coordinates, the cockpit at rest.
    pub up: Option<Vec3>,
    /// Looking through the sight (`bEntered`).
    pub sighting: bool,
    /// More values for the cockpit's code (`fm.actor.fSightCurForwardAngle`…).
    pub extra: Vec<(&'static str, f64)>,
    /// The last pose before hidden nodes were dropped.
    posed: Vec<Mat4>,
}

/// A cockpit mirror's surface triangles (material `MIRROR`): positions in their node's frame,
/// texture coordinates and node index (`docs/behavior/cockpit.md`, "Mirror").
#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub vertices: Vec<(Vec3, glam::Vec2, u32)>,
    pub triangles: Vec<[usize; 3]>,
}

/// How far the mirror camera sits from the glass, relative to the eye's distance (`Cockpit`'s
/// mirror camera: 0.45, a wider view than a flat mirror).
const MIRROR_EYE_SCALE: f32 = 0.45;

impl Mirror {
    /// The mirror geometry of a cockpit mesh, from the batches using its mirror texture.
    pub fn of(mesh: &MeshData) -> Option<Self> {
        let tex = mesh.mirror_texture?;
        let mut m = Mirror::default();
        let mut index = std::collections::HashMap::new();
        for b in mesh.batches.iter().filter(|b| b.texture == tex) {
            let ids = &mesh.indices[b.first as usize..(b.first + b.count) as usize];
            for t in ids.chunks_exact(3) {
                let tri = [0, 1, 2].map(|k| {
                    *index.entry(t[k]).or_insert_with(|| {
                        let v = mesh.vertices[t[k] as usize];
                        m.vertices
                            .push((Vec3::from(v.pos), glam::Vec2::from(v.uv), v.node));
                        m.vertices.len() - 1
                    })
                });
                m.triangles.push(tri);
            }
        }
        (!m.triangles.is_empty()).then_some(m)
    }

    /// The view-projection of the mirror's image: eye-relative world coordinates to the clip
    /// space of a picture laid out like the mirror's texture, so each point of the glass shows
    /// what the pilot (at the origin) would see in it. `xf` places the cockpit, `nodes` are its
    /// posed node transforms; `None` when the mirror is hidden or faces away.
    pub fn view_proj(&self, xf: Mat4, nodes: &[Mat4], far: f32) -> Option<Mat4> {
        let pts: Vec<Vec3> = self
            .vertices
            .iter()
            .map(|(p, _, n)| {
                let m = xf * nodes.get(*n as usize).copied().unwrap_or(Mat4::IDENTITY);
                (m != Mat4::ZERO && xf != Mat4::ZERO).then(|| m.transform_point3(*p))
            })
            .collect::<Option<_>>()?;
        let mut normal = Vec3::ZERO;
        for t in &self.triangles {
            normal += (pts[t[1]] - pts[t[0]]).cross(pts[t[2]] - pts[t[0]]);
        }
        let centre = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
        let mut n = normal.try_normalize()?;
        // The glass faces the pilot.
        if n.dot(-centre) < 0.0 {
            n = -n;
        }
        let ex = n.any_orthonormal_vector();
        let ey = n.cross(ex);
        let local = |p: Vec3| {
            let d = p - centre;
            Vec3::new(d.dot(ex), d.dot(ey), d.dot(n))
        };
        // Texture coordinates as an affine function of the position on the glass.
        let (mut ata, mut atu, mut atv) = (glam::Mat3::ZERO, Vec3::ZERO, Vec3::ZERO);
        for ((_, uv, _), p) in self.vertices.iter().zip(&pts) {
            let l = local(*p);
            let r = Vec3::new(l.x, l.y, 1.0);
            ata += glam::Mat3::from_cols(r * r.x, r * r.y, r * r.z);
            atu += r * uv.x;
            atv += r * uv.y;
        }
        if ata.determinant().abs() < 1e-12 {
            return None;
        }
        let inv = ata.inverse();
        let (fu, fv) = (inv * atu, inv * atv);
        let e = local(Vec3::ZERO);
        if e.z <= 1e-3 {
            return None;
        }
        // The camera: the eye mirrored behind the glass, drawn in towards it.
        let c = Vec3::new(e.x, e.y, -e.z) * MIRROR_EYE_SCALE;
        // Through the camera, a point p meets the glass at q with q·w = p.z·c − c.z·p,
        // w = p.z − c.z (rows act on the glass-frame point (x, y, z, 1)).
        let w = Vec4::new(0.0, 0.0, 1.0, -c.z);
        let qx = Vec4::new(-c.z, 0.0, c.x, 0.0);
        let qy = Vec4::new(0.0, -c.z, c.y, 0.0);
        let u = qx * fu.x + qy * fu.y + w * fu.z;
        let v = qx * fv.x + qy * fv.y + w * fv.z;
        let depth = (far - c.z) / far;
        let proj = Mat4::from_cols(u * 2.0 - w, w - v * 2.0, Vec4::new(0.0, 0.0, depth, 0.0), w)
            .transpose();
        let to_glass = Mat4::from_cols(ex.extend(0.0), ey.extend(0.0), n.extend(0.0), Vec4::W)
            .transpose()
            * Mat4::from_translation(-centre);
        Some(proj * to_glass)
    }
}

impl Cockpit {
    /// `aircraft_him` is the aircraft's own model, whose skin materials the cockpit shows.
    pub fn load(
        vfs: &Vfs,
        classes: &il2_data::Classes,
        class: &str,
        aircraft_him: &str,
        paint: &crate::world::Paint,
        skin: Option<&il2_render::render::Image>,
    ) -> Option<Cockpit> {
        let (cockpit_class, path) = classes.cockpit(class)?;
        Self::load_class(
            vfs,
            classes,
            &cockpit_class,
            &path,
            aircraft_him,
            paint,
            skin,
        )
    }

    /// Loads one crew station: cockpit class `cockpit_class` with hierarchy `path`.
    pub fn load_class(
        vfs: &Vfs,
        classes: &il2_data::Classes,
        cockpit_class: &str,
        path: &str,
        aircraft_him: &str,
        paint: &crate::world::Paint,
        skin: Option<&il2_render::render::Image>,
    ) -> Option<Cockpit> {
        let (cockpit_class, path) = (cockpit_class.to_owned(), path.to_owned());
        let mut loader = Loader::new(vfs);
        // Markings on the parts of the aircraft the cockpit carries (wings), as outside.
        loader.paint = paint.clone();
        loader.skin = skin.cloned();
        // The aircraft's skin, as it's loaded for the outside view.
        loader.season = Some("summer".into());
        loader.skip_suffix = Some("_night".into());
        // Cockpits ship 1×1 placeholders for the skin materials and take the aircraft's at run
        // time (`materialReplace("Gloss1D0o", …)`).
        let dir = &aircraft_him[..aircraft_him.rfind('/').map_or(0, |i| i + 1)];
        for kind in ["Gloss", "Matt"] {
            for n in 1..=2 {
                for d in 0..=2 {
                    let name = format!("{kind}{n}D{d}o");
                    loader
                        .replace
                        .insert(name.to_ascii_lowercase(), format!("{dir}{name}.mat"));
                }
            }
        }
        for d in 0..=2 {
            loader
                .replace
                .insert(format!("overlayd{d}o"), format!("{dir}OverlayD{d}o.mat"));
        }
        let mut mesh = loader.load_hier(&path, true).ok()?;
        mesh.textures = loader.take_images();
        if std::env::var_os("IL2_TRACE").is_some() {
            for w in &loader.warnings {
                eprintln!("cockpit {path}: {w}");
            }
        }
        let eye = loader
            .hier_hooks(&path)
            .ok()?
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("CAMERA"))
            .map(|(_, p)| p)?;
        let rig = loader.hier_rig(&path).ok()?;
        // A hook's node and frame in it: a gunner's view turns with the turret.
        let owners = loader.hier_hook_owners(&path).unwrap_or_default();
        let frames = loader
            .hier_hook_frames(&path, &vec![Mat4::IDENTITY; rig.names.len()])
            .unwrap_or_default();
        let hook = |name: &str| {
            let (_, node) = owners.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
            let i = rig.find(node)?;
            let (_, local) = frames.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
            Some((i, *local))
        };
        let camera = hook("CAMERA");
        let rest = rig.pose(&vec![None; rig.names.len()]);
        let sight = hook("CAMERAAIM").map(|(i, local)| rest[i] * local);
        let up = loader.hier_hooks(&path).ok().and_then(|h| {
            h.into_iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("CAMERAUP"))
                .map(|(_, p)| p)
        });
        let hier = il2_formats::him::Hier::parse(&vfs.read(&path).ok()?).ok()?;
        let visible = hier.nodes.iter().map(|n| !n.hidden).collect();
        let instruments = Instruments::new(classes.cockpit_pool(&cockpit_class));
        if let Some(e) = instruments.as_ref().and_then(|i| i.error.as_ref()) {
            eprintln!("cockpit {cockpit_class}: {e}");
        }
        let mirror = Mirror::of(&mesh);
        Some(Cockpit {
            chunks: Vec::new(),
            mirror,
            mesh: Some(mesh),
            eye,
            rig,
            visible,
            instruments,
            acc: 0.0,
            prev_vel: None,
            accel: DVec3::ZERO,
            camera,
            sight,
            up,
            sighting: false,
            extra: Vec::new(),
            posed: Vec::new(),
        })
    }

    /// Whether the station has a bomb sight's eyepiece (`CAMERAAIM`).
    pub fn has_sight(&self) -> bool {
        self.sight.is_some()
    }

    /// Sets a switch field the cockpit's own code reads (`cockpitDimControl`,
    /// `cockpitLightControl`).
    pub fn set_switch(&mut self, field: &str, on: bool) {
        if let Some(ins) = self.instruments.as_mut() {
            ins.set_field(field, on as u8 as f32, true);
        }
    }

    /// Looks through the bomb sight or leaves it (`doToggleAim`): the cockpit's code shows
    /// the sight's reticle and asks for the view while its `bEntered` is set, starting from the
    /// eyepiece's direction (`aAim`, `tAim`, `kAim`).
    pub fn set_sighting(&mut self, on: bool) {
        if self.sight.is_none() {
            return;
        }
        self.sighting = on;
        let rest = self.sight_rest();
        if let Some(ins) = self.instruments.as_mut() {
            ins.set_field("bEntered", on as u8 as f32, true);
            if on {
                let d = rest.x_axis.truncate().normalize();
                let az = (-(d.y.atan2(d.x)).to_degrees()).rem_euclid(360.0);
                let t = d.z.clamp(-1.0, 1.0).asin().to_degrees();
                ins.set_field("aAim", az, false);
                ins.set_field("tAim", t, false);
                ins.set_field("kAim", 0.0, false);
            } else {
                ins.clear_view_orient();
            }
        }
    }

    /// The eyepiece's frame.
    fn sight_rest(&self) -> Mat4 {
        self.sight.unwrap_or_else(|| self.camera_frame())
    }

    /// The view through the sight in body coordinates (x along the line of sight, z up): at
    /// the eyepiece, turned as the cockpit's code asks (`HookPilot.setInstantOrient`).
    pub fn sight_frame(&self) -> Mat4 {
        let rest = self.sight_rest();
        let Some([a, t, k]) = self.instruments.as_ref().and_then(|i| i.view_orient()) else {
            return rest;
        };
        let rot = orient_matrix(a, t, k);
        Mat4::from_translation(rest.w_axis.truncate()) * rot
    }

    /// The sight's field of view, horizontal degrees (`saveBSFov`, 23.913° unless the cockpit
    /// keeps another).
    pub fn sight_fov(&self) -> f32 {
        self.instruments
            .as_ref()
            .and_then(|i| i.field("saveBSFov"))
            .filter(|f| (5.0..=90.0).contains(f))
            .unwrap_or(23.913)
    }

    /// A gunner station's turret: the gun direction (`Orient` yaw and tangage, degrees) as
    /// the cockpit's code clips it; the turret parts follow in the next pose.
    pub fn aim(&mut self, yaw: f32, tangage: f32) -> (f32, f32) {
        match self.instruments.as_mut() {
            Some(i) => i.aim(yaw, tangage),
            None => (yaw, tangage),
        }
    }

    /// The view's frame in body coordinates (looking along its x axis, z up): the `CAMERA`
    /// hook with the cockpit posed as `nodes`.
    /// The `CAMERA` hook with the cockpit as last posed (hidden nodes, such as the bones
    /// gunners' hooks hang on, still count).
    pub fn camera_frame(&self) -> Mat4 {
        match self.camera {
            Some((i, local)) if i < self.posed.len() => self.posed[i] * local,
            _ => Mat4::from_translation(self.eye),
        }
    }

    /// Runs the instruments for `dt` seconds of flight and returns the cockpit's node transforms.
    /// Takes which of the aircraft's parts show, for the cockpit code that asks.
    pub fn reflect_airframe<'a>(&mut self, parts: impl Iterator<Item = (&'a str, bool)>) {
        let mut n = 0;
        for (i, (name, on)) in parts.enumerate() {
            match self.chunks.get_mut(i) {
                Some(c) if c.0 == name => c.1 = on,
                _ => {
                    self.chunks.truncate(i);
                    self.chunks.push((name.to_owned(), on));
                }
            }
            n = i + 1;
        }
        self.chunks.truncate(n);
    }

    pub fn pose(&mut self, sim: &Sim, guns: &[GunReading], time_of_day: f64, dt: f64) -> Vec<Mat4> {
        if let Some(prev) = self.prev_vel {
            if dt > 0.0 {
                self.accel = self.accel * 0.8 + (sim.vel - prev) / dt * 0.2;
            }
        }
        self.prev_vel = Some(sim.vel);
        let mut motion: Vec<Option<NodeMotion>> = vec![None; self.rig.names.len()];
        if let Some(ins) = self.instruments.as_mut() {
            // The cockpit's interpolators step with the simulation tick.
            self.acc += dt;
            let ticks = (self.acc / il2_fm::sim::TICK) as usize;
            self.acc -= ticks as f64 * il2_fm::sim::TICK;
            let mut table = world_table(sim, guns, time_of_day, self.accel);
            for t in 0..8 {
                table.insert(format!("fm.turret[{t}].bIsOperable"), 1.0);
                table.insert(format!("fm.turret[{t}].bIsAIControlled"), 0.0);
            }
            for (k, v) in &self.extra {
                table.insert((*k).to_owned(), *v);
            }
            for (name, on) in &self.chunks {
                table.insert(
                    format!("fm.actor.hierMesh().isChunkVisible(\"{name}\")"),
                    *on as u8 as f64,
                );
            }
            let states = ins.update(table, ticks.min(10));
            for (name, st) in states {
                let Some(i) = self.rig.find(name) else {
                    continue;
                };
                motion[i] = Some(NodeMotion {
                    angles: st.angles,
                    offset: st.offset,
                });
                if let Some(v) = st.visible {
                    self.visible[i] = v;
                }
            }
            if std::env::var_os("IL2_TRACE").is_some() {
                if let Some(e) = &ins.error {
                    eprintln!("cockpit: {e}");
                }
            }
        }
        if let Ok(hide) = std::env::var("IL2_HIDE") {
            for n in hide.split(',') {
                if let Some(i) = self.rig.find(n) {
                    self.visible[i] = false;
                }
            }
        }
        let mut nodes = self.rig.pose(&motion);
        self.posed.clone_from(&nodes);
        for (m, &v) in nodes.iter_mut().zip(&self.visible) {
            if !v {
                *m = Mat4::ZERO;
            }
        }
        nodes
    }

    /// The first failure inside the instrument code it recovered from (diagnostics).
    pub fn soft_error(&self) -> Option<&str> {
        self.instruments.as_ref().and_then(Instruments::soft_error)
    }

    /// The paths the instrument code read that `world_table` doesn't provide.
    pub fn missing(&self) -> Vec<String> {
        self.instruments
            .as_ref()
            .map(Instruments::missing)
            .unwrap_or_default()
    }
}

/// What the cockpit code reads from the flight model and the world, by access path, in the
/// original's units (`docs/behavior/cockpit.md`, "World values").
fn world_table(
    s: &Sim,
    guns: &[GunReading],
    time_of_day: f64,
    accel: DVec3,
) -> HashMap<String, f64> {
    let mut t: HashMap<String, f64> = HashMap::new();
    let mut put = |k: &str, v: f64| {
        t.insert(k.to_owned(), v);
    };
    let fwd = s.ori * DVec3::X;
    let body_vel = s.ori.inverse() * s.vel;
    let speed = s.vel.length();
    let yaw = fwd.y.atan2(fwd.x).to_degrees();
    let pitch = fwd.z.clamp(-1.0, 1.0).asin().to_degrees();
    // Gravity minus acceleration in body axes: what a slip ball feels.
    let ball = s.ori.inverse() * (DVec3::new(0.0, 0.0, -9.81) - accel);
    let body_w = s.w;
    put("fm.getAltitude()", s.pos.z);
    put("fm.Loc.x", s.pos.x);
    put("fm.Loc.y", s.pos.y);
    put("fm.Loc.z", s.pos.z);
    put("fm.getSpeedKMH()", body_vel.x * 3.6);
    put("fm.getSpeed()", speed);
    put("fm.getSpeed2KMH()", speed * 3.6);
    put("fm.getVertSpeed()", s.vel.z);
    put("fm.getAOA()", s.aoa.to_degrees());
    put("fm.getOverload()", -ball.z / 9.81);
    put("fm.getBallAccel().x", ball.x);
    put("fm.getBallAccel().y", ball.y);
    put("fm.getBallAccel().z", ball.z);
    put("fm.getW().x", body_w.x);
    put("fm.getW().y", body_w.y);
    put("fm.getW().z", body_w.z);
    put("fm.Or.getKren()", s.bank_deg());
    put("fm.Or.getTangage()", pitch);
    put("fm.Or.getYaw()", yaw);
    put("fm.Or.azimut()", (360.0 - yaw).rem_euclid(360.0));
    put("fm.Or.getAzimut()", (360.0 - yaw).rem_euclid(360.0));
    put("fm.M.fuel", s.fuel);
    put("fm.M.maxFuel", s.ac.fuel_max);
    put("fm.M.nitro", s.nitro);
    let ct = &s.ct;
    put("fm.CT.getRudder()", ct.rudder);
    put("fm.CT.RudderControl", ct.rudder);
    put("fm.CT.getElevator()", ct.elevator);
    put("fm.CT.ElevatorControl", ct.elevator);
    put("fm.CT.getAileron()", ct.aileron);
    put("fm.CT.AileronControl", ct.aileron);
    put("fm.CT.PowerControl", ct.throttle);
    put("fm.CT.getPowerControl()", ct.throttle);
    put("fm.CT.FlapsControl", ct.flaps);
    put("fm.CT.getFlap()", ct.flaps);
    put("fm.CT.GearControl", ct.gear);
    put("fm.CT.getGear()", s.ct.gear);
    for k in ["L", "R", "C"] {
        put(&format!("fm.CT.getGear{k}()"), s.ct.gear);
    }
    put("fm.CT.BrakeControl", ct.brakes);
    put("fm.CT.getBrake()", ct.brakes);
    put("fm.CT.getBrakeL()", ct.brakes);
    put("fm.CT.getBrakeR()", ct.brakes);
    put("fm.CT.AirBrakeControl", ct.airbrake);
    put("fm.CT.getAirBrake()", s.airbrake);
    put("fm.CT.bHasBrakeControl", 1.0);
    put("fm.CT.getTrimElevatorControl()", s.trim[1]);
    put("fm.CT.trimElevator", s.trim[1]);
    put("fm.CT.getTrimAileronControl()", s.trim[0]);
    put("fm.CT.trimAileron", s.trim[0]);
    put("fm.CT.getTrimRudderControl()", s.trim[2]);
    put("fm.CT.trimRudder", s.trim[2]);
    put("fm.Gears.bTailwheelLocked", ct.tail_lock as u8 as f64);
    put("fm.Gears.isHydroOperable()", 1.0);
    put("fm.Gears.bIsHydroOperable", 1.0);
    put("fm.Gears.isOperable()", 1.0);
    for k in ["lgear", "rgear", "cgear"] {
        put(&format!("fm.Gears.{k}"), s.on_ground as u8 as f64);
    }
    put("fm.Gears.onGround()", s.on_ground as u8 as f64);
    put("fm.EI.getNum()", s.engines.len() as f64);
    put("fm.EI.engines.length", s.engines.len() as f64);
    for (i, e) in s.engines.iter().enumerate() {
        let p = format!("fm.EI.engines[{i}]");
        let mut put = |k: &str, v: f64| {
            t.insert(format!("{p}.{k}"), v);
        };
        put("getRPM()", e.rpm());
        put("getw()", e.w);
        put("getManifoldPressure()", e.manifold);
        put("tOilIn", e.t_oil_in);
        put("tOilOut", e.t_oil_out);
        put("tWaterOut", e.t_water);
        put("tWaterCritMax", 120.0);
        put("tOilCritMax", 110.0);
        put("getStage()", e.stage as f64);
        put("getReadyness()", e.readyness);
        put("getControlThrottle()", ct.throttle);
        put("getControlMix()", e.mix);
        put("getControlMagnetos()", e.magneto as f64);
        put("getControlCompressor()", 0.0);
        put("getControlRadiator()", e.radiator);
        put("getControlProp()", e.prop_manual.unwrap_or(1.0));
        put("getPropPhi()", e.phi);
        put("getPropPhiMin()", 0.0);
        put("getThrustOutput()", e.thrust);
        put("getPowerOutput()", ct.throttle);
        put("getEngineLoad()", ct.throttle);
        put("getEngineForce().x", e.thrust);
        put("getControlAfterburner()", ct.wep as u8 as f64);
        put("getExtinguishers()", 1.0);
        put("getCylindersOperable()", 1.0);
        put("getCylinders()", 1.0);
        put("isRunning()", e.running() as u8 as f64);
    }
    for g in guns {
        {
            let h = g.hook;
            t.insert(
                format!("fm.actor.getGunByHookName({h:?}).countBullets()"),
                g.ammo as f64,
            );
            t.insert(
                format!("fm.actor.getGunByHookName({h:?}).haveBullets()"),
                (g.ammo > 0) as u8 as f64,
            );
            t.insert(
                format!("fm.actor.getBulletEmitterByHookName({h:?}).haveBullets()"),
                (g.ammo > 0) as u8 as f64,
            );
        }
    }
    for i in 0..4 {
        let firing = guns.iter().any(|g| g.firing && g.trigger == i);
        t.insert(format!("fm.CT.saveWeaponControl[{i}]"), firing as u8 as f64);
        t.insert(format!("fm.CT.WeaponControl[{i}]"), firing as u8 as f64);
    }
    t.insert("World.getTimeofDay()".into(), time_of_day);
    t.insert("World.cur().Atm.ro0".into(), 1.225);
    t.insert("World.cur().Atm.T0".into(), 288.15);
    t.insert("World.cur().Atm.P0".into(), 101_325.0);
    t.insert("World.cur().Atm.g".into(), 9.81);
    // The difficulty's Realistic Navigation Instruments (the cockpits' compasses and beacons).
    t.insert(
        "World.cur().diffCur.RealisticNavigationInstruments".into(),
        REALISTIC_NAV.load(std::sync::atomic::Ordering::Relaxed) as u8 as f64,
    );
    t.insert("World.rnd().nextFloat()".into(), 0.5);
    t.insert("Geom.DEG2RAD()".into(), std::f64::consts::PI / 180.0);
    t
}

/// The difficulty's Realistic Navigation Instruments, set when the flight starts.
pub static REALISTIC_NAV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A head orientation as the original's `Orient.set(azimuth, tangage, roll)` (degrees:
/// azimuth to the right, tangage up) in body coordinates: x along the view, z up.
pub fn orient_matrix(azimuth: f32, tangage: f32, roll: f32) -> Mat4 {
    Mat4::from_rotation_z((-azimuth).to_radians())
        * Mat4::from_rotation_y((-tangage).to_radians())
        * Mat4::from_rotation_x(roll.to_radians())
}

#[cfg(test)]
mod mirror_tests {
    use super::*;
    use glam::Vec2;

    /// A 0.4 × 0.2 m mirror 1 m ahead of the eye, facing it; u runs along +y, v down along z.
    fn mirror() -> Mirror {
        let corner = |y: f32, z: f32| {
            (
                Vec3::new(1.0, y, z),
                Vec2::new(0.5 + y / 0.4, 0.5 - z / 0.2),
                0,
            )
        };
        Mirror {
            vertices: vec![
                corner(-0.2, -0.1),
                corner(0.2, -0.1),
                corner(0.2, 0.1),
                corner(-0.2, 0.1),
            ],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
        }
    }

    fn uv_of(vp: Mat4, p: Vec3) -> (Vec2, f32) {
        let c = vp * p.extend(1.0);
        let ndc = c.truncate() / c.w;
        (Vec2::new((ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5), ndc.z)
    }

    #[test]
    fn shows_what_is_behind_the_pilot() {
        let vp = mirror()
            .view_proj(Mat4::IDENTITY, &[Mat4::IDENTITY], 10_000.0)
            .unwrap();
        // Straight behind: the middle of the glass.
        let (uv, z) = uv_of(vp, Vec3::new(-10.0, 0.0, 0.0));
        assert!(uv.abs_diff_eq(Vec2::splat(0.5), 1e-4), "{uv}");
        assert!(z > 0.0 && z < 1.0);
        // Behind and to the left (+y): seen on the glass's +y side, where the line from the
        // camera (1.45 m, behind the glass) to the point crosses it.
        let (uv, _) = uv_of(vp, Vec3::new(-10.0, 2.0, 0.0));
        let y = 2.0 * 0.45 / 11.45;
        assert!((uv.x - (0.5 + y / 0.4)).abs() < 1e-4, "{uv}");
        // Above: higher on the glass (smaller v).
        let (uv, _) = uv_of(vp, Vec3::new(-10.0, 0.0, 1.0));
        assert!(uv.y < 0.5 && (uv.x - 0.5).abs() < 1e-4);
        // Behind the glass (in front of the pilot, beyond the mirror): clipped by depth.
        let (_, z) = uv_of(vp, Vec3::new(5.0, 0.0, 0.0));
        assert!(!(0.0..=1.0).contains(&z));
    }

    #[test]
    fn hidden_mirror_draws_nothing() {
        assert!(mirror()
            .view_proj(Mat4::IDENTITY, &[Mat4::ZERO], 10_000.0)
            .is_none());
    }
}

#[cfg(test)]
mod orient_tests {
    use super::orient_matrix;
    use glam::Vec3;

    /// Tangage −90° looks straight down; azimuth 90° looks to the right (−y).
    #[test]
    fn head_orientations() {
        let fwd = |a, t| orient_matrix(a, t, 0.0).x_axis.truncate();
        assert!(fwd(0.0, -90.0).distance(Vec3::new(0.0, 0.0, -1.0)) < 1e-5);
        assert!(fwd(90.0, 0.0).distance(Vec3::new(0.0, -1.0, 0.0)) < 1e-5);
        let up = orient_matrix(0.0, -60.0, 0.0).z_axis.truncate();
        assert!(up.x > 0.8, "looking down, up leans forward: {up}");
    }
}
