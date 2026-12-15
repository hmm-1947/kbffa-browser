use super::*;

impl Game {
    pub(super) fn place_block(&mut self, id: u64) -> bool {
        let hit = match self.target(id) {
            Some(h) => h,
            None => return false,
        };
        let x = hit.x + hit.nx;
        let y = hit.y + hit.ny;
        let z = hit.z + hit.nz;
        if !self.can_place(x, y, z) || self.in_spawn_build_zone(x, y, z) {
            return false;
        }
        let block_id = self.players.get(&id).unwrap().block;
        self.world.set(x, y, z, block_id as u16);
        self.placed.insert((x, y, z), self.time + BLOCK_LIFETIME);
        let p = self.players.get_mut(&id).unwrap();
        p.stats.blocks_placed += 1;
        self.events.push(GameEvent {
            kind: "block_place".to_string(),
            id: Some(id),
            victim: None,
            killer: None,
            sound: Some(sound_of(block_id).to_string()),
            power: None,
            text: None,
            ..Default::default()
        });
        true
    }

    pub(super) fn place_plate(&mut self, id: u64) {
        if self.players.get(&id).unwrap().plate.is_some() {
            self.events.push(GameEvent::simple("plate_cd", id));
            return;
        }
        let hit = match self.target(id) {
            Some(h) if h.ny == 1 => h,
            _ => return,
        };
        let (x, y, z) = (hit.x, hit.y + 1, hit.z);
        if in_ad_zone(x, y, z) || self.in_spawn_build_zone(x, y, z)
            || self.world.get(x, y, z) != 0 || self.plates.iter().any(|pl| pl.x == x && pl.y == y && pl.z == z) {
            return;
        }
        let plate_id = self.next_entity_id;
        self.next_entity_id += 1;
        self.plates.push(Plate { id: plate_id, x, y, z, owner: id, expire: self.time + PLATE_LIFETIME });
        let p = self.players.get_mut(&id).unwrap();
        p.plate = Some(plate_id);
        p.swing_tick = self.time;
        self.events.push(GameEvent::simple("plate_place", id));
    }

    pub(super) fn update_plates(&mut self) {
        let launch_speed = if self.arena_event == Some(ArenaEvent::SuperLaunchPlates) { PLATE_LAUNCH_VY * 1.35 } else { PLATE_LAUNCH_VY };
        let mut i = self.plates.len();
        while i > 0 {
            i -= 1;
            let (px, py, pz, expire, owner, plate_id) = {
                let pl = &self.plates[i];
                (pl.x, pl.y, pl.z, pl.expire, pl.owner, pl.id)
            };
            if self.time >= expire || !self.world.is_solid(px, py - 1, pz) {
                self.plates.remove(i);
                if let Some(o) = self.players.get_mut(&owner) {
                    if o.plate == Some(plate_id) {
                        o.plate = None;
                    }
                }
                continue;
            }
            let mut launched = Vec::new();
            for (qid, q) in &self.players {
                if !q.alive || q.hidden() || q.parkour {
                    continue;
                }
                let b = player_box(&q.pos, 0.0);
                if b.min_x < px as f64 + 0.875
                    && b.max_x > px as f64 + 0.125
                    && b.min_z < pz as f64 + 0.875
                    && b.max_z > pz as f64 + 0.125
                    && b.min_y < py as f64 + 0.25
                    && b.max_y > py as f64
                {
                    launched.push(*qid);
                }
            }
            for qid in launched {
                let q = self.players.get_mut(&qid).unwrap();
                q.vel.y = launch_speed;
                q.on_ground = false;
                q.airborne_cause = (owner != qid).then_some((AirborneCause::Plate(owner), self.time, q.movement_epoch));
                self.events.push(GameEvent::simple("launch", qid));
            }
        }
    }

