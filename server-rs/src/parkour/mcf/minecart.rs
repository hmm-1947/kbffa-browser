use super::*;
use crate::physics::{overlaps_solid, player_box, Vec3};
use crate::raycast::{ray_box, raycast_blocks};
use std::collections::VecDeque;

type Cell = (i32, i32, i32);
type RailEnd = (i32, i32, i32); // X direction, rise, Z direction

const DISPENSER: Cell = (-136, 55, 905);
const END_RAIL: Cell = (-138, 58, 906);
const RAIL_HEIGHT: f64 = 0.0625;
const SEAT_HEIGHT: f64 = 0.18;

fn rail_ends(shape: &str) -> Option<[RailEnd; 2]> {
    const N: RailEnd = (0, 0, -1);
    const S: RailEnd = (0, 0, 1);
    const E: RailEnd = (1, 0, 0);
    const W: RailEnd = (-1, 0, 0);
    Some(match shape {
        "north_south" => [N, S],
        "east_west" => [E, W],
        "north_east" => [N, E],
        "north_west" => [N, W],
        "south_east" => [S, E],
        "south_west" => [S, W],
        "ascending_north" => [(0, 1, -1), S],
        "ascending_south" => [N, (0, 1, 1)],
        "ascending_east" => [(1, 1, 0), W],
        "ascending_west" => [E, (-1, 1, 0)],
        _ => return None,
    })
}

struct TrackSegment {
    end: Vec3,
    powered: bool,
}

pub(super) struct TrackCart {
    id: u64,
    pos: Vec3,
    segments: VecDeque<TrackSegment>,
    speed: f64,
}

impl TrackCart {
    fn advance(&mut self) -> f64 {
        let mut yaw = 0.0;
        let Some(segment) = self.segments.front() else {
            return yaw;
        };
        self.speed = if segment.powered {
            (self.speed + 0.04).min(0.4)
        } else {
            self.speed * 0.997
        };
        let mut remaining = self.speed;
        while let Some(segment) = self.segments.front() {
            let dx = segment.end.x - self.pos.x;
            let dy = segment.end.y - self.pos.y;
            let dz = segment.end.z - self.pos.z;
            let length = dx.hypot(dy).hypot(dz);
            yaw = (-dx).atan2(dz).to_degrees();
            if length > remaining {
                let fraction = remaining / length;
                self.pos.x += dx * fraction;
                self.pos.y += dy * fraction;
                self.pos.z += dz * fraction;
                break;
            }
            self.pos = segment.end;
            self.segments.pop_front();
            remaining -= length;
            if remaining <= 0.0 {
                break;
            }
        }
        yaw
    }
}

fn seat(pos: Vec3) -> Vec3 {
    Vec3 {
        y: pos.y + SEAT_HEIGHT,
        ..pos
    }
}

fn move_rider(player: &mut Player, pos: Vec3) {
    player.pos = pos;
    player.vel = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    player.on_ground = false;
    player.fall_distance = 0.0;
}

fn dismount(player: &mut Player, pos: Vec3) {
    player.minecart = None;
    player.movement_epoch = player.movement_epoch.wrapping_add(1);
    move_rider(player, pos);
}

fn dismount_pos(world: &World, pos: Vec3) -> Vec3 {
    for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let next = Vec3 {
            x: pos.x + dx,
            y: pos.y,
            z: pos.z + dz,
        };
        let floor = Vec3 {
            y: pos.y - 0.2,
            ..next
        };
        if !overlaps_solid(world, &player_box(&next, 0.0))
            && overlaps_solid(world, &player_box(&floor, 0.0))
        {
            return next;
        }
    }
    seat(pos)
}

