use super::*;
use rand::seq::IteratorRandom;

#[path = "bot/voice.rs"]
mod voice;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use voice::{chat_topic, specialist, Topic, VOICES};

const NAME: &str = "Jason";
const BOT_NAMES: [&str; 6] = [NAME, "Maya", "Theo", "Nina", "Eli", "Ivy"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Specialty {
    Duelist,
    Runner,
    Clutch,
    Archer,
    Pearls,
    Traps,
}

struct BotStyle {
    specialty: Specialty,
    reaction: i64,
    spacing: f64,
    bow_range: f64,
    turn_speed: f64,
    bow_window: i64,
    feather_range: f64,
    plate_range: f64,
    pearl_rise: f64,
    cover_draw_ticks: i32,
}

const BOT_STYLES: [BotStyle; BOT_NAMES.len()] = [
    BotStyle {
        specialty: Specialty::Duelist,
        reaction: 4,
        spacing: 2.15,
        bow_range: 12.0,
        turn_speed: 1.0,
        bow_window: 30,
        feather_range: 6.0,
        plate_range: 15.0,
        pearl_rise: 6.5,
        cover_draw_ticks: 5,
    },
    BotStyle {
        specialty: Specialty::Runner,
        reaction: 5,
        spacing: 1.8,
        bow_range: 17.0,
        turn_speed: 0.95,
        bow_window: 18,
        feather_range: 5.0,
        plate_range: 12.0,
        pearl_rise: 7.5,
        cover_draw_ticks: 9,
    },
    BotStyle {
        specialty: Specialty::Clutch,
        reaction: 8,
        spacing: 2.7,
        bow_range: 9.0,
        turn_speed: 0.82,
        bow_window: 24,
        feather_range: 9.0,
        plate_range: 11.0,
        pearl_rise: 8.0,
        cover_draw_ticks: 2,
    },
    BotStyle {
        specialty: Specialty::Archer,
        reaction: 6,
        spacing: 2.35,
        bow_range: 9.0,
        turn_speed: 0.9,
        bow_window: 52,
        feather_range: 10.0,
        plate_range: 12.0,
        pearl_rise: 8.0,
        cover_draw_ticks: 4,
    },
    BotStyle {
        specialty: Specialty::Pearls,
        reaction: 5,
        spacing: 1.95,
        bow_range: 15.0,
        turn_speed: 1.0,
        bow_window: 22,
        feather_range: 8.0,
        plate_range: 10.0,
        pearl_rise: 4.0,
        cover_draw_ticks: 8,
    },
    BotStyle {
        specialty: Specialty::Traps,
        reaction: 7,
        spacing: 2.5,
        bow_range: 10.0,
        turn_speed: 0.86,
        bow_window: 24,
        feather_range: 8.0,
        plate_range: 17.0,
        pearl_rise: 9.5,
        cover_draw_ticks: 6,
    },
];
const MELEE: f64 = 4.5;
const STUCK_TICKS: i64 = 400;
const REPLAN_TICKS: i64 = 10;
const SEARCH_LIMIT: usize = 12_000;
const MAX_DROP: i32 = 48;
const MIN_CLICK_TICKS: i64 = 4;
const MAX_CLICK_TICKS: i64 = 6;
const YAW_STEP: f64 = 0.48;
const PITCH_STEP: f64 = 0.42;
const PLACE_SLOT: usize = 2;
const PEARL_SLOT: usize = 3;
const PLATE_SLOT: usize = 4;
const FEATHER_SLOT: usize = 5;
const CHAT_REACTION_TICKS: i64 = TPS as i64;
const CHAT_TICKS_PER_WORD: i64 = 7;
const CHAT_GAP: i64 = 5 * TPS as i64;
const REPLY_COOLDOWN: i64 = 15 * TPS as i64;
const TOPIC_COOLDOWN: i64 = 50 * TPS as i64;
const RECENT_LINES: usize = 24;
const STREAK_THRESHOLD: i64 = 3;
const BANTER_COOLDOWN: i64 = 12 * TPS as i64;
const SNEAK_DISTANCE: f64 = 2.4;
const BELOW: (i32, i32, i32) = (0, -1, 0);
const BLOCK_SUPPORTS: &[Cell] = &[
    BELOW,
    (1, 0, 0),
    (-1, 0, 0),
    (0, 0, 1),
    (0, 0, -1),
    (0, 1, 0),
];

type Cell = (i32, i32, i32);

#[derive(Default)]
pub(super) struct BotState {
    target: Option<u64>,
    next_target_at: i64,
    safe: Option<Vec3>,
    best: f64,
    progress_at: i64,
    strafe: f64,
    strafe_until: i64,
    aim_offset: f64,
    melee_target: Option<u64>,
    react_at: i64,
    next_click_at: i64,
    next_sprint_jump_at: i64,
    plate_approach_until: i64,
    trap_wait_until: i64,
    running_bridge: bool,
    pearl_plan: Option<(u64, i64, f64, f64)>,
    next_pearl_plan_at: i64,
    path: VecDeque<Cell>,
    planned_at: i64,
    roaming: bool,
    patrol_origin: Option<Cell>,
    movement_epoch: u32,
}

pub(super) type BotRoster = [(Option<u64>, BotState); BOT_NAMES.len()];

#[derive(Default)]
pub(super) struct BotChat {
    pending: VecDeque<BotReply>,
    typing: Option<(BotReply, i64)>,
    greeted: HashSet<u64>,
    banter: Option<BotBanter>,
    next_banter_at: i64,
    next_line_at: i64,
    sender_replies: HashMap<u64, i64>,
    topic_replies: HashMap<(u64, Topic), i64>,
    recent_lines: VecDeque<&'static str>,
}

struct BotBanter {
    speaker: u64,
    subject: u64,
    text: String,
    ready_at: i64,
}

struct BotReply {
    speaker: u64,
    player: u64,
    text: &'static str,
    truce: bool,
}

impl BotReply {
    fn still_relevant(&self, players: &HashMap<u64, Player>) -> bool {
        players
            .get(&self.speaker)
            .is_some_and(|p| p.is_bot && p.alive && !p.parkour && !p.hidden())
            && players
                .get(&self.player)
                .is_some_and(|p| human(p) && (!self.truce || p.sneak_truce))
    }

    fn typing_ticks(&self) -> i64 {
        CHAT_REACTION_TICKS + CHAT_TICKS_PER_WORD * self.text.split_whitespace().count() as i64
    }
}

fn human(p: &Player) -> bool {
    !p.is_bot && !p.parkour && !p.hidden()
}

fn opponent(p: &Player) -> bool {
    !p.parkour && !p.hidden() && p.alive && !p.creative && !wants_truce(p)
}

fn streak_priority(player: &Player) -> f64 {
    let hot = (player.kill_streak - (STREAK_THRESHOLD - 1)).clamp(0, 5) as f64;
    let struggling = (player.death_streak - (STREAK_THRESHOLD - 1)).clamp(0, 5) as f64;
    5.0 * struggling - 6.0 * hot
}

pub(super) fn wants_truce(p: &Player) -> bool {
    p.chat_typing || p.sneak_truce
}

fn yaw_to(from: &Vec3, to: &Vec3) -> f64 {
    (from.x - to.x).atan2(to.z - from.z)
}

fn aware_of(world: &World, me: &Player, target: &Player, current: Option<u64>, time: i64) -> bool {
    let eye = me.eye();
    let other = target.eye();
    let range = distance(&eye, &other);
    let recent_attacker = me.last_attacker == Some(target.id) && time - me.last_attack_time <= 30;
    if range <= 5.0 || (recent_attacker && range <= 18.0) {
        return true;
    }
    if range > 38.0 {
        return false;
    }
    let bearing = yaw_to(&eye, &other) - me.yaw;
    if current != Some(target.id) && bearing.cos() < 0.15 {
        return false;
    }
    raycast_blocks(
        world,
        eye.x,
        eye.y,
        eye.z,
        (other.x - eye.x) / range,
        (other.y - eye.y) / range,
        (other.z - eye.z) / range,
        range,
    )
    .is_none()
}

fn distance(a: &Vec3, b: &Vec3) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

fn centre(cell: Cell) -> Vec3 {
    Vec3 {
        x: f64::from(cell.0) + 0.5,
        y: f64::from(cell.1),
        z: f64::from(cell.2) + 0.5,
    }
}

fn ground(world: &World, x: f64, y: f64, z: f64, depth: i32) -> bool {
    let (x, z, top) = (x.floor() as i32, z.floor() as i32, y.floor() as i32);
    (top - depth..=top).any(|y| world.is_solid(x, y, z))
}

fn safe_step(world: &World, pos: &Vec3, yaw: f64) -> bool {
    [0.7, 1.4].iter().all(|d| {
        let (x, z) = (pos.x - yaw.sin() * d, pos.z + yaw.cos() * d);
        !world.is_solid(x.floor() as i32, pos.y.floor() as i32 + 1, z.floor() as i32)
            && ground(world, x, pos.y, z, 3)
    })
}

fn standable(world: &World, (x, y, z): Cell) -> bool {
    world.is_solid(x, y - 1, z) && !world.is_solid(x, y, z) && !world.is_solid(x, y + 1, z)
}

fn clear_walk(world: &World, pos: &Vec3, goal: Cell) -> bool {
    if (pos.y - f64::from(goal.1)).abs() > 0.15 {
        return false;
    }
    let end = centre(goal);
    let (dx, dz) = (end.x - pos.x, end.z - pos.z);
    let steps = (dx.hypot(dz) * 3.0).ceil().max(1.0) as i32;
    (1..=steps).all(|step| {
        let fraction = f64::from(step) / f64::from(steps);
        let (x, z) = (pos.x + dx * fraction, pos.z + dz * fraction);
        [-0.22, 0.22].into_iter().all(|offset| {
            standable(
                world,
                ((x + offset).floor() as i32, goal.1, z.floor() as i32),
            ) && standable(
                world,
                (x.floor() as i32, goal.1, (z + offset).floor() as i32),
            )
        })
    })
}

fn clear_sprint_jump(world: &World, player: &Player, yaw: f64) -> bool {
    let pos = player.pos;
    let y = (pos.y + 0.05).floor() as i32;
    let reach = if player.effect("speed").is_some() {
        4.5
    } else {
        3.5
    };
    let (sin, cos) = yaw.sin_cos();
    let goal = (
        (pos.x - sin * reach).floor() as i32,
        y,
        (pos.z + cos * reach).floor() as i32,
    );
    clear_walk(world, &pos, goal)
        && (0..=9).all(|step| {
            let distance = step as f64 * reach / 9.0;
            !world.is_solid(
                (pos.x - sin * distance).floor() as i32,
                y + 2,
                (pos.z + cos * distance).floor() as i32,
            )
        })
}

fn footing(world: &World, pos: &Vec3) -> Option<Cell> {
    let (x, y, z) = (
        pos.x.floor() as i32,
        (pos.y + 0.05).floor() as i32,
        pos.z.floor() as i32,
    );
    for down in 0..=MAX_DROP {
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if (down == 0 || (dx, dz) == (0, 0)) && standable(world, (x + dx, y - down, z + dz)) {
                return Some((x + dx, y - down, z + dz));
            }
        }
    }
    None
}

