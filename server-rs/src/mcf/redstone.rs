use super::*;

impl Mcf {
    fn state_of(&self, id: u16) -> Option<(String, Vec<(String, String)>)> {
        self.props.get(id as usize).cloned()
    }

    fn with_prop(&self, id: u16, key: &str, val: &str) -> Option<u16> {
        let (n, mut p) = self.state_of(id)?;
        let slot = p.iter_mut().find(|k| k.0 == key)?;
        slot.1 = val.to_string();
        let key = format!("{}[{}]", n, p.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join(","));
        self.exact.get(&key).copied()
    }

    fn prop(&self, id: u16, key: &str) -> Option<String> {
        self.props.get(id as usize)?.1.iter().find(|k| k.0 == key).map(|k| k.1.clone())
    }

    fn set_prop(&mut self, env: &mut Env, x: i32, y: i32, z: i32, key: &str, val: &str) {
        if let Some(id) = self.with_prop(env.world.get(x, y, z), key, val) {
            self.set_block(env, x, y, z, id);
        }
    }

    fn button_sound(env: &mut Env, name: &str, x: i32, y: i32, z: i32, pressed: bool) {
        let sound = if name.contains("stone") { "block.stone_button.click" } else { "block.wooden_button.click" };
        env.events.push(super::exec::ev("pk_sound", None, serde_json::json!({
            "name": sound, "x": x, "y": y, "z": z, "vol": 0.6, "pitch": if pressed { 0.6 } else { 0.5 }
        })));
    }

    pub fn interact(&mut self, env: &mut Env, pid: u64, x: i32, y: i32, z: i32) {
        let id = env.world.get(x, y, z);
        let Some((name, _)) = self.state_of(id) else { return };
        let sound = if name.ends_with("_button") {
            if self.prop(id, "powered").as_deref() == Some("true") { return; }
            let time = if name.contains("stone") { 20 } else { 30 };
            self.pressed.insert((x, y, z), self.tick + time);
            self.set_prop(env, x, y, z, "powered", "true");
            Self::button_sound(env, &name, x, y, z, true);
            return;
        } else if name == "lever" {
            let on = self.prop(id, "powered").as_deref() != Some("true");
            self.set_prop(env, x, y, z, "powered", if on { "true" } else { "false" });
            "random.click"
        } else if (name.ends_with("_door") || name.ends_with("trapdoor") || name.ends_with("_fence_gate")) && !name.starts_with("iron") {
            let open = if self.prop(id, "open").as_deref() == Some("true") { "false" } else { "true" };
            self.set_prop(env, x, y, z, "open", open);
            match self.prop(id, "half").as_deref() {
                Some("lower") if name.ends_with("_door") => self.set_prop(env, x, y + 1, z, "open", open),
                Some("upper") if name.ends_with("_door") => self.set_prop(env, x, y - 1, z, "open", open),
                _ => {}
            }
            "random.door_open"
        } else {
            return;
        };
        env.events.push(super::exec::ev("pk_sound", Some(pid), serde_json::json!({  "name": sound, "x": x, "y": y, "z": z, "vol": 1.0, "pitch": 1.0 })));
    }

