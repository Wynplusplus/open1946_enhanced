//! The mission's other aircraft: AI flights spawned from `[Wing]` sections, flown by `ai::AiPilot`
//! with the AI flight model, drawn with shared meshes.

use crate::ai::{AiPilot, Contact, Phase};
use crate::airframe::Airframe;
use crate::weapons::{self, Bullet, Gun, Projectile, Rng, Store};
use crate::world::{self, AircraftAssets};
use glam::{DMat4, DVec3};
use il2_fm::Sim;
use il2_formats::map::HeightField;
use il2_formats::mission::{Mission, Wing};
use il2_render::{GpuMesh, MeshData, Renderer};
use il2_vfs::Vfs;
use std::collections::HashMap;

struct ClassAssets {
    assets: AircraftAssets,
    mesh: Option<MeshData>,
    gpu: Option<GpuMesh>,
}

pub struct AiPlane {
    pub name: String,
    pub army: u8,
    class: usize,
    pub sim: Sim,
    pub pilot: AiPilot,
    pub airframe: Airframe,
    gpu: Option<GpuMesh>,
    trace_t: f64,
    pub guns: Vec<Gun>,
    /// Bombs and rockets.
    pub stores: Vec<Store>,
    /// Its flight and whether the player leads that flight.
    wing: String,
    player_leads: bool,
    /// Who it is fighting: contact id (0 player, 1 + n AI) and whether it attacks or evades.
    engaged: Option<(usize, bool)>,
    think: f64,
    /// The runtime's maneuvers (`maneuver.rs`) flying combat; the autopilot flies the route.
    pub man: crate::maneuver::Maneuver,
    /// Ticks since the last task decision (`Pilot.update` decides every 8).
    decide: u32,
    /// Smoke and fire of its damaged systems.
    trails: crate::smoke::Trails,
}

pub struct Traffic {
    classes: Vec<ClassAssets>,
    pub planes: Vec<AiPlane>,
    /// The player's side.
    pub player_army: u8,
    /// Simulation time (s), for the pilots' aim error.
    clock: f64,
}

/// Regiment name -> army (1 red, 2 blue) from `PaintSchemes/regiments.ini`.
pub fn armies(vfs: &Vfs) -> HashMap<String, u8> {
    let mut out = HashMap::new();
    let Ok(d) = vfs.read("PaintSchemes/regiments.ini") else {
        return out;
    };
    let f = il2_formats::SectFile::parse(&d);
    for (sect, army) in [("Red", 1u8), ("Blue", 2u8)] {
        if let Some(s) = f.section_ci(sect) {
            for (k, _) in &s.entries {
                out.insert(k.to_ascii_lowercase(), army);
            }
        }
    }
    out
}

/// A wing's army: its name without the squadron and flight digits names the regiment.
pub fn wing_army(armies: &HashMap<String, u8>, wing: &str) -> u8 {
    let reg = &wing[..wing.len().saturating_sub(2)];
    armies.get(&reg.to_ascii_lowercase()).copied().unwrap_or(1)
}