    pub(super) fn shoot(&mut self, id: u64) {
        let (bow_ticks, arrows, yaw, eye, look) = {
            let p = self.players.get(&id).unwrap();
            (p.bow_ticks, p.arrows, p.yaw, p.eye(), p.look())
        };
        let mut f = bow_ticks as f64 / 20.0;
        f = (f * f + f * 2.0) / 3.0;
        if f < 0.1 {
            return;
        }
        if f > 1.0 {
            f = 1.0;
        }
        if !INFINITE_ARROWS {
            if arrows <= 0 {
                return;
            }
            self.players.get_mut(&id).unwrap().arrows -= 1;
        }
        let sp = f * 3.0;
        let pos = Vec3 { x: eye.x - yaw.cos() * 0.16, y: eye.y - 0.1, z: eye.z - yaw.sin() * 0.16 };
        let vel = Vec3 {
            x: (look.x + gauss() * 0.0075) * sp,
            y: (look.y + gauss() * 0.0075) * sp,
            z: (look.z + gauss() * 0.0075) * sp,
        };
        let eid = self.next_entity_id;
        self.next_entity_id += 1;
        self.arrows.push(Projectile { id: eid, pos, prev: pos, vel, owner: id, age: 0, stuck: false, stuck_ticks: 0 });
        self.events.push(GameEvent { kind: "bow_shoot".to_string(), id: Some(id), victim: None, killer: None, sound: None, power: Some(f), text: None, ..Default::default() });
        self.players.get_mut(&id).unwrap().swing_tick = self.time;
    }

    pub(super) fn pearl_origin(eye: Vec3, yaw: f64) -> Vec3 {
        Vec3 { x: eye.x - yaw.cos() * 0.16, y: eye.y - 0.1, z: eye.z - yaw.sin() * 0.16 }
    }

    pub(super) fn throw_pearl(&mut self, id: u64) {
        let (pearls, yaw, eye, look) = {
            let p = self.players.get(&id).unwrap();
            (p.pearls, p.yaw, p.eye(), p.look())
        };
        if pearls <= 0 {
            return;
        }
        self.players.get_mut(&id).unwrap().pearls -= 1;
        let pos = Self::pearl_origin(eye, yaw);
        let vel = Vec3 {
            x: (look.x + gauss() * 0.0075) * PEARL_SPEED,
            y: (look.y + gauss() * 0.0075) * PEARL_SPEED,
            z: (look.z + gauss() * 0.0075) * PEARL_SPEED,
        };
        let eid = self.next_entity_id;
        self.next_entity_id += 1;
        self.pearls.push(Projectile { id: eid, pos, prev: pos, vel, owner: id, age: 0, stuck: false, stuck_ticks: 0 });
        let p = self.players.get_mut(&id).unwrap();
        p.stats.pearls_thrown += 1;
        p.swing_tick = self.time;
        self.events.push(GameEvent::simple("pearl_throw", id));
    }

    fn sweep(&self, pr: &Projectile, sp: f64, dx: f64, dy: f64, dz: f64) -> (Option<crate::raycast::RayHit>, f64, Option<u64>) {
        let bh = raycast_blocks(&self.world, pr.pos.x, pr.pos.y, pr.pos.z, dx, dy, dz, sp);
        let mut bt = bh.as_ref().map(|h| h.t).unwrap_or(sp);
        let mut who = None;
        for (qid, q) in &self.players {
            if !q.alive || q.hidden() || q.parkour || (*qid == pr.owner && pr.age < 5) {
                continue;
            }
            if let Some(t) = ray_box(pr.pos.x, pr.pos.y, pr.pos.z, dx, dy, dz, &player_box(&q.pos, 0.3), bt) {
                if t <= bt {
                    who = Some(*qid);
                    bt = t;
                }
            }
        }
        (bh, bt, who)
    }

    pub(super) fn update_arrows(&mut self) {
        let mut i = self.arrows.len();
        while i > 0 {
            i -= 1;
            self.arrows[i].prev = self.arrows[i].pos;
            if self.arrows[i].stuck {
                self.arrows[i].stuck_ticks += 1;
                if self.arrows[i].stuck_ticks > ARROW_STAY_TICKS {
                    self.arrows.remove(i);
                }
                continue;
            }
            self.arrows[i].age += 1;
            let v = self.arrows[i].vel;
            let sp = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
            if sp < 1e-6 {
                let a = &mut self.arrows[i];
                a.stuck = true;
                a.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
                continue;
            }
            let (dx, dy, dz) = (v.x / sp, v.y / sp, v.z / sp);
            let (bh, bt, who) = self.sweep(&self.arrows[i], sp, dx, dy, dz);
            if who.is_some() || bh.is_some() {
                let a = &self.arrows[i];
                let owner = a.owner;
                let impact = Vec3 { x: a.pos.x + dx * bt, y: a.pos.y + dy * bt, z: a.pos.z + dz * bt };
                let splash = self.arena_event == Some(ArenaEvent::SplashArrows);
                if let Some(victim) = who {
                    if self.hit_from(victim, owner, splash.then_some(impact)) && owner != victim {
                        self.events.push(GameEvent::simple("arrow_hit_player", owner));
                    }
                    self.arrows.remove(i);
                } else {
                    let a = &mut self.arrows[i];
                    a.pos = impact;
                    a.stuck = true;
                    a.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
                    self.events.push(GameEvent::simple("arrow_hit", owner));
                }
                if splash {
                    self.arrow_splash(impact, owner, who);
                }
                continue;
            }
            let a = &mut self.arrows[i];
            a.pos.x += a.vel.x;
            a.pos.y += a.vel.y;
            a.pos.z += a.vel.z;
            a.vel.x *= 0.99;
            a.vel.y = a.vel.y * 0.99 - 0.05;
            a.vel.z *= 0.99;
            if a.pos.y < VOID_Y - 30.0 {
                self.arrows.remove(i);
            }
        }
    }