    fn powered_at(&self, env: &Env, x: i32, y: i32, z: i32, triggers: &[(i32, i32, i32)]) -> bool {
        let redstone = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].iter().any(|d| {
            self.props.get(env.world.get(x + d.0, y + d.1, z + d.2) as usize).map_or(false, |s| s.0 == "redstone_block")
        });
        redstone
            || triggers.iter().any(|&(tx, ty, tz)| {
                let id = env.world.get(tx, ty, tz);
                let Some(s) = self.props.get(id as usize) else { return false };
                if s.0.ends_with("_button") {
                    self.pressed.contains_key(&(tx, ty, tz))
                } else if s.0.ends_with("_pressure_plate") {
                    self.pressed_plates.contains_key(&(tx, ty, tz))
                } else {
                    self.prop(id, "powered").as_deref() == Some("true")
                }
            })
    }

    fn plate_doors(&self, env: &Env, (x, y, z): (i32, i32, i32)) -> Vec<(i32, i32, i32)> {
        let mut out = Vec::new();
        for cy in [y, y - 1] {
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let pos = (x + dx, cy + dy, z + dz);
                let id = env.world.get(pos.0, pos.1, pos.2);
                if self.props.get(id as usize).map_or(false, |s| s.0 == "iron_door" || s.0 == "iron_trapdoor") {
                    out.push(pos);
                }
            }
        }
        out
    }

    fn set_door(&mut self, env: &mut Env, (x, y, z): (i32, i32, i32), open: bool) {
        let value = if open { "true" } else { "false" };
        let id = env.world.get(x, y, z);
        if self.prop(id, "open").as_deref() == Some(value) {
            return;
        }
        let half = self.prop(id, "half");
        let door = self.state_of(id).map_or(false, |s| s.0 == "iron_door");
        self.set_prop(env, x, y, z, "open", value);
        match half.as_deref() {
            Some("lower") if door => self.set_prop(env, x, y + 1, z, "open", value),
            Some("upper") if door => self.set_prop(env, x, y - 1, z, "open", value),
            _ => {}
        }
        let name = if open { "random.door_open" } else { "random.door_close" };
        env.events.push(super::exec::ev("pk_sound", None, serde_json::json!({ "name": name, "x": x, "y": y, "z": z, "vol": 1.0, "pitch": 1.0 })));
    }

    fn set_plate(&mut self, env: &mut Env, (x, y, z): (i32, i32, i32), on: bool) {
        let Some((name, _)) = self.state_of(env.world.get(x, y, z)) else { return };
        if !name.ends_with("_pressure_plate") {
            return;
        }
        let state = match (name.contains("weighted"), on) {
            (true, true) => "power=1",
            (true, false) => "power=0",
            (false, true) => "powered=true",
            (false, false) => "powered=false",
        };
        if let Some(id) = self.exact.get(&format!("{}[{}]", name, state)).copied() {
            self.set_block(env, x, y, z, id);
        }
        env.events.push(super::exec::ev("pk_sound", None, serde_json::json!({ "name": "block.pressure_plate.click", "x": x, "y": y, "z": z, "vol": 1.0, "pitch": 1.0 })));
    }

    fn step_plates(&mut self, env: &mut Env) {
        let now = self.tick;
        let mut stood = Vec::new();
        for p in env.players.values().filter(|p| p.parkour && p.alive) {
            let y = (p.pos.y + 0.01).floor() as i32;
            for x in (p.pos.x - 0.2375).floor() as i32..=(p.pos.x + 0.2375).floor() as i32 {
                for z in (p.pos.z - 0.2375).floor() as i32..=(p.pos.z + 0.2375).floor() as i32 {
                    let id = env.world.get(x, y, z);
                    if let Some(s) = self.props.get(id as usize).filter(|s| s.0.ends_with("_pressure_plate")) {
                        stood.push(((x, y, z), if s.0.contains("weighted") { 10 } else { 20 }));
                    }
                }
            }
        }
        for (pos, hold) in stood {
            if self.pressed_plates.insert(pos, now + hold).is_none() {
                self.set_plate(env, pos, true);
                for door in self.plate_doors(env, pos) {
                    self.set_door(env, door, true);
                }
            }
        }
        let released: Vec<(i32, i32, i32)> = self.pressed_plates.iter().filter(|e| *e.1 <= now).map(|e| *e.0).collect();
        for pos in released {
            self.pressed_plates.remove(&pos);
            self.set_plate(env, pos, false);
            let held: Vec<(i32, i32, i32)> = self.pressed_plates.keys().flat_map(|&k| self.plate_doors(env, k)).collect();
            for door in self.plate_doors(env, pos) {
                if !held.contains(&door) {
                    self.set_door(env, door, false);
                }
            }
        }
    }

    pub fn step_triggers(&mut self, env: &mut Env) {
        self.step_plates(env);
        let now = self.tick;
        let released: Vec<(i32, i32, i32)> = self.pressed.iter().filter(|e| *e.1 <= now).map(|e| *e.0).collect();
        for (x, y, z) in released {
            self.pressed.remove(&(x, y, z));
            if let Some((name, _)) = self.state_of(env.world.get(x, y, z)) {
                if name.ends_with("_button") && self.prop(env.world.get(x, y, z), "powered").as_deref() == Some("true") {
                    self.set_prop(env, x, y, z, "powered", "false");
                    Self::button_sound(env, &name, x, y, z, false);
                }
            }
        }
        for i in 0..self.cmdblocks.len() {
            let c = self.cmdblocks[i].clone();
            let on = c.auto || self.powered_at(env, c.x, c.y, c.z, &c.triggers);
            let was = self.powered.contains(&i);
            if on {
                self.powered.insert(i);
            } else {
                self.powered.remove(&i);
            }
            if on && (c.repeating || !was) {
                let ctx = Ctx::at((c.x as f64 + 0.5, c.y as f64 + 0.5, c.z as f64 + 0.5));
                self.line(env, &c.command, &ctx);
            }
        }
    }
}