fn clear_line(world: &World, from: Cell, dx: i32, dz: i32, steps: i32) -> bool {
    (1..steps).all(|i| {
        let (x, z) = (from.0 + dx * i, from.2 + dz * i);
        !world.is_solid(x, from.1, z)
            && !world.is_solid(x, from.1 + 1, z)
            && !world.is_solid(x, from.1 + 2, z)
    })
}

fn place_aim(game: &Game, eye: &Vec3, cell: Cell, supports: &[Cell]) -> Option<(f64, f64)> {
    if !game.can_place(cell.0, cell.1, cell.2) || game.in_spawn_build_zone(cell.0, cell.1, cell.2) {
        return None;
    }
    let world = &game.world;
    for &(dx, dy, dz) in supports {
        let support = (cell.0 + dx, cell.1 + dy, cell.2 + dz);
        if !world.is_solid(support.0, support.1, support.2) {
            continue;
        }
        let face = Vec3 {
            x: f64::from(support.0) + 0.5 - f64::from(dx) * 0.5,
            y: f64::from(support.1) + 0.5 - f64::from(dy) * 0.5,
            z: f64::from(support.2) + 0.5 - f64::from(dz) * 0.5,
        };
        let (rx, ry, rz) = (face.x - eye.x, face.y - eye.y, face.z - eye.z);
        let len = (rx * rx + ry * ry + rz * rz).sqrt();
        if len < 0.1 || len > REACH_BLOCK - 0.3 {
            continue;
        }
        let hit = raycast_blocks(
            world,
            eye.x,
            eye.y,
            eye.z,
            rx / len,
            ry / len,
            rz / len,
            REACH_BLOCK,
        );
        if hit.is_some_and(|h| (h.x, h.y, h.z) == support && (h.nx, h.ny, h.nz) == (-dx, -dy, -dz))
        {
            return Some((yaw_to(eye, &face), -ry.atan2(rx.hypot(rz))));
        }
    }
    None
}

fn clutch_aim(game: &Game, eye: &Vec3, pos: &Vec3, vel: &Vec3, lookahead: i32) -> Option<(f64, f64)> {
    for tick in 1..=lookahead {
        let t = f64::from(tick);
        let x = (pos.x + vel.x * t).floor() as i32;
        let z = (pos.z + vel.z * t).floor() as i32;
        let y = (pos.y + vel.y * (t - 1.0)).floor() as i32 - 1;
        for down in 0..3 {
            if let Some(aim) = place_aim(game, eye, (x, y - down, z), BLOCK_SUPPORTS) {
                return Some(aim);
            }
        }
    }
    None
}

fn pillar_input(game: &Game, player: &Player, rec: &mut InputRec) -> bool {
    let pos = player.pos;
    let (x, z) = (pos.x.floor() as i32, pos.z.floor() as i32);
    let y = (pos.y + 0.02).floor() as i32;
    let base = if game.world.is_solid(x, y - 1, z) {
        y
    } else {
        y - 1
    };
    if !standable(&game.world, (x, base, z))
        || game.world.is_solid(x, base + 2, z)
        || game.world.is_solid(x, base + 3, z)
        || base > BUILD_MAX_Y
        || game.in_spawn_build_zone(x, base, z)
    {
        return false;
    }
    let center = centre((x, base, z));
    let offset = (center.x - pos.x).hypot(center.z - pos.z);
    rec.slot = PLACE_SLOT;
    rec.pitch = std::f64::consts::FRAC_PI_2;
    if offset > 0.13 && player.on_ground {
        rec.yaw = yaw_to(&pos, &center);
        rec.fwd = 0.45;
    } else {
        rec.jump = player.on_ground && (rec.pitch - player.pitch).abs() <= PITCH_STEP;
        rec.use_click =
            !player.on_ground && pos.y >= f64::from(base + 1) && game.can_place(x, base, z);
    }
    true
}

fn planned_pearl(world: &World, eye: Vec3, goal: Cell, min_angle: i32) -> Option<(f64, f64)> {
    let center = centre(goal);
    let bearing = yaw_to(&eye, &center);
    for offset in [0.0, 0.11, -0.11, 0.22, -0.22] {
        let yaw = bearing + offset;
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        for degrees in (min_angle..=85).step_by(2) {
            let pitch = -f64::from(degrees).to_radians();
            let (sin_pitch, cos_pitch) = pitch.sin_cos();
            let mut pos = Game::pearl_origin(eye, yaw);
            let mut vel = Vec3 {
                x: -sin_yaw * cos_pitch * PEARL_SPEED,
                y: -sin_pitch * PEARL_SPEED,
                z: cos_yaw * cos_pitch * PEARL_SPEED,
            };
            for _ in 0..100 {
                let speed = vel.x.hypot(vel.y).hypot(vel.z);
                if let Some(hit) = raycast_blocks(
                    world,
                    pos.x,
                    pos.y,
                    pos.z,
                    vel.x / speed,
                    vel.y / speed,
                    vel.z / speed,
                    speed,
                ) {
                    let landing = (hit.x, hit.y + 1, hit.z);
                    if hit.ny == 1
                        && (landing.1 - goal.1).abs() <= 2
                        && distance(&centre(landing), &center) <= 3.0
                        && standable(world, landing)
                    {
                        return Some((yaw, pitch));
                    }
                    break;
                }
                pos.x += vel.x;
                pos.y += vel.y;
                pos.z += vel.z;
                if vel.y < 0.0 && pos.y < center.y - 2.0 {
                    break;
                }
                vel.x *= PEARL_DRAG;
                vel.y = vel.y * PEARL_DRAG - PEARL_GRAVITY;
                vel.z *= PEARL_DRAG;
            }
        }
    }
    None
}

fn bridge(game: &Game, eye: &Vec3, pos: &Vec3, aim: &Vec3, rec: &mut InputRec) -> bool {
    let world = &game.world;
    let (dx, dz) = (aim.x - pos.x, aim.z - pos.z);
    let (sx, sz) = if dx.abs() > dz.abs() {
        (dx.signum() as i32, 0)
    } else {
        (0, dz.signum() as i32)
    };
    let (x, y, z) = (
        pos.x.floor() as i32,
        (pos.y + 0.05).floor() as i32 - 1,
        pos.z.floor() as i32,
    );
    // Sneaking can leave the player's centre just beyond the supporting block.
    let (x, z) = if !world.is_solid(x, y, z) && world.is_solid(x - sx, y, z - sz) {
        (x - sx, z - sz)
    } else {
        (x, z)
    };
    let cell = (x + sx, y, z + sz);
    let overhang = if sx != 0 {
        (pos.x - f64::from(x + i32::from(sx > 0))) * f64::from(sx)
    } else {
        (pos.z - f64::from(z + i32::from(sz > 0))) * f64::from(sz)
    };
    let along = yaw_to(
        pos,
        &Vec3 {
            x: pos.x + f64::from(sx),
            y: pos.y,
            z: pos.z + f64::from(sz),
        },
    );
    rec.fwd = 0.0;
    if world.is_solid(cell.0, cell.1, cell.2) {
        rec.yaw = along;
        rec.fwd = 0.9;
    } else if let Some((yaw, pitch)) = place_aim(game, eye, cell, BLOCK_SUPPORTS) {
        rec.sneak = true;
        rec.yaw = yaw;
        rec.pitch = pitch;
        rec.slot = PLACE_SLOT;
        rec.use_click = true;
        let (sin, cos) = yaw.sin_cos();
        let (dx, dz) = (f64::from(sx), f64::from(sz));
        rec.fwd = dz * cos - dx * sin;
        rec.strafe = dx * cos + dz * sin;
        rec.stop_sprint = true;
        return (-0.25..=0.1).contains(&overhang);
    } else if overhang < 0.25 {
        rec.sneak = true;
        rec.yaw = along;
        rec.pitch = 0.5;
        rec.fwd = 1.0;
    }
    false
}

fn neighbours(world: &World, from: Cell, out: &mut Vec<(Cell, u32)>) {
    let (x, y, z) = from;
    out.clear();
    for (dx, dz) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        let diagonal = dx != 0 && dz != 0;
        if diagonal
            && (world.is_solid(x + dx, y, z)
                || world.is_solid(x, y, z + dz)
                || world.is_solid(x + dx, y + 1, z)
                || world.is_solid(x, y + 1, z + dz))
        {
            continue;
        }
        let step = if diagonal { 14 } else { 10 };
        let up = (x + dx, y + 1, z + dz);
        if !diagonal && !world.is_solid(x, y + 2, z) && standable(world, up) {
            out.push((up, step + 8));
            continue;
        }
        let near = (x + dx, y, z + dz);
        if standable(world, near) {
            out.push((near, step));
            continue;
        }
        for reach in 1..=9 {
            if diagonal && reach > 2 {
                break;
            }
            if !clear_line(world, from, dx, dz, reach + 1) {
                break;
            }
            let lowest = if reach <= 3 { 0 } else { (reach - 3) * 3 };
            let (tx, tz) = (x + dx * reach, z + dz * reach);
            let landing = (lowest..=y + world.oy)
                .take_while(|down| !world.is_solid(tx, y - down, tz))
                .find(|down| standable(world, (tx, y - down, tz)));
            if let Some(down) = landing {
                out.push((
                    (tx, y - down, tz),
                    step * reach as u32 + if reach > 1 { 25 } else { 0 } + down as u32,
                ));
                break;
            }
        }
    }
}

fn estimate(a: Cell, b: Cell) -> u32 {
    let (dx, dz) = ((a.0 - b.0).unsigned_abs(), (a.2 - b.2).unsigned_abs());
    10 * dx.max(dz) + 4 * dx.min(dz) + (a.1 - b.1).unsigned_abs()
}