impl Traffic {
    /// Spawns every AI aircraft of the mission (the player's wingmen included).
    pub fn from_mission(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        m: &Mission,
        field: &HeightField,
        runways: &[il2_formats::statics::Placed],
        ships: Option<&crate::ground::Ground>,
    ) -> Traffic {
        let slots = deck_slots(m);
        let armies = armies(vfs);
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let mut armoury = weapons::Armoury::default();
        let player_army = m
            .player_wing
            .as_deref()
            .map_or(1, |w| wing_army(&armies, w));
        let mut t = Traffic {
            classes: Vec::new(),
            planes: Vec::new(),
            player_army,
            clock: 0.0,
        };
        let mut by_class: HashMap<String, usize> = HashMap::new();
        for wing in &m.wings {
            let is_player = m.player_wing.as_deref() == Some(&wing.name);
            // One model per class and regiment: the regiment decides the markings.
            let key = format!(
                "{}|{}",
                wing.class,
                &wing.name[..wing.name.len().saturating_sub(2)]
            );
            let class = match by_class.get(&key) {
                Some(&c) => c,
                None => match world::load_aircraft_painted(
                    vfs,
                    fms,
                    &wing.class,
                    false,
                    &world::markings(vfs, fms, &wing.class, &wing.name, 0, false),
                ) {
                    Ok(mut assets) => {
                        let mesh = std::mem::take(&mut assets.mesh);
                        t.classes.push(ClassAssets {
                            assets,
                            mesh: Some(mesh),
                            gpu: None,
                        });
                        by_class.insert(key, t.classes.len() - 1);
                        t.classes.len() - 1
                    }
                    Err(e) => {
                        eprintln!("AI flight {}: {e}", wing.name);
                        continue;
                    }
                },
            };
            for i in 0..wing.planes as usize {
                if is_player && i == m.player_num as usize {
                    continue;
                }
                let a = &t.classes[class].assets;
                let deck = ships.zip(slots.get(&(wing.name.clone(), i)));
                let (sim, mut pilot) = match deck.and_then(|(g, &(ref chief, unit, slot))| {
                    spawn_on_deck(a, wing, i, g, chief, unit, slot)
                }) {
                    Some(sp) => sp,
                    None => spawn(a, wing, i, field, runways),
                };
                if let Some(l) = wing
                    .waypoints
                    .iter()
                    .find(|w| w.kind.starts_with("LANDING"))
                {
                    pilot.landing_ship = l
                        .target
                        .clone()
                        .filter(|(t, _)| t.ends_with("_Chief"))
                        .map(|(t, u)| (t, u as usize));
                    if let Some((x, y, heading)) = world::takeoff_spot(runways, l.x, l.y) {
                        let (fx, fy) = (heading.cos(), heading.sin());
                        let (tx, ty) = (x + fx * 300.0, y + fy * 300.0);
                        pilot.landing_runway =
                            Some((DVec3::new(tx, ty, field.height_at(tx, ty)), heading));
                    }
                }
                let mut sim = sim;
                sim.ai = true;
                sim.structure.twin_fin = a.twin_fin;
                sim.fuel *= (wing.fuel_percent / 100.0).clamp(0.0, 1.0);
                let airframe = Airframe::new(
                    a.rig.names.clone(),
                    a.rig.parents.clone(),
                    &a.hidden,
                    a.gear_chunks.clone(),
                );
                t.planes.push(AiPlane {
                    name: format!("{}{}", wing.name, i),
                    army: wing_army(&armies, &wing.name),
                    class,
                    sim,
                    pilot,
                    airframe,
                    gpu: None,
                    trace_t: 0.0,
                    guns: Self::guns(&mut armoury, &classes_db, &wing.class, &wing.weapons, a),
                    stores: {
                        let w = classes_db.aircraft_weapons(&wing.class).unwrap_or_default();
                        weapons::mount_stores(&classes_db, &w, &wing.weapons, &a.hook_frames)
                    },
                    wing: wing.name.clone(),
                    player_leads: is_player && m.player_num == 0,
                    engaged: None,
                    think: 0.0,
                    man: crate::maneuver::Maneuver::new(
                        wing.skills.get(i).copied().unwrap_or(1),
                        (t.planes.len() as u64 + 1) * 7919,
                    ),
                    decide: 0,
                    trails: Default::default(),
                });
            }
        }
        eprintln!(
            "AI: {} aircraft in {} classes",
            t.planes.len(),
            t.classes.len()
        );
        t
    }

    /// One AI aircraft flying straight from `pos` towards `toward` (tests and gunnery practice).
    pub fn single(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        class: &str,
        pos: DVec3,
        toward: DVec3,
        speed: f64,
    ) -> Option<Traffic> {
        let mut assets = world::load_aircraft_with(vfs, fms, class, false)
            .map_err(|e| eprintln!("target {class}: {e}"))
            .ok()?;
        let mesh = std::mem::take(&mut assets.mesh);
        let mut sim = world::spawn_at(assets.fm.clone(), pos, toward, speed);
        sim.ai = true;
        sim.structure.twin_fin = assets.twin_fin;
        let d = toward - pos;
        let far = pos + d.normalize() * 200_000.0;
        let wp = il2_formats::mission::Waypoint {
            kind: "NORMFLY".into(),
            x: far.x,
            y: far.y,
            z: pos.z,
            speed: speed * 3.6,
            target: None,
        };
        let mut pilot = AiPilot::new(vec![wp], 0, 0, 2);
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let guns = Self::guns(
            &mut weapons::Armoury::default(),
            &classes_db,
            class,
            "default",
            &assets,
        );
        pilot.ct.gear = 0.0;
        let airframe = Airframe::new(
            assets.rig.names.clone(),
            assets.rig.parents.clone(),
            &assets.hidden,
            assets.gear_chunks.clone(),
        );
        Some(Traffic {
            classes: vec![ClassAssets {
                assets,
                mesh: Some(mesh),
                gpu: None,
            }],
            player_army: 2,
            clock: 0.0,
            planes: vec![AiPlane {
                name: "target".into(),
                army: 1,
                class: 0,
                sim,
                pilot,
                airframe,
                gpu: None,
                trace_t: 0.0,
                guns,
                stores: Vec::new(),
                wing: "target".into(),
                player_leads: false,
                engaged: None,
                think: 0.0,
                man: crate::maneuver::Maneuver::new(1, 1),
                decide: 0,
                trails: Default::default(),
            }],
        })
    }

    fn guns(
        armoury: &mut weapons::Armoury,
        classes: &il2_data::Classes,
        class: &str,
        loadout: &str,
        a: &AircraftAssets,
    ) -> Vec<Gun> {
        let w = classes.aircraft_weapons(class).unwrap_or_default();
        weapons::mount(armoury, classes, &w, loadout, &a.hook_frames)
    }

