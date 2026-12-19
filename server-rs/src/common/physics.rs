use crate::config::*;
use crate::world::{World, SCAFFOLDING, SCAFFOLDING_BOTTOM};

const SWIMMING_HEIGHT: f64 = 0.6;

pub fn low_passage(world: &World, pos: &Vec3) -> bool {
    let mut bounds = player_box(pos, 0.0);
    if !overlaps_solid(world, &bounds) { return false; }
    bounds.max_y = pos.y + SWIMMING_HEIGHT;
    !overlaps_solid(world, &bounds)
}

#[derive(Clone, Copy)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(Clone, Copy)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

pub fn player_box(pos: &Vec3, pad: f64) -> Aabb {
    let h = PW / 2.0 + pad;
    Aabb {
        min_x: pos.x - h,
        min_y: pos.y - pad,
        min_z: pos.z - h,
        max_x: pos.x + h,
        max_y: pos.y + PH + pad,
        max_z: pos.z + h,
    }
}

pub fn overlaps_solid(world: &World, b: &Aabb) -> bool {
    let x0 = b.min_x.floor() as i32;
    let x1 = b.max_x.ceil() as i32 - 1;
    let y0 = b.min_y.floor() as i32 - !world.shapes.is_empty() as i32;
    let y1 = b.max_y.ceil() as i32 - 1;
    let z0 = b.min_z.floor() as i32;
    let z1 = b.max_z.ceil() as i32 - 1;
    let mut tmp = Vec::new();
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                if world.shapes.is_empty() {
                    if world.is_solid(x, y, z) {
                        return true;
                    }
                    continue;
                }
                tmp.clear();
                world.boxes_at(x, y, z, &mut tmp);
                for c in &tmp {
                    if b.max_x > c[0] && b.min_x < c[3] && b.max_y > c[1] && b.min_y < c[4] && b.max_z > c[2] && b.min_z < c[5] {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn offset(b: &Aabb, x: f64, y: f64, z: f64) -> Aabb {
    Aabb {
        min_x: b.min_x + x,
        min_y: b.min_y + y,
        min_z: b.min_z + z,
        max_x: b.max_x + x,
        max_y: b.max_y + y,
        max_z: b.max_z + z,
    }
}

fn reduce(v: f64, s: f64) -> f64 {
    if v > -s && v < s {
        0.0
    } else if v > 0.0 {
        v - s
    } else {
        v + s
    }
}

pub struct MoveResult {
    pub on_ground: bool,
    pub h_collide: bool,
    pub stopped_x: bool,
    pub stopped_y: bool,
    pub stopped_z: bool,
}

pub fn move_entity(
    world: &World,
    pos: &mut Vec3,
    sneaking: bool,
    on_ground_prev: bool,
    dx: f64,
    dy: f64,
    dz: f64,
    swimming: bool,
) -> MoveResult {
    let mut bounds = player_box(pos, 0.0);
    if swimming { bounds.max_y = pos.y + SWIMMING_HEIGHT; }
    move_box(world, pos, bounds, sneaking, on_ground_prev, dx, dy, dz, if swimming { 0.0 } else { STEP_HEIGHT })
}

pub fn move_horse(world: &World, pos: &mut Vec3, on_ground: bool, velocity: Vec3) -> MoveResult {
    let bounds = Aabb {
        min_x: pos.x - 0.698, max_x: pos.x + 0.698,
        min_y: pos.y, max_y: pos.y + 1.6,
        min_z: pos.z - 0.698, max_z: pos.z + 0.698,
    };
    move_box(world, pos, bounds, false, on_ground, velocity.x, velocity.y, velocity.z, 1.0)
}

fn move_box(
    world: &World,
    pos: &mut Vec3,
    mut box_: Aabb,
    sneaking: bool,
    on_ground_prev: bool,
    mut dx: f64,
    dy: f64,
    mut dz: f64,
    step_height: f64,
) -> MoveResult {
    if sneaking && on_ground_prev {
        let s = 0.05;
        while dx != 0.0 && !overlaps_solid(world, &offset(&box_, dx, -1.0, 0.0)) {
            dx = reduce(dx, s);
        }
        while dz != 0.0 && !overlaps_solid(world, &offset(&box_, 0.0, -1.0, dz)) {
            dz = reduce(dz, s);
        }
        while dx != 0.0 && dz != 0.0 && !overlaps_solid(world, &offset(&box_, dx, -1.0, dz)) {
            dx = reduce(dx, s);
            dz = reduce(dz, s);
        }
    }

    let ox = dx;
    let oy = dy;
    let oz = dz;

    let boxes = collect_boxes(world, &box_, dx, dy, dz, sneaking);
    let start = box_;
    let (dx1, dy1, dz1) = sweep(&boxes, &mut box_, dx, dy, dz);
    let mut res = MoveResult {
        on_ground: oy != dy1 && oy < 0.0,
        h_collide: ox != dx1 || oz != dz1,
        stopped_x: ox != dx1,
        stopped_y: oy != dy1,
        stopped_z: oz != dz1,
    };

    if step_height > 0.0 && !world.shapes.is_empty() && res.h_collide && (on_ground_prev || res.on_ground) && (ox != 0.0 || oz != 0.0) {
        let mut b2 = start;
        let sb = collect_boxes(world, &start, ox, step_height, oz, sneaking);
        let (_, up, _) = sweep(&sb, &mut b2, 0.0, step_height, 0.0);
        let (dx2, _, dz2) = sweep(&sb, &mut b2, ox, 0.0, oz);
        let (_, down, _) = sweep(&sb, &mut b2, 0.0, -up, 0.0);
        let _ = down;
        if dx2 * dx2 + dz2 * dz2 > dx1 * dx1 + dz1 * dz1 + 1e-9 && b2.min_y >= start.min_y - 1e-9 {
            box_ = b2;
            res = MoveResult {
                on_ground: oy <= 0.0,
                h_collide: ox != dx2 || oz != dz2,
                stopped_x: ox != dx2,
                stopped_y: oy < 0.0,
                stopped_z: oz != dz2,
            };
        }
    }

    pos.x = (box_.min_x + box_.max_x) / 2.0;
    pos.y = box_.min_y;
    pos.z = (box_.min_z + box_.max_z) / 2.0;
    res
}

pub const STEP_HEIGHT: f64 = 0.6;

fn collect_boxes(world: &World, b: &Aabb, dx: f64, dy: f64, dz: f64, descending: bool) -> Vec<[f64; 6]> {
    let x0 = (b.min_x + dx.min(0.0)).floor() as i32;
    let x1 = (b.max_x + dx.max(0.0)).ceil() as i32 - 1;
    let y0 = (b.min_y + dy.min(0.0)).floor() as i32 - !world.shapes.is_empty() as i32;
    let y1 = (b.max_y + dy.max(0.0)).ceil() as i32 - 1;
    let z0 = (b.min_z + dz.min(0.0)).floor() as i32;
    let z1 = (b.max_z + dz.max(0.0)).ceil() as i32 - 1;
    let mut out = Vec::new();
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let flags = world.flags_at(x, y, z);
                if flags & SCAFFOLDING != 0 {
                    // Its platform only collides with players already above it.
                    let (x, y, z) = (f64::from(x), f64::from(y), f64::from(z));
                    if !descending && b.min_y > y + 1.0 - 1e-5 {
                        out.push([x, y + 0.875, z, x + 1.0, y + 1.0, z + 1.0]);
                    } else if flags & SCAFFOLDING_BOTTOM != 0 && b.min_y > y - 1e-5 {
                        out.push([x, y, z, x + 1.0, y + 0.125, z + 1.0]);
                    }
                } else {
                    world.boxes_at(x, y, z, &mut out);
                }
            }
        }
    }
    out
}