fn find_path(world: &World, start: Cell, goal: Cell) -> VecDeque<Cell> {
    let mut open = BinaryHeap::new();
    let mut seen: HashMap<Cell, (u32, Cell)> = HashMap::new();
    let mut moves = Vec::new();
    seen.insert(start, (0, start));
    open.push(Reverse((estimate(start, goal), 0, start)));
    let (mut best, mut closest) = (start, estimate(start, goal));
    let mut visited = 0;
    while let Some(Reverse((_, cost, cell))) = open.pop() {
        if seen[&cell].0 < cost {
            continue;
        }
        let remaining = estimate(cell, goal);
        if remaining < closest {
            (best, closest) = (cell, remaining);
        }
        visited += 1;
        if cell == goal || visited >= SEARCH_LIMIT {
            break;
        }
        neighbours(world, cell, &mut moves);
        for &(next, step) in &moves {
            let total = cost + step;
            if seen.get(&next).is_none_or(|known| total < known.0) {
                seen.insert(next, (total, cell));
                open.push(Reverse((total + estimate(next, goal), total, next)));
            }
        }
    }
    collect_path(&seen, start, best)
}

fn collect_path(seen: &HashMap<Cell, (u32, Cell)>, start: Cell, mut goal: Cell) -> VecDeque<Cell> {
    let mut path = VecDeque::new();
    while goal != start {
        path.push_front(goal);
        goal = seen[&goal].1;
    }
    path
}

fn patrol_route(world: &World, start: Cell, previous: Option<Cell>) -> VecDeque<Cell> {
    let mut pending = VecDeque::from([start]);
    let mut seen = HashMap::from([(start, (0, start))]);
    let mut moves = Vec::new();
    let mut goals = Vec::new();
    let mut nearby = Vec::new();
    while let Some(cell) = pending.pop_front() {
        let depth = seen[&cell].0;
        if cell != start {
            nearby.push(cell);
        }
        if depth >= 5 && previous.is_none_or(|previous| estimate(previous, cell) >= 35) {
            goals.push(cell);
        }
        if depth >= 9 || seen.len() >= 180 {
            continue;
        }
        neighbours(world, cell, &mut moves);
        for &(next, _) in &moves {
            if (next.0 - cell.0).abs() <= 1
                && (next.2 - cell.2).abs() <= 1
                && cell.1 - next.1 <= 2
                && !seen.contains_key(&next)
            {
                seen.insert(next, (depth + 1, cell));
                pending.push_back(next);
            }
        }
    }
    let candidates = if goals.is_empty() { &nearby } else { &goals };
    if candidates.is_empty() {
        return VecDeque::new();
    }
    let goal = candidates[rand::thread_rng().gen_range(0..candidates.len())];
    collect_path(&seen, start, goal)
}

fn follow_path(
    world: &World,
    path: &mut VecDeque<Cell>,
    player: &Player,
    target_distance: Option<f64>,
    rec: &mut InputRec,
) -> bool {
    let pos = player.pos;
    while path.front().is_some_and(|&cell| {
        let point = centre(cell);
        (point.x - pos.x).hypot(point.z - pos.z) < 0.6 && (point.y - pos.y).abs() < 0.85
    }) {
        path.pop_front();
    }
    let Some(&cell) = path.front() else {
        return false;
    };
    let (skip, lookahead) = if player.on_ground {
        path.iter()
            .copied()
            .take(5)
            .enumerate()
            .take_while(|&(_, next)| clear_walk(world, &pos, next))
            .last()
            .unwrap_or((0, cell))
    } else {
        (0, cell)
    };
    path.drain(..skip);
    let next = centre(lookahead);
    let gap = (next.x - pos.x).hypot(next.z - pos.z);
    rec.yaw = yaw_to(&pos, &next);
    rec.pitch = 0.1;
    rec.fwd = f64::from(gap > 0.25);
    let edge = !ground(
        world,
        pos.x - rec.yaw.sin() * 0.5,
        pos.y,
        pos.z + rec.yaw.cos() * 0.5,
        1,
    );
    rec.sprint = target_distance.map_or(gap > 3.5, |distance| {
        gap > 2.0 || (player.sprinting && gap > 0.8 && distance > 5.0)
    });
    rec.stop_sprint = !rec.sprint && player.on_ground;
    rec.jump =
        player.on_ground && (player.h_collide || next.y > pos.y + 0.5 || (edge && gap > 1.6));
    true
}