    /// The tracer and bullet types the AI guns use, for `effects::Tracers`.
    pub fn gun_specs(&self) -> Vec<std::sync::Arc<weapons::GunSpec>> {
        self.planes
            .iter()
            .flat_map(|p| p.guns.iter().map(|g| g.spec.clone()))
            .collect()
    }

    /// One AI aircraft with a loadout flying a route from `pos` (tests).
    pub fn with_route(
        vfs: &Vfs,
        fms: &il2_data::FlightModels,
        class: &str,
        loadout: &str,
        pos: DVec3,
        speed: f64,
        way: Vec<il2_formats::mission::Waypoint>,
    ) -> Option<Traffic> {
        let toward = way
            .first()
            .map_or(pos + DVec3::X, |w| DVec3::new(w.x, w.y, pos.z));
        let mut t = Self::single(vfs, fms, class, pos, toward, speed)?;
        let classes_db = il2_data::Classes::new(vfs, &fms.keys);
        let w = classes_db.aircraft_weapons(class).unwrap_or_default();
        let a = &t.classes[0].assets;
        let p = &mut t.planes[0];
        p.stores = weapons::mount_stores(&classes_db, &w, loadout, &a.hook_frames);
        p.pilot.way = way;
        p.pilot.cur = 0;
        p.name = "test".into();
        Some(t)
    }

    /// One line per aircraft: where it is and what it does (diagnostics).
    pub fn report(&self, field: &HeightField) -> String {
        let mut out = String::new();
        for p in &self.planes {
            let s = &p.sim;
            out += &format!(
                "{:10} army {} {:?} wp {} pos {:.0} {:.0} agl {:.0} {:.0} km/h{}\n",
                p.name,
                p.army,
                p.pilot.phase,
                p.pilot.cur,
                s.pos.x,
                s.pos.y,
                s.pos.z - field.height_at(s.pos.x, s.pos.y),
                s.vel.length() * 3.6,
                if s.structure.destroyed {
                    " DESTROYED"
                } else {
                    ""
                }
            );
        }
        out
    }

    /// Position, velocity and army of every AI aircraft still flying.
    pub fn contacts(&self) -> Vec<(DVec3, DVec3, u8)> {
        self.planes
            .iter()
            .filter(|p| !p.sim.structure.destroyed)
            .map(|p| (p.sim.pos, p.sim.vel, p.army))
            .collect()
    }

    /// Hit targets for the AI aircraft (ids 1 + index).
    pub fn targets(&self, out: &mut Vec<crate::hitbox::Target>) {
        for (n, p) in self.planes.iter().enumerate() {
            let c = &self.classes[p.class].assets;
            let mut nodes = world::pose(c, &p.sim.ct);
            p.airframe.apply(&mut nodes, &p.sim);
            out.push(
                crate::hitbox::Target::new(1 + n, p.sim.pos, p.sim.ori, &nodes, &c.boxes)
                    .with_hulls(&c.hulls),
            );
        }
    }

    /// Damage to AI aircraft `n` (its index) in chunk `node`.
    pub fn shot(&mut self, n: usize, node: usize, tnt: f64) {
        let Some(p) = self.planes.get_mut(n) else {
            return;
        };
        let toughness = self.classes[p.class].assets.toughness;
        p.airframe.shot(&mut p.sim, node, tnt, &toughness);
    }

    /// Whether any damage state of AI aircraft `n`'s part is still shown.
    pub fn part_visible(&self, n: usize, part: &str) -> bool {
        self.planes
            .get(n)
            .is_some_and(|p| p.airframe.visible_level(part).is_some())
    }

    /// `n` damage levels on AI aircraft `n`'s chunk.
    pub fn dmg_levels(&mut self, n: usize, levels: usize, chunk: &str) {
        if let Some(p) = self.planes.get_mut(n) {
            p.airframe.next_dmg_levels(&mut p.sim, levels, chunk);
        }
    }

    /// Smoke and fire trails of the AI aircraft's damaged systems.
    pub fn update_trails(&mut self, fx: &mut crate::particles::Effects) {
        for p in &mut self.planes {
            let a = &self.classes[p.class].assets;
            let wing: [bool; 4] = std::array::from_fn(|t| {
                a.tank_chunks[t]
                    .as_deref()
                    .is_some_and(|c| c.to_ascii_lowercase().starts_with("wing"))
            });
            p.trails.update(fx, &p.sim, &a.hook_frames, &wing);
        }
    }

    /// A round through AI aircraft `n`'s collision `parts`; `vel` is the round's world velocity.
    pub fn bullet(
        &mut self,
        n: usize,
        parts: &[crate::hitbox::PartHit],
        vel: DVec3,
        mass: f64,
        power_type: i32,
    ) {
        let Some(p) = self.planes.get_mut(n) else {
            return;
        };
        let a = &self.classes[p.class].assets;
        let mut shot = crate::airframe::Shot::new(vel, p.sim.vel, p.sim.ori, mass, power_type);
        let mut jams = Vec::new();
        crate::hitbone::bullet(&mut p.airframe, &mut p.sim, a, parts, &mut shot, &mut jams);
        weapons::jam(&mut p.guns, &jams);
    }

