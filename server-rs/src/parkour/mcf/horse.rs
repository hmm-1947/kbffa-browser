use super::*;
use crate::physics::{move_horse, overlaps_solid, player_box, Aabb, Vec3};
use crate::raycast::{ray_box, raycast_blocks};

const SEAT_HEIGHT: f64 = 0.9;
const HORSE_SPEED: f64 = 0.36;
const HORSE_JUMP: f64 = 0.86;

pub(super) struct HorseState {
    home: McEntity,
    velocity: Vec3,
    grounded: bool,
    jump_held: bool,
    unattended_ticks: u32,
}

impl HorseState {
    pub(super) fn new(home: McEntity) -> Self {
        Self {
            home,
            velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            grounded: false,
            jump_held: false,
            unattended_ticks: 0,
        }
    }

    fn reset(&mut self, entity: &mut McEntity) {
        entity.pos = self.home.pos;
        entity.rot = self.home.rot;
        entity.dirty = true;
        self.velocity = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        self.grounded = false;
        self.jump_held = false;
        self.unattended_ticks = 0;
    }
}

fn horse_position(entity: &McEntity) -> Vec3 {
    Vec3 { x: entity.pos.0, y: entity.pos.1, z: entity.pos.2 }
}

fn seat(player: &mut Player, pos: Vec3) {
    player.pos = Vec3 { y: pos.y + SEAT_HEIGHT, ..pos };
    player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    player.on_ground = false;
    player.sneaking = false;
    player.swimming = false;
    player.fall_distance = 0.0;
}

fn dismount(player: &mut Player, world: &World, pos: Vec3) {
    player.horse = None;
    player.movement_epoch = player.movement_epoch.wrapping_add(1);
    for (dx, dz) in [(1.1, 0.0), (-1.1, 0.0), (0.0, 1.1), (0.0, -1.1)] {
        let next = Vec3 { x: pos.x + dx, y: pos.y, z: pos.z + dz };
        let below = Vec3 { y: pos.y - 0.3, ..next };
        if !overlaps_solid(world, &player_box(&next, 0.0)) && overlaps_solid(world, &player_box(&below, 0.0)) {
            player.pos = next;
            player.prev = next;
            return;
        }
    }
    player.pos = Vec3 { y: pos.y + 1.6, ..pos };
    player.prev = player.pos;
}

impl Mcf {
    pub(crate) fn mount_horse(&mut self, env: &mut Env, id: u64, eye: Vec3, look: Vec3) -> bool {
        if !env.players.get(&id).is_some_and(|p| p.alive && p.parkour && !p.hidden() && !p.creative
            && p.horse.is_none() && p.minecart.is_none() && !p.input.sneak) {
            return false;
        }
        let reach = raycast_blocks(env.world, eye.x, eye.y, eye.z, look.x, look.y, look.z, 4.5)
            .map_or(4.5, |hit| hit.t);
        let closest = self.ents.iter().filter(|e| e.kind == "horse" && self.horses.contains_key(&e.id)
            && !env.players.values().any(|p| p.horse == Some(e.id))).filter_map(|e| {
            let pos = horse_position(e);
            let bounds = Aabb {
                min_x: pos.x - 0.7, max_x: pos.x + 0.7,
                min_y: pos.y, max_y: pos.y + 2.1,
                min_z: pos.z - 0.7, max_z: pos.z + 0.7,
            };
            ray_box(eye.x, eye.y, eye.z, look.x, look.y, look.z, &bounds, reach).map(|t| (t, e.id, pos))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, horse, pos)) = closest else { return false; };
        let player = env.players.get_mut(&id).unwrap();
        player.horse = Some(horse);
        player.movement_epoch = player.movement_epoch.wrapping_add(1);
        seat(player, pos);
        true
    }

    pub(super) fn step_horses(&mut self, env: &mut Env) {
        for (&id, state) in &mut self.horses {
            if !self.ents.iter().any(|e| e.id == id) {
                // The original map has spawners in both horse pens. Restore
                // their animals when a discarded horse would empty a pen.
                let mut horse = state.home.clone();
                state.reset(&mut horse);
                self.ents.push(horse);
                self.removed.retain(|&removed| removed != id);
            }
            let horse = self.ents.iter_mut().find(|e| e.id == id).unwrap();
            let mut pos = horse_position(horse);
            let mut rider = env.players.values_mut().find(|p| p.horse == Some(id));
            if rider.as_ref().is_some_and(|p| !p.alive || !p.parkour || p.hidden() || p.creative || p.input.sneak) {
                let p = rider.take().unwrap();
                if p.parkour && p.alive && !p.hidden() && !p.creative {
                    dismount(p, env.world, pos);
                } else {
                    p.horse = None;
                }
            }
            if let Some(p) = rider.as_ref() {
                state.unattended_ticks = 0;
                let input = &p.input;
                let (sin, cos) = p.yaw.sin_cos();
                let speed = HORSE_SPEED / input.fwd.hypot(input.strafe).max(1.0);
                state.velocity.x = (input.strafe * cos - input.fwd * sin) * speed;
                state.velocity.z = (input.fwd * cos + input.strafe * sin) * speed;
                if state.grounded && input.jump && !state.jump_held {
                    state.velocity.y = HORSE_JUMP;
                }
                state.jump_held = input.jump;
                let yaw = p.yaw.to_degrees();
                if horse.rot.0 != yaw {
                    horse.rot.0 = yaw;
                    horse.dirty = true;
                }
            } else {
                state.velocity.x = 0.0;
                state.velocity.z = 0.0;
                state.jump_held = false;
                state.unattended_ticks = state.unattended_ticks.saturating_add(1);
            }
            let movement = move_horse(env.world, &mut pos, state.grounded, state.velocity);
            state.grounded = movement.on_ground;
            if movement.stopped_y { state.velocity.y = 0.0; }
            state.velocity.y = (state.velocity.y - 0.08) * 0.98;
            if horse.pos != (pos.x, pos.y, pos.z) {
                horse.pos = (pos.x, pos.y, pos.z);
                horse.dirty = true;
            }
            if pos.y < -16.0 {
                if let Some(p) = rider.take() {
                    p.horse = None;
                    p.pos = pos;
                }
                state.reset(horse);
                continue;
            }
            if let Some(p) = rider {
                seat(p, pos);
            } else if state.unattended_ticks >= 600
                && (state.home.pos.0 - pos.x).hypot(state.home.pos.2 - pos.z) > 12.0
                && !env.players.values().any(|p| p.parkour && p.alive
                    && (p.pos.x - pos.x).hypot(p.pos.z - pos.z).hypot(p.pos.y - pos.y) < 25.0) {
                state.reset(horse);
            }
        }
    }
}