    fn arrow_splash(&mut self, impact: Vec3, owner: u64, direct_hit: Option<u64>) {
        const RADIUS: f64 = 3.5;
        self.events.push(GameEvent {
            kind: "arrow_splash".into(),
            world: Some(false),
            extra: Some(serde_json::json!([impact.x, impact.y, impact.z])),
            ..Default::default()
        });
        let targets: Vec<u64> = self.players.values().filter(|p| {
            let dx = p.pos.x - impact.x;
            let dy = p.pos.y + PH / 2.0 - impact.y;
            let dz = p.pos.z - impact.z;
            p.id != owner && Some(p.id) != direct_hit && p.alive && !p.hidden() && !p.parkour && !p.creative
                && dx * dx + dy * dy + dz * dz <= RADIUS * RADIUS
        }).map(|p| p.id).collect();
        for target in targets {
            self.hit_from(target, owner, Some(impact));
        }
    }

    pub(super) fn update_pearls(&mut self) {
        let mut i = self.pearls.len();
        while i > 0 {
            i -= 1;
            self.pearls[i].prev = self.pearls[i].pos;
            self.pearls[i].age += 1;
            let v = self.pearls[i].vel;
            let sp = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
            if sp < 1e-6 {
                self.pearls.remove(i);
                continue;
            }
            let (dx, dy, dz) = (v.x / sp, v.y / sp, v.z / sp);
            let (bh, bt, who) = self.sweep(&self.pearls[i], sp, dx, dy, dz);
            if who.is_some() || bh.is_some() {
                let owner = self.pearls[i].owner;
                let pos = self.pearls[i].pos;
                let pt = Vec3 { x: pos.x + dx * bt, y: pos.y + dy * bt, z: pos.z + dz * bt };
                if let Some(w) = who {
                    if w != owner {
                        self.hit(w, owner);
                    }
                }
                let alive = self.players.get(&owner).map(|o| o.alive).unwrap_or(false);
                if alive {
                    let normal = if who.is_none() { bh.map(|h| (h.nx, h.ny, h.nz)) } else { None };
                    self.teleport(owner, pt, normal);
                }
                self.pearls.remove(i);
                continue;
            }
            let pr = &mut self.pearls[i];
            pr.pos.x += pr.vel.x;
            pr.pos.y += pr.vel.y;
            pr.pos.z += pr.vel.z;
            pr.vel.x *= PEARL_DRAG;
            pr.vel.y = pr.vel.y * PEARL_DRAG - PEARL_GRAVITY;
            pr.vel.z *= PEARL_DRAG;
            if pr.pos.y < VOID_Y - 40.0 || pr.age > 300 {
                self.pearls.remove(i);
            }
        }
    }

    fn teleport(&mut self, id: u64, pt: Vec3, n: Option<(i32, i32, i32)>) {
        let mut x = pt.x;
        let mut y = pt.y;
        let mut z = pt.z;
        if let Some((nx, ny, nz)) = n {
            if (ny as f64).abs() < 0.5 {
                x += nx as f64 * 0.31;
                z += nz as f64 * 0.31;
            } else if ny < 0 {
                y -= 1.8;
            }
        }
        let p = self.players.get_mut(&id).unwrap();
        p.movement_epoch = p.movement_epoch.wrapping_add(1);
        p.airborne_cause = Some((AirborneCause::Pearl, self.time, p.movement_epoch));
        p.pos.x = x;
        p.pos.y = y;
        p.pos.z = z;
        for _ in 0..80 {
            if !overlaps_solid(&self.world, &player_box(&p.pos, 0.0)) {
                break;
            }
            p.pos.y += 0.1;
        }
        p.fall_distance = 0.0;
        p.prev = p.pos;
        self.events.push(GameEvent::simple("teleport", id));
    }
}