    /// One simulation tick for every AI aircraft: choose whom to fight, fly, shoot.
    /// `player` is the player's aircraft (position, velocity, army, still flying).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        field: &HeightField,
        ships: Option<&crate::ground::Ground>,
        dt: f64,
        player: (DVec3, DVec3, u8, bool),
        rng: &mut Rng,
        bullets: &mut Vec<Bullet>,
        projectiles: &mut Vec<Projectile>,
        target_of: &dyn Fn(&str) -> Option<DVec3>,
    ) {
        let ground = |x: f64, y: f64| field.height_at(x, y);
        // Everyone the pilots can see: id, position, velocity, army.
        let mut contacts: Vec<(usize, DVec3, DVec3, u8)> = Vec::new();
        if player.3 {
            contacts.push((0, player.0, player.1, player.2));
        }
        for (n, p) in self.planes.iter().enumerate() {
            if !p.sim.structure.destroyed && !matches!(p.pilot.phase, Phase::Lineup(_)) {
                contacts.push((1 + n, p.sim.pos, p.sim.vel, p.army));
            }
        }
        // Flight leaders: the lowest-numbered aircraft of each flight still flying its route.
        let leaders: Vec<Option<(DVec3, DVec3)>> = self
            .planes
            .iter()
            .map(|p| {
                if p.pilot.index == 0 {
                    return None;
                }
                if p.player_leads {
                    return player.3.then_some((player.0, player.1));
                }
                self.planes
                    .iter()
                    .filter(|q| {
                        q.wing == p.wing
                            && q.pilot.index < p.pilot.index
                            && !q.sim.structure.destroyed
                            && q.pilot.phase == Phase::Cruise
                    })
                    .min_by_key(|q| q.pilot.index)
                    .map(|q| (q.sim.pos, q.sim.vel))
            })
            .collect();
        // What the maneuvers see of everyone (the player's attitude from its velocity; OpenIL2).
        let mut others: Vec<crate::maneuver::Other> = Vec::new();
        if player.3 {
            others.push(crate::maneuver::Other {
                id: 0,
                pos: player.0,
                vel: player.1,
                ori: glam::DQuat::from_rotation_arc(DVec3::X, player.1.normalize_or(DVec3::X)),
                w: DVec3::ZERO,
                army: player.2,
                ok: true,
                fighter: true,
                energy: 9.81 * player.0.z + 0.5 * player.1.length_squared(),
                t_turn: 20.0,
                vmax_allowed: 200.0,
            });
        }
        for (n, p) in self.planes.iter().enumerate() {
            let flown = p.sim.systems.crew[0] < 100 && !p.sim.systems.bailing_out;
            others.push(crate::maneuver::Other {
                id: 1 + n,
                pos: p.sim.pos,
                vel: p.sim.vel,
                ori: p.sim.ori,
                w: p.sim.w + p.sim.wtrue,
                army: p.army,
                ok: !p.sim.structure.destroyed && flown && !p.sim.systems.mortal,
                fighter: self.classes[p.class].assets.fighter,
                energy: 9.81 * p.sim.pos.z + 0.5 * p.sim.vel.length_squared(),
                t_turn: p.sim.ac.t_turn,
                vmax_allowed: p.sim.ac.vmax_allowed,
            });
        }
        let mut messages: Vec<crate::maneuver::Message> = Vec::new();
        let time_ms = (self.clock * 1000.0) as u64;
        self.clock += dt;
        for (n, p) in self.planes.iter_mut().enumerate() {
            let g = field.height_at(p.sim.pos.x, p.sim.pos.y);
            let fighter = self.classes[p.class].assets.fighter;
            let mut fire = false;
            // A dead pilot or a crew bailing out leaves the aircraft to itself.
            let flown = p.sim.systems.crew[0] < 100 && !p.sim.systems.bailing_out;
            let alive = !p.sim.structure.destroyed && flown;
            // The runtime's `Pilot` decides every 8 ticks: defend when the danger felt is high,
            // fighters attack the target they picked, otherwise the route (`ai.md`).
            p.decide += 1;
            let bullet_speed = p
                .guns
                .iter()
                .find(|g| g.ammo > 0)
                .and_then(|g| g.spec.bullets.first())
                .map(|b| b.speed);
            if alive
                && p.pilot.phase == Phase::Cruise
                && (p.decide >= 8 || p.man.get_maneuver() == 0)
            {
                p.decide = 0;
                decide(p, fighter, bullet_speed.is_some(), &others);
            }
            let fly_maneuver = alive && p.pilot.phase == Phase::Cruise && !p.man.delegate();
            let mut man_fire = [false; 4];
            if fly_maneuver {
                let w = p.pilot.way.get(p.pilot.cur);
                let world = crate::maneuver::World {
                    others: &others,
                    height: &ground,
                    way_speed: w.map_or(0.0, |w| w.speed / 3.6),
                    way_z: w.map_or(p.sim.pos.z, |w| w.z),
                    bullet_speed,
                    army: p.army,
                    my_id: 1 + n,
                    time_ms,
                };
                let mut ct = p.pilot.ct;
                messages.extend(p.man.update(&mut p.sim, &mut ct, &world, dt));
                ct.gear = 0.0;
                p.pilot.ct = ct;
                man_fire = p.man.triggers;
            }
            let contact = p.engaged.and_then(|(id, attack)| {
                contacts
                    .iter()
                    .find(|c| c.0 == id)
                    .map(|c| (Contact { pos: c.1, vel: c.2 }, attack))
            });
            let inputs = match (&contact, alive) {
                _ if fly_maneuver => {
                    fire = man_fire[0] || man_fire[1];
                    p.pilot.ct
                }
                (Some((c, true)), true) => {
                    let speed = p
                        .guns
                        .first()
                        .and_then(|g| g.spec.bullets.first())
                        .map_or(800.0, |b| b.speed);
                    let (i, f) = p.pilot.attack(&p.sim, c, g, speed);
                    fire = f;
                    i
                }
                (Some((c, false)), true) => p.pilot.evade(&p.sim, c, g),
                _ => {
                    p.engaged = None;
                    match leaders[n].filter(|_| p.pilot.phase == Phase::Cruise) {
                        // Echelon right, 40 m back and 40 m out per place.
                        Some((lp, lv)) => {
                            let k = p.pilot.index as f64;
                            p.pilot.follow(
                                &p.sim,
                                lp,
                                lv,
                                DVec3::new(-40.0 * k, -40.0 * k, 0.0),
                                g,
                                &ground,
                                dt,
                            )
                        }
                        None if !flown => il2_fm::Inputs {
                            gear: p.sim.ct.gear,
                            ..Default::default()
                        },
                        None => p.pilot.update(&p.sim, g, &ground, dt),
                    }
                }
            };
            // A carrier's landing spot moves with the ship.
            if let (Some((chief, unit)), Some(g)) = (&p.pilot.landing_ship, ships) {
                if let Some((at, heading)) = g.carrier_landing(chief, *unit) {
                    p.pilot.landing_runway = Some((at, heading));
                    if matches!(p.pilot.phase, Phase::Landing { .. }) {
                        p.pilot.phase = Phase::Landing { at, heading };
                    }
                }
            }
            p.sim.tick(&inputs, &crate::ground::Surface(field, ships));
            let a = &self.classes[p.class].assets;
            for ev in std::mem::take(&mut p.sim.systems.events) {
                crate::system_event(&mut p.airframe, &mut p.sim, a, &ev);
            }
            let g = field.height_at(p.sim.pos.x, p.sim.pos.y);
            p.pilot.constrain(&mut p.sim, g);
            if alive {
                let enemies: Vec<(DVec3, DVec3)> = contacts
                    .iter()
                    .filter(|c| c.0 != 1 + n && c.3 != p.army)
                    .map(|c| (c.1, c.2))
                    .collect();
                let arcs = self.classes[p.class].assets.turret_arcs.as_deref();
                crate::gunners::fire(
                    &mut p.guns,
                    arcs,
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    &enemies,
                    p.pilot.skill,
                    dt,
                    rng,
                    1 + n,
                    bullets,
                );
                // Level bombing at a ground-attack waypoint: release when the bombs' fall carries them onto
                // the target.
                let mut bomb = false;
                if p.engaged.is_none() && p.pilot.phase == Phase::Cruise {
                    if let Some(w) = p
                        .pilot
                        .way
                        .get(p.pilot.cur)
                        .filter(|w| w.kind.starts_with("GATTACK"))
                    {
                        let t = w
                            .target
                            .as_ref()
                            .and_then(|(name, _)| target_of(name))
                            .unwrap_or_else(|| DVec3::new(w.x, w.y, 0.0));
                        let t = DVec3::new(t.x, t.y, field.height_at(t.x, t.y));
                        let h = (p.sim.pos.z - t.z).max(0.0);
                        let fall = (2.0 * h / 9.81).sqrt() * 1.05;
                        // Drag shortens the bombs' travel by about 3.5 %.
                        let impact = p.sim.pos.truncate() + p.sim.vel.truncate() * fall * 0.965;
                        let toward =
                            (t.truncate() - p.sim.pos.truncate()).dot(p.sim.vel.truncate()) > 0.0;
                        let has_bombs = p.stores.iter().any(|s| s.trigger == 3 && s.count > 0);
                        // Release as the predicted impact passes the target, if not too far to the side.
                        let vh = p.sim.vel.truncate().normalize_or_zero();
                        let rel = t.truncate() - impact;
                        let (along, cross) = (rel.dot(vh), rel.perp_dot(vh).abs());
                        if has_bombs && toward && along < 15.0 && along > -80.0 && cross < 200.0 {
                            bomb = true;
                        }
                        if std::env::var("IL2_TRACE_AI").is_ok_and(|n| n == p.name) && bomb {
                            eprintln!("{}: bombs away, predicted miss {along:.0} m along, {cross:.0} m across", p.name);
                        }
                        if !has_bombs
                            && p.pilot.cur + 1 < p.pilot.way.len()
                            && (p.sim.pos.truncate() - t.truncate()).length() < 1500.0
                        {
                            p.pilot.cur += 1;
                        }
                    }
                }
                weapons::release(
                    &mut p.stores,
                    &[false, false, false, bomb],
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    dt,
                    rng,
                    projectiles,
                );
                let t = [fire, fire, false, false];
                let recoil = weapons::fire(
                    &mut p.guns,
                    &t,
                    p.sim.pos,
                    p.sim.ori,
                    p.sim.vel,
                    dt,
                    rng,
                    1 + n,
                    bullets,
                );
                if recoil != DVec3::ZERO {
                    let m = p.sim.mass();
                    p.sim.vel += p.sim.ori * recoil / m;
                }
            }
            p.airframe.update(&mut p.sim, field, dt);
            if !std::env::var("IL2_TRACE_AI").is_ok_and(|n| n == p.name) {
                p.airframe.messages.clear();
            }
            if std::env::var("IL2_TRACE_AI").is_ok_and(|n| n == p.name) {
                p.trace_t += dt;
                if p.trace_t >= 2.0 {
                    p.trace_t = 0.0;
                    let s = &p.sim;
                    eprintln!(
                        "{} {:?} man {} task {} tgt {:?} dng {:?}/{:.2} wp {} pos {:.0} {:.0} {:.0} agl {:.0} {:.0} km/h pitch {:+.1} bank {:+.0} aoa {:+.1} ct a{:+.2} e{:+.2} r{:+.2} t{:.2} fire {fire} {}",
                        p.name, p.pilot.phase, p.man.get_maneuver(), p.man.task, p.man.target, p.man.danger, p.man.danger_aggressiveness, p.pilot.cur, s.pos.x, s.pos.y, s.pos.z, s.pos.z - g, s.vel.length() * 3.6,
                        (s.ori * DVec3::X).z.asin().to_degrees(), s.bank_deg(), s.aoa,
                        s.ct.aileron, s.ct.elevator, s.ct.rudder, s.ct.throttle,
                        p.airframe.messages.join(", ")
                    );
                }
            }
        }
        // What the pilots' maneuvers did to others: danger felt, being shot at.
        for m in messages {
            match m {
                crate::maneuver::Message::Danger {
                    target,
                    a,
                    dist,
                    from,
                    de,
                } if target >= 1 => {
                    if let Some(q) = self.planes.get_mut(target - 1) {
                        q.man.inc_danger(a, dist, from, de);
                    }
                }
                crate::maneuver::Message::ShotAt { target, from } if target >= 1 => {
                    let army_from = if from == 0 {
                        Some(player.2)
                    } else {
                        self.planes.get(from - 1).map(|q| q.army)
                    };
                    if let (Some(q), Some(army)) = (self.planes.get_mut(target - 1), army_from) {
                        let fighter = self.classes[q.class].assets.fighter;
                        set_as_danger(q, from, army, fighter);
                    }
                }
                _ => {}
            }
        }
    }

    /// Places every AI aircraft relative to the camera `eye` and returns the meshes to draw.
    pub fn prepare(&mut self, r: &Renderer, eye: DVec3) -> Vec<&GpuMesh> {
        for c in &mut self.classes {
            if c.gpu.is_none() {
                if let Some(m) = c.mesh.take() {
                    c.gpu = Some(r.upload(&m));
                }
            }
        }
        for p in &mut self.planes {
            let c = &self.classes[p.class];
            let Some(base) = &c.gpu else { continue };
            let g = p.gpu.get_or_insert_with(|| r.instance_of(base));
            r.set_transform(
                g,
                DMat4::from_rotation_translation(p.sim.ori, p.sim.pos - eye).as_mat4(),
            );
            let mut nodes = world::pose(&c.assets, &p.sim.ct);
            p.airframe.apply(&mut nodes, &p.sim);
            r.set_nodes(g, &nodes);
        }
        self.planes.iter().filter_map(|p| p.gpu.as_ref()).collect()
    }
}