impl BotChat {
    fn pick_line(&mut self, lines: &[&'static str]) -> &'static str {
        let line = lines
            .iter()
            .copied()
            .filter(|line| !self.recent_lines.contains(line))
            .choose(&mut rand::thread_rng())
            .unwrap_or_else(|| {
                *self
                    .recent_lines
                    .iter()
                    .find(|line| lines.contains(line))
                    .unwrap()
            });
        self.recent_lines.retain(|recent| *recent != line);
        self.recent_lines.push_back(line);
        if self.recent_lines.len() > RECENT_LINES {
            self.recent_lines.pop_front();
        }
        line
    }
}

impl Game {
    pub(super) fn clear_bot_banter(&mut self) {
        self.bot_chat.banter = None;
    }

    pub(super) fn queue_bot_banter(
        &mut self,
        victim: u64,
        killer: Option<u64>,
        ended_streak: i64,
        airborne_cause: Option<AirborneCause>,
    ) {
        let fallen = &self.players[&victim];
        if self.bot_count == 0
            || self.time < self.bot_chat.next_banter_at
            || self.bot_chat.banter.is_some()
            || fallen.parkour
            || fallen.hidden()
            || !self.players.values().any(human)
        {
            return;
        }
        let winner = killer
            .and_then(|id| self.players.get(&id))
            .filter(|p| !p.hidden() && !p.parkour);
        let streak = winner.map_or(0, |p| p.kill_streak);
        let milestone = streak == STREAK_THRESHOLD || (streak >= 5 && (streak - 5) % 3 == 0);
        let anchor = winner.map_or(fallen.pos, |p| p.pos);
        let witness = || {
            self.bots
                .iter()
                .filter_map(|(id, _)| self.players.get(id.as_ref()?))
                .filter(|p| p.alive && !p.hidden() && Some(p.id) != killer)
                .map(|p| (p, (p.pos.x - anchor.x).hypot(p.pos.z - anchor.z)))
                .filter(|(_, distance)| *distance <= 26.0)
                .min_by(|(a, da), (b, db)| da.total_cmp(db).then_with(|| a.id.cmp(&b.id)))
                .map(|(p, _)| p)
        };
        let winner_bot = winner.filter(|p| p.is_bot);
        let fallen_bot = fallen.is_bot.then_some(fallen);
        let mut rng = rand::thread_rng();
        let (speaker, subject, text) = if milestone {
            let Some(leader) = winner else {
                return;
            };
            let Some(speaker) = fallen_bot.or_else(witness).or(winner_bot) else {
                return;
            };
            let voice = &VOICES[BOT_NAMES
                .iter()
                .position(|name| *name == speaker.name)
                .unwrap_or(0)];
            let lines = if speaker.id == leader.id {
                &voice.boast
            } else {
                &voice.rivalry
            };
            let text = self
                .bot_chat
                .pick_line(lines)
                .replace("{streak}", &streak.to_string())
                .replace("{name}", &leader.name);
            (speaker, leader, text)
        } else if ended_streak >= STREAK_THRESHOLD && winner.is_some() {
            let Some(speaker) = winner_bot.or_else(witness) else {
                return;
            };
            let line = self.bot_chat.pick_line(&[
                "there goes {name}'s {streak}-kill streak. finally.",
                "{name} had {streak}. Someone finally shut that down.",
                "{name}, that {streak}-kill run was good while it lasted.",
                "And that's the end of {name}'s {streak}-kill run.",
            ]);
            (
                speaker,
                fallen,
                line.replace("{streak}", &ended_streak.to_string())
                    .replace("{name}", &fallen.name),
            )
        } else if fallen.death_streak < STREAK_THRESHOLD {
            let plate_owner = match airborne_cause {
                Some(AirborneCause::Plate(owner)) => Some(owner),
                _ => None,
            };
            if let Some(plate_bot) = plate_owner
                .and_then(|id| self.players.get(&id))
                .filter(|p| p.is_bot)
            {
                let line = self.bot_chat.pick_line(&[
                    "{name}, that plate was a one-way trip.",
                    "That plate needed a warning sign, {name}.",
                    "I said step on it, {name}. I didn't say where you'd land.",
                    "{name} found the launch plate before they found a landing.",
                ]);
                (plate_bot, fallen, line.replace("{name}", &fallen.name))
            } else if plate_owner.is_some() {
                let Some(speaker) = fallen_bot.or_else(witness) else {
                    return;
                };
                let text = if speaker.id == victim {
                    self.bot_chat
                        .pick_line(&[
                            "ok, who put the express elevator to the void there?",
                            "that plate did not come with a return ticket.",
                            "i was expecting a slightly better landing.",
                        ])
                        .into()
                } else {
                    self.bot_chat
                        .pick_line(&[
                            "{name} took the scenic route into the void.",
                            "Well, {name} found the launch plate.",
                            "That launch took {name} a little farther than planned.",
                        ])
                        .replace("{name}", &fallen.name)
                };
                (speaker, fallen, text)
            } else if matches!(airborne_cause, Some(AirborneCause::Pearl)) {
                let Some(speaker) = fallen_bot.or_else(witness) else {
                    return;
                };
                let text = if speaker.id == victim {
                    self.bot_chat
                        .pick_line(&[
                            "next time i'm pearling onto something solid.",
                            "i picked a great shortcut to nowhere.",
                            "next pearl needs a landing plan.",
                        ])
                        .into()
                } else {
                    self.bot_chat
                        .pick_line(&[
                            "{name}'s pearl booked a one-way trip.",
                            "{name} just speedran the trip to the void.",
                            "That pearl needed another block of landing room, {name}.",
                        ])
                        .replace("{name}", &fallen.name)
                };
                (speaker, fallen, text)
            } else if let Some(speaker) = winner_bot.filter(|_| rng.gen_ratio(1, 8)) {
                let lines = [
                    "the edge wins again",
                    "that's one way to clear the arena",
                    "that landing needed a little work",
                ];
                (
                    speaker,
                    fallen,
                    format!("{}, {}.", fallen.name, self.bot_chat.pick_line(&lines)),
                )
            } else if killer.is_none() && rng.gen_ratio(1, 5) {
                let Some(speaker) = fallen_bot.or_else(witness) else {
                    return;
                };
                let text = if speaker.id == victim {
                    let slot = BOT_NAMES
                        .iter()
                        .position(|name| *name == speaker.name)
                        .unwrap_or(0);
                    self.bot_chat.pick_line(&VOICES[slot].missed_jump).into()
                } else {
                    self.bot_chat
                        .pick_line(&[
                            "{name} found the one block that wasn't there.",
                            "That was a bold jump, {name}.",
                            "{name} took the quick way down.",
                            "{name}, I think there was meant to be a bridge there.",
                        ])
                        .replace("{name}", &fallen.name)
                };
                (speaker, fallen, text)
            } else {
                return;
            }
        } else {
            return;
        };
        self.bot_chat.next_banter_at = self.time + BANTER_COOLDOWN;
        self.bot_chat.banter = Some(BotBanter {
            speaker: speaker.id,
            subject: subject.id,
            text,
            ready_at: self.time + rng.gen_range(2..=4) * TPS as i64,
        });
    }

    fn send_bot_banter(&mut self) {
        if self.time < self.bot_chat.next_line_at
            || !self
                .bot_chat
                .banter
                .as_ref()
                .is_some_and(|line| self.time >= line.ready_at)
        {
            return;
        }
        let line = self.bot_chat.banter.take().unwrap();
        if self.time >= line.ready_at + BANTER_COOLDOWN
            || !self.players.values().any(human)
            || !self
                .players
                .get(&line.subject)
                .is_some_and(|p| !p.hidden() && !p.parkour)
        {
            return;
        }
        if let Some(bot) = self
            .players
            .get(&line.speaker)
            .filter(|p| p.is_bot && !p.hidden() && !p.parkour)
        {
            self.bot_chat.next_line_at = self.time + CHAT_GAP;
            self.world_chat(false, format!("<{}> {}", bot.name, line.text));
        }
    }

    pub(super) fn queue_bot_reply(&mut self, sender: u64, message: &str) {
        if self.bot_count == 0
            || !self.players.get(&sender).is_some_and(human)
            || !self.bot_chat.pending.is_empty()
            || self.bot_chat.typing.is_some()
            || self.time < self.bot_chat.next_line_at
        {
            return;
        }
        let Some((topic, addressed)) = chat_topic(message) else {
            return;
        };
        let chat = &mut self.bot_chat;
        chat.sender_replies.retain(|_, until| *until > self.time);
        chat.topic_replies.retain(|_, until| *until > self.time);
        if chat.sender_replies.contains_key(&sender)
            || chat.topic_replies.contains_key(&(sender, topic))
        {
            return;
        }
        let preferred = addressed.unwrap_or_else(|| specialist(topic));
        let available = |slot: usize| {
            let id = self.bots[slot].0?;
            self.players
                .get(&id)
                .filter(|p| p.alive && !p.parkour && !p.hidden())
                .map(|_| (slot, id))
        };
        let Some((slot, speaker)) = available(preferred).or_else(|| {
            addressed
                .is_none()
                .then(|| (0..self.bot_count).find_map(available))
                .flatten()
        }) else {
            return;
        };
        let text = chat.pick_line(VOICES[slot].reply(topic));
        chat.pending.push_back(BotReply {
            speaker,
            player: sender,
            text,
            truce: false,
        });
        chat.sender_replies
            .insert(sender, self.time + REPLY_COOLDOWN);
        chat.topic_replies
            .insert((sender, topic), self.time + TOPIC_COOLDOWN);
    }

    fn update_bot_reply(&mut self) -> Option<u64> {
        self.bot_chat.greeted.retain(|id| {
            self.players
                .get(id)
                .is_some_and(|p| human(p) && p.sneak_truce)
        });
        let typing = &mut self.bot_chat.typing;
        if typing
            .as_ref()
            .is_some_and(|(reply, _)| !reply.still_relevant(&self.players))
        {
            *typing = None;
        }
        if let Some((reply, ready_at)) = typing {
            let speaker = reply.speaker;
            if self.time >= *ready_at {
                let (reply, _) = typing.take().unwrap();
                self.bot_chat.next_line_at = self.time + CHAT_GAP;
                self.world_chat(
                    false,
                    format!("<{}> {}", self.players[&speaker].name, reply.text),
                );
            }
            return Some(speaker);
        }
        if self.time < self.bot_chat.next_line_at {
            return None;
        }
        if let Some(reply) = self
            .bot_chat
            .pending
            .pop_front()
            .filter(|reply| reply.still_relevant(&self.players))
        {
            let speaker = reply.speaker;
            let ready_at = self.time + reply.typing_ticks();
            self.bot_chat.typing = Some((reply, ready_at));
            return Some(speaker);
        }
        None
    }

    pub(crate) fn enable_bots(&mut self) {
        self.bot_count = BOT_NAMES.len();
    }

    pub(crate) fn disable_bots(&mut self) {
        self.bot_count = 0;
        self.bot_chat = BotChat::default();
        for (id, _) in std::mem::take(&mut self.bots) {
            if let Some(id) = id {
                self.remove_player(id);
                self.plates.retain(|plate| plate.owner != id);
            }
        }
    }

    pub(crate) fn run_bot(&mut self) {
        if self.bot_count == 0 {
            return;
        }
        let replying = self.update_bot_reply();
        if replying.is_none() {
            self.send_bot_banter();
        }
        for slot in 0..self.bot_count {
            let (id, mut state) = std::mem::take(&mut self.bots[slot]);
            let id = match id.filter(|id| self.players.contains_key(id)) {
                Some(id) => {
                    self.think(id, &mut state, slot, replying == Some(id));
                    id
                }
                None => {
                    state = BotState::default();
                    self.add_bot(BOT_NAMES[slot])
                }
            };
            self.bots[slot] = (Some(id), state);
        }
    }

    fn add_bot(&mut self, name: &str) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut p = Player::new(id, name.to_string(), true);
        self.respawn(&mut p);
        self.players.insert(id, p);
        self.world_chat(false, format!("\u{a7}e{name} joined the game"));
        id
    }

    fn think(&mut self, id: u64, state: &mut BotState, slot: usize, replying: bool) {
        let Some(me) = self.players.get(&id).filter(|p| p.alive && !p.parkour) else {
            return;
        };
        if state.movement_epoch != me.movement_epoch {
            *state = BotState {
                movement_epoch: me.movement_epoch,
                best: f64::MAX,
                progress_at: self.time,
                next_target_at: self.time + slot as i64,
                ..Default::default()
            };
        }
        let style = &BOT_STYLES[slot];
        state.running_bridge = false;
        let specialty = style.specialty;
        let replan_ticks = REPLAN_TICKS + slot as i64;
        let (pos, eye, on_ground, h_collide) = (me.pos, me.eye(), me.on_ground, me.h_collide);
        let (fall, pearls, bow) = (me.vel.y, me.pearls, me.bow_ticks);
        let mut rec = InputRec {
            seq: self.time,
            yaw: me.yaw,
            pitch: me.pitch,
            ..Default::default()
        };
        if on_ground {
            state.safe = Some(pos);
        }
        let nearest =
            |a: &&Player, b: &&Player| distance(&pos, &a.pos).total_cmp(&distance(&pos, &b.pos));
        let visitor = self
            .players
            .values()
            .filter(|p| {
                slot == 0
                    && human(p)
                    && p.alive
                    && !p.creative
                    && !p.chat_typing
                    && p.sneak_truce
                    && (p.input.sneak || !self.bot_chat.greeted.contains(&p.id))
            })
            .min_by(nearest);
        if let Some(player) = visitor {
            let target_eye = player.eye();
            let range = distance(&eye, &target_eye);
            let close = on_ground && range <= SNEAK_DISTANCE && (pos.y - player.pos.y).abs() <= 1.1;
            if close
                && (range < 1e-6
                    || raycast_blocks(
                        &self.world,
                        eye.x,
                        eye.y,
                        eye.z,
                        (target_eye.x - eye.x) / range,
                        (target_eye.y - eye.y) / range,
                        (target_eye.z - eye.z) / range,
                        range,
                    )
                    .is_none())
            {
                rec.sneak = true;
                rec.yaw = yaw_to(&pos, &player.pos);
                rec.pitch = (eye.y - target_eye.y)
                    .atan2((pos.x - player.pos.x).hypot(pos.z - player.pos.z));
                state.melee_target = None;
                state.path.clear();
                if self.bot_chat.pending.is_empty()
                    && self.bot_chat.typing.is_none()
                    && self.time >= self.bot_chat.next_line_at
                    && self.bot_chat.greeted.insert(player.id)
                {
                    let text = self.bot_chat.pick_line(&VOICES[slot].truce);
                    self.bot_chat.pending.push_back(BotReply {
                        speaker: id,
                        player: player.id,
                        text,
                        truce: true,
                    });
                }
                self.push_input(id, state, style, rec);
                return;
            }
        }
        if replying {
            state.melee_target = None;
            self.push_input(id, state, style, rec);
            return;
        }

        let vel = me.vel;
        let pearl_in_flight = self.pearls.iter().any(|pearl| pearl.owner == id);
        let clutch = specialty == Specialty::Clutch;
        let clutch_fall_speed = if clutch { -0.16 } else { -0.25 };
        let ground_depth = (pos.y as i32 + self.world.oy).max(MAX_DROP);
        if !on_ground
            && fall < clutch_fall_speed
            && me.use_delay <= 1
            && !ground(&self.world, pos.x + vel.x, pos.y, pos.z + vel.z, ground_depth)
        {
            if let Some((yaw, pitch)) = clutch_aim(self, &eye, &pos, &vel, if clutch { 3 } else { 1 }) {
                rec.yaw = yaw;
                rec.pitch = pitch;
                rec.slot = PLACE_SLOT;
                rec.use_click = true;
                self.push_input(id, state, style, rec);
                return;
            }
            let pearl_specialist = specialty == Specialty::Pearls;
            let pearl_fall_speed = if pearl_specialist { -0.42 } else { -0.65 };
            if fall < pearl_fall_speed && pearls > 0 && !pearl_in_flight {
                if let Some(safe) = state.safe {
                    if pearl_specialist && self.time >= state.next_pearl_plan_at {
                        state.next_pearl_plan_at = self.time + 8;
                        let goal = (safe.x.floor() as i32, safe.y.floor() as i32, safe.z.floor() as i32);
                        state.pearl_plan = planned_pearl(&self.world, eye, goal, -10)
                            .map(|(yaw, pitch)| (id, self.time + 8, yaw, pitch));
                    }
                    let recovery = state.pearl_plan
                        .filter(|&(target, expires, _, _)| target == id && self.time < expires)
                        .map(|(_, _, yaw, pitch)| (yaw, pitch));
                    let horizontal = (safe.x - eye.x).hypot(safe.z - eye.z);
                    let flight = horizontal / 1.3;
                    let rise = safe.y - eye.y + 0.5 + 0.015 * flight * flight;
                    (rec.yaw, rec.pitch) = recovery.unwrap_or_else(|| (
                        yaw_to(&pos, &safe), -rise.atan2(horizontal).clamp(-1.4, 1.4),
                    ));
                    rec.slot = PEARL_SLOT;
                    rec.use_click = true;
                    self.push_input(id, state, style, rec);
                    return;
                }
            }
        }

        let eligible = |p: &Player| p.id != id && opponent(p) && !self.in_spawn_combat_zone(&p.pos);
        let current = state
            .target
            .and_then(|id| self.players.get(&id))
            .filter(|p| eligible(p));
        if visitor.is_none() && self.time >= state.next_target_at {
            state.next_target_at = self.time + 8 + slot as i64;
            let score = |p: &Player| {
                let mut score = distance(&pos, &p.pos) + streak_priority(p);
                if state.target == Some(p.id) {
                    score -= 5.0;
                }
                if me.last_attacker == Some(p.id) && self.time - me.last_attack_time <= 30 {
                    score -= 8.0;
                }
                score
            };
            state.target = self
                .players
                .values()
                .filter(|p| eligible(p))
                .filter(|p| {
                    let descending = !on_ground && state.target == Some(p.id);
                    let at_lobby = pos.y >= self.spawn.y - 1.0
                        && self.spawn_platform.contains(&(pos.x.floor() as i32, pos.z.floor() as i32));
                    let below_lobby = human(p) && (at_lobby || descending)
                        && p.pos.y <= pos.y - 4.0
                        && (p.pos.x - pos.x).hypot(p.pos.z - pos.z) <= 48.0;
                    slot == 0 || below_lobby || aware_of(&self.world, me, p, state.target, self.time)
                })
                .min_by(|a, b| score(a).total_cmp(&score(b)).then_with(|| a.id.cmp(&b.id)))
                .map(|p| p.id);
            if state.target != current.map(|p| p.id) {
                state.path.clear();
                state.best = f64::MAX;
                state.progress_at = self.time;
                state.pearl_plan = None;
                state.plate_approach_until = 0;
            }
        } else if current.is_none() {
            state.target = None;
        }
        let visiting = visitor.is_some();
        let target = visitor
            .or_else(|| state.target.and_then(|id| self.players.get(&id)))
            .map(|p| {
                (
                    p.id,
                    p.pos,
                    p.eye(),
                    p.prev,
                    p.bow_ticks,
                    p.kill_streak >= STREAK_THRESHOLD,
                )
            });
        let Some((target_id, aim, aim_eye, prev, target_bow, hot_streak)) = target else {
            state.melee_target = None;
            state.best = f64::MAX;
            state.progress_at = self.time;
            if !state.roaming {
                state.roaming = true;
                state.path.clear();
                state.planned_at = self.time - replan_ticks + slot as i64;
            }
            if me.on_ground
                && (state.path.is_empty() || h_collide)
                && self.time - state.planned_at >= replan_ticks
            {
                state.planned_at = self.time;
                if let Some(start) = footing(&self.world, &pos) {
                    state.path = patrol_route(&self.world, start, state.patrol_origin);
                    state.patrol_origin = Some(start);
                }
            }
            follow_path(&self.world, &mut state.path, me, None, &mut rec);
            self.push_input(id, state, style, rec);
            return;
        };
        if state.roaming {
            state.roaming = false;
            state.path.clear();
            state.planned_at = self.time - replan_ticks + slot as i64;
        }

        let dist = distance(&pos, &aim);
        let flat = (aim.x - pos.x).hypot(aim.z - pos.z);
        let toward = yaw_to(&pos, &aim);
        let (dx, dy, dz) = (aim.x - eye.x, aim.y + 1.0 - eye.y, aim.z - eye.z);
        let range = (dx * dx + dy * dy + dz * dz).sqrt();
        let sight = range < 1e-6
            || raycast_blocks(
                &self.world,
                eye.x,
                eye.y,
                eye.z,
                dx / range,
                dy / range,
                dz / range,
                range,
            )
            .is_none();

        if dist < state.best - 1.0 || (dist <= MELEE && sight) {
            state.best = dist;
            state.progress_at = self.time;
        } else if self.time - state.progress_at > STUCK_TICKS {
            state.path.clear();
            state.planned_at = self.time;
            state.best = dist;
            state.progress_at = self.time;
        }

        if self.time >= state.strafe_until {
            let mut r = rand::thread_rng();
            if specialty == Specialty::Runner {
                state.strafe = if state.strafe == 0.0 { 1.0 } else { -state.strafe };
                state.strafe_until = self.time + r.gen_range(6..=13);
            } else {
                state.strafe = f64::from(r.gen_range(-1..=1));
                state.strafe_until = self.time + r.gen_range(9..=22);
            }
            let error = match specialty {
                Specialty::Duelist => 0.028,
                Specialty::Archer => 0.018,
                _ => 0.055,
            };
            state.aim_offset = r.gen_range(-error..=error);
        }

        let in_spawn = self.in_spawn_combat_zone(&pos);
        let advance = safe_step(&self.world, &pos, toward);
        let melee = !visiting
            && dist <= MELEE
            && sight
            && !in_spawn
            && (aim.y - pos.y).abs() < 2.5
            && (flat <= REACH_ATTACK || advance);
        let goal = footing(&self.world, &aim);
        if !melee && on_ground && self.time - state.planned_at >= replan_ticks {
            state.planned_at = self.time;
            if state.path.back().copied() != goal || h_collide {
                state.path = match (footing(&self.world, &pos), goal) {
                    (Some(start), Some(goal)) => find_path(&self.world, start, goal),
                    _ => VecDeque::new(),
                };
            }
        }
        let melee_target = melee.then_some(target_id);
        if state.melee_target != melee_target {
            state.melee_target = melee_target;
            let reaction = style.reaction - if hot_streak { 2 } else { 0 };
            state.react_at = self.time + reaction + rand::thread_rng().gen_range(0..=3);
        }

        if self.time < state.plate_approach_until {
            let plate = me
                .plate
                .and_then(|id| self.plates.iter().find(|plate| plate.id == id));
            if let Some(plate) = plate {
                let goal = if on_ground {
                    centre((plate.x, plate.y, plate.z))
                } else {
                    aim
                };
                rec.yaw = yaw_to(&pos, &goal);
                rec.pitch = 0.0;
                rec.fwd = f64::from((goal.x - pos.x).hypot(goal.z - pos.z) > 0.2);
                rec.sprint = !on_ground && flat > 3.0;
                self.push_input(id, state, style, rec);
                return;
            }
        }

        if specialty == Specialty::Traps && !visiting && !in_spawn && on_ground && sight {
            if self.time < state.trap_wait_until && me.plate.is_some() && flat > 2.8 {
                rec.yaw = toward;
                rec.sneak = true;
                self.push_input(id, state, style, rec);
                return;
            }
            let vx = aim.x - prev.x;
            let vz = aim.z - prev.z;
            if me.plate.is_none() && me.use_delay <= 1 && (2.8..=7.0).contains(&flat)
                && (aim.y - pos.y).abs() < 1.5 && vx.hypot(vz) > 0.06
            {
                for ticks in [6.0, 9.0, 4.0] {
                    let cell = ((aim.x + vx * ticks).floor() as i32, (aim.y + 0.05).floor() as i32,
                        (aim.z + vz * ticks).floor() as i32);
                    if let Some((yaw, pitch)) = place_aim(self, &eye, cell, &[BELOW]) {
                        rec.yaw = yaw;
                        rec.pitch = pitch;
                        rec.slot = PLATE_SLOT;
                        rec.sneak = true;
                        rec.use_click = true;
                        self.push_input(id, state, style, rec);
                        return;
                    }
                }
            }
        }

        if let Some(goal) = goal {
            let rise = f64::from(goal.1) - pos.y;
            let needs_climb = rise > 1.15 && state.path.back().copied() != Some(goal);
            let pearl_shortcut = specialty == Specialty::Pearls
                && !advance && state.path.is_empty() && flat >= 6.0 && rise >= -4.0;
            if !visiting && !in_spawn && (needs_climb || pearl_shortcut) {
                if on_ground
                    && pearls > 0
                    && !pearl_in_flight
                    && (2.0..=26.0).contains(&flat)
                    && (pearl_shortcut || rise >= style.pearl_rise || flat >= 8.0 || pos.y >= f64::from(BUILD_MAX_Y))
                {
                    if self.time >= state.next_pearl_plan_at {
                        state.next_pearl_plan_at = self.time + 12;
                        let min_angle = if pearl_shortcut { -12 } else { 25 };
                        state.pearl_plan = planned_pearl(&self.world, eye, goal, min_angle)
                            .map(|(yaw, pitch)| (target_id, self.time + 10, yaw, pitch));
                    }
                    if let Some((target, expires, yaw, pitch)) = state.pearl_plan {
                        if target == target_id && self.time < expires {
                            rec.yaw = yaw;
                            rec.pitch = pitch;
                            rec.slot = PEARL_SLOT;
                            rec.use_click = true;
                            self.push_input(id, state, style, rec);
                            return;
                        }
                    }
                }
                if needs_climb && flat <= 4.75 && pillar_input(self, me, &mut rec) {
                    self.push_input(id, state, style, rec);
                    return;
                }
            }
        }

        if on_ground && !in_spawn {
            let (sin, cos) = toward.sin_cos();
            let ahead = |d: f64| {
                (
                    (pos.x - sin * d).floor() as i32,
                    (pos.y + 0.05).floor() as i32,
                    (pos.z + cos * d).floor() as i32,
                )
            };
            let needs_lift = (2.5..=14.0).contains(&(aim.y - pos.y))
                || (aim.y >= pos.y - 2.0 && state.path.is_empty() && !advance);
            let launching =
                me.plate.is_none() && (5.0..=style.plate_range).contains(&flat) && needs_lift;
            let taking_cover = !visiting
                && target_bow >= style.cover_draw_ticks
                && sight
                && (5.0..=14.0).contains(&dist);
            if launching || taking_cover {
                let slot = if launching { PLATE_SLOT } else { PLACE_SLOT };
                let first = ahead(1.4);
                let second = if !launching && self.placed.contains_key(&first) {
                    (first.0, first.1 + 1, first.2)
                } else {
                    ahead(2.0)
                };
                for cell in [first, second] {
                    if launching && !standable(&self.world, cell) {
                        continue;
                    }
                    if let Some((yaw, pitch)) = place_aim(self, &eye, cell, &[BELOW]) {
                        rec.yaw = yaw;
                        rec.pitch = pitch;
                        rec.slot = slot;
                        rec.use_click = true;
                        rec.stop_sprint = true;
                        self.push_input(id, state, style, rec);
                        return;
                    }
                }
            }
        }

        if melee {
            state.path.clear();
            rec.yaw = toward + state.aim_offset;
            rec.pitch = -(aim.y + 1.1 - eye.y).atan2(flat);
            rec.fwd = if flat > style.spacing && advance {
                1.0
            } else if flat < style.spacing - 0.9
                && safe_step(&self.world, &pos, toward + std::f64::consts::PI)
            {
                -1.0
            } else {
                0.0
            };
            let sprint_distance = if specialty == Specialty::Duelist { 2.35 } else { 2.75 };
            rec.sprint = rec.fwd > 0.0 && flat > sprint_distance;
            rec.stop_sprint = !rec.sprint;
            let side = toward - std::f64::consts::FRAC_PI_2 * state.strafe;
            if safe_step(&self.world, &pos, side) {
                rec.strafe = state.strafe;
            }
            let reach = distance(
                &eye,
                &Vec3 {
                    x: aim.x,
                    y: eye.y.clamp(aim.y, aim_eye.y),
                    z: aim.z,
                },
            );
            rec.attack = reach <= REACH_ATTACK + 0.2 && self.time >= state.react_at;
            rec.jump = on_ground && h_collide;
        } else if !visiting
            && on_ground
            && sight
            && me.arrows > 0
            && !in_spawn
            && dist > style.bow_range
            && dist < 45.0
            && (specialty == Specialty::Archer || aim.y - pos.y < 2.5)
            && (bow >= 0 || (self.time + slot as i64 * 13) % 80 < style.bow_window)
        {
            let archer = specialty == Specialty::Archer;
            let flight = range / if archer { (3.0 - range * 0.005).max(2.6) } else { 2.6 };
            let lead_factor = if archer { 1.0 } else { 0.7 };
            let lead = Vec3 {
                x: aim.x + (aim.x - prev.x) * flight * lead_factor,
                y: aim.y,
                z: aim.z + (aim.z - prev.z) * flight * lead_factor,
            };
            rec.yaw = yaw_to(&pos, &lead) + state.aim_offset * 0.5;
            let rise = aim.y + 1.0 - eye.y + 0.025 * flight * flight;
            rec.pitch = -rise.atan2((lead.x - eye.x).hypot(lead.z - eye.z));
            rec.slot = 1;
            rec.use_held = bow < if archer { 20 } else { 18 };
            rec.stop_sprint = true;
        } else {
            if !follow_path(&self.world, &mut state.path, me, Some(flat), &mut rec) {
                rec.yaw = toward;
                rec.pitch = -(aim_eye.y - eye.y).atan2(flat);
                if advance {
                    rec.fwd = 1.0;
                    rec.sprint = !visiting && flat > 6.0;
                    rec.jump = on_ground && h_collide;
                } else if on_ground && aim.y > pos.y - 6.0 {
                    state.running_bridge = bridge(self, &eye, &pos, &aim, &mut rec);
                }
            }
        }

        if !visiting
            && on_ground
            && flat >= style.feather_range
            && rec.slot == 0
            && rec.fwd > 0.5
            && !rec.jump
            && !rec.use_click
            && safe_step(&self.world, &pos, rec.yaw)
            && me.effect("speed").is_none()
        {
            rec.slot = FEATHER_SLOT;
            rec.use_click = true;
        }

        if visiting && flat < 4.0 {
            rec.fwd = rec.fwd.min(0.65);
            rec.sprint = false;
            rec.stop_sprint = true;
        }
        self.push_input(id, state, style, rec);
    }

    fn push_input(&mut self, id: u64, state: &mut BotState, style: &BotStyle, mut rec: InputRec) {
        let yaw_step = YAW_STEP * style.turn_speed;
        let pitch_step = PITCH_STEP * style.turn_speed;
        if let Some(p) = self.players.get_mut(&id) {
            let pi = std::f64::consts::PI;
            let yaw_delta = (rec.yaw - p.yaw + pi).rem_euclid(2.0 * pi) - pi;
            let pitch_delta = rec.pitch - p.pitch;
            rec.yaw = (p.yaw + yaw_delta.clamp(-yaw_step, yaw_step)).rem_euclid(2.0 * pi);
            rec.pitch = p.pitch + pitch_delta.clamp(-pitch_step, pitch_step);
            let aligned = yaw_delta.abs() <= yaw_step && pitch_delta.abs() <= pitch_step;
            if style.specialty == Specialty::Archer && rec.slot == 1 && !aligned {
                rec.use_held = true;
            }
            if rec.sprint
                && rec.slot == 0
                && rec.fwd > 0.5
                && !rec.jump
                && state.melee_target.is_none()
                && p.on_ground
                && p.jump_ticks <= 1
                && yaw_delta.abs() < 0.25
                && self.time >= state.next_sprint_jump_at
                && clear_sprint_jump(&self.world, p, rec.yaw)
            {
                rec.jump = true;
                state.next_sprint_jump_at = self.time + rand::thread_rng().gen_range(13..=19);
            }
            if p.on_ground {
                let remaining_turn = (yaw_delta.abs() - yaw_step).max(0.0);
                let pace = (remaining_turn.cos() * 1.4).clamp(0.0, 1.0);
                rec.fwd *= pace;
                rec.strafe *= pace;
                rec.jump &= remaining_turn < 0.65;
            }
            let can_click = aligned && self.time >= state.next_click_at;
            rec.attack &= can_click;
            rec.use_click &= can_click && p.use_delay <= 1;
            if state.running_bridge && rec.use_click {
                rec.sneak = false;
            }
            if rec.attack || rec.use_click {
                state.next_click_at =
                    self.time + rand::thread_rng().gen_range(MIN_CLICK_TICKS..=MAX_CLICK_TICKS);
            }
            if rec.slot == PLATE_SLOT && rec.use_click {
                state.path.clear();
                if rec.sneak {
                    state.trap_wait_until = self.time + 15;
                } else {
                    state.plate_approach_until = self.time + 24;
                }
            }
            if rec.slot == PEARL_SLOT && rec.use_click {
                state.pearl_plan = None;
            }
            p.queue.clear();
            p.queue.push_back(rec);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(game: &Game) -> Vec3 {
        for radius in 10..60 {
            for step in 0..32 {
                let angle = f64::from(step) * std::f64::consts::TAU / 32.0;
                let x = (game.spawn.x + angle.cos() * f64::from(radius)).floor() as i32;
                let z = (game.spawn.z + angle.sin() * f64::from(radius)).floor() as i32;
                for y in (1..game.spawn.y as i32 - 8).rev() {
                    if (-2..=2)
                        .all(|dx| (-2..=2).all(|dz| standable(&game.world, (x + dx, y, z + dz))))
                    {
                        return centre((x, y, z));
                    }
                }
            }
        }
        panic!("no open ground");
    }

    #[test]
    fn jason_prioritizes_hot_streaks_and_leaves_struggling_players_alone_when_possible() {
        let mut game = Game::new();
        game.world = World::new();
        let close = game.add_player("Close".into());
        let farther = game.add_player("Farther".into());
        game.players.get_mut(&close).unwrap().pos = centre((20, 21, 3));
        game.players.get_mut(&farther).unwrap().pos = centre((20, 21, 8));
        game.players.get_mut(&farther).unwrap().kill_streak = 5;
        game.bot_count = 1;
        game.run_bot();
        let bot = game.bots[0].0.unwrap();
        game.players.get_mut(&bot).unwrap().pos = centre((20, 21, 0));
        game.run_bot();
        assert_eq!(game.bots[0].1.target, Some(farther));

        let player = game.players.get_mut(&farther).unwrap();
        player.kill_streak = 0;
        player.death_streak = 5;
        game.time = game.bots[0].1.next_target_at;
        game.run_bot();
        assert_eq!(game.bots[0].1.target, Some(close));
    }

    #[test]
    fn bots_build_combat_streaks_and_comment_on_milestones_without_earning_coins() {
        let mut game = Game::new();
        game.enable_bots();
        game.run_bot();
        game.add_player("Audience".into());
        let winner = game.bots[0].0.unwrap();
        let victim = game.bots[1].0.unwrap();
        game.players.get_mut(&winner).unwrap().kill_streak = 2;
        let fallen = game.players.get_mut(&victim).unwrap();
        fallen.last_attacker = Some(winner);
        fallen.last_attack_time = game.time;
        game.kill(victim);
        assert_eq!(game.players[&winner].kill_streak, 3);
        assert_eq!(game.players[&winner].stats.coins, 0);
        let line = game.bot_chat.banter.as_ref().unwrap();
        assert_eq!(line.speaker, victim);
        assert!(line.text.contains("Jason"));
        let expected = format!("<Maya> {}", line.text);
        game.time = line.ready_at;
        game.run_bot();
        assert!(game
            .events
            .iter()
            .any(|event| event.text.as_ref().is_some_and(|text| text == &expected)));

        game.queue_bot_banter(victim, Some(winner), 0, Some(AirborneCause::Plate(winner)));
        assert!(game.bot_chat.banter.is_none());
        game.time = game.bot_chat.next_banter_at;
        game.players.get_mut(&winner).unwrap().kill_streak = 0;
        game.queue_bot_banter(victim, None, 0, Some(AirborneCause::Plate(winner)));
        let line = game.bot_chat.banter.as_ref().unwrap();
        assert_eq!(line.speaker, winner);
        assert!(line.text.contains("Maya"));
    }

    #[test]
    fn full_roster_stays_online_and_bots_fight_each_other() {
        let mut game = Game::new();
        game.world = World::new();
        game.enable_bots();
        game.run_bot();
        let ids: [_; BOT_NAMES.len()] = std::array::from_fn(|slot| game.bots[slot].0.unwrap());
        assert_eq!(game.players.len(), 6);
        assert_eq!(ids.map(|id| game.players[&id].name.as_str()), BOT_NAMES);

        for (slot, id) in ids[..2].iter().enumerate() {
            let player = game.players.get_mut(id).unwrap();
            player.pos = centre((20, 21, 2 * slot as i32));
            player.yaw = slot as f64 * std::f64::consts::PI;
        }
        for _ in 0..35 {
            game.time += 1;
            game.run_bot();
            for id in &ids[..2] {
                let input = game.players.get_mut(id).unwrap().queue.pop_front().unwrap();
                game.apply_input(*id, input);
            }
            for id in &ids[..2] {
                game.actions(*id, None);
            }
            if ids[..2]
                .iter()
                .any(|id| game.players[id].last_attacker.is_some())
            {
                break;
            }
        }
        assert_eq!(game.bots[0].1.target, Some(ids[1]));
        assert_eq!(game.bots[1].1.target, Some(ids[0]));
        assert!(ids[..2]
            .iter()
            .any(|id| game.players[id].last_attacker.is_some()));
        assert_eq!(std::array::from_fn(|slot| game.bots[slot].0.unwrap()), ids);
    }

    #[test]
    fn jason_uses_the_feather_then_sprint_jumps_on_a_clear_chase() {
        let mut game = Game::new();
        game.world = World::new();
        for x in 19..=21 {
            for z in -1..=10 {
                game.world.set(x, 20, z, id_of("stone").into());
            }
        }
        let target = game.add_player("Target".into());
        game.players.get_mut(&target).unwrap().pos = centre((20, 21, 8));
        game.bot_count = 1;
        game.run_bot();
        let bot = game.bots[0].0.unwrap();
        let player = game.players.get_mut(&bot).unwrap();
        player.pos = centre((20, 21, 0));
        player.yaw = 0.0;
        player.on_ground = true;

        game.time += 1;
        game.run_bot();
        let input = game
            .players
            .get_mut(&bot)
            .unwrap()
            .queue
            .pop_front()
            .unwrap();
        assert_eq!(input.slot, FEATHER_SLOT);
        assert!(input.use_click);
        game.apply_input(bot, input);
        game.actions(bot, None);
        assert_eq!(game.players[&bot].effect("speed"), Some(1));

        game.time += 1;
        game.run_bot();
        let input = &game.players[&bot].queue[0];
        assert_eq!(input.slot, 0);
        assert!(input.sprint && input.jump);
    }

    #[test]
    fn jason_stays_online_when_players_join_and_leave() {
        let mut game = Game::new();
        game.bot_count = 1;
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        assert_eq!(game.players.len(), 1);
        let id = game.add_player("Human".into());
        game.update();
        assert_eq!(game.players.len(), 2);
        game.remove_player(id);
        game.update();
        assert_eq!(game.players.len(), 1);
        assert!(game.players[&bot].is_bot);

        loop {
            let origin = game.players[&bot].pos;
            let moved = (0..240).any(|_| {
                game.update();
                let pos = game.players[&bot].pos;
                (pos.x - origin.x).hypot(pos.z - origin.z) >= 2.0
            });
            assert!(
                moved,
                "Jason did not patrol arena {}",
                crate::kbffa::maps::arena_index(game.map_revision)
            );
            game.change_map();
            if crate::kbffa::maps::arena_index(game.map_revision) == 0 {
                break;
            }
        }
    }

    #[test]
    fn jason_patrols_after_a_kill() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        let block = u16::from(game.players[&human].block);
        let spawn_x = game.spawn.x.floor() as i32;
        let spawn_y = game.spawn.y.floor() as i32 - 1;
        let spawn_z = game.spawn.z.floor() as i32;
        for x in spawn_x - 2..=spawn_x + 2 {
            for z in spawn_z - 2..=spawn_z + 2 {
                game.world.set(x, spawn_y, z, block);
            }
        }
        for x in 16..=26 {
            for z in -5..=5 {
                game.world.set(x, 20, z, block);
            }
        }
        let start = centre((20, 21, 0));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = start;
        jason.on_ground = true;
        let target = game.players.get_mut(&human).unwrap();
        target.pos = centre((20, 21, 3));
        assert!(game.hit(human, bot));
        game.kill(human);
        assert!(!game.players[&human].alive);
        game.update();
        assert!(game.bots[0].1.roaming);

        let mut furthest = 0.0_f64;
        let mut steps = 0;
        let mut last = start;
        for _ in 0..200 {
            game.update();
            let pos = game.players[&bot].pos;
            furthest = furthest.max(distance(&start, &pos));
            if distance(&last, &pos) > 0.04 {
                steps += 1;
            }
            last = pos;
        }
        assert!(game.bots[0].1.roaming);
        assert!(
            furthest >= 3.0 && steps >= 80,
            "Jason only moved in {steps} ticks and reached {furthest} blocks"
        );
    }

    #[test]
    fn jason_lands_on_a_block_placed_during_a_fall() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        let block = game.players[&human].block;
        game.world.set(21, 21, 0, u16::from(block));
        let jason = game.players.get_mut(&bot).unwrap();
        assert_eq!(jason.name, NAME);
        assert_eq!(jason.hotbar, DEFAULT_HOTBAR);
        assert_eq!(jason.pearls, START_PEARLS);
        assert_eq!(jason.arrows, START_ARROWS);
        assert_eq!(jason.block, block);
        jason.pos = Vec3 {
            x: 20.5,
            y: 24.6,
            z: 0.5,
        };
        jason.on_ground = false;
        jason.yaw = -std::f64::consts::FRAC_PI_2;
        jason.vel = Vec3 {
            x: 0.0,
            y: -0.33,
            z: 0.0,
        };
        let epoch = jason.movement_epoch;

        for _ in 0..10 {
            game.update();
            if game.players[&bot].on_ground {
                break;
            }
        }
        assert_eq!(game.world.get(20, 21, 0), u16::from(block));
        assert!(game
            .events
            .iter()
            .any(|event| event.kind == "block_place" && event.id == Some(bot)));
        let jason = &game.players[&bot];
        assert!(jason.on_ground);
        assert_eq!(jason.pos.y, 22.0);
        assert_eq!(jason.movement_epoch, epoch);
        assert_eq!(jason.pearls, START_PEARLS);
    }

    #[test]
    fn jason_places_and_uses_a_pressure_plate_to_gain_height() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        let block = u16::from(game.players[&human].block);
        for z in 0..4 {
            game.world.set(20, 20, z, block);
        }
        game.world.set(20, 25, 7, block);
        let target = game.players.get_mut(&human).unwrap();
        target.pos = centre((20, 26, 7));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;
        jason.on_ground = true;

        for _ in 0..24 {
            game.update();
            if game.players[&bot].vel.y == PLATE_LAUNCH_VY {
                break;
            }
        }
        assert_eq!(game.plates.len(), 1);
        assert_eq!(game.plates[0].owner, bot);
        assert!(game
            .events
            .iter()
            .any(|event| event.kind == "launch" && event.id == Some(bot)));
    }