fn sweep(boxes: &[[f64; 6]], b: &mut Aabb, mut dx: f64, mut dy: f64, mut dz: f64) -> (f64, f64, f64) {
    for c in boxes {
        if b.max_x <= c[0] || b.min_x >= c[3] || b.max_z <= c[2] || b.min_z >= c[5] {
            continue;
        }
        if dy > 0.0 && b.max_y <= c[1] {
            dy = dy.min(c[1] - b.max_y);
        } else if dy < 0.0 && b.min_y >= c[4] {
            dy = dy.max(c[4] - b.min_y);
        }
    }
    b.min_y += dy;
    b.max_y += dy;
    for c in boxes {
        if b.max_y <= c[1] || b.min_y >= c[4] || b.max_z <= c[2] || b.min_z >= c[5] {
            continue;
        }
        if dx > 0.0 && b.max_x <= c[0] {
            dx = dx.min(c[0] - b.max_x);
        } else if dx < 0.0 && b.min_x >= c[3] {
            dx = dx.max(c[3] - b.min_x);
        }
    }
    b.min_x += dx;
    b.max_x += dx;
    for c in boxes {
        if b.max_y <= c[1] || b.min_y >= c[4] || b.max_x <= c[0] || b.min_x >= c[3] {
            continue;
        }
        if dz > 0.0 && b.max_z <= c[2] {
            dz = dz.min(c[2] - b.max_z);
        } else if dz < 0.0 && b.min_z >= c[5] {
            dz = dz.max(c[5] - b.min_z);
        }
    }
    b.min_z += dz;
    b.max_z += dz;
    (dx, dy, dz)
}