/// Whom to fight (OpenIL2's own rules, `docs/behavior/ai.md`, "Air combat"): an enemy close
/// behind is evaded; fighters attack the nearest enemy they see; others keep to their route.
/// The task layer (`Pilot.setPriorities` / `setManeuverByTask`), until `AirGroup` and the
/// native defence tables are ported: defend when the danger felt passes the skill threshold,
/// fighters with ammunition attack the nearest enemy they see, otherwise fly the route.
fn decide(p: &mut AiPlane, fighter: bool, has_guns: bool, others: &[crate::maneuver::Other]) {
    use crate::maneuver::*;
    let n = p.man.task;
    let ok = |id: Option<usize>| {
        id.and_then(|i| others.iter().find(|o| o.id == i))
            .filter(|o| o.ok)
    };
    if ok(p.man.target).is_none() {
        p.man.target = None;
    }
    if ok(p.man.danger).is_none() {
        p.man.danger = None;
    }
    p.engaged = None;
    let busy_maneuvers = [
        PILOT_DEAD,
        49,
        TAKEOFF,
        64,
        102,
        PULL_UP,
        PULL_UP_EMERGENCY,
        GAIN,
        60,
        61,
    ];
    if busy_maneuvers.contains(&p.man.get_maneuver()) {
        return;
    }
    let skill = p.man.skill as f64;
    let thr = (1.0 - 0.12 * skill) * p.man.rnd.range(0.95, 1.01);
    let danger = ok(p.man.danger).filter(|d| d.fighter).cloned();
    if let (Some(d), true) = (danger, p.man.danger_aggressiveness > thr) {
        if n != TASK_DEFENCE {
            p.man.set_task(TASK_DEFENCE);
            p.man.clear_stack();
            p.man.set_maneuver(NONE);
        }
        if p.man.get_maneuver() == NONE {
            defence(p, &d, fighter);
        }
        return;
    }
    if p.man.get_maneuver() != NONE && !p.man.delegate() {
        // A maneuver under way finishes before the next task.
        return;
    }
    let contacts: Vec<(usize, DVec3, DVec3, u8)> = others
        .iter()
        .filter(|o| o.ok)
        .map(|o| (o.id, o.pos, o.vel, o.army))
        .collect();
    let pick = engage(p, usize::MAX - 1, fighter, &contacts).filter(|(_, attack)| *attack);
    match pick {
        Some((id, _)) if fighter && has_guns => {
            p.man.target = Some(id);
            p.man.set_task(TASK_ATTACK_AIR);
            p.man.clear_stack();
            p.man.set_maneuver(ATTACK);
        }
        _ => {
            if p.man.task != TASK_FLY_WAYPOINT || !p.man.delegate() {
                p.man.set_task(TASK_FLY_WAYPOINT);
                p.man.clear_stack();
                p.man.set_maneuver(WAYPOINT);
            }
        }
    }
}