    #[test]
    fn jason_builds_cover_against_a_drawn_bow() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Archer".into());
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        let block = u16::from(game.players[&human].block);
        for z in 0..8 {
            game.world.set(20, 20, z, block);
        }
        let archer = game.players.get_mut(&human).unwrap();
        archer.pos = centre((20, 21, 7));
        archer.slot = 1;
        archer.bow_ticks = 10;
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;
        jason.on_ground = true;

        for _ in 0..12 {
            game.update();
            if game.placed.contains_key(&(20, 22, 1)) {
                break;
            }
        }
        assert!(game.placed.contains_key(&(20, 21, 1)));
        assert!(game.placed.contains_key(&(20, 22, 1)));
    }

    #[test]
    fn jason_limits_swings_and_respects_chat_and_sneaking() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game.players.values().find(|p| p.is_bot).unwrap().id;
        game.players.get_mut(&human).unwrap().pos = centre((20, 21, 2));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;

        game.apply_input(
            human,
            InputRec {
                sneak: true,
                ..Default::default()
            },
        );
        game.run_bot();
        assert!(game.bots[0].1.melee_target.is_none());
        assert!(!game.hit(human, bot));
        game.apply_input(human, InputRec::default());
        assert!(!game.hit(human, bot));
        game.apply_input(
            human,
            InputRec {
                sneak: true,
                attack: true,
                ..Default::default()
            },
        );
        let mut swings = Vec::new();
        for _ in 0..40 {
            game.time += 1;
            game.run_bot();
            let rec = game
                .players
                .get_mut(&bot)
                .unwrap()
                .queue
                .pop_front()
                .unwrap();
            if rec.attack {
                swings.push(game.time);
            }
        }
        assert!(swings.len() >= 5);
        assert!(swings
            .windows(2)
            .all(|pair| pair[1] - pair[0] >= MIN_CLICK_TICKS));
        assert_eq!(game.bots[0].1.melee_target, Some(human));

        game.apply_input(
            human,
            InputRec {
                chat_typing: true,
                ..Default::default()
            },
        );
        game.run_bot();
        assert!(game.bots[0].1.melee_target.is_none());
        assert!(!game.hit(human, bot));
        game.apply_input(human, InputRec::default());
        game.command(human, "How do I use a pressure plate?");
        assert_eq!(game.update_bot_reply(), Some(bot));
        let long_reply = format!("<Jason> {}", game.bot_chat.typing.as_ref().unwrap().0.text);
        let long_reply_at = game.bot_chat.typing.as_ref().unwrap().1;
        let long_delay = long_reply_at - game.time;
        game.time = long_reply_at - 1;
        assert_eq!(game.update_bot_reply(), Some(bot));
        assert!(!game.events.iter().any(|event| event
            .text
            .as_deref()
            .is_some_and(|text| text.starts_with("<Jason>"))));
        game.run_bot();
        assert!(!game.players[&bot].queue[0].attack);
        assert_eq!(game.players[&bot].queue[0].fwd, 0.0);
        game.time += 1;
        assert_eq!(game.update_bot_reply(), Some(bot));
        assert!(game
            .events
            .iter()
            .any(|event| event.text.as_deref() == Some(&long_reply)));

        game.time += REPLY_COOLDOWN;
        game.command(human, "Jason u r craZY");
        assert_eq!(game.update_bot_reply(), Some(bot));
        let short_reply = format!("<Jason> {}", game.bot_chat.typing.as_ref().unwrap().0.text);
        let short_reply_at = game.bot_chat.typing.as_ref().unwrap().1;
        assert!(short_reply_at - game.time < long_delay);
        game.time = short_reply_at;
        assert_eq!(game.update_bot_reply(), Some(bot));
        assert!(game
            .events
            .iter()
            .any(|event| event.text.as_deref() == Some(&short_reply)));
    }

    #[test]
    fn bots_ignore_general_chat_route_questions_and_rotate_replies() {
        let mut game = Game::new();
        game.enable_bots();
        game.run_bot();
        let player = game.add_player("Human".into());
        game.queue_bot_reply(player, "nice pearl, i fell again");
        game.queue_bot_reply(player, "who threw that pearl?");
        assert!(game.bot_chat.pending.is_empty());

        game.queue_bot_reply(player, "How do I use a pressure plate?");
        assert_eq!(game.bot_chat.pending[0].speaker, game.bots[5].0.unwrap());
        let first = game.bot_chat.pending[0].text;
        game.queue_bot_reply(player, "Maya, how do I use a plate?");
        assert_eq!(game.bot_chat.pending.len(), 1);

        game.update_bot_reply();
        game.time = game.bot_chat.typing.as_ref().unwrap().1;
        game.update_bot_reply();
        game.time = REPLY_COOLDOWN;
        game.queue_bot_reply(player, "Maya, how do I use a plate?");
        assert!(game.bot_chat.pending.is_empty());

        game.time = TOPIC_COOLDOWN;
        game.queue_bot_reply(player, "Maya, how do I use a plate?");
        assert_eq!(game.bot_chat.pending[0].speaker, game.bots[1].0.unwrap());
        assert_ne!(game.bot_chat.pending[0].text, first);
    }

    #[test]
    fn jason_walks_up_and_crouches_back_before_greeting() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game
            .players
            .values()
            .find(|player| player.is_bot)
            .unwrap()
            .id;
        let block = u16::from(game.players[&human].block);
        for x in 19..=21 {
            for z in 0..=8 {
                game.world.set(x, 20, z, block);
            }
        }
        game.players.get_mut(&human).unwrap().pos = centre((20, 21, 7));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;
        jason.on_ground = true;
        let initial_swing = jason.swing_tick;
        game.apply_input(
            human,
            InputRec {
                sneak: true,
                ..Default::default()
            },
        );

        for _ in 0..100 {
            game.update();
            if game.players[&bot].sneaking {
                break;
            }
        }
        assert!(game.players[&bot].sneaking);
        assert!(distance(&game.players[&bot].pos, &game.players[&human].pos) <= SNEAK_DISTANCE);
        assert_eq!(game.players[&bot].swing_tick, initial_swing);
        assert_eq!(game.bot_chat.pending.len(), 1);
        game.update();
        let (reply, ready_at) = game.bot_chat.typing.as_ref().unwrap();
        assert_eq!(*ready_at - game.time, reply.typing_ticks());
        let message = format!("<Jason> {}", reply.text);
        for _ in 0..120 {
            game.update();
        }
        assert_eq!(
            game.events
                .iter()
                .filter(|event| event.text.as_deref() == Some(&message))
                .count(),
            1
        );
        assert!(game.players[&bot].sneaking);
        assert_eq!(game.players[&bot].swing_tick, initial_swing);
    }

    #[test]
    fn jason_uses_a_pearl_to_reach_a_high_platform() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game
            .players
            .values()
            .find(|player| player.is_bot)
            .unwrap()
            .id;
        let block = u16::from(game.players[&human].block);
        for x in 16..=24 {
            for z in 6..=13 {
                game.world.set(x, 27, z, block);
            }
        }
        game.world.set(20, 20, 0, block);
        game.players.get_mut(&human).unwrap().pos = centre((20, 28, 9));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;
        jason.on_ground = true;

        for _ in 0..120 {
            game.update();
            if game.players[&bot].pos.y >= 28.0 {
                break;
            }
        }
        assert_eq!(game.players[&bot].pearls, START_PEARLS - 1);
        assert!(game.players[&bot].pos.y >= 28.0);
    }

    #[test]
    fn jason_builds_up_toward_a_higher_opponent() {
        let mut game = Game::new();
        game.world = World::new();
        game.bot_count = 1;
        let human = game.add_player("Human".into());
        game.update();
        let bot = game
            .players
            .values()
            .find(|player| player.is_bot)
            .unwrap()
            .id;
        let block = u16::from(game.players[&human].block);
        game.world.set(20, 20, 0, block);
        game.world.set(20, 24, 4, block);
        game.players.get_mut(&human).unwrap().pos = centre((20, 25, 4));
        let jason = game.players.get_mut(&bot).unwrap();
        jason.pos = centre((20, 21, 0));
        jason.yaw = 0.0;
        jason.on_ground = true;
        jason.pearls = 0;

        for _ in 0..100 {
            game.update();
            if game.players[&bot].pos.y >= 24.0 {
                break;
            }
        }
        assert!(game.placed.contains_key(&(20, 21, 0)));
        assert!(game.placed.contains_key(&(20, 22, 0)));
        assert!(game.players[&bot].pos.y >= 24.0);
    }

    #[test]
    fn speed_bridging_places_a_block_before_stepping_off_the_edge() {
        let mut game = Game::new();
        game.world = World::new();
        let theo = game.add_bot("Theo");
        let block = u16::from(game.players[&theo].block);
        game.world.set(20, 20, 0, block);
        let bot = game.players.get_mut(&theo).unwrap();
        bot.pos = Vec3 { x: 21.08, y: 21.0, z: 0.5 };
        bot.on_ground = true;
        let (eye, pos) = (bot.eye(), bot.pos);
        let mut input = InputRec { seq: 1, ..Default::default() };
        let running_bridge = bridge(&game, &eye, &pos, &centre((25, 21, 0)), &mut input);
        assert!(running_bridge && input.use_click && input.fwd.hypot(input.strafe) > 0.9);

        let bot = game.players.get_mut(&theo).unwrap();
        bot.yaw = input.yaw;
        bot.pitch = input.pitch;
        let mut state = BotState { running_bridge, ..Default::default() };
        game.push_input(theo, &mut state, &BOT_STYLES[2], input);
        let queued = game.players[&theo].queue.front().unwrap();
        assert!(queued.use_click && !queued.sneak);
        game.update();
        assert!(game.world.is_solid(21, 20, 0));
        assert!(game.players[&theo].pos.x > 21.08);
    }

    #[test]
    fn ivy_places_a_trap_in_a_running_players_path() {
        let mut game = Game::new();
        game.world = World::new();
        let human = game.add_player("Human".into());
        let ivy = game.add_bot("Ivy");
        let block = u16::from(game.players[&human].block);
        for x in 19..=26 {
            game.world.set(x, 20, 0, block);
        }
        let runner = game.players.get_mut(&human).unwrap();
        runner.pos = centre((24, 21, 0));
        runner.prev = Vec3 { x: runner.pos.x + 0.5, ..runner.pos };
        let bot = game.players.get_mut(&ivy).unwrap();
        bot.pos = centre((20, 21, 0));
        bot.on_ground = true;
        let candidate = (21, 21, 0);
        let (yaw, pitch) = place_aim(&game, &game.players[&ivy].eye(), candidate, &[BELOW]).unwrap();
        let bot = game.players.get_mut(&ivy).unwrap();
        bot.yaw = yaw;
        bot.pitch = pitch;
        let mut state = BotState {
            target: Some(human),
            next_target_at: 20,
            movement_epoch: bot.movement_epoch,
            ..Default::default()
        };
        game.think(ivy, &mut state, 5, false);
        assert!(game.players[&ivy].queue.front().is_some_and(|input| input.slot == PLATE_SLOT && input.use_click));
        assert_eq!(state.plate_approach_until, 0);
        game.update();
        assert!(game.plates.iter().any(|plate| plate.owner == ivy && (plate.x, plate.y, plate.z) == candidate));
        game.players.get_mut(&human).unwrap().pos = centre(candidate);
        game.update_plates();
        assert!(game.players[&human].vel.y > 0.0);
    }

    #[test]
    fn maya_descends_to_a_player_beyond_lobby_sight_range() {
        let mut game = Game::new();
        game.world = World::new();
        game.spawn = centre((0, 81, 0));
        let human = game.add_player("Human".into());
        let maya = game.add_bot("Maya");
        let block = u16::from(game.players[&human].block);
        for x in -3..=3 {
            for z in -3..=3 {
                game.world.set(x, 80, z, block);
            }
        }
        for x in -10..=10 {
            for z in -10..=10 {
                game.world.set(x, 20, z, block);
            }
        }
        game.spawn_platform = Game::find_spawn_platform(&game.world, &game.spawn);
        game.players.get_mut(&human).unwrap().pos = centre((0, 21, 6));
        let bot = game.players.get_mut(&maya).unwrap();
        bot.pos = game.spawn;
        bot.on_ground = true;
        let mut state = BotState::default();
        for _ in 0..240 {
            game.think(maya, &mut state, 1, false);
            game.update();
            let bot = &game.players[&maya];
            if bot.on_ground && bot.pos.y < 22.0 {
                return;
            }
        }
        let pos = game.players[&maya].pos;
        panic!("Maya did not land on the arena below the lobby, last position ({}, {}, {})", pos.x, pos.y, pos.z);
    }

    #[test]
    fn bot_reaches_and_damages_a_player_on_every_map() {
        let mut game = Game::new();
        game.bot_count = 1;
        let id = game.add_player("Target".into());
        let mut failed = Vec::new();
        for map in 0.. {
            let target = spot(&game);
            let (mut hits, mut first, mut deaths) = (0, 0, 0);
            for tick in 0..2400 {
                let p = game.players.get_mut(&id).unwrap();
                if !p.alive || p.pos.y < target.y - 4.0 || distance(&p.pos, &target) > 8.0 {
                    p.alive = true;
                    p.pos = target;
                    p.vel = Vec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    };
                }
                game.events.clear();
                game.update();
                let landed = game
                    .events
                    .iter()
                    .filter(|e| e.kind == "hurt" && e.id == Some(id))
                    .count();
                if landed > 0 && hits == 0 {
                    first = tick / 20;
                }
                hits += landed;
                deaths += game
                    .events
                    .iter()
                    .filter(|e| e.kind == "death" && e.victim != Some(id))
                    .count();
            }
            println!("map {map}: {hits} hits, first after {first}s, bot deaths {deaths}");
            if hits == 0 {
                failed.push(map);
            }
            game.change_map();
            if crate::kbffa::maps::arena_index(game.map_revision) == 0 {
                break;
            }
        }
        assert!(
            failed.is_empty(),
            "bot never hit the player on maps {failed:?}"
        );
    }
}
