use super::*;
use crate::parkour::maps::PARKOUR_JSON;

const PARKOUR_PACKS: &str = include_str!("../../../public/maps/parkour-datapacks.json");
const PARKOUR_STATE: &str = include_str!("../../../public/maps/parkour-state.json");

pub(super) fn new_runtime(world: &World) -> Mcf {
    let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap_or_default();
    Mcf::new(&json(PARKOUR_PACKS), &json(PARKOUR_JSON), &json(PARKOUR_STATE), world.data.clone())
}

impl Game {
    pub(crate) fn teleport_to_parkour_level(&mut self, id: u64, args: &str) -> Result<i32, &'static str> {
        let player = self.players.get(&id).filter(|player| player.admin).ok_or("Only admins can use /tplvl.")?;
        if !player.parkour || !player.alive { return Err("Join Parkour and respawn before using /tplvl."); }
        let level: i32 = args.trim().parse().map_err(|_| "Usage: /tplvl <level>")?;
        let checkpoint = self.mcf.funcs.get("main:set_spawnpoint").into_iter().flatten().find_map(|line| {
            let mut parts = line.split_whitespace();
            if parts.next()? != "spawnpoint" { return None; }
            let range = parts.next()?.strip_prefix("@a[scores={level=")?.strip_suffix("}]")?;
            let matches = if let Some((min, max)) = range.split_once("..") {
                let min = min.parse::<i32>().ok()?;
                let max = max.parse::<i32>().ok()?;
                (min..=max).contains(&level)
            } else {
                range.parse::<i32>().ok()? == level
            };
            if !matches { return None; }
            let x: f64 = parts.next()?.parse().ok()?;
            let y: f64 = parts.next()?.parse().ok()?;
            let z: f64 = parts.next()?.parse().ok()?;
            let yaw: f64 = parts.next()?.parse().ok()?;
            let pitch: f64 = parts.next()?.parse().ok()?;
            Some((x + 0.5, y, z + 0.5, yaw, pitch))
        }).ok_or("That Parkour level has no checkpoint.")?;
        let name = player.name.clone();
        let (x, y, z, yaw, pitch) = checkpoint;
        self.parkour_env(|mcf, env| {
            let tags = mcf.ptags.entry(id).or_default();
            for tag in ["spawn", "end", "finished"] { tags.remove(tag); }
            tags.insert("ingame".into());
            mcf.set_score("level", &name, level);
            mcf.pspawn.insert(id, checkpoint);
            mcf.tp_player(env, id, (x, y, z), Some((yaw, pitch)));
        });
        self.save_progress(id);
        Ok(level)
    }

    pub(super) fn save_progress(&mut self, id: u64) {
        let Some(p) = self.players.get(&id).filter(|p| p.parkour && !p.spectator) else {
            return;
        };
        let key = p.progress_key.clone();
        let mut store = self.progress.lock().unwrap();
        let old = store.data.get(&key);
        let pos = if p.alive && p.pos.y >= 0.0 {
            Some((p.pos.x, p.pos.y, p.pos.z, p.yaw, p.pitch))
        } else {
            old.and_then(|s| s.pos)
        };
        let mut tags: Vec<String> = self.mcf.ptags.get(&id).map(|t| t.iter().cloned().collect()).unwrap_or_default();
        tags.sort();
        let mut next = crate::progress::Saved {
            revision: old.map_or(0, |s| s.revision),
            velocity: if p.alive && p.pos.y >= 0.0 { Some((p.vel.x, p.vel.y, p.vel.z)) } else { None },
            pos,
            spawn: self.mcf.spawn_of(id),
            tags,
            mode: self.mcf.pmode.get(&id).cloned(),
            elytra: self.mcf.pelytra.contains(&id),
            scores: self.mcf.scores.iter().filter_map(|(o, m)| m.get(&p.name).map(|v| (o.clone(), *v))).collect(),
        };
        if old != Some(&next) {
            next.revision = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros() as u64).max(next.revision + 1);
            if let Some(writer) = &p.progress_writer { writer.send_replace(Some(next.clone())); }
            store.data.insert(key, next);
            store.dirty = true;
        }
    }

    pub(super) fn restore_progress(&mut self, id: u64) {
        let Some(name) = self.players.get(&id).map(|p| p.name.clone()) else {
            return;
        };
        let Some(saved) = self.progress.lock().unwrap().data.get(&self.players[&id].progress_key).cloned() else {
            return;
        };
        self.mcf.ptags.insert(id, saved.tags.into_iter().collect());
        if let Some(mode) = saved.mode {
            self.mcf.pmode.insert(id, mode);
        }
        if let Some(spawn) = saved.spawn {
            self.mcf.pspawn.insert(id, spawn);
        }
        if saved.elytra {
            self.mcf.pelytra.insert(id);
        }
        for (objective, value) in saved.scores {
            self.mcf.set_score(&objective, &name, value);
        }
        let resume = saved.pos.or_else(|| saved.spawn.map(|(x,y,z,yaw,pitch)| (x,y,z,yaw.to_radians(),pitch.to_radians())));
        if let (Some((x, y, z, yaw, pitch)), Some(p)) = (resume, self.players.get_mut(&id)) {
            p.pos = Vec3 { x, y, z };
            p.fall_distance = 0.0;
            p.prev = p.pos;
            if let Some((vx, vy, vz)) = saved.velocity { p.vel = Vec3 { x: vx, y: vy, z: vz }; }
            p.yaw = yaw;
            p.pitch = pitch;
            p.prev_yaw = yaw;
            p.prev_pitch = pitch;
            self.events.push(crate::mcf::tp_event(id, (x, y, z), yaw, pitch));
        }
    }

    pub(super) fn parkour_env<R>(&mut self, f: impl FnOnce(&mut Mcf, &mut Env) -> R) -> R {
        let mut env = Env { players: &mut self.players, world: &mut self.parkour, events: &mut self.events };
        f(&mut self.mcf, &mut env)
    }

    pub(crate) fn sync_parkour_player(&mut self, id: u64) {
        if self.players.get(&id).is_some_and(|p| p.parkour) {
            self.parkour_env(|mcf, env| mcf.full_sync(env, id));
        }
    }

    pub(super) fn tick_parkour(&mut self) {
        if !self.players.values().any(|p| p.parkour) {
            return;
        }
        // Level 1 starts directly above the boundary with level 20. Reject the
        // shortcut before the datapack can assign the level 20 checkpoint.
        let bypasses: Vec<_> = self.players.values().filter(|p| {
            p.parkour && p.alive && !p.spectator && !p.creative
                && !self.mcf.ptags.get(&p.id).is_some_and(|tags| tags.contains("training_mode"))
                && self.mcf.score("level", &p.name).unwrap_or(0) < 19
                && p.pos.y >= 0.0 && p.pos.x + 0.3 > -138.0 && p.pos.x - 0.3 < -118.0
                && p.pos.z + 0.3 > 868.0 && p.pos.z - 0.3 < 888.0
        }).map(|p| p.id).collect();
        for id in bypasses { self.fall(id); }
        self.parkour_env(|mcf, env| {
            mcf.run_tick(env);
            mcf.delta_sync(env);
        });
        if self.time % 5 == 0 {
            let ids: Vec<u64> = self.players.values().filter(|p| p.parkour).map(|p| p.id).collect();
            for id in ids {
                self.save_progress(id);
            }
        }
    }
}