/// OpenIL2's stand-in for the runtime's native `doFighterDefense` (not yet specified): turn on
/// an attacker in front, break and turn when one is close behind, extend in a military turn
/// with an energy lead.
fn defence(p: &mut AiPlane, d: &crate::maneuver::Other, fighter: bool) {
    use crate::maneuver::*;
    let rel = d.pos - p.sim.pos;
    let heading =
        glam::DQuat::from_rotation_z((p.sim.ori * DVec3::X).y.atan2((p.sim.ori * DVec3::X).x));
    let local = heading.inverse() * rel;
    let dist = rel.length();
    let on_back = local.x < 0.0 && dist < 2000.0;
    let near = dist < 300.0;
    let de = (9.81 * p.sim.pos.z + 0.5 * p.sim.vel.length_squared() - d.energy) * 0.1019;
    if !fighter {
        p.man.set_maneuver(if on_back && near { 7 } else { 14 });
        return;
    }
    if !on_back {
        p.man.target = Some(d.id);
        p.man.set_maneuver(ATTACK);
    } else if near {
        p.man.set_maneuver(7);
        p.man.push(14);
    } else if de > 200.0 {
        p.man.set_maneuver(15);
    } else {
        p.man.set_maneuver(14);
        p.man.push(ATTACK);
        p.man.target = Some(d.id);
    }
}

