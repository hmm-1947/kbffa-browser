use super::*;

const LEVEL_TWENTY_SEVEN_PULSE: u64 = (1 << 6) | (1 << 12) | (1 << 22) | (1 << 28);

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommandBlockMode { Impulse, Repeat, Chain }

#[derive(Clone, Copy)]
struct CommandBlockState {
    mode: CommandBlockMode,
    direction: (i32, i32, i32),
    yaw: f64,
    conditional: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imported_command_blocks_follow_chain_direction_and_conditions() {
        let blocks = [
            (1, 1, 1, "function imported:begin", 0),
            (2, 1, 1, "scoreboard players add #runner test 10", 1),
            (3, 1, 1, "execute if block 0 1 1 air run scoreboard players add #runner test 10000", 1),
            (4, 1, 1, "scoreboard players add #runner test 10000", 1),
            (5, 1, 1, "scoreboard players add #runner test 100", 1),
            (5, 1, 2, "scoreboard players add #runner test 1000", 1),
            (1, 1, 4, "scoreboard players add #repeat test 1", 1),
        ].map(|(x,y,z,command,auto)| json!({
            "id": "minecraft:command_block", "x":x, "y":y, "z":z, "Command":command, "auto":auto
        }));
        let meta = json!({"palette": [
            "minecraft:air", "minecraft:redstone_block", "minecraft:command_block[facing=east]",
            "minecraft:chain_command_block[conditional=true,facing=east]",
            "minecraft:chain_command_block[facing=east]", "minecraft:chain_command_block[facing=south]",
            "minecraft:chain_command_block[conditional=true,facing=south]", "minecraft:repeating_command_block"
        ], "blockEntities":blocks, "enabledDatapacks":["base", "custom"]});
        let packs = json!({
            "base/data/imported/function/begin.mcfunction": "scoreboard players add #runner test 10000",
            "custom/data/imported/function/begin.mcfunction": "scoreboard players add #runner test 1",
            "disabled/data/imported/function/begin.mcfunction": "scoreboard players add #runner test 10000"
        });
        let mut world = World::sized(8, 4, 8, 0, 0, 0);
        for (x, z, id) in [(0,1,1),(1,1,2),(2,1,3),(3,1,4),(4,1,3),(5,1,5),(5,2,6),(1,4,7)] {
            world.set(x, 1, z, id);
        }
        let mut mcf = Mcf::new(&packs, &meta, &Value::Null, world.data.clone());
        let mut players = HashMap::new();
        let mut events = Vec::new();
        let mut env = Env { players: &mut players, world: &mut world, events: &mut events };
        mcf.run_tick(&mut env);
        assert_eq!(mcf.score("test", "#runner"), None);
        mcf.run_tick(&mut env);
        assert_eq!(mcf.score("test", "#runner"), Some(1111));
        mcf.run_tick(&mut env);
        assert_eq!(mcf.score("test", "#runner"), Some(1111));
        assert_eq!(mcf.score("test", "#repeat"), Some(2));
    }
}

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
            if self.pressed.contains_key(&(x, y, z)) { return; }
            let time = if (x, y, z) == (-124, 7, 947) { 100 } else if name.contains("stone") { 20 } else { 30 };
            self.pressed.insert((x, y, z), self.tick + time);
            self.set_prop(env, x, y, z, "powered", "true");
            self.dispense_track_cart(env, (x, y, z));
            for door in self.button_doors(env, (x, y, z)) {
                self.set_door(env, door, true);
            }
            Self::button_sound(env, &name, x, y, z, true);
            return;
        } else if name == "iron_door" && x == -114 && (38..=39).contains(&y) && z == 935 {
            self.pressed_plates.insert((-115, 38, 935), self.tick + 40);
            self.set_door(env, (-114, 38, 935), true);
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
                    out.push(self.door_base(id, pos));
                }
            }
        }
        out
    }

    fn door_base(&self, id: u16, (x, y, z): (i32, i32, i32)) -> (i32, i32, i32) {
        if self.prop(id, "half").as_deref() == Some("upper") {
            (x, y - 1, z)
        } else {
            (x, y, z)
        }
    }

    fn button_doors(&self, env: &Env, (x, y, z): (i32, i32, i32)) -> Vec<(i32, i32, i32)> {
        let id = env.world.get(x, y, z);
        let support = match self.prop(id, "face").as_deref() {
            Some("floor") => (x, y - 1, z),
            Some("ceiling") => (x, y + 1, z),
            _ => match self.prop(id, "facing").as_deref() {
                Some("north") => (x, y, z + 1),
                Some("south") => (x, y, z - 1),
                Some("east") => (x - 1, y, z),
                Some("west") => (x + 1, y, z),
                _ => (x, y, z),
            },
        };
        let mut doors = Vec::new();
        // The buried redstone circuit connects this floor button to the distant iron door.
        if (x, y, z) == (-124, 7, 947) {
            doors.push((-133, 6, 948));
        }
        for (x, y, z) in [(x, y, z), support] {
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let pos = (x + dx, y + dy, z + dz);
                let id = env.world.get(pos.0, pos.1, pos.2);
                if self.props.get(id as usize).is_some_and(|s| matches!(s.0.as_str(), "iron_door" | "iron_trapdoor")) {
                    let door = self.door_base(id, pos);
                    if !doors.contains(&door) {
                        doors.push(door);
                    }
                }
            }
        }
        doors
    }

    fn release_door(&mut self, env: &mut Env, door: (i32, i32, i32)) {
        if !self.pressed.keys().any(|&pos| self.button_doors(env, pos).contains(&door))
            && !self.pressed_plates.keys().any(|&pos| self.plate_doors(env, pos).contains(&door))
        {
            self.set_door(env, door, false);
        }
    }

    fn set_door(&mut self, env: &mut Env, (x, y, z): (i32, i32, i32), open: bool) {
        let value = if open { "true" } else { "false" };
        let id = env.world.get(x, y, z);
        let half = self.prop(id, "half");
        let door = self.state_of(id).map_or(false, |s| s.0 == "iron_door");
        let other_y = match half.as_deref() {
            Some("lower") if door => Some(y + 1),
            Some("upper") if door => Some(y - 1),
            _ => None,
        };
        let changed = self.prop(id, "open").as_deref() != Some(value)
            || other_y.is_some_and(|other| self.prop(env.world.get(x, other, z), "open").as_deref() != Some(value));
        if !changed { return; }
        self.set_prop(env, x, y, z, "open", value);
        if let Some(other) = other_y {
            self.set_prop(env, x, other, z, "open", value);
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
        for p in env.players.values().filter(|p| p.parkour && p.alive && !p.spectator) {
            let y = (p.pos.y + 0.01).floor() as i32;
            // Level 42 has a pressure plate on only one side of its narrow iron doorway.
            // Keep it powered while a player approaches from either side or crosses it.
            if (-120.0..-108.0).contains(&p.pos.x)
                && (35.0..45.0).contains(&p.pos.y)
                && (930.0..941.0).contains(&p.pos.z)
            {
                stood.push(((-115, 38, 935), 40));
            }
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
            // Reassert this narrow passage while it is occupied, including players
            // approaching the closed door off-center from the far side.
            if pos == (-115, 38, 935) {
                self.set_door(env, (-114, 38, 935), true);
            }
            if self.pressed_plates.insert(pos, now + hold).is_none() {
                self.set_plate(env, pos, true);
                for door in self.plate_doors(env, pos) {
                    self.set_door(env, door, true);
                }
                if let Some(doors) = self.latched_plate_doors.get(&pos).cloned() {
                    for (x, y, z) in doors {
                        if self.block_matches("iron_door[half=lower]", env.world.get(x, y, z)) {
                            self.set_door(env, (x, y, z), true);
                        }
                    }
                }
            }
        }
        let released: Vec<(i32, i32, i32)> = self.pressed_plates.iter().filter(|e| *e.1 <= now).map(|e| *e.0).collect();
        for pos in released {
            self.pressed_plates.remove(&pos);
            self.set_plate(env, pos, false);
            for door in self.plate_doors(env, pos) {
                self.release_door(env, door);
            }
        }
    }

    pub fn step_triggers(&mut self, env: &mut Env) {
        self.step_level_five_pistons(env);
        self.step_level_eleven_piston(env);
        self.step_plates(env);
        self.step_level_twenty_two_piston(env);
        self.step_level_twenty_seven_pistons(env);
        self.step_level_twenty_nine_pistons(env);
        self.step_level_thirty_four_pistons(env);
        for (button, piston) in [((-32, 12, 938), (-31, 9, 938)), ((-51, 45, 1010), (-50, 43, 1009))] {
            let powered = self.pressed.contains_key(&button);
            self.move_sticky_piston(env, piston, (0, 1, 0), "up", powered, None);
        }
        self.step_level_twenty_seven_lamp(env);
        let now = self.tick;
        let released: Vec<(i32, i32, i32)> = self.pressed.iter().filter(|e| *e.1 <= now).map(|e| *e.0).collect();
        for (x, y, z) in released {
            self.pressed.remove(&(x, y, z));
            if let Some((name, _)) = self.state_of(env.world.get(x, y, z)) {
                if name.ends_with("_button") && self.prop(env.world.get(x, y, z), "powered").as_deref() == Some("true") {
                    self.set_prop(env, x, y, z, "powered", "false");
                    Self::button_sound(env, &name, x, y, z, false);
                    for door in self.button_doors(env, (x, y, z)) {
                        self.release_door(env, door);
                    }
                }
            }
        }
        self.step_command_blocks(env);
        self.step_level_fifteen_doors(env);
    }

    fn command_block_state(&self, env: &Env, (x, y, z): (i32, i32, i32)) -> Option<CommandBlockState> {
        let (name, props) = self.props.get(env.world.get(x, y, z) as usize)?;
        let mode = match name.as_str() {
            "command_block" => CommandBlockMode::Impulse,
            "repeating_command_block" => CommandBlockMode::Repeat,
            "chain_command_block" => CommandBlockMode::Chain,
            _ => return None,
        };
        let prop = |key| props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        let (direction, yaw) = match prop("facing") {
            Some("south") => ((0, 0, 1), 0.0),
            Some("west") => ((-1, 0, 0), 90.0),
            Some("east") => ((1, 0, 0), -90.0),
            Some("up") => ((0, 1, 0), 0.0),
            Some("down") => ((0, -1, 0), 0.0),
            _ => ((0, 0, -1), 180.0),
        };
        Some(CommandBlockState { mode, direction, yaw, conditional: prop("conditional") == Some("true") })
    }

    fn command_block_condition(&self, env: &Env, (x, y, z): (i32, i32, i32), state: CommandBlockState) -> bool {
        let (dx, dy, dz) = state.direction;
        let behind = (x - dx, y - dy, z - dz);
        !state.conditional || (self.command_block_state(env, behind).is_some()
            && self.cmdblock_at.get(&behind).is_some_and(|&i| self.cmdblock_success[i] > 0))
    }

    fn run_command_block(&mut self, env: &mut Env, i: usize, state: CommandBlockState) {
        let (x, y, z) = self.cmdblocks[i].pos();
        let command = self.cmdblocks[i].command.clone();
        let mut ctx = Ctx::at((x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5));
        ctx.rot.0 = state.yaw;
        self.cmdblock_success[i] = self.line(env, &command, &ctx).max(0);
    }

    fn step_command_blocks(&mut self, env: &mut Env) {
        let mut visited = HashSet::new();
        for i in 0..self.cmdblocks.len() {
            let pos = self.cmdblocks[i].pos();
            let due = self.cmdblock_pending.remove(&i);
            let Some(state) = self.command_block_state(env, pos) else {
                self.powered.remove(&i);
                self.cmdblock_success[i] = 0;
                continue;
            };
            if state.mode == CommandBlockMode::Chain { continue; }
            let c = &self.cmdblocks[i];
            let on = c.auto || self.powered_at(env, c.x, c.y, c.z, &c.triggers);
            let was = if on { !self.powered.insert(i) } else { self.powered.remove(&i) };
            if on && (state.mode == CommandBlockMode::Repeat || !was) {
                self.cmdblock_pending.insert(i, self.command_block_condition(env, pos, state));
            }
            match due {
                Some(true) => {
                    self.run_command_block(env, i, state);
                    self.run_command_chain(env, pos, state.direction, &mut visited);
                }
                Some(false) => self.cmdblock_success[i] = 0,
                None => {}
            }
        }
    }

    fn run_command_chain(
        &mut self, env: &mut Env, mut pos: (i32, i32, i32),
        mut direction: (i32, i32, i32), visited: &mut HashSet<usize>,
    ) {
        for _ in 0..65536 {
            pos = (pos.0 + direction.0, pos.1 + direction.1, pos.2 + direction.2);
            let Some(&i) = self.cmdblock_at.get(&pos) else { break };
            let Some(state) = self.command_block_state(env, pos) else { break };
            if state.mode != CommandBlockMode::Chain { break; }
            let c = &self.cmdblocks[i];
            if c.auto || self.powered_at(env, c.x, c.y, c.z, &c.triggers) {
                if self.command_block_condition(env, pos, state) {
                    if !visited.insert(i) { break; }
                    self.run_command_block(env, i, state);
                } else {
                    self.cmdblock_success[i] = 0;
                }
            }
            direction = state.direction;
        }
    }

    fn step_level_fifteen_doors(&mut self, env: &mut Env) {
        // The map's timer places torches two blocks below these doors. The
        // solid blocks above the torches relay power to the lower door halves.
        for x in [-32, -31] {
            let torch = env.world.get(x, 1, 884);
            let powered = self.block_matches("redstone_torch", torch)
                && self.prop(torch, "lit").as_deref() != Some("false")
                && env.world.is_solid(x, 2, 884);
            if self.block_matches("iron_door[half=lower]", env.world.get(x, 3, 884)) {
                self.set_door(env, (x, 3, 884), powered);
            }
        }
    }

    fn step_level_five_pistons(&mut self, env: &mut Env) {
        // The level's tick function switches this redstone block. The two
        // mirrored lines each pass through 9, 17 and 25 redstone ticks of delay.
        let source = env.world.get(-52, 42, 861);
        let powered = self.props.get(source as usize).is_some_and(|s| s.0 == "redstone_block");
        let previous = self.level_five_redstone;
        self.level_five_redstone = (previous << 1) | u64::from(powered);
        let changed = previous ^ self.level_five_redstone;
        for (y, z, delay) in [(43, 854, 18), (42, 849, 34), (43, 846, 50)] {
            let bit = 1 << delay;
            if changed & bit == 0 {
                continue;
            }
            let extend = self.level_five_redstone & bit != 0;
            for (x, dx, facing) in [(-56, 1, "east"), (-48, -1, "west")] {
                self.move_sticky_piston(env, (x, y, z), (dx, 0, 0), facing, extend, None);
            }
        }
    }

    fn step_level_eleven_piston(&mut self, env: &mut Env) {
        // Three four-redstone-tick repeaters connect the button to the piston.
        let powered = self.pressed.contains_key(&(60, 41, 884));
        let previous = self.level_eleven_redstone;
        self.level_eleven_redstone = (previous << 1) | u64::from(powered);
        let delay = 1 << 24;
        if (previous ^ self.level_eleven_redstone) & delay != 0 {
            self.move_sticky_piston(env, (57, 39, 877), (0, 1, 0), "up", self.level_eleven_redstone & delay != 0, None);
        }
    }

    fn step_level_twenty_two_piston(&mut self, env: &mut Env) {
        // The plate cuts power to the normally extended piston through two
        // four-redstone-tick repeaters and an inverting redstone torch.
        let pressed = self.pressed_plates.contains_key(&(-114, 52, 906));
        let previous = self.level_twenty_two_redstone;
        self.level_twenty_two_redstone = (previous << 1) | u32::from(pressed);
        let delay = 1 << 18;
        if (previous ^ self.level_twenty_two_redstone) & delay != 0 {
            let extend = self.level_twenty_two_redstone & delay == 0;
            self.move_sticky_piston(env, (-118, 51, 906), (1, 0, 0), "east", extend, None);
        }
    }

    fn step_level_twenty_seven_pistons(&mut self, env: &mut Env) {
        let pressed = self.pressed_plates.contains_key(&(-7, 34, 893));
        let previous = self.level_twenty_seven_redstone;
        self.level_twenty_seven_redstone = (previous << 1) | u64::from(pressed);
        // Two pairs of parallel repeater paths stretch the plate's pulse.
        // The second and third pistons have another two and four redstone ticks of delay.
        for (x, y, delay) in [(-4, 34, 0), (-3, 35, 4), (-2, 36, 8)] {
            let paths = LEVEL_TWENTY_SEVEN_PULSE << delay;
            let powered = self.level_twenty_seven_redstone & paths != 0;
            if powered != (previous & paths != 0) {
                self.move_sticky_piston(env, (x, y, 890), (0, 0, 1), "south", powered, None);
            }
        }
    }

    fn step_level_twenty_seven_lamp(&mut self, env: &mut Env) {
        let pressed = self.pressed_plates.contains_key(&(4, 38, 897));
        let previous = self.level_twenty_seven_lamp_redstone;
        self.level_twenty_seven_lamp_redstone = (previous << 1) | u64::from(pressed);
        let powered = self.level_twenty_seven_lamp_redstone & LEVEL_TWENTY_SEVEN_PULSE != 0;
        if powered != (previous & LEVEL_TWENTY_SEVEN_PULSE != 0) {
            // The lamp moves beside a block already powered by a separate repeater.
            let lamp = self.exact.get("redstone_lamp[lit=true]").copied();
            self.move_sticky_piston(env, (4, 37, 903), (0, 0, -1), "north", powered, lamp);
        }
    }

    fn step_level_twenty_nine_pistons(&mut self, env: &mut Env) {
        // The level timer replaces the redstone block with stone while the lever is on.
        let extend = self.block_matches("stone", env.world.get(45, 37, 890));
        for x in [45, 46] {
            for z in [893, 894] {
                self.move_sticky_piston(env, (x, 39, z), (0, 1, 0), "up", extend, None);
            }
        }
    }

    fn step_level_thirty_four_pistons(&mut self, env: &mut Env) {
        // The plate cuts power to the torch holding the two passage blocks out.
        let extend = !self.pressed_plates.contains_key(&(-10, 42, 927));
        for y in [42, 43] {
            self.move_sticky_piston(env, (-9, y, 929), (0, 0, -1), "north", extend, None);
        }
    }

    fn move_sticky_piston(
        &mut self,
        env: &mut Env,
        (x, y, z): (i32, i32, i32),
        (dx, dy, dz): (i32, i32, i32),
        facing: &str,
        extend: bool,
        extended_payload: Option<u16>,
    ) {
        let base = env.world.get(x, y, z);
        if !self.block_matches("sticky_piston", base) {
            return;
        }
        let Some(head) = self.block_id(&format!("piston_head[facing={facing},short=false,type=sticky]")) else { return };
        let near = (x + dx, y + dy, z + dz);
        let far = (x + 2 * dx, y + 2 * dy, z + 2 * dz);
        let (from, to) = if extend { (near, far) } else { (far, near) };
        let block = env.world.get(from.0, from.1, from.2);
        let original = if self.orig_at(env.world, near.0, near.1, near.2) == head {
            self.orig_at(env.world, far.0, far.1, far.2)
        } else {
            self.orig_at(env.world, near.0, near.1, near.2)
        };
        let extended_payload = extended_payload.unwrap_or(original);
        let (expected, moved) = if extend { (original, extended_payload) } else { (extended_payload, original) };
        if block != expected || original == 0 || env.world.get(to.0, to.1, to.2) != if extend { 0 } else { head } {
            return;
        }
        self.set_block(env, to.0, to.1, to.2, moved);
        self.set_block(env, from.0, from.1, from.2, if extend { head } else { 0 });
        let state = if extend { "true" } else { "false" };
        let next_base = self.with_prop(base, "extended", state).or_else(|| {
            if extend {
                self.exact.get(&format!("sticky_piston[extended=true,facing={facing}]")).copied()
            } else {
                Some(self.orig_at(env.world, x, y, z))
            }
        });
        if let Some(next_base) = next_base {
            self.set_block(env, x, y, z, next_base);
        }
        if dy == 1 && extend {
            let top = (far.1 + 1) as f64;
            let slime = self.block_matches("slime_block", moved);
            for p in env.players.values_mut().filter(|p| p.parkour && p.alive && !p.spectator) {
                let bounds = crate::physics::player_box(&p.pos, 0.0);
                if bounds.min_y >= far.1 as f64 && bounds.min_y < top
                    && bounds.min_x < (x + 1) as f64 && bounds.max_x > x as f64
                    && bounds.min_z < (z + 1) as f64 && bounds.max_z > z as f64
                {
                    p.pos.y = top;
                    p.prev = p.pos;
                    p.vel.y = p.vel.y.max(if slime { 1.0 } else { 0.0 });
                    if slime {
                        p.on_ground = false;
                        p.fall_distance = 0.0;
                    }
                }
            }
        }
    }
}