impl Mcf {
    fn rail(&self, world: &World, (x, y, z): Cell) -> Option<([RailEnd; 2], bool)> {
        let (name, props) = self.props.get(world.get(x, y, z) as usize)?;
        if !matches!(
            name.as_str(),
            "rail" | "powered_rail" | "detector_rail" | "activator_rail"
        ) {
            return None;
        }
        let prop = |key| {
            props
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, value)| value.as_str())
        };
        Some((
            rail_ends(prop("shape").unwrap_or("north_south"))?,
            name == "powered_rail" && prop("powered") == Some("true"),
        ))
    }

    fn level_twenty_one_track(&self, world: &World, start: Cell) -> Option<VecDeque<TrackSegment>> {
        let mut cell = start;
        let mut entry = (-1, 0, 0); // The solid stop west of the dispenser's launch rail.
        let mut track = VecDeque::new();
        let mut visited = HashSet::new();
        while visited.insert(cell) {
            let (ends, powered) = self.rail(world, cell)?;
            if !ends.contains(&entry) {
                return None;
            }
            let (dx, rise, dz) = ends.into_iter().find(|end| *end != entry)?;
            let (x, y, z) = cell;
            track.push_back(TrackSegment {
                end: Vec3 {
                    x: f64::from(x) + 0.5 + f64::from(dx) * 0.5,
                    y: f64::from(y + rise) + RAIL_HEIGHT,
                    z: f64::from(z) + 0.5 + f64::from(dz) * 0.5,
                },
                powered,
            });
            if cell == END_RAIL {
                return Some(track);
            }
            let (next, next_entry) = [y + rise, y + rise - 1].into_iter().find_map(|next_y| {
                let next = (x + dx, next_y, z + dz);
                let next_entry = (-dx, y + rise - next_y, -dz);
                let (ends, _) = self.rail(world, next)?;
                ends.contains(&next_entry).then_some((next, next_entry))
            })?;
            cell = next;
            entry = next_entry;
        }
        None
    }

    pub(super) fn dispense_level_twenty_one_cart(&mut self, env: &mut Env) {
        if self.level_twenty_one_cart.is_some() {
            return;
        }
        let (x, y, z) = DISPENSER;
        if !self.block_matches("dispenser", env.world.get(x, y, z)) {
            return;
        }
        let Some(segments) = self.level_twenty_one_track(env.world, (x, y, z - 1)) else {
            return;
        };
        let pos = Vec3 {
            x: f64::from(x) + 0.5,
            y: f64::from(y) + RAIL_HEIGHT,
            z: f64::from(z) - 0.5,
        };
        let id = self.next_eid;
        self.summon(
            env,
            "minecart",
            (pos.x, pos.y, pos.z),
            serde_json::json!({ "Rotation": [-90, 0] }),
        );
        if self.next_eid != id {
            self.level_twenty_one_cart = Some(TrackCart {
                id,
                pos,
                segments,
                speed: 0.0,
            });
            env.events.push(exec::ev(
                "pk_sound",
                None,
                serde_json::json!({
                    "name": "block.dispenser.dispense",
                    "x": x, "y": y, "z": z, "vol": 0.8, "pitch": 1.0
                }),
            ));
        }
    }

    pub(crate) fn mount_level_twenty_one_cart(
        &self,
        env: &mut Env,
        id: u64,
        eye: Vec3,
        look: Vec3,
    ) -> bool {
        let Some(cart) = self
            .level_twenty_one_cart
            .as_ref()
            .filter(|c| self.ent(c.id).is_some())
        else {
            return false;
        };
        if env.players.values().any(|p| p.minecart == Some(cart.id)) {
            return false;
        }
        let pos = cart.pos;
        let bounds = crate::physics::Aabb {
            min_x: pos.x - 0.49,
            max_x: pos.x + 0.49,
            min_y: pos.y,
            max_y: pos.y + 0.7,
            min_z: pos.z - 0.49,
            max_z: pos.z + 0.49,
        };
        let reach = 4.5;
        let obstruction = raycast_blocks(
            env.world, eye.x, eye.y, eye.z, look.x, look.y, look.z, reach,
        );
        if ray_box(
            eye.x,
            eye.y,
            eye.z,
            look.x,
            look.y,
            look.z,
            &bounds,
            obstruction.map_or(reach, |hit| hit.t),
        )
        .is_none()
        {
            return false;
        }
        let Some(player) = env
            .players
            .get_mut(&id)
            .filter(|p| p.alive && p.parkour && !p.creative && !p.hidden() && !p.input.sneak)
        else {
            return false;
        };
        player.minecart = Some(cart.id);
        player.movement_epoch = player.movement_epoch.wrapping_add(1);
        move_rider(player, seat(pos));
        true
    }

    pub(super) fn step_level_twenty_one_cart(&mut self, env: &mut Env) {
        let Some(mut cart) = self.level_twenty_one_cart.take() else {
            return;
        };
        let mut rider = env
            .players
            .values_mut()
            .find(|p| p.minecart == Some(cart.id));
        if rider
            .as_ref()
            .is_some_and(|p| !p.alive || !p.parkour || p.creative || p.hidden() || p.input.sneak)
        {
            dismount(rider.take().unwrap(), dismount_pos(env.world, cart.pos));
        }
        let live = self.ents.iter_mut().find(|e| e.id == cart.id);
        if let Some(entity) = live {
            // Keep the cart on the launch rail until a player boards it.
            if cart.speed == 0.0 && rider.is_none() {
                self.level_twenty_one_cart = Some(cart);
                return;
            }
            let yaw = cart.advance();
            entity.pos = (cart.pos.x, cart.pos.y, cart.pos.z);
            entity.rot.0 = yaw;
            entity.dirty = true;
            if !cart.segments.is_empty() {
                if let Some(player) = rider {
                    move_rider(player, seat(cart.pos));
                }
                self.level_twenty_one_cart = Some(cart);
                return;
            }
        }
        if let Some(player) = rider {
            let exit = if cart.segments.len() <= 1 {
                Vec3 {
                    x: f64::from(END_RAIL.0) + 0.5,
                    y: f64::from(END_RAIL.1 + 1),
                    z: f64::from(END_RAIL.2) + 1.5,
                }
            } else {
                dismount_pos(env.world, cart.pos)
            };
            dismount(player, exit);
        }
        if self.ent(cart.id).is_some() {
            let mut ctx = Ctx::at((cart.pos.x, cart.pos.y, cart.pos.z));
            ctx.ent = Some(Ref::E(cart.id));
            self.call(env, "main:minecart/destroy", &ctx);
        }
    }
}