/// `Pilot.setAsDanger`: being shot at by `from`. Skill decides whether the pilot notices.
fn set_as_danger(p: &mut AiPlane, from: usize, army: u8, fighter: bool) {
    use crate::maneuver::*;
    let m = &mut p.man;
    if m.get_maneuver() == PILOT_DEAD || m.get_maneuver() == TAKEOFF {
        return;
    }
    if army == p.army {
        m.set_maneuver(8);
        return;
    }
    match m.skill {
        0 if m.rnd.int(0, 99) < 98 => return,
        1 if m.rnd.int(0, 99) < 97 => return,
        2 | 3 if m.mn_time < 1.0 => return,
        _ => {}
    }
    if m.task == TASK_STAY_FORMATION {
        m.set_task(TASK_FLY_WAYPOINT);
        m.set_maneuver(NONE);
    }
    m.danger = Some(from);
    if fighter && m.task != TASK_DEFENCE {
        m.target = Some(from);
        m.set_task(TASK_DEFENCE);
        m.set_maneuver(NONE);
        m.clear_stack();
    }
}

fn engage(
    p: &AiPlane,
    n: usize,
    fighter: bool,
    contacts: &[(usize, DVec3, DVec3, u8)],
) -> Option<(usize, bool)> {
    let me = 1 + n;
    let sight = [2500.0, 3500.0, 4500.0, 5500.0][p.pilot.skill.min(3) as usize];
    let fwd = p.sim.ori * DVec3::X;
    let mut best: Option<(usize, f64)> = None;
    for &(id, pos, _, army) in contacts {
        if id == me || army == p.army {
            continue;
        }
        let rel = pos - p.sim.pos;
        let d = rel.length();
        // Someone close on our tail.
        if d < 600.0 && rel.normalize_or_zero().dot(fwd) < -0.5 {
            return Some((id, false));
        }
        if d < sight && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((id, d));
        }
    }
    if !fighter {
        return None;
    }
    // Keep the current target unless it got away.
    if let Some((id, true)) = p.engaged {
        if contacts
            .iter()
            .any(|c| c.0 == id && (c.1 - p.sim.pos).length() < sight * 1.5)
        {
            return Some((id, true));
        }
    }
    best.map(|(id, _)| (id, true))
}

/// Deck slots of the flights taking off from carriers (`TAKEOFF … N_Chief unit`): per (wing, plane)
/// the carrier column, unit and slot, numbered per carrier in mission order (OpenIL2).
pub fn deck_slots(m: &Mission) -> HashMap<(String, usize), (String, usize, usize)> {
    let mut next: HashMap<(String, usize), usize> = HashMap::new();
    let mut out = HashMap::new();
    for wing in &m.wings {
        let Some(w0) = wing.waypoints.first() else {
            continue;
        };
        let Some((chief, unit)) = w0
            .target
            .clone()
            .filter(|(t, _)| t.ends_with("_Chief") && w0.kind.starts_with("TAKEOFF"))
        else {
            continue;
        };
        let n = next.entry((chief.clone(), unit as usize)).or_insert(0);
        for i in 0..wing.planes as usize {
            out.insert((wing.name.clone(), i), (chief.clone(), unit as usize, *n));
            *n += 1;
        }
    }
    out
}

/// An aircraft starting on a carrier deck in slot `slot`, waiting its turn to take off.
fn spawn_on_deck(
    a: &AircraftAssets,
    wing: &Wing,
    i: usize,
    ships: &crate::ground::Ground,
    chief: &str,
    unit: usize,
    slot: usize,
) -> Option<(Sim, AiPilot)> {
    let (at, heading, vel) =
        ships.carrier_takeoff(chief, unit, slot, a.fm.length, a.fm.wingspan)?;
    let (h, pitch) = a.parked;
    let ori =
        glam::DQuat::from_rotation_z(heading) * glam::DQuat::from_rotation_y(-pitch.to_radians());
    let mut sim = Sim::new(a.fm.clone(), at + DVec3::new(0.0, 0.0, h), ori, 0.0);
    sim.set_engines_idle(true);
    sim.vel = vel;
    let skill = wing.skills.get(i).copied().unwrap_or(1);
    let mut p = AiPilot::new(wing.waypoints.clone(), 0, i, skill);
    p.phase = Phase::Lineup(3.0 + 15.0 * slot as f64);
    Some((sim, p))
}

/// Where and how a wing's `i`-th aircraft starts: lined up on the runway for a `TAKEOFF` waypoint
/// (each one 40 m further back, 15 s later), else in the air at the first waypoint in echelon.
fn spawn(
    a: &AircraftAssets,
    wing: &Wing,
    i: usize,
    field: &HeightField,
    runways: &[il2_formats::statics::Placed],
) -> (Sim, AiPilot) {
    let skill = wing.skills.get(i).copied().unwrap_or(1);
    let way = wing.waypoints.clone();
    let Some(w0) = way.first() else {
        let sim = world::spawn_airborne(a.fm.clone(), field, 1000.0, 100.0);
        return (sim, AiPilot::new(way, 0, i, skill));
    };
    if w0.kind.starts_with("TAKEOFF") {
        if let Some((x, y, heading)) = world::takeoff_spot(runways, w0.x, w0.y) {
            let back = 40.0 * i as f64;
            let side = if i % 2 == 1 { 12.0 } else { 0.0 };
            let (fx, fy) = (heading.cos(), heading.sin());
            let (h, pitch) = a.parked;
            let sim = world::spawn_on_ground(
                a.fm.clone(),
                field,
                x - fx * back - fy * side,
                y - fy * back + fx * side,
                heading,
                h,
                pitch,
            );
            let mut p = AiPilot::new(way, 0, i, skill);
            p.phase = Phase::Lineup(3.0 + 15.0 * i as f64);
            return (sim, p);
        }
    }
    let next = way.get(1).unwrap_or(w0);
    let start = DVec3::new(w0.x, w0.y, w0.z.max(field.height_at(w0.x, w0.y) + 300.0));
    let dir = (DVec3::new(next.x, next.y, start.z) - start).normalize_or(DVec3::Y);
    let right = DVec3::new(dir.y, -dir.x, 0.0);
    let pos = start - dir * (40.0 * i as f64) + right * (30.0 * i as f64);
    let sim = world::spawn_at(a.fm.clone(), pos, pos + dir, (w0.speed / 3.6).max(70.0));
    let first = if w0.kind.starts_with("TAKEOFF") { 1 } else { 0 };
    let mut p = AiPilot::new(way.clone(), first, i, skill);
    p.ct.gear = 0.0;
    (sim, p)
}
