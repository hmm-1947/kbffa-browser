use rand::Rng;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crate::blocks::{id_of, sound_of};
use crate::config::*;
use crate::physics::{low_passage, move_entity, overlaps_solid, player_box, Vec3};
use crate::raycast::{ray_box, raycast_blocks};
use crate::mcf::{Env, Mcf};
use crate::kbffa::maps::build_map;
use crate::parkour::maps::{build_parkour, ParkourMeta};
use crate::world::{World, SCAFFOLDING};

#[path = "../kbffa/arena_event.rs"]
mod arena_event;
use arena_event::ArenaEvent;
use arena::MapVote;

pub const LAG_CREDIT_MAX: u32 = 40;
const ATTACK_HISTORY_TICKS: i64 = 5;

fn gauss() -> f64 {
    let mut r = rand::thread_rng();
    let s: f64 = (0..6).map(|_| r.gen::<f64>()).sum();
    (s - 3.0) * 1.414
}

#[derive(Clone, Default)]
pub struct Input {
    pub fwd: f64,
    pub strafe: f64,
    pub jump: bool,
    pub sneak: bool,
    pub swim: bool,
}

#[derive(Clone, Default)]
pub struct Actions {
    pub attack: bool,
    pub use_held: bool,
    pub sprint_tap: bool,
    pub use_pending: bool,
}

#[derive(Clone, Copy)]
pub struct AttackView {
    pub tick: i64,
    pub blend: f64,
    pub yaw: f64,
    pub pitch: f64,
}

struct AttackPosition {
    previous: Vec3,
    current: Vec3,
    epoch: u32,
}

#[derive(Clone, Default)]
pub struct InputRec {
    pub seq: i64,
    pub fwd: f64,
    pub strafe: f64,
    pub jump: bool,
    pub toggle_flight: bool,
    pub spectator_speed: u8,
    pub sneak: bool,
    pub chat_typing: bool,
    pub swim: bool,
    pub yaw: f64,
    pub pitch: f64,
    pub slot: usize,
    pub sprint: bool,
    pub stop_sprint: bool,
    pub attack: bool,
    pub attack_view: Option<AttackView>,
    pub use_held: bool,
    pub use_click: bool,
    pub place_seq: i64,
    pub target: Option<BlockTarget>,
}

#[derive(Clone, Copy, serde::Serialize)]
pub struct BlockTarget {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub nx: i32,
    pub ny: i32,
    pub nz: i32,
}

mod player;
pub use player::{Player, PlayerStats};

#[path = "../kbffa/bot.rs"]
mod bot;
#[path = "../kbffa/arena.rs"]
mod arena;
#[path = "../kbffa/items.rs"]
mod arena_items;
#[path = "../parkour/session.rs"]
mod parkour_session;

#[derive(Clone, Copy)]
enum AirborneCause {
    Plate(u64),
    Pearl,
}

pub struct Plate {
    pub id: u64,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub owner: u64,
    pub expire: i64,
}

pub struct Projectile {
    pub id: u64,
    pub pos: Vec3,
    pub prev: Vec3,
    pub vel: Vec3,
    pub owner: u64,
    pub age: i64,
    pub stuck: bool,
    pub stuck_ticks: i64,
}

#[derive(Clone, Default, serde::Serialize)]
pub struct GameEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub victim: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub killer: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub block: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(rename = "victimName", skip_serializing_if = "Option::is_none")]
    pub victim_name: Option<String>,
    #[serde(rename = "killerName", skip_serializing_if = "Option::is_none")]
    pub killer_name: Option<String>,
    #[serde(rename = "killMsg", skip_serializing_if = "Option::is_none")]
    pub kill_msg: Option<[u8; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra: Option<serde_json::Value>,
    #[serde(skip)]
    pub world: Option<bool>,
    #[serde(skip)]
    pub global: bool,
    #[serde(skip)]
    pub private: bool,
}

impl GameEvent {
    fn footstep(kind: &str, id: u64, world: &World, pos: Vec3) -> Self {
        let block = world.get(pos.x.floor() as i32, (pos.y - 0.01).floor() as i32, pos.z.floor() as i32);
        Self { block: Some(block), ..Self::simple(kind, id) }
    }

    fn simple(kind: &str, id: u64) -> Self {
        GameEvent { kind: kind.to_string(), id: Some(id), victim: None, killer: None, sound: None, power: None, text: None, ..Default::default() }
    }
}

#[derive(serde::Deserialize, serde::Serialize)]
struct ArenaBlockEdit { x: i32, y: i32, z: i32, id: u16 }

#[derive(serde::Deserialize, serde::Serialize)]
struct SavedArenaEdits { arena: usize, blocks: Vec<ArenaBlockEdit> }

pub struct Game {
    pub world: World,
    pub parkour: World,
    pub parkour_meta: ParkourMeta,
    pub mcf: Mcf,
    pub progress: crate::progress::Shared,
    pub map_revision: u64,
    pub next_rotation: std::time::Instant,
    pub(crate) arena_event: Option<ArenaEvent>,
    arena_event_start: Instant,
    map_vote: Option<MapVote>,
    next_vote_id: u64,
    pub(crate) recent_guest_bans: HashMap<String, String>,
    pub spawn: Vec3,
    spawn_platform: HashSet<(i32, i32)>,
    pub players: HashMap<u64, Player>,
    attack_history: VecDeque<(i64, HashMap<u64, AttackPosition>)>,
    pub arrows: Vec<Projectile>,
    pub pearls: Vec<Projectile>,
    pub plates: Vec<Plate>,
    pub placed: HashMap<(i32, i32, i32), i64>,
    arena_edits: HashMap<usize, HashMap<(i32, i32, i32), u16>>,
    pub(crate) arena_edits_dirty: bool,
    pub time: i64,
    pub events: Vec<GameEvent>,
    next_id: u64,
    next_entity_id: u64,
    bot_count: usize,
    bots: bot::BotRoster,
    bot_chat: bot::BotChat,
}

impl Game {
    pub fn new() -> Self {
        let mut world = World::new();
        let (_, spawn) = build_map(&mut world, 0);
        let spawn_platform = Self::find_spawn_platform(&world, &spawn);
        let (parkour, parkour_meta) = build_parkour();
        let mcf = parkour_session::new_runtime(&parkour);
        let now = Instant::now();
        Game {
            world,
            parkour,
            parkour_meta,
            mcf,
            progress: Default::default(),
            map_revision: 0,
            next_rotation: now + Duration::from_secs(600),
            arena_event: None,
            arena_event_start: now + arena_event::START_DELAY,
            map_vote: None,
            next_vote_id: 0,
            recent_guest_bans: HashMap::new(),
            spawn,
            spawn_platform,
            players: HashMap::new(),
            attack_history: VecDeque::new(),
            arrows: Vec::new(),
            pearls: Vec::new(),
            plates: Vec::new(),
            placed: HashMap::new(),
            arena_edits: HashMap::new(),
            arena_edits_dirty: false,
            time: 0,
            events: Vec::new(),
            next_id: 1,
            next_entity_id: 1,
            bot_count: 0,
            bots: Default::default(),
            bot_chat: Default::default(),
        }
    }

    pub fn add_player(&mut self, name: String) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut p = Player::new(id, name.clone(), false);
        self.respawn(&mut p);
        self.players.insert(id, p);
        self.events.push(GameEvent { kind: "chat".to_string(), id: None, victim: None, killer: None, sound: None, power: None, text: Some(format!("\u{a7}e{} joined the game", name)), world: Some(false), ..Default::default() });
        id
    }

    pub fn remove_player(&mut self, id: u64) {
        self.save_progress(id);
        if let Some(p) = self.players.remove(&id) {
            self.mcf.player_left(id, &p.name);
            self.arrows.retain(|projectile| projectile.owner != id);
            self.pearls.retain(|projectile| projectile.owner != id);
            if !p.hidden() {
                self.world_chat(p.parkour, format!("\u{a7}e{} left the game", p.name));
            }
        }
    }

    pub fn set_slot(&mut self, id: u64, n: usize) {
        if let Some(p) = self.players.get_mut(&id) {
            if p.slot != n {
                p.bow_ticks = -1;
            }
            p.slot = n;
            p.act.use_pending = false;
            p.pending_target = None;
        }
    }

    fn respawn(&mut self, p: &mut Player) {
        p.movement_epoch = p.movement_epoch.wrapping_add(1);
        p.minecart = None;
        p.horse = None;
        p.health = 20.0;
        p.fire = 0;
        p.sneak_truce = false;
        p.input.swim = false;
        p.swimming = false;
        p.regen = 0;
        if p.parkour {
            let (mut x, mut y, mut z) = self.parkour_meta.spawn;
            if let Some(s) = self.mcf.spawn_of(p.id) {
                (x, y, z) = (s.0, s.1, s.2);
                p.yaw = s.3.to_radians();
                p.pitch = s.4.to_radians();
                self.events.push(crate::mcf::tp_event(p.id, (x, y, z), p.yaw, p.pitch));
            }
            p.pos = Vec3 { x, y, z };
            p.fall_distance = 0.0;
            p.prev = p.pos;
            p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            p.alive = true;
            p.on_ground = false;
            p.hurt_time = 0;
            p.hurt_anim = 0;
            p.bow_ticks = -1;
            p.want_sprint = false;
            p.sprinting = false;
            p.last_attacker = None;
            self.events.push(GameEvent::simple("respawn", p.id));
            return;
        }
        let mut r = rand::thread_rng();
        p.effects.clear();
        p.pos.x = self.spawn.x + (r.gen::<f64>() - 0.5) * 1.6;
        p.pos.y = self.spawn.y;
        p.pos.z = self.spawn.z + (r.gen::<f64>() - 0.5) * 1.6;
        p.fall_distance = 0.0;
        p.prev = p.pos;
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        p.yaw = p.pos.x.atan2(-p.pos.z);
        p.pitch = 0.0;
        p.prev_yaw = p.yaw;
        p.prev_pitch = 0.0;
        p.alive = true;
        p.on_ground = false;
        p.hurt_time = 0;
        p.hurt_anim = 0;
        p.pearls = START_PEARLS;
        p.arrows = START_ARROWS;
        p.bow_ticks = -1;
        p.want_sprint = false;
        p.sprinting = false;
        p.step_distance = 0.0;
        p.last_attacker = None;
        p.slot = 0;
        self.events.push(GameEvent::simple("respawn", p.id));
    }

    pub(crate) fn set_admin(&mut self, id: u64, admin: bool) {
        let Some(p) = self.players.get_mut(&id) else { return; };
        p.admin = admin;
        if !admin {
            p.invisible = false;
            self.set_game_mode(id, crate::moderation::GameMode::Survival);
        }
    }

    pub(crate) fn set_game_mode(&mut self, id: u64, mode: crate::moderation::GameMode) {
        use crate::moderation::GameMode;
        let Some(p) = self.players.get_mut(&id) else { return; };
        let creative = matches!(mode, GameMode::Creative);
        let spectator = matches!(mode, GameMode::Spectator);
        if (p.creative, p.spectator) == (creative, spectator) { return; }
        p.movement_epoch = p.movement_epoch.wrapping_add(1);
        if spectator {
            p.spectator_origin = Some((p.parkour, p.pos));
            p.spectator_speed = 4;
            p.last_attacker = None;
            p.plate = None;
        }
        let origin = if spectator { None } else { p.spectator_origin.take() };
        p.creative = creative;
        if creative { p.fire = 0; }
        p.flying = spectator;
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        p.fall_distance = 0.0;
        p.input = Input::default();
        p.queue.clear();
        p.act = Actions::default();
        p.bow_ticks = -1;
        p.pending_target = None;
        p.action_target = None;
        if let Some((parkour, pos)) = origin {
            if p.parkour != parkour { self.command(id, if parkour { "/parkour" } else { "/kbffa" }); }
            let p = self.players.get_mut(&id).unwrap();
            p.pos = pos;
            p.prev = pos;
        }
        self.players.get_mut(&id).unwrap().spectator = spectator;
        if spectator {
            self.arrows.retain(|a| a.owner != id);
            self.pearls.retain(|a| a.owner != id);
            self.plates.retain(|a| a.owner != id);
        }
        self.events.push(GameEvent::simple("teleport", id));
    }

    pub(crate) fn teleport_to_player(&mut self, source: u64, target: u64) -> Result<(), &'static str> {
        let p = &self.players[&target];
        let (parkour, pos) = (p.parkour, p.pos);
        if !p.alive || !self.players[&source].alive {
            return Err("Both players must be alive to teleport.");
        }
        if self.players[&source].parkour != parkour {
            self.command(source, if parkour { "/parkour" } else { "/kbffa" });
        }
        let p = self.players.get_mut(&source).unwrap();
        p.movement_epoch = p.movement_epoch.wrapping_add(1);
        p.minecart = None;
        p.horse = None;
        p.pos = pos;
        p.prev = pos;
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        p.fall_distance = 0.0;
        p.act = Actions::default();
        p.input = Input::default();
        p.queue.clear();
        p.pending_target = None;
        p.action_target = None;
        self.events.push(GameEvent::simple("teleport", source));
        Ok(())
    }

    pub fn update(&mut self) {
        self.tick_arena_rotation();
        self.check_map_vote();
        ArenaEvent::update(&mut self.arena_event, Instant::now(), self.arena_event_start);
        self.time += 1;
        self.run_bot();
        let ids: Vec<u64> = self.players.keys().copied().collect();
        for id in ids {
            let pk = self.players.get(&id).map(|p| p.parkour).unwrap_or(false);
            if pk {
                std::mem::swap(&mut self.world, &mut self.parkour);
            }
            self.tick_player(id);
            if pk {
                std::mem::swap(&mut self.world, &mut self.parkour);
            }
        }
        self.update_plates();
        self.update_arrows();
        self.update_pearls();
        self.expire();
        self.tick_parkour();
        self.record_attack_positions();
    }

    fn record_attack_positions(&mut self) {
        self.attack_history.retain(|(tick, _)| self.time - tick < ATTACK_HISTORY_TICKS);
        let positions = self.players.values()
            .filter(|p| p.alive && !p.parkour && !p.hidden())
            .map(|p| (p.id, AttackPosition { previous: p.prev, current: p.pos, epoch: p.movement_epoch }))
            .collect();
        self.attack_history.push_back((self.time, positions));
    }

    fn tick_player(&mut self, id: u64) {
        {
            let alive = self.players.get(&id).map(|p| p.alive).unwrap_or(false);
            if !alive {
                let due = {
                    let p = self.players.get_mut(&id).unwrap();
                    if let Some(last) = p.queue.back() {
                        p.input_ack = last.seq;
                        p.queue.clear();
                    }
                    self.time >= p.respawn_at
                };
                if due {
                    let mut p = self.players.remove(&id).unwrap();
                    self.respawn(&mut p);
                    self.players.insert(id, p);
                }
                return;
            }
            {
                let p = self.players.get_mut(&id).unwrap();
                p.prev = p.pos;
                p.prev_yaw = p.yaw;
                p.prev_pitch = p.pitch;
            }
            let rec = self.players.get_mut(&id).unwrap().queue.pop_front();
            let stepped = rec.is_some();
            if let Some(rec) = rec {
                self.step_input(id, rec);
                let extra = {
                    let p = self.players.get_mut(&id).unwrap();
                    if p.alive && p.queue.len() > 3 && p.lag_credit > 0 {
                        p.lag_credit -= 1;
                        p.queue.pop_front()
                    } else {
                        None
                    }
                };
                if let Some(rec) = extra {
                    self.step_input(id, rec);
                }
            } else if let Some(p) = self.players.get_mut(&id) {
                p.lag_credit = (p.lag_credit + 1).min(LAG_CREDIT_MAX);
            }
            let idle_step = {
                let p = self.players.get_mut(&id).unwrap();
                if stepped {
                    p.starved = 0;
                    false
                } else if !p.alive {
                    false
                } else {
                    p.starved += 1;
                    p.starved >= if p.input_ack == 0 { 3 } else { LAG_CREDIT_MAX } || p.hurt_time > HURT_RESISTANT / 2
                }
            };
            if idle_step {
                {
                    let p = self.players.get_mut(&id).unwrap();
                    p.input.fwd = 0.0;
                    p.input.strafe = 0.0;
                    p.input.jump = false;
                    if p.spectator { p.input.sneak = false; }
                }
                self.mv(id);
                let void = self.players.get(&id).map(|p| p.pos.y < if p.parkour { -16.0 } else { VOID_Y }).unwrap_or(false);
                if void {
                    self.fall(id);
                }
            }
        }
        self.hazards(id);
    }

    fn step_input(&mut self, id: u64, rec: InputRec) {
        let attack_view = rec.attack_view;
        self.apply_input(id, rec);
        self.actions(id, attack_view);
        self.mv(id);
        let void = self.players.get(&id).map(|p| p.pos.y < if p.parkour { -16.0 } else { VOID_Y }).unwrap_or(false);
        if void {
            self.fall(id);
        }
    }

    pub(crate) fn recover_movement(&mut self, id: u64, epoch: u32, first_seq: i64, bytes: &[u8]) {
        let mut steps = bytes.chunks_exact(7);
        if !steps.remainder().is_empty() || steps.len() as u64 > crate::RESUME_GRACE.as_secs() * TPS
            || !(1..=9_007_199_254_740_991 - steps.len() as i64).contains(&first_seq) {
            return;
        }
        let p = self.players.get_mut(&id).unwrap();
        if !p.alive || p.movement_epoch != epoch || first_seq > p.input_ack + 1 {
            return;
        }
        let already_applied = (p.input_ack + 1 - first_seq).min(steps.len() as i64) as usize;
        let budget = p.starved as usize;
        if budget == 0 || already_applied == steps.len() {
            return;
        }
        p.queue.clear();
        p.act = Actions::default();
        p.pending_target = None;
        p.bow_ticks = -1;
        p.starved = 0;
        p.lag_credit = 0;
        let parkour = p.parkour;
        if parkour {
            std::mem::swap(&mut self.world, &mut self.parkour);
        }
        // Replay controls against the current world. Combat and world actions
        // depend on live state and cannot be carried over from the outage.
        for (index, step) in steps.by_ref().enumerate().skip(already_applied).take(budget) {
            let flags = step[5];
            let axis = |b: u8| ((f64::from(b) - 127.0) / 127.0).clamp(-1.0, 1.0);
            let place_seq = self.players[&id].place_seq;
            self.apply_input(id, InputRec {
                seq: first_seq + index as i64,
                fwd: axis(step[0]),
                strafe: axis(step[1]),
                yaw: f64::from(u16::from_le_bytes([step[2], step[3]])) * std::f64::consts::TAU / 65536.0,
                pitch: axis(step[4]) * std::f64::consts::FRAC_PI_2,
                jump: flags & 1 != 0,
                sneak: flags & 2 != 0,
                swim: flags & 4 != 0,
                sprint: flags & 8 != 0,
                stop_sprint: flags & 16 != 0,
                toggle_flight: flags & 32 != 0,
                slot: usize::from(step[6] % 9),
                spectator_speed: (step[6] / 9).min(10),
                place_seq,
                ..Default::default()
            });
            self.mv(id);
            let p = &self.players[&id];
            if p.pos.y < if p.parkour { -16.0 } else { VOID_Y } {
                self.fall(id);
                break;
            }
            self.hazards(id);
            let p = &self.players[&id];
            if !p.alive || p.movement_epoch != epoch {
                break;
            }
        }
        let p = self.players.get_mut(&id).unwrap();
        p.prev = p.pos;
        p.prev_yaw = p.yaw;
        p.prev_pitch = p.pitch;
        if parkour {
            std::mem::swap(&mut self.world, &mut self.parkour);
        }
    }

    fn hazards(&mut self, id: u64) {
        let Some(p) = self.players.get_mut(&id).filter(|p| p.parkour && p.alive && !p.hidden()) else {
            return;
        };
        let (mut lava, mut water) = (false, false);
        for x in (p.pos.x - 0.299).floor() as i32..=(p.pos.x + 0.299).floor() as i32 {
            for z in (p.pos.z - 0.299).floor() as i32..=(p.pos.z + 0.299).floor() as i32 {
                for y in (p.pos.y + 0.001).floor() as i32..=(p.pos.y + 1.799).floor() as i32 {
                    // The parkour map is installed in world during this player's tick.
                    let flags = self.world.flags_at(x, y, z);
                    lava |= flags & 4 != 0;
                    water |= flags & 2 != 0;
                }
            }
        }
        let immune = p.effect("fire_resistance").is_some() || p.effect("resistance").map_or(false, |a| a >= 4);
        let mut damage = 0.0;
        if p.creative {
            p.fire = 0;
        } else if lava {
            p.fire = 300;
            if p.hurt_time <= HURT_RESISTANT / 2 {
                damage = 4.0;
            }
        } else if water {
            p.fire = 0;
        } else if p.fire > 0 {
            p.fire -= 1;
            if p.fire % 20 == 0 && p.hurt_time <= HURT_RESISTANT / 2 {
                damage = 1.0;
            }
        }
        if immune {
            damage = 0.0;
        }
        if damage > 0.0 {
            p.health -= damage;
            p.hurt_time = HURT_RESISTANT;
            p.hurt_anim = 10;
            p.regen = 0;
            let dead = p.health <= 0.0;
            let name = p.name.clone();
            self.events.push(GameEvent { kind: "hurt".to_string(), id: Some(id), ..Default::default() });
            if dead {
                self.world_chat(true, format!("{name} tried to swim in lava"));
                self.fall(id);
            }
        } else if p.health < 20.0 {
            p.regen += 1;
            let every = if p.effect("saturation").is_some() { 10 } else { 80 };
            if p.regen >= every {
                p.regen = 0;
                p.health = (p.health + 1.0).min(20.0);
            }
        }
    }

    fn fall(&mut self, id: u64) {
        if self.players.get(&id).map(|p| p.parkour).unwrap_or(false) {
            let mut p = self.players.remove(&id).unwrap();
            self.respawn(&mut p);
            self.players.insert(id, p);
        } else {
            self.kill(id);
        }
    }

    fn apply_input(&mut self, id: u64, r: InputRec) {
        {
            let p = self.players.get_mut(&id).unwrap();
            if p.spectator { p.spectator_speed = r.spectator_speed; }
            p.input.fwd = r.fwd;
            p.input.strafe = r.strafe;
            p.input.jump = r.jump;
            if r.attack {
                p.sneak_truce = false;
            } else if r.sneak && !p.input.sneak {
                p.sneak_truce = true;
            }
            p.input.sneak = r.sneak;
            p.chat_typing = r.chat_typing;
            p.input.swim = r.swim;
            if p.creative && r.toggle_flight {
                p.flying = !p.flying;
                p.vel.y = 0.0;
            }
            p.yaw = r.yaw;
            p.pitch = r.pitch;
        }
        let slot = self.players.get(&id).unwrap().slot;
        if r.slot != slot {
            self.set_slot(id, r.slot);
        }
        let p = self.players.get_mut(&id).unwrap();
        if r.stop_sprint {
            p.want_sprint = false;
        }
        if r.sprint {
            p.act.sprint_tap = true;
        }
        if r.attack {
            p.act.attack = true;
        }
        p.action_target = r.target;
        if r.use_click {
            p.act.use_pending = true;
            p.pending_target = r.target;
        }
        p.act.use_held = r.use_held;
        p.place_seq = r.place_seq;
        p.input_ack = r.seq;
    }

    fn actions(&mut self, id: u64, attack_view: Option<AttackView>) {
        if let Some(p) = self.players.get_mut(&id).filter(|p| p.creative || p.spectator) {
            p.act.attack = false;
            p.act.use_pending = false;
            p.act.use_held = false;
            p.pending_target = None;
            p.action_target = None;
            p.place_ack = p.place_seq;
            return;
        }
        if self.players.get(&id).map(|p| p.parkour).unwrap_or(false) {
            let p = self.players.get_mut(&id).unwrap();
            let (attack, used) = (p.act.attack, p.act.use_pending);
            let target = p.pending_target.or(p.action_target);
            let (eye, dir) = (p.eye(), p.look());
            p.act.attack = false;
            p.act.use_pending = false;
            p.pending_target = None;
            if attack {
                let t = self.time;
                self.players.get_mut(&id).unwrap().swing_tick = t;
                if let Some(target) = self.pick_player(id, None) {
                    let protected = |i: u64| self.mcf.ptags.get(&i).is_some_and(|tags| tags.contains("spawn"));
                    if !protected(id) && !protected(target) {
                        self.melee(id, target, None);
                    }
                }
            }
            if used || attack {
                let mut env = Env { players: &mut self.players, world: &mut self.world, events: &mut self.events };
                let key = if used { "interaction" } else { "attack" };
                self.mcf.click_entity(&env, id, (eye.x, eye.y, eye.z), (dir.x, dir.y, dir.z), key);
                let mounted = used && (self.mcf.mount_horse(&mut env, id, eye, dir)
                    || self.mcf.mount_track_cart(&mut env, id, eye, dir));
                if let (true, Some(t)) = (used && !mounted, target) {
                    let near = (t.x as f64 + 0.5 - eye.x).powi(2) + (t.y as f64 + 0.5 - eye.y).powi(2) + (t.z as f64 + 0.5 - eye.z).powi(2) < 36.0;
                    if near {
                        self.mcf.interact(&mut env, id, t.x, t.y, t.z);
                    }
                }
            }
            let p = self.players.get_mut(&id).unwrap();
            p.bow_ticks = -1;
            p.place_ack = p.place_seq;
            return;
        }

        let (attack, use_held, use_pending, slot, bow_ticks) = {
            let p = self.players.get(&id).unwrap();
            (p.act.attack, p.act.use_held, p.act.use_pending, p.slot, p.bow_ticks)
        };
        if self.players.get(&id).unwrap().use_delay > 0 {
            self.players.get_mut(&id).unwrap().use_delay -= 1;
        }
        if attack {
            let p = self.players.get_mut(&id).unwrap();
            p.act.attack = false;
            p.swing_tick = self.time;
            let can_sprint = p.input.fwd > 0.0 && !p.input.sneak && p.bow_ticks < 0 && !p.h_collide;
            p.sprinting = can_sprint && (p.want_sprint || p.act.sprint_tap);
            if let Some(target) = self.pick_player(id, attack_view) {
                self.melee(id, target, attack_view.map(|view| view.yaw));
            }
        }

        let hotbar_type = self.players.get(&id).unwrap().hotbar[slot.min(8)];
        let use_delay = self.players.get(&id).unwrap().use_delay;

        if hotbar_type == "bow" {
            if use_held && (bow_ticks >= 0 || self.players.get(&id).unwrap().arrows > 0) {
                let draw_rate = if self.arena_event == Some(ArenaEvent::RapidDraw) { 2 } else { 1 };
                let p = self.players.get_mut(&id).unwrap();
                p.bow_ticks = if p.bow_ticks < 0 { 0 } else { p.bow_ticks + draw_rate };
            } else if bow_ticks >= 0 {
                self.shoot(id);
                self.players.get_mut(&id).unwrap().bow_ticks = -1;
            }
        } else {
            self.players.get_mut(&id).unwrap().bow_ticks = -1;
            let mut waiting = (use_held || use_pending) && use_delay > 0;
            if (use_held || use_pending) && use_delay == 0 {
                {
                    let p = self.players.get_mut(&id).unwrap();
                    if use_pending {
                        if let Some(t) = p.pending_target {
                            p.action_target = Some(t);
                        }
                    }
                    p.act.use_pending = false;
                    p.pending_target = None;
                }
                match hotbar_type {
                    "block" => {
                        waiting = false;
                        {
                            let p = self.players.get_mut(&id).unwrap();
                            p.use_delay = 4;
                            p.place_ack = p.place_seq;
                        }
                        if self.place_block(id) {
                            let t = self.time;
                            self.players.get_mut(&id).unwrap().swing_tick = t;
                        }
                    }
                    "pearl" => {
                        self.players.get_mut(&id).unwrap().use_delay = 4;
                        self.throw_pearl(id);
                    }
                    "feather" if use_pending => {
                        let p = self.players.get_mut(&id).unwrap();
                        if p.effect("speed").is_none() {
                            p.effects.push(("speed".into(), 15 * 20, 1));
                        }
                    }
                    "plate" => {
                        self.players.get_mut(&id).unwrap().use_delay = 4;
                        self.place_plate(id);
                    }
                    _ => {}
                }
            }
            if hotbar_type != "block" || !waiting {
                let p = self.players.get_mut(&id).unwrap();
                p.place_ack = p.place_seq;
            }
        }
    }

    fn mv(&mut self, id: u64) {
        let arena_effect = self.arena_event.and_then(ArenaEvent::effect);
        let p = self.players.get_mut(&id).unwrap();
        if !p.parkour || p.creative || p.spectator || (p.minecart.is_some() || p.horse.is_some()) { p.swimming = false; }
        if p.minecart.is_some() || p.horse.is_some() {
            return;
        }
        let inp = p.input.clone();
        p.sneaking = inp.sneak;
        if p.hurt_time > 0 {
            p.hurt_time -= 1;
        }
        if p.hurt_anim > 0 {
            p.hurt_anim -= 1;
        }
        if p.spectator {
            let speed = 0.55 * 1.25_f64.powi(i32::from(p.spectator_speed) - 4)
                / inp.fwd.hypot(inp.strafe).max(1.0);
            let (sin, cos) = p.yaw.sin_cos();
            let (pitch_sin, pitch_cos) = p.pitch.sin_cos();
            let forward = inp.fwd * pitch_cos;
            p.vel.x = (inp.strafe * cos - forward * sin) * speed;
            p.vel.z = (forward * cos + inp.strafe * sin) * speed;
            p.vel.y = (f64::from(i32::from(inp.jump) - i32::from(inp.sneak)) - inp.fwd * pitch_sin) * speed;
            let w = &self.world;
            p.pos.x = (p.pos.x + p.vel.x).clamp((-w.ox - 64) as f64, (w.sx - w.ox + 64) as f64);
            p.pos.y = (p.pos.y + p.vel.y).clamp(-8.0, (w.sy + 64) as f64);
            p.pos.z = (p.pos.z + p.vel.z).clamp((-w.oz - 64) as f64, (w.sz - w.oz + 64) as f64);
            p.on_ground = false;
            p.sneaking = false;
            p.sprinting = false;
            return;
        }
        if p.creative && p.flying {
            if p.act.sprint_tap && inp.fwd > 0.0 { p.want_sprint = true; }
            if inp.fwd <= 0.0 { p.want_sprint = false; }
            p.act.sprint_tap = false;
            let speed = (if p.want_sprint { 1.05 } else { 0.55 }) / inp.fwd.hypot(inp.strafe).max(1.0);
            let (sin, cos) = p.yaw.sin_cos();
            let dx = (inp.strafe * cos - inp.fwd * sin) * speed;
            let dz = (inp.fwd * cos + inp.strafe * sin) * speed;
            let dy = (i32::from(inp.jump) - i32::from(inp.sneak)) as f64 * 0.35;
            let w = &self.world;
            p.sneaking = false;
            p.sprinting = p.want_sprint;
            p.fall_distance = 0.0;
            let horizontal_drag = if inp.fwd == 0.0 && inp.strafe == 0.0 { 0.78 } else { 0.6 };
            p.vel.x = p.vel.x * horizontal_drag + dx * 0.4;
            p.vel.y = p.vel.y * 0.6 + dy * 0.4;
            p.vel.z = p.vel.z * horizontal_drag + dz * 0.4;
            let res = move_entity(w, &mut p.pos, false, false, p.vel.x, p.vel.y, p.vel.z, false);
            if res.stopped_x { p.vel.x = 0.0; }
            if res.stopped_y { p.vel.y = 0.0; }
            if res.stopped_z { p.vel.z = 0.0; }
            p.pos.x = p.pos.x.clamp((-w.ox - 16) as f64, (w.sx - w.ox + 16) as f64);
            p.pos.z = p.pos.z.clamp((-w.oz - 16) as f64, (w.sz - w.oz + 16) as f64);
            p.pos.y = p.pos.y.clamp(-8.0, (w.sy + 64) as f64);
            p.on_ground = res.on_ground;
            if p.on_ground && inp.sneak { p.flying = false; }
            p.h_collide = res.h_collide;
            return;
        }
        if p.act.sprint_tap && inp.fwd > 0.0 && !p.sneaking {
            p.want_sprint = true;
        }
        p.act.sprint_tap = false;
        if inp.fwd <= 0.0 || p.sneaking || p.bow_ticks >= 0 {
            p.want_sprint = false;
        }
        if p.want_sprint && p.h_collide {
            p.want_sprint = false;
        }
        p.sprinting = p.want_sprint;
        if p.vel.x.abs() < 0.005 {
            p.vel.x = 0.0;
        }
        if p.vel.y.abs() < 0.005 {
            p.vel.y = 0.0;
        }
        if p.vel.z.abs() < 0.005 {
            p.vel.z = 0.0;
        }
        if p.jump_ticks > 0 {
            p.jump_ticks -= 1;
        }
        for e in p.effects.iter_mut() {
            e.1 -= 1;
        }
        p.effects.retain(|e| e.1 > 0);
        let (bx, bz) = (p.pos.x.floor() as i32, p.pos.z.floor() as i32);
        let fl_feet = self.world.flags_at(bx, (p.pos.y + 0.1).floor() as i32, bz);
        let fl_body = self.world.flags_at(bx, (p.pos.y + 0.9).floor() as i32, bz);
        let fl_below = self.world.flags_at(bx, (p.pos.y - 0.5).floor() as i32, bz);
        let fluid = self.world.fluid_flags(&p.pos);
        let in_water = fluid & 2 != 0;
        let in_lava = fluid & 4 != 0;
        let past_swimming = p.swimming;
        p.swimming = false;
        if p.parkour && !p.creative && !in_lava {
            let entering = inp.fwd > 0.0 && {
                let ahead = Vec3 { x: p.pos.x - p.yaw.sin() * 0.45, y: p.pos.y, z: p.pos.z + p.yaw.cos() * 0.45 };
                (in_water || self.world.fluid_flags(&ahead) & 6 == 2) && low_passage(&self.world, &ahead)
            };
            p.swimming = (in_water && inp.swim) || entering || (past_swimming && low_passage(&self.world, &p.pos));
        }
        let swimming = p.swimming && in_water;
        if in_water || p.swimming { p.sneaking = false; }
        let scaffolding = self.world.flags_at(bx, p.pos.y.floor() as i32, bz) & SCAFFOLDING != 0;
        let climbing = scaffolding || (fl_feet | fl_body) & 1 != 0;
        let in_web = (fl_feet | fl_body) & 256 != 0;
        // Level 37 reverses gravity in the lower half of the room.
        let reverse_gravity_at = |pos: &Vec3| {
            (-75.0..-55.0).contains(&pos.x)
                && (0.0..30.0).contains(&pos.y)
                && (910.0..930.0).contains(&pos.z)
        };
        let reverse_gravity = p.parkour && reverse_gravity_at(&p.pos);
        let levitation = p.effect("levitation");
        let slip = if p.on_ground {
            if fl_below & 64 != 0 {
                0.989
            } else if fl_below & 32 != 0 {
                0.98
            } else if fl_below & 8 != 0 {
                0.8
            } else {
                0.6
            }
        } else {
            1.0
        };
        let effect = |name| {
            let arena_amp = arena_effect
                .filter(|(kind, _)| !p.parkour && *kind == name)
                .map(|(_, amp)| amp);
            p.effect(name).max(arena_amp)
        };
        let speed = effect("speed");
        let feather_equipped = !p.parkour && p.hotbar[p.slot.min(8)] == "feather";
        let equipped_multiplier: f64 = if feather_equipped { 1.4 } else { 1.0 };
        let effect_multiplier = speed.map_or(1.0, |a| 1.0 + 0.2 * (a + 1) as f64);
        let speed_multiplier = equipped_multiplier.max(effect_multiplier)
            * if feather_equipped && speed.is_some() { 1.15 } else { 1.0 };
        let jump_boost = effect("jump_boost").map(|a| 0.1 * (a + 1) as f64).unwrap_or(0.0);
        let slow_falling = effect("slow_falling").is_some();
        if inp.jump {
            if in_water || in_lava {
                p.vel.y += 0.04;
            } else if p.on_ground && p.jump_ticks == 0 {
                p.vel.y = JUMP_VY + jump_boost;
                self.events.push(GameEvent::footstep("jump", id, &self.world, p.pos));
                if !p.parkour && !p.sneaking && speed_multiplier > 1.0 {
                    let momentum = p.vel.x.hypot(p.vel.z);
                    if momentum > 0.0 {
                        let launch = 1.0 + (speed_multiplier - 1.0).min(0.10 / momentum);
                        p.vel.x *= launch;
                        p.vel.z *= launch;
                    }
                }
                if p.sprinting {
                    p.vel.x -= p.yaw.sin() * 0.2;
                    p.vel.z += p.yaw.cos() * 0.2;
                }
                p.jump_ticks = 10;
            }
        } else {
            p.jump_ticks = 0;
        }

        let mut strafe = inp.strafe * 0.98;
        let mut fwd = inp.fwd * 0.98;
        if in_water && inp.sneak { p.vel.y -= 0.05; }
        if swimming {
            p.vel.y -= p.pitch.sin() * fwd * 0.06;
            fwd *= p.pitch.cos();
        }
        if p.sneaking {
            strafe *= 0.3;
            fwd *= 0.3;
        }
        if p.bow_ticks >= 0 {
            strafe *= 0.2;
            fwd *= 0.2;
        }
        let coasting = p.creative && inp.fwd == 0.0 && inp.strafe == 0.0;
        let f4 = if p.on_ground { (slip * 0.91_f64).max(if coasting { 0.75 } else { 0.0 }) } else { 0.91 };
        let mut base = 0.1 * if p.sprinting { 1.3 } else { 1.0 };
        base *= speed_multiplier;
        if let Some(a) = p.effect("slowness") {
            base *= (1.0 - 0.15 * (a + 1) as f64).max(0.0);
        }
        let accel = if swimming {
            0.045
        } else if in_water {
            0.025
        } else if in_lava {
            0.02
        } else if p.on_ground {
            (base * 0.16277136) / (f4 * f4 * f4)
        } else if p.sprinting {
            0.026
        } else {
            0.02
        };
        let mut d = strafe * strafe + fwd * fwd;
        if d >= 1e-4 {
            d = d.sqrt();
            if d < 1.0 {
                d = 1.0;
            }
            d = accel / d;
            strafe *= d;
            fwd *= d;
            let sin = p.yaw.sin();
            let cos = p.yaw.cos();
            p.vel.x += strafe * cos - fwd * sin;
            p.vel.z += fwd * cos + strafe * sin;
        }

        if climbing {
            p.vel.x = p.vel.x.clamp(-0.15, 0.15);
            p.vel.z = p.vel.z.clamp(-0.15, 0.15);
            if p.vel.y < -0.15 {
                p.vel.y = -0.15;
            }
            if p.sneaking && !scaffolding && p.vel.y < 0.0 {
                p.vel.y = 0.0;
            }
            if p.h_collide || inp.jump {
                p.vel.y = if reverse_gravity { p.vel.y.max(0.2) } else { 0.2 };
            }
        }
        if in_web {
            p.vel.x *= 0.25;
            p.vel.y *= 0.05;
            p.vel.z *= 0.25;
        }

        let sneaking = p.sneaking;
        let on_ground_prev = p.on_ground;
        let (vx, vy, vz) = (p.vel.x, p.vel.y, p.vel.z);
        let start_y = p.pos.y;
        let res = move_entity(&self.world, &mut p.pos, sneaking, on_ground_prev, vx, vy, vz, p.swimming);
        p.on_ground = res.on_ground;
        p.h_collide = res.h_collide;
        if res.stopped_x {
            p.vel.x = 0.0;
        }
        if res.stopped_y {
            p.vel.y = 0.0;
            if vy < 0.0 && !sneaking && self.world.flags_at(bx, (p.pos.y - 0.2).floor() as i32, bz) & 8 != 0 {
                p.vel.y = -vy;
                p.on_ground = false;
            }
        }
        if res.stopped_z {
            p.vel.z = 0.0;
        }
        if p.on_ground {
            p.airborne_cause = None;
        }
        if in_web {
            p.vel.x = 0.0;
            p.vel.y = 0.0;
            p.vel.z = 0.0;
        }

        let landed_in_fluid = self.world.fluid_flags(&p.pos) & 6;
        if !in_water && landed_in_fluid & 2 != 0 {
            let sound = if vy < -0.45 { "water_splash" } else { "water_enter" };
            self.events.push(GameEvent::simple(sound, id));
        }
        if in_water || in_lava || landed_in_fluid != 0 || climbing || in_web || levitation.is_some()
            || slow_falling || reverse_gravity || (p.parkour && reverse_gravity_at(&p.pos)) {
            p.fall_distance = 0.0;
        } else {
            p.fall_distance += (start_y - p.pos.y).max(0.0);
            if res.on_ground {
                let power = (p.fall_distance + 1e-6 - 3.0).floor();
                if p.on_ground && power > 0.0 {
                    let sound = if power > 4.0 { "fall_big" } else { "fall_small" };
                    self.events.push(GameEvent::footstep(sound, id, &self.world, p.pos));
                }
                p.fall_distance = 0.0;
                let protected = self.mcf.ptags.get(&id).is_some_and(|tags| tags.contains("spawn"));
                if p.parkour && !p.creative && p.on_ground && !protected && power > 0.0 {
                    let surface = self.world.flags_at(
                        p.pos.x.floor() as i32, (p.pos.y - 0.01).floor() as i32, p.pos.z.floor() as i32);
                    let cushion = if surface & (16 | 4096) != 0 { 0.2 } else { 1.0 };
                    let resistance = p.effect("resistance").map_or(1.0, |amp| (1.0 - 0.2 * f64::from(amp + 1)).max(0.0));
                    let damage = power * cushion * resistance;
                    if damage > 0.0 {
                        p.health -= damage;
                        p.regen = 0;
                        p.hurt_time = HURT_RESISTANT;
                        p.hurt_anim = 10;
                        self.events.push(GameEvent::simple("hurt", id));
                        if p.health <= 0.0 {
                            let name = p.name.clone();
                            self.world_chat(true, format!("{name} hit the ground too hard"));
                            self.fall(id);
                            return;
                        }
                    }
                }
            }
        }
        let walked = ((p.pos.x - p.prev.x).powi(2) + (p.pos.z - p.prev.z).powi(2)).sqrt();
        if walked > 0.0 {
            p.step_distance += walked;
            if p.on_ground && p.step_distance >= 1.65 {
                p.step_distance %= 1.65;
                self.events.push(GameEvent::footstep("step", id, &self.world, p.pos));
            }
        }

        if fl_below & 144 != 0 && p.on_ground {
            p.vel.x *= 0.4;
            p.vel.z *= 0.4;
        }
        if in_water || in_lava {
            let k = if in_lava { 0.5 } else if swimming { 0.88 } else { 0.8 };
            p.vel.x *= k;
            p.vel.y = p.vel.y * k - if swimming { 0.004 } else { 0.02 };
            p.vel.z *= k;
            if in_water && fluid & 2048 != 0 { p.vel.y = (p.vel.y - 0.03).max(-0.3); }
            else if in_water && fluid & 1024 != 0 { p.vel.y = (p.vel.y + 0.06).min(0.7); }
            if p.h_collide && (in_lava || inp.jump || swimming && inp.fwd > 0.0) {
                let b = player_box(&Vec3 { x: p.pos.x + p.vel.x, y: p.pos.y + 0.6, z: p.pos.z + p.vel.z }, 0.0);
                if !overlaps_solid(&self.world, &b) {
                    p.vel.y = 0.3;
                }
            }
        } else if let Some(a) = levitation {
            p.vel.y += (0.05 * (a + 1) as f64 - p.vel.y) * 0.2;
            p.vel.x *= f4;
            p.vel.z *= f4;
        } else {
            let gravity = if reverse_gravity { -0.08 } else if !p.parkour && slow_falling && p.vel.y <= 0.0 { 0.01 } else { 0.08 };
            p.vel.y = (p.vel.y - gravity) * 0.98;
            p.vel.x *= f4;
            p.vel.z *= f4;
        }
    }

    fn pick_player(&self, id: u64, view: Option<AttackView>) -> Option<u64> {
        let p = self.players.get(&id)?;
        let e = p.eye();
        let d = if let Some(view) = view {
            Player::look_at(view.yaw, view.pitch)
        } else {
            p.look()
        };
        let frame = view.and_then(|view| {
            self.attack_history.iter().find(|(tick, _)| *tick == view.tick)
                .map(|(_, positions)| (positions, view.blend))
        });
        let bh = raycast_blocks(&self.world, e.x, e.y, e.z, d.x, d.y, d.z, REACH_ATTACK);
        let mut bt = bh.as_ref().map(|h| h.t).unwrap_or(REACH_ATTACK);
        let mut best = None;
        for (qid, q) in &self.players {
            if *qid == id || !q.alive || q.hidden() || q.parkour != p.parkour {
                continue;
            }
            let pos = if let Some((positions, blend)) = frame {
                let Some(sample) = positions.get(qid).filter(|sample| sample.epoch == q.movement_epoch) else { continue; };
                let interpolate = |a: f64, b: f64| a + (b - a) * blend;
                Vec3 {
                    x: interpolate(sample.previous.x, sample.current.x),
                    y: interpolate(sample.previous.y, sample.current.y),
                    z: interpolate(sample.previous.z, sample.current.z),
                }
            } else {
                q.pos
            };
            if let Some(t) = ray_box(e.x, e.y, e.z, d.x, d.y, d.z, &player_box(&pos, 0.1), bt) {
                if t < bt || (t == bt && best.map_or(bh.is_none(), |other| *qid < other)) {
                    best = Some(*qid);
                    bt = t;
                }
            }
        }
        best
    }

    fn find_spawn_platform(world: &World, spawn: &Vec3) -> HashSet<(i32, i32)> {
        let y = spawn.y.floor() as i32 - 1;
        let mut columns = HashSet::new();
        let mut pending = vec![(spawn.x.floor() as i32, spawn.z.floor() as i32)];
        while let Some((x, z)) = pending.pop() {
            if world.is_solid(x, y, z) && columns.insert((x, z)) {
                pending.extend([(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]);
            }
        }
        columns
    }

    fn in_spawn_build_zone(&self, x: i32, y: i32, z: i32) -> bool {
        let y = f64::from(y);
        self.in_spawn_combat_zone(&Vec3 { x: f64::from(x) + 0.5, y, z: f64::from(z) + 0.5 })
            || (y >= self.spawn.y - 1.0 && y <= self.spawn.y + 4.0 && self.spawn_platform.contains(&(x, z)))
    }

    fn in_spawn_combat_zone(&self, pos: &Vec3) -> bool {
        let s = &self.spawn;
        // Keep the immediate spawn area protected on every arena.
        // Include players whose hitbox still overlaps the edge of the platform.
        let x = ((pos.x - s.x).abs() + 0.2).floor();
        let z = ((pos.z - s.z).abs() + 0.2).floor();
        x.max(z) <= 5.0 && x + z <= 7.0 && pos.y >= s.y - 1.0 && pos.y <= s.y + 4.0
    }

    fn hit(&mut self, victim: u64, attacker: u64) -> bool {
        self.hit_from(victim, attacker, None)
    }

    fn hit_from(&mut self, victim: u64, attacker: u64, origin: Option<Vec3>) -> bool {
        let (vpos, apos) = {
            let v = self.players.get(&victim).unwrap();
            let Some(a) = self.players.get(&attacker) else { return false; };
            if a.is_bot && bot::wants_truce(v) {
                return false;
            }
            (v.pos, a.pos)
        };
        if self.in_spawn_combat_zone(&vpos) || self.in_spawn_combat_zone(&apos) {
            return false;
        }
        let v = self.players.get_mut(&victim).unwrap();
        if v.hurt_time > HURT_RESISTANT / 2 {
            return false;
        }
        v.hurt_time = HURT_RESISTANT;
        v.hurt_anim = 10;
        v.last_attacker = Some(attacker);
        v.last_attack_time = self.time;
        let (horizontal, lift) = if origin.is_some() { (0.65, 0.52) } else { (0.4, 0.4) };
        let origin = origin.unwrap_or(apos);
        let mut dx = origin.x - vpos.x;
        let mut dz = origin.z - vpos.z;
        let mut r = rand::thread_rng();
        while dx * dx + dz * dz < 1e-4 {
            dx = (r.gen::<f64>() - 0.5) * 0.02;
            dz = (r.gen::<f64>() - 0.5) * 0.02;
        }
        let f = (dx * dx + dz * dz).sqrt();
        v.vel.x = v.vel.x / 2.0 - (dx / f) * horizontal;
        v.vel.y = (v.vel.y / 2.0 + lift).min(lift);
        v.vel.z = v.vel.z / 2.0 - (dz / f) * horizontal;
        self.events.push(GameEvent { kind: "hurt".to_string(), id: Some(victim), angle: Some(dz.atan2(dx).to_degrees()), ..Default::default() });
        true
    }

    fn melee(&mut self, id: u64, target: u64, swing_yaw: Option<f64>) {
        if !self.hit(target, id) {
            return;
        }
        self.events.push(GameEvent::simple("melee_hit", id));
        let (is_stick, sprinting, yaw) = {
            let p = self.players.get(&id).unwrap();
            (p.hotbar[p.slot.min(8)] == "stick", p.sprinting, swing_yaw.unwrap_or(p.yaw))
        };
        let stick_kb = if self.arena_event == Some(ArenaEvent::HeavySticks) { KB_LEVEL * 1.5 } else { KB_LEVEL };
        let kb = (if is_stick { stick_kb } else { 0.0 }) + if sprinting { 1.0 } else { 0.0 };
        if kb > 0.0 {
            {
                let t = self.players.get_mut(&target).unwrap();
                t.vel.x += -yaw.sin() * kb * 0.5;
                t.vel.y += 0.1;
                t.vel.z += yaw.cos() * kb * 0.5;
            }
            let p = self.players.get_mut(&id).unwrap();
            p.vel.x *= 0.6;
            p.vel.z *= 0.6;
            p.want_sprint = false;
            p.sprinting = false;
            p.act.sprint_tap = false;
        }
    }

    fn target(&mut self, id: u64) -> Option<crate::raycast::RayHit> {
        let (e, d, claimed) = {
            let p = self.players.get_mut(&id)?;
            (p.eye(), p.look(), p.action_target.take())
        };
        let hit = raycast_blocks(&self.world, e.x, e.y, e.z, d.x, d.y, d.z, REACH_BLOCK);
        let claimed = match claimed {
            Some(c) => c,
            None => return hit,
        };
        if claimed.nx.abs() + claimed.ny.abs() + claimed.nz.abs() != 1 {
            return hit;
        }
        if let Some(h) = &hit {
            if h.x == claimed.x && h.y == claimed.y && h.z == claimed.z {
                return Some(crate::raycast::RayHit { x: h.x, y: h.y, z: h.z, nx: claimed.nx, ny: claimed.ny, nz: claimed.nz, t: h.t });
            }
        }
        if !self.world.is_solid(claimed.x, claimed.y, claimed.z) {
            return hit;
        }
        let cx = claimed.x as f64 + 0.5 - e.x;
        let cy = claimed.y as f64 + 0.5 - e.y;
        let cz = claimed.z as f64 + 0.5 - e.z;
        let dist = (cx * cx + cy * cy + cz * cz).sqrt();
        if dist > REACH_BLOCK + 1.0 {
            return hit;
        }
        let los = raycast_blocks(&self.world, e.x, e.y, e.z, cx / dist, cy / dist, cz / dist, dist + 0.5);
        match los {
            Some(l) if l.x == claimed.x && l.y == claimed.y && l.z == claimed.z => {
                Some(crate::raycast::RayHit { x: claimed.x, y: claimed.y, z: claimed.z, nx: claimed.nx, ny: claimed.ny, nz: claimed.nz, t: dist })
            }
            _ => hit,
        }
    }

    fn can_place(&self, x: i32, y: i32, z: i32) -> bool {
        if !self.world.in_bounds(x, y, z) || y > BUILD_MAX_Y || in_ad_zone(x, y, z) || self.world.get(x, y, z) != 0 {
            return false;
        }
        if self.plates.iter().any(|pl| pl.x == x && pl.y == y && pl.z == z) {
            return false;
        }
        for q in self.players.values() {
            if !q.alive || q.hidden() || q.parkour {
                continue;
            }
            let b = player_box(&q.pos, 0.0);
            if b.min_x < (x + 1) as f64 && b.max_x > x as f64 && b.min_y < (y + 1) as f64 && b.max_y > y as f64 && b.min_z < (z + 1) as f64 && b.max_z > z as f64 {
                return false;
            }
        }
        true
    }

    pub fn editor_palette(&self, parkour: bool) -> Vec<u16> {
        if parkour {
            (1..self.parkour_meta.palette.len() as u16).collect()
        } else {
            crate::kbffa::maps::arena_palette().collect()
        }
    }

    pub fn select_editor_block(&mut self, id: u64, block: u16, held: usize) -> Option<(usize, u16)> {
        let p = self.players.get_mut(&id).filter(|p| p.creative)?;
        let valid = if p.parkour {
            block > 0 && usize::from(block) < self.parkour_meta.palette.len()
        } else {
            crate::kbffa::maps::arena_palette().contains(&block)
        };
        if !valid { return None; }
        let slot = p.creative_slots.iter().position(|&id| id == block)
            .or_else(|| (0..9).map(|offset| (held + offset) % 9).find(|&slot| p.creative_slots[slot] == 0))
            .unwrap_or(held);
        p.creative_slots[slot] = block;
        p.slot = slot;
        Some((slot, block))
    }

    pub fn edit_map(&mut self, id: u64, action: &str, yaw: f64, pitch: f64, slot: usize) -> Option<(usize, u16)> {
        let p = self.players.get(&id).filter(|p| p.creative && p.alive)?;
        let world = if p.parkour { &self.parkour } else { &self.world };
        let parkour = p.parkour;
        let eye = p.eye();
        let selected = p.creative_slots[slot];
        let pitch = pitch.clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
        let cp = pitch.cos();
        let hit = crate::raycast::raycast_voxels(world, eye.x, eye.y, eye.z,
            -yaw.sin() * cp, -pitch.sin(), yaw.cos() * cp, REACH_BLOCK, true)?;
        let (x, y, z) = (hit.x, hit.y, hit.z);
        let (x, y, z, block) = match action {
            "pick" => {
                let block = world.get(x, y, z);
                return self.select_editor_block(id, block, slot);
            }
            "break" => (x, y, z, 0),
            "place" if selected != 0 => (x + hit.nx, y + hit.ny, z + hit.nz, selected),
            "replace" if selected != 0 => (x, y, z, selected),
            _ => return None,
        };
        if !world.in_bounds(x, y, z) { return None; }
        if block != 0 {
            if (action == "place" && world.get(x, y, z) != 0) || self.players.values().any(|p| {
                if !p.alive || p.parkour != parkour || (p.hidden() && p.id != id) { return false; }
                let b = player_box(&p.pos, 0.0);
                b.min_x < (x + 1) as f64 && b.max_x > x as f64
                    && b.min_y < (y + 1) as f64 && b.max_y > y as f64
                    && b.min_z < (z + 1) as f64 && b.max_z > z as f64
            }) { return None; }
        }
        if parkour {
            self.parkour_env(|mcf, env| mcf.set_block(env, x, y, z, block));
        } else {
            self.world.set(x, y, z, block);
            self.placed.remove(&(x, y, z));
            let old = self.arena_edits.entry(crate::kbffa::maps::arena_index(self.map_revision))
                .or_default().insert((x, y, z), block);
            self.arena_edits_dirty |= old != Some(block);
        }
        None
    }

    fn kill(&mut self, id: u64) {
        let (last_attacker, last_attack_time, ended_streak, airborne_cause) = {
            let Some(p) = self.players.get(&id).filter(|p| p.alive) else { return; };
            let airborne_cause = p.airborne_cause
                .filter(|&(_, tick, epoch)| self.time - tick <= KILL_CREDIT_TICKS && epoch == p.movement_epoch)
                .map(|(cause, _, _)| cause);
            (p.last_attacker, p.last_attack_time, p.kill_streak, airborne_cause)
        };
        let mut killer = None;
        if let Some(a) = last_attacker {
            if self.time - last_attack_time <= KILL_CREDIT_TICKS && a != id && self.players.contains_key(&a) {
                killer = Some(a);
            }
        }
        let mut claimed_bounty = 0;
        if let Some(k) = killer {
            let bounty = self.players[&id].stats.bounty;
            let guest_victim = self.players[&id].guest_stats_key.is_some();
            let bot_victim = self.players[&id].is_bot;
            let kp = self.players.get_mut(&k).unwrap();
            let earns_rewards = (!bot_victim || !kp.is_bot) && (!guest_victim || kp.account_uid.is_none());
            if earns_rewards {
                kp.kills += 1;
                kp.stats.coins = crate::moderation::coin_balance(kp.stats.coins, 1).unwrap_or(kp.stats.coins);
            }
            if earns_rewards || kp.is_bot {
                kp.kill_streak += 1;
                kp.stats.max_kill_streak = kp.stats.max_kill_streak.max(kp.kill_streak);
                kp.death_streak = 0;
            }
            let capacity = crate::moderation::MAX_COINS.saturating_sub(kp.stats.coins).max(0);
            claimed_bounty = bounty.clamp(0, capacity);
            kp.stats.coins += claimed_bounty;
            kp.pearls = kp.pearls.saturating_add(PEARL_PER_KILL);
        }
        let p = self.players.get_mut(&id).unwrap();
        p.stats.bounty -= claimed_bounty;
        p.deaths += 1;
        p.kill_streak = 0;
        p.death_streak += 1;
        p.alive = false;
        p.respawn_at = self.time + RESPAWN_TICKS;
        p.bow_ticks = -1;
        let victim_name = self.players.get(&id).map(|p| p.name.clone());
        let killer_name = killer.and_then(|k| self.players.get(&k).map(|p| p.name.clone()));
        if claimed_bounty > 0 {
            let text = format!("{} \u{a7}b\u{a7}l{} \u{a7}dclaimed \u{a7}6\u{a7}l{claimed_bounty} bounty coins \u{a7}dfor taking down \u{a7}c\u{a7}l{}\u{a7}r\u{a7}e\u{a7}l!\u{a7}r", crate::moderation::rainbow("[BOUNTY CLAIMED]", true),
                killer_name.as_deref().unwrap_or("Player"), victim_name.as_deref().unwrap_or("Player"));
            self.announce_bounty(killer, id, text);
        }
        let kill_msg = killer.and_then(|k| {
            let category = self.players.get(&k)?.kill_msg;
            (category >= 1 && category <= KILL_MSG_CATEGORIES).then(|| [category, rand::thread_rng().gen_range(0..KILL_MSG_COUNT)])
        });
        self.events.push(GameEvent { kind: "death".to_string(), id: None, victim: Some(id), killer, victim_name, killer_name, kill_msg, ..Default::default() });
        self.queue_bot_banter(id, killer, ended_streak, airborne_cause);
    }

    fn expire(&mut self) {
        let expired: Vec<(i32, i32, i32)> = self.placed.iter().filter(|(_, &t)| self.time >= t).map(|(&k, _)| k).collect();
        for (x, y, z) in expired {
            self.world.set(x, y, z, 0);
            self.placed.remove(&(x, y, z));
        }
    }

    fn chat_event(&mut self, text: String) {
        self.events.push(GameEvent { kind: "chat".to_string(), id: None, victim: None, killer: None, sound: None, power: None, text: Some(text), ..Default::default() });
    }

    pub(crate) fn announce_bounty(&mut self, actor: Option<u64>, target: u64, text: String) {
        self.events.push(GameEvent {
            kind: "chat".into(),
            id: actor,
            victim: Some(target),
            text: Some(text),
            sound: Some("bounty_xp".into()),
            global: true,
            ..Default::default()
        });
    }

    pub(crate) fn world_chat(&mut self, parkour: bool, text: String) {
        self.chat_event(text);
        if let Some(e) = self.events.last_mut() {
            e.world = Some(parkour);
        }
    }

    pub fn command(&mut self, id: u64, text: &str) {
        let start = self.events.len();
        let origin = self.players.get(&id).map(|p| p.parkour).unwrap_or(false);
        let invisible = self.players.get(&id).is_some_and(Player::hidden);
        self.run_command(id, text);
        for e in self.events.iter_mut().skip(start) {
            if e.kind == "chat" && e.world.is_none() {
                e.world = Some(origin);
            }
            if invisible && e.kind == "chat" {
                e.to = Some(id);
                e.private = true;
            }
        }
    }

    fn run_command(&mut self, id: u64, text: &str) {
        let msg: String = text.trim().chars().filter(|c| *c != '\u{a7}').collect();
        if msg.is_empty() {
            return;
        }
        if !msg.starts_with('/') {
            let name = self.players.get(&id).map(Player::display_name).unwrap_or_else(|| "Player".to_string());
            self.chat_event(format!("<{}> {}", name, msg));
            self.queue_bot_reply(id, &msg);
            return;
        }
        let cmd = msg.split_whitespace().next().unwrap_or("").to_lowercase();
        if cmd == "/parkour" || cmd == "/hub" || cmd == "/lobby" || cmd == "/kbffa" {
            let to_parkour = cmd == "/parkour";
            if self.players.get(&id).map(|p| p.parkour) == Some(to_parkour) {
                return;
            }
            let entering = self.players.get(&id).map(|p| !p.parkour).unwrap_or(false) && to_parkour;
            self.save_progress(id);
            if let Some(mut p) = self.players.remove(&id) {
                if p.parkour != to_parkour && !p.hidden() {
                    self.world_chat(p.parkour, format!("\u{a7}e{} left the game", p.name));
                    self.world_chat(to_parkour, format!("\u{a7}e{} joined the game", p.name));
                }
                self.arrows.retain(|a| a.owner != id);
                self.pearls.retain(|a| a.owner != id);
                p.parkour = to_parkour;
                p.creative_slots = [0; 9];
                p.queue.clear();
                p.act = Actions::default();
                p.input = Input::default();
                p.plate = None;
                p.pending_target = None;
                p.action_target = None;
                p.last_attacker = None;
                p.effects.clear();
                self.respawn(&mut p);
                self.players.insert(id, p);
                self.events.push(GameEvent::simple("world", id));
                if to_parkour {
                    self.parkour_env(|mcf, env| {
                        mcf.load(env);
                        mcf.full_sync(env, id);
                    });
                    if entering {
                        self.restore_progress(id);
                    }
                }
            }
            return;
        }
        if cmd == "/bot" {
            self.chat_event("Bots are not available on this server.".to_string());
            return;
        }
        self.chat_event("\u{a7}cUnknown or incomplete command, see below for error".to_string());
        self.chat_event(format!("\u{a7}c\u{a7}n{}\u{a7}r\u{a7}c\u{a7}o<--[HERE]", &msg[1..]));
    }
}

pub const DEFAULT_HOTBAR: [&str; 9] = ["stick", "bow", "block", "pearl", "plate", "feather", "", "", ""];

pub const BLOCK_PRICE: i64 = 100;
pub const KILL_MSG_PRICE: i64 = 50;
pub const KILL_MSG_CATEGORIES: u8 = 10;
pub const KILL_MSG_COUNT: u8 = 10;

pub fn parse_hotbar(s: &str) -> Option<[&'static str; 9]> {
    let mut out = [""; 9];
    let mut n = 0;
    for part in s.split(',') {
        if n >= 9 {
            return None;
        }
        let item = match part {
            "stick" => "stick",
            "bow" => "bow",
            "block" => "block",
            "pearl" => "pearl",
            "plate" => "plate",
            "feather" => "feather",
            "" => "",
            _ => return None,
        };
        if !item.is_empty() && out.contains(&item) {
            return None;
        }
        out[n] = item;
        n += 1;
    }
    if n == 9 { Some(out) } else { None }
}

pub fn choose_block(name: &str) -> Option<u8> {
    let id = id_of(name);
    (id != 0 && !matches!(name, "bedrock" | "spawn")).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_input_cannot_add_simulation_steps() {
        let mut game = Game::new();
        let id = game.add_player("InputTester".into());
        let p = game.players.get_mut(&id).unwrap();
        for seq in 1..=10 {
            p.queue.push_back(InputRec { seq, ..Default::default() });
        }
        game.tick_player(id);
        assert_eq!(game.players[&id].input_ack, 1);
        assert_eq!(game.players[&id].queue.len(), 9);
    }

    #[test]
    fn reconnect_replays_only_missed_movement_and_respects_collision() {
        let mut game = Game::new();
        let id = game.add_player("Reconnecting".into());
        let p = game.players.get_mut(&id).unwrap();
        p.pos = Vec3 { x: 0.5, y: 150.0, z: 0.5 };
        p.input_ack = 5;
        p.creative = true;
        p.flying = true;
        p.starved = 12;
        let epoch = p.movement_epoch;
        for y in 149..154 {
            game.world.set(0, y, 2, u16::from(crate::blocks::id_of("stone")));
        }
        // Forward, no strafe, facing +Z, level pitch, no extra controls, slot 0.
        let bytes = [254, 127, 0, 0, 127, 0, 36].repeat(20);
        game.recover_movement(id, epoch.wrapping_add(1), 4, &bytes);
        assert_eq!(game.players[&id].input_ack, 5);
        game.recover_movement(id, epoch, 4, &bytes);
        let p = &game.players[&id];
        assert_eq!(p.input_ack, 17);
        assert!(p.pos.z > 1.0 && p.pos.z < 2.0);
        let z = p.pos.z;
        game.recover_movement(id, epoch, 4, &bytes);
        assert_eq!(game.players[&id].pos.z, z);
    }

    #[test]
    fn reconnect_uses_parkour_terrain_for_parkour_players() {
        let mut game = Game::new();
        let id = game.add_player("ParkourReconnect".into());
        let p = game.players.get_mut(&id).unwrap();
        p.pos = Vec3 { x: 20.5, y: 75.0, z: 800.5 };
        p.parkour = true;
        p.creative = true;
        p.flying = true;
        p.starved = 12;
        let epoch = p.movement_epoch;
        let stone = game.parkour_meta.palette.iter().position(|state| state == "minecraft:stone").unwrap() as u16;
        for y in 74..79 {
            game.parkour.set(20, y, 800, 0);
            game.parkour.set(20, y, 801, 0);
            game.parkour.set(20, y, 802, stone);
        }
        game.recover_movement(id, epoch, 1, &[254, 127, 0, 0, 127, 0, 36].repeat(12));
        let p = &game.players[&id];
        assert_eq!(p.input_ack, 12);
        assert!(p.pos.z > 801.0 && p.pos.z < 802.0, "{}", p.pos.z);
        assert_eq!(game.parkour.get(20, 75, 802), stone);
    }

    #[test]
    fn starved_ticks_earn_bounded_catch_up() {
        let mut game = Game::new();
        let id = game.add_player("LagTester".into());
        for _ in 0..5 {
            game.tick_player(id);
        }
        assert_eq!(game.players[&id].lag_credit, 5);
        let p = game.players.get_mut(&id).unwrap();
        for seq in 1..=10 {
            p.queue.push_back(InputRec { seq, ..Default::default() });
        }
        game.tick_player(id);
        assert_eq!(game.players[&id].input_ack, 2);
        assert_eq!(game.players[&id].lag_credit, 4);
    }

    #[test]
    fn map_editor_picks_exact_blocks_and_replicates_edits() {
        let mut game = Game::new();
        let id = game.add_player("Editor".into());
        game.players.get_mut(&id).unwrap().pos = Vec3 { x: 0.5, y: 150.0, z: 0.5 };
        let block = crate::kbffa::maps::arena_palette().next().unwrap();
        game.world.set(0, 151, 3, block);
        game.world.set(0, 151, 4, block);
        game.edit_map(id, "break", 0.0, 0.0, 0);
        assert_eq!(game.world.get(0, 151, 3), block);

        game.players.get_mut(&id).unwrap().creative = true;
        assert_eq!(game.edit_map(id, "pick", 0.0, 0.0, 0), Some((0, block)));
        assert_eq!(game.select_editor_block(id, u16::MAX, 0), None);
        assert_eq!(game.players[&id].creative_slots[0], block);
        game.edit_map(id, "break", 0.0, 0.0, 0);
        let snapshot = crate::serialize::serialize_snapshot(&game, false);
        assert!(snapshot["blocks"].as_array().unwrap().contains(
            &serde_json::json!({"x": 0, "y": 151, "z": 3, "id": 0})
        ));
        game.edit_map(id, "place", 0.0, 0.0, 0);
        assert_eq!(game.world.get(0, 151, 3), block);
        let replacement = crate::kbffa::maps::arena_palette().nth(1).unwrap();
        assert_eq!(game.select_editor_block(id, replacement, 0), Some((1, replacement)));
        assert_eq!(game.players[&id].creative_slots[..2], [block, replacement]);
        game.edit_map(id, "replace", 0.0, 0.0, 1);
        assert_eq!(game.world.get(0, 151, 3), replacement);
        while crate::kbffa::maps::arena_index(game.map_revision + 1) != 0 { game.change_map(); }
        game.change_map();
        assert_eq!(game.world.get(0, 151, 3), replacement);
    }

    #[test]
    fn creative_flight_toggles_and_uses_jump_and_sneak() {
        let mut game = Game::new();
        let id = game.add_player("Editor".into());
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: 0.5, y: 150.0, z: 0.5 };
        player.creative = true;
        assert!(!player.flying);
        game.apply_input(id, InputRec { toggle_flight: true, jump: true, ..Default::default() });
        assert!(game.players[&id].flying);
        game.mv(id);
        assert!(game.players[&id].pos.y > 150.1);
        let player = game.players.get_mut(&id).unwrap();
        let height = player.pos.y;
        player.input.jump = false;
        player.input.sneak = true;
        game.mv(id);
        assert!(game.players[&id].pos.y < height);
        game.apply_input(id, InputRec { toggle_flight: true, ..Default::default() });
        assert!(!game.players[&id].flying);
        game.players.get_mut(&id).unwrap().input.sneak = false;
    }

    #[test]
    fn creative_flight_coasts_after_releasing_forward() {
        let mut game = Game::new();
        let id = game.add_player("Flyer".into());
        let p = game.players.get_mut(&id).unwrap();
        p.creative = true;
        p.flying = true;
        p.pos = Vec3 { x: 0.5, y: 150.0, z: 0.5 };
        p.yaw = 0.0;
        p.input.fwd = 1.0;
        game.mv(id);
        let p = game.players.get_mut(&id).unwrap();
        let before = p.pos.z;
        let speed = p.vel.z;
        p.input.fwd = 0.0;
        game.mv(id);
        let p = &game.players[&id];
        assert!(p.pos.z > before);
        assert!(p.vel.z > 0.0 && p.vel.z < speed);
    }

    #[test]
    fn map_vote_requires_sixty_percent_and_counts_each_player_once() {
        let mut game = Game::new();
        let parkour = game.add_player("Parkour".into());
        game.players.get_mut(&parkour).unwrap().parkour = true;
        let players: Vec<_> = (0..10).map(|i| game.add_player(format!("Voter{i}"))).collect();
        assert_eq!(game.map_vote_command(players[0], "/changemap"), Some(None));
        let vote_id = game.open_map_vote().unwrap();
        assert_eq!(game.cast_map_vote(players[0], vote_id, true), None);
        assert!(matches!(game.map_vote_command(players[1], "/changemap"), Some(Some(_))));
        assert!(game.cast_map_vote(parkour, vote_id, true).is_some());
        assert_eq!(game.cast_map_vote(players[9], vote_id, false), None);
        for &id in &players[1..5] {
            assert_eq!(game.cast_map_vote(id, vote_id, true), None);
        }
        assert!(game.cast_map_vote(players[1], vote_id, true).is_some());
        assert_eq!(game.map_revision, 0);
        assert!(game.cast_map_vote(players[9], vote_id, true).is_some());
        assert_eq!(game.cast_map_vote(players[5], vote_id, true), None);
        assert_eq!(game.map_revision, 1);
        assert!(game.map_vote.is_none());
    }

    #[test]
    fn two_player_vote_can_fail_and_solo_rotates_immediately() {
        let mut game = Game::new();
        let first = game.add_player("First".into());
        let second = game.add_player("Second".into());
        game.map_vote_command(first, "/changemap");
        let vote_id = game.open_map_vote().unwrap();
        game.cast_map_vote(second, vote_id, false);
        assert!(game.map_vote.is_none());
        assert_eq!(game.map_revision, 0);
        game.map_vote_command(first, "/changemap");
        let vote_id = game.open_map_vote().unwrap();
        game.cast_map_vote(first, vote_id, true);
        game.cast_map_vote(second, vote_id, true);
        assert_eq!(game.map_revision, 1);
        game.map_vote_command(first, "/changemap");
        game.remove_player(second);
        game.check_map_vote();
        assert!(game.map_vote.is_none());
        assert_eq!(game.map_revision, 1);
        game.map_vote_command(first, "/changemap");
        assert_eq!(game.map_revision, 2);
        assert!(game.open_map_vote().is_none());
    }

    #[test]
    fn speed_boost_carries_horizontal_momentum_into_a_jump() {
        let mut game = Game::new();
        let regular = game.add_player("RegularJump".into());
        let boosted = game.add_player("BoostedJump".into());
        for id in [regular, boosted] {
            let p = game.players.get_mut(&id).unwrap();
            p.pos = Vec3 { x: 0.5, y: 101.0, z: 0.5 };
            p.vel.z = 0.25;
            p.on_ground = true;
            p.input.jump = true;
        }
        game.players.get_mut(&boosted).unwrap().effects.push(("speed".into(), 300, 1));
        game.mv(regular);
        game.mv(boosted);
        assert!(game.players[&boosted].pos.z > game.players[&regular].pos.z + 0.09);
        assert_eq!(game.players[&boosted].pos.y, game.players[&regular].pos.y);
    }

    #[test]
    fn feather_click_starts_a_fifteen_second_boost() {
        let mut game = Game::new();
        let id = game.add_player("FeatherTester".into());
        let p = game.players.get_mut(&id).unwrap();
        p.slot = DEFAULT_HOTBAR.iter().position(|item| *item == "feather").unwrap();
        p.act.use_held = true;
        game.actions(id, None);
        assert!(game.players[&id].effect("speed").is_none());
        game.players.get_mut(&id).unwrap().act.use_pending = true;
        game.actions(id, None);
        assert_eq!(game.players[&id].effects, vec![("speed".into(), 300, 1)]);
    }

    #[test]
    fn melee_uses_the_rendered_target_position_within_reach_and_line_of_sight() {
        let mut game = Game::new();
        game.world = World::new();
        let hitter = game.add_player("Hitter".into());
        let target = game.add_player("Target".into());
        let p = game.players.get_mut(&hitter).unwrap();
        p.pos = Vec3 { x: 20.5, y: 30.0, z: 0.5 };
        p.yaw = 0.0;
        p.pitch = 0.0;
        let q = game.players.get_mut(&target).unwrap();
        q.pos = Vec3 { x: 21.5, y: 30.0, z: 3.5 };
        q.prev = Vec3 { x: 20.5, ..q.pos };
        game.record_attack_positions();
        let view = AttackView { tick: game.time, blend: 0.2, yaw: 0.0, pitch: 0.0 };
        assert_eq!(game.pick_player(hitter, None), None);
        assert_eq!(game.pick_player(hitter, Some(view)), Some(target));
        game.world.set(20, 31, 2, id_of("stone").into());
        assert_eq!(game.pick_player(hitter, Some(view)), None);
        game.world.set(20, 31, 2, 0);
        game.players.get_mut(&target).unwrap().movement_epoch += 1;
        assert_eq!(game.pick_player(hitter, Some(view)), None);
    }

    #[test]
    fn a_forward_tap_rearms_sprint_knockback_on_the_attack_tick() {
        let mut game = Game::new();
        game.world = World::new();
        let hitter = game.add_player("Hitter".into());
        let target = game.add_player("Target".into());
        game.players.get_mut(&hitter).unwrap().pos = Vec3 { x: 20.5, y: 30.0, z: 0.5 };
        let victim = game.players.get_mut(&target).unwrap();
        victim.pos = Vec3 { x: 20.5, y: 30.0, z: 2.5 };
        victim.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        game.step_input(hitter, InputRec {
            fwd: 1.0, sprint: true, stop_sprint: true, attack: true, ..Default::default()
        });
        assert!((game.players[&target].vel.z - (0.4 + (KB_LEVEL + 1.0) * 0.5)).abs() < 1e-9);
        assert!(!game.players[&hitter].sprinting);
    }

    #[test]
    fn guest_victims_do_not_increase_signed_in_kills_or_coins() {
        let mut game = Game::new();
        let attacker = game.add_player("AccountPlayer".into());
        let victim = game.add_player("GuestPlayer".into());
        game.players.get_mut(&attacker).unwrap().account_uid = Some("account".into());
        let p = game.players.get_mut(&victim).unwrap();
        p.guest_stats_key = Some("guest".into());
        p.last_attacker = Some(attacker);
        p.last_attack_time = game.time;
        game.kill(victim);
        assert_eq!(game.players[&attacker].kills, 0);
        assert_eq!(game.players[&attacker].stats.coins, 0);
        assert_eq!(game.players[&victim].deaths, 1);
    }

    #[test]
    fn a_human_earns_normal_kill_rewards_for_a_bot() {
        let mut game = Game::new();
        let attacker = game.add_player("AccountPlayer".into());
        let victim = game.add_player("Bot".into());
        game.players.get_mut(&attacker).unwrap().account_uid = Some("account".into());
        let bot = game.players.get_mut(&victim).unwrap();
        bot.is_bot = true;
        bot.last_attacker = Some(attacker);
        bot.last_attack_time = game.time;

        game.kill(victim);

        let player = &game.players[&attacker];
        assert_eq!((player.kills, player.stats.coins, player.kill_streak), (1, 1, 1));
        let snapshot = crate::serialize::serialize_snapshot(&game, false);
        let player = snapshot["players"].as_array().unwrap().iter()
            .find(|player| player["id"].as_u64() == Some(attacker)).unwrap();
        assert_eq!(player["killStreak"], 1);
        assert_eq!(player["stats"]["maxKillStreak"], 1);

        game.kill(attacker);
        let player = &game.players[&attacker];
        assert_eq!(player.kill_streak, 0);
        assert_eq!(player.stats.max_kill_streak, 1);
    }

    #[test]
    fn kills_earn_coins_and_unlocking_a_block_charges_only_once() {
        let mut game = Game::new();
        let attacker = game.add_player("CoinTester".into());
        let victim = game.add_player("Victim".into());
        let p = game.players.get_mut(&victim).unwrap();
        p.last_attacker = Some(attacker);
        p.last_attack_time = game.time;
        game.kill(victim);
        game.kill(victim);
        let p = game.players.get_mut(&attacker).unwrap();
        assert_eq!(p.stats.coins, 1);
        let block = choose_block("white_concrete").unwrap();
        assert!(!p.buy_block(block));
        p.stats.coins = BLOCK_PRICE;
        assert!(p.buy_block(block));
        assert_eq!(p.stats.coins, 0);
        assert_eq!(p.stats.unlocked_blocks, vec![block]);
        assert!(p.buy_block(block));
        assert_eq!(p.stats.coins, 0);
    }

    #[test]
    fn bounty_survives_an_uncredited_death_and_is_paid_once_on_a_kill() {
        let mut game = Game::new();
        let hunter = game.add_player("Hunter".into());
        let target = game.add_player("Target".into());
        game.players.get_mut(&target).unwrap().stats.bounty = 9;
        game.kill(target);
        assert_eq!(game.players[&target].stats.bounty, 9);
        let time = game.time;
        let target_player = game.players.get_mut(&target).unwrap();
        target_player.alive = true;
        target_player.last_attacker = Some(hunter);
        target_player.last_attack_time = time;
        game.kill(target);
        game.kill(target);
        assert_eq!(game.players[&target].stats.bounty, 0);
        assert_eq!(game.players[&hunter].stats.coins, 10);
        for parkour in [false, true] {
            let snapshot = crate::serialize::serialize_snapshot(&game, parkour);
            let claims = snapshot["events"].as_array().unwrap().iter().filter(|event| {
                event["type"] == "chat"
                    && event["sound"] == "bounty_xp"
                    && event["text"].as_str().is_some_and(|text| text.contains("\u{a7}l9 bounty coins"))
            }).count();
            assert_eq!(claims, 1);
        }
    }

    #[test]
    fn terracotta_isles_players_join_and_land_on_the_upper_platform() {
        let mut game = Game::new();
        game.map_revision = 7;
        let rotating = game.add_player("Rotating".into());
        game.change_map();
        let joining = game.add_player("Joining".into());
        for id in [rotating, joining] {
            let p = &game.players[&id];
            assert_eq!(p.pos.y, 151.0);
            assert!(game.world.is_solid(p.pos.x.floor() as i32, 150, p.pos.z.floor() as i32));
            assert!(!overlaps_solid(&game.world, &player_box(&p.pos, 0.0)));
        }
        for _ in 0..10 { game.update(); }
        for id in [rotating, joining] {
            let p = &game.players[&id];
            assert!(p.on_ground);
            assert!((p.pos.y - 151.0).abs() < 0.01);
        }
    }

    #[test]
    fn saved_arena_edits_survive_restart_and_rotation() {
        let mut game = Game::new();
        game.load_arena_edits(include_str!("../../../data/arena-edits.json")).unwrap();
        let json = game.arena_edits_json().unwrap();
        let mut restarted = Game::new();
        restarted.load_arena_edits(&json).unwrap();
        restarted.change_map();
        restarted.change_map();
        for edits in serde_json::from_str::<Vec<SavedArenaEdits>>(&json).unwrap() {
            if edits.arena != 2 { continue; }
            assert!(!edits.blocks.is_empty());
            for block in edits.blocks {
                assert_eq!(restarted.world.get(block.x, block.y, block.z), block.id);
                assert!(restarted.arena_edit_positions().any(|&pos| pos == (block.x, block.y, block.z)));
            }
        }
    }

    #[test]
    fn blocks_and_plates_cannot_be_placed_near_the_spawn_platform_edge() {
        let mut game = Game::new();
        let id = game.add_player("Builder".into());
        let floor = game.spawn.y as i32 - 1;
        game.world.set(4, floor, 0, id_of("stone") as u16);
        game.world.set(4, floor + 1, 0, 0);
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: 4.5, y: f64::from(floor + 2), z: 0.5 };
        player.pitch = std::f64::consts::FRAC_PI_2;
        assert!(!game.place_block(id));
        game.place_plate(id);
        assert!(game.plates.is_empty());
        assert_eq!(game.world.get(4, floor + 1, 0), 0);

        game.map_revision = 3;
        game.change_map(); // Ocean Works has a seven-block spawn radius.
        assert!(game.in_spawn_build_zone(7, 126, 0));
        assert!(!game.in_spawn_build_zone(8, 126, 0));
    }

    #[test]
    fn parkour_blocks_the_jump_from_level_one_into_level_twenty() {
        let mut game = Game::new();
        let id = game.add_player("Runner".into());
        game.command(id, "/parkour");
        game.mcf.set_score("level", "Runner", 1);
        game.mcf.pspawn.insert(id, (-136.5, 52.0, 853.5, 0.0, 0.0));
        let shortcut = Vec3 { x: -136.5, y: 125.0, z: 868.5 };
        game.players.get_mut(&id).unwrap().pos = shortcut;
        game.tick_parkour();
        assert_eq!(game.players[&id].pos.z, 853.5);
        assert_ne!(game.mcf.score("level", "Runner"), Some(20));

        game.mcf.set_score("level", "Runner", 19);
        game.players.get_mut(&id).unwrap().pos = Vec3 { y: 54.0, ..shortcut };
        game.tick_parkour();
        assert_eq!(game.players[&id].pos.z, 868.5);
    }

    #[test]
    fn combat_is_blocked_at_the_spawn_island_edges() {
        let mut game = Game::new();
        let attacker = game.add_player("Attacker".into());
        let victim = game.add_player("Victim".into());
        let outside = Vec3 { x: 8.0, y: 101.0, z: 0.5 };
        game.players.get_mut(&attacker).unwrap().pos = outside;
        for (x, y, z) in [(5.75, 101.0, 2.75), (-4.7, 102.3, -1.5), (3.5, 104.0, 3.5)] {
            game.players.get_mut(&victim).unwrap().pos = Vec3 { x, y, z };
            assert!(!game.hit(victim, attacker));
            assert!(!game.hit(attacker, victim));
        }
        game.players.get_mut(&victim).unwrap().pos = Vec3 { x: 6.3, y: 101.0, z: 0.5 };
        assert!(game.hit(victim, attacker));
    }

    #[test]
    fn parkour_player_lands_on_mushroom_caps_and_stems() {
        let mut game = Game::new();
        let id = game.add_player("MushroomRunner".into());
        game.command(id, "/parkour");
        std::mem::swap(&mut game.world, &mut game.parkour);

        for (x, y, z) in [(25.5, 54.0, 975.5), (25.5, 55.0, 978.5), (2.5, 52.0, 910.5)] {
            let player = game.players.get_mut(&id).unwrap();
            player.pos = Vec3 { x, y: y + 2.0, z };
            player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            player.on_ground = false;
            for _ in 0..25 { game.mv(id); }
            let player = &game.players[&id];
            assert!(player.on_ground, "did not land at ({x}, {y}, {z})");
            assert!((player.pos.y - y).abs() < 0.001);
        }
    }

    #[test]
    fn parkour_timer_keeps_running_with_a_legacy_afk_tag() {
        let mut game = Game::new();
        let id = game.add_player("IdleRunner".into());
        game.command(id, "/parkour");
        game.mcf.set_score("time", "IdleRunner", 1);
        game.mcf.ptags.entry(id).or_default().extend(["ingame".into(), "afk".into()]);
        game.parkour_env(|mcf, env| {
            let ctx = crate::mcf::Ctx::at((0.0, 0.0, 0.0));
            for _ in 0..20 {
                mcf.line(env, "function time:tick", &ctx);
            }
        });
        assert_eq!(game.mcf.score("time", "IdleRunner"), Some(2));
    }

    #[test]
    fn parkour_rejoin_restores_logout_position_checkpoint_and_level() {
        let mut game = Game::new();
        let id = game.add_player("Runner".into());
        game.command(id, "/parkour");
        for _ in 0..20 { game.update(); }
        game.mcf.set_score("level", "Runner", 5);
        game.mcf.pspawn.insert(id, (-52.5, 52.0, 856.5, 270.0, 0.0));
        let p = game.players.get_mut(&id).unwrap();
        p.pos = Vec3 { x: -42.2, y: 53.2, z: 860.5 };
        p.on_ground = false;
        p.vel.y = 0.12;
        game.remove_player(id);

        let mut fresh = Game::new();
        fresh.progress = game.progress.clone();
        let id = fresh.add_player("Runner".into());
        fresh.command(id, "/parkour");
        assert_eq!(fresh.mcf.score("level", "Runner"), Some(5));
        let mut p = fresh.players.remove(&id).unwrap();
        assert_eq!((p.pos.x, p.pos.y, p.pos.z, p.vel.y), (-42.2, 53.2, 860.5, 0.12));
        fresh.respawn(&mut p);
        assert_eq!((p.pos.x, p.pos.y, p.pos.z), (-52.5, 52.0, 856.5));
    }

    #[test]
    fn parkour_falls_damage_players_and_lethal_landings_respawn_immediately() {
        let mut game = Game::new();
        let id = game.add_player("Faller".into());
        game.world = World::sized(32, 160, 32, 0, 0, 0);
        let floor = id_of("stone") as u16;
        game.world.set(20, 39, 0, floor);

        for (height, expected_health, slow_falling) in [(3.0, 20.0, false), (9.0, 14.0, false), (25.0, 20.0, true)] {
            let p = game.players.get_mut(&id).unwrap();
            p.parkour = true;
            p.health = 20.0;
            p.pos = Vec3 { x: 20.5, y: 40.0 + height, z: 0.5 };
            p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            p.on_ground = false;
            p.fall_distance = 0.0;
            p.effects = if slow_falling { vec![("slow_falling".into(), 100, 0)] } else { Vec::new() };
            for _ in 0..50 { game.mv(id); }
            assert!((game.players[&id].pos.y - 40.0).abs() < 0.001, "height {height}: landed at {}", game.players[&id].pos.y);
            assert_eq!(game.players[&id].health, expected_health);
        }

        let p = game.players.get_mut(&id).unwrap();
        p.effects.clear();
        p.creative = true;
        p.fire = 100;
        p.pos.y = 65.0;
        p.on_ground = false;
        let lava = 200;
        game.world.flags.resize(lava as usize + 1, 0);
        game.world.flags[lava as usize] = 4;
        game.world.solid.resize(lava as usize + 1, true);
        game.world.solid[lava as usize] = false;
        game.world.set(20, 40, 0, lava);
        for _ in 0..50 {
            game.mv(id);
            game.hazards(id);
        }
        assert!((game.players[&id].pos.y - 40.0).abs() < 0.001);
        assert_eq!(game.players[&id].health, 20.0);
        assert_eq!(game.players[&id].fire, 0);

        game.world.set(20, 40, 0, 0);
        let p = game.players.get_mut(&id).unwrap();
        p.creative = false;
        p.pos.y = 65.0;
        p.on_ground = false;
        game.events.clear();
        for _ in 0..60 {
            game.mv(id);
            if game.events.iter().any(|e| e.kind == "respawn" && e.id == Some(id)) {
                assert_eq!(game.players[&id].pos.y, 131.0);
                assert_eq!(game.players[&id].health, 20.0);
                return;
            }
        }
        panic!("lethal fall did not immediately respawn the player");
    }

    #[test]
    fn parkour_water_matches_swimming_input_and_sounds_once_on_entry() {
        let mut game = Game::new();
        let id = game.add_player("Swimmer".into());
        game.world = World::sized(32, 160, 32, 0, 0, 0);
        let water = 200;
        game.world.flags.resize(water as usize + 1, 0);
        game.world.flags[water as usize] = 2;
        game.world.solid.resize(water as usize + 1, true);
        game.world.solid[water as usize] = false;
        for y in 39..=43 {
            for z in 0..=2 { game.world.set(20, y, z, water); }
        }
        let p = game.players.get_mut(&id).unwrap();
        p.parkour = true;
        p.pos = Vec3 { x: 20.5, y: 44.2, z: 0.5 };
        p.vel.y = -0.7;
        p.fall_distance = 27.0;
        game.events.clear();
        game.mv(id);
        game.mv(id);
        assert_eq!(game.events.iter().filter(|e| e.kind == "water_splash").count(), 1);
        assert_eq!(game.players[&id].fall_distance, 0.0);
        assert_eq!(game.players[&id].health, 20.0);

        let mut velocities = Vec::new();
        for swim in [false, true, false] {
            let p = game.players.get_mut(&id).unwrap();
            p.pos = Vec3 { x: 20.5, y: 41.0, z: 0.5 };
            p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            p.input = Input { fwd: 1.0, swim, ..Default::default() };
            p.pitch = -0.6;
            p.yaw = 0.0;
            game.mv(id);
            velocities.push(game.players[&id].vel);
        }
        assert!(velocities[1].y > 0.02 && velocities[1].z > velocities[0].z);
        assert_eq!(velocities[0].y, velocities[2].y);
        assert_eq!(velocities[0].z, velocities[2].z);
    }

    #[test]
    fn level_thirty_four_water_tunnel_uses_swimming_height() {
        let mut game = Game::new();
        let id = game.add_player("TunnelSwimmer".into());
        std::mem::swap(&mut game.parkour, &mut game.world);
        let pos = Vec3 { x: -10.5, y: 53.0, z: 925.5 };
        assert!(low_passage(&game.world, &pos));
        let player = game.players.get_mut(&id).unwrap();
        player.parkour = true;
        player.pos = pos;
        player.yaw = std::f64::consts::PI;
        player.input.fwd = 1.0;
        game.mv(id);
        assert!(game.players[&id].swimming);
        for _ in 0..65 {
            game.mv(id);
            if game.players[&id].pos.z < 918.0 { break; }
        }
        assert!(game.players[&id].pos.z < 918.0);
        assert!(game.players[&id].swimming);
    }

    #[test]
    fn landing_emits_one_sound_at_the_minecraft_thresholds() {
        let mut game = Game::new();
        let id = game.add_player("A".into());
        let floor = game.spawn.y.floor() as i32;
        game.world.set(0, floor, 0, id_of("stone") as u16);
        for (height, expected) in [(3, None), (4, Some("fall_small")), (7, Some("fall_small")), (8, Some("fall_big"))] {
            let p = game.players.get_mut(&id).unwrap();
            p.pos = Vec3 { x: 0.5, y: (floor + 1 + height) as f64, z: 0.5 };
            p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
            p.on_ground = false;
            game.events.clear();
            for _ in 0..60 {
                game.mv(id);
            }
            let sounds: Vec<_> = game.events.iter().filter(|e| e.kind.starts_with("fall_")).map(|e| e.kind.as_str()).collect();
            assert_eq!(sounds, expected.into_iter().collect::<Vec<_>>(), "height {height}");
        }
    }

    #[test]
    fn buttons_power_map_predicates_until_their_release_tick() {
        let mut game = Game::new();
        let player = game.add_player("A".into());
        game.command(player, "/parkour");
        game.update();
        game.parkour_env(|mcf, env| {
            let ctx = crate::mcf::Ctx::at((0.0, 0.0, 0.0));
            for (name, duration) in [("stone_button", 20), ("oak_button", 30)] {
                let spec = format!("{}[face=wall,facing=east,powered=false]", name);
                let off = mcf.block_id(&spec).unwrap();
                mcf.set_block(env, 0, 10, 766, off);
                mcf.interact(env, 1, 0, 10, 766);
                mcf.line(env, "execute if block 0 10 766 #minecraft:buttons[powered=true] run scoreboard players add #button temp 1", &ctx);
                mcf.tick += duration - 1;
                mcf.interact(env, 1, 0, 10, 766);
                mcf.step_triggers(env);
                assert_ne!(env.world.get(0, 10, 766), off);
                mcf.tick += 1;
                mcf.step_triggers(env);
                assert_eq!(env.world.get(0, 10, 766), off);
            }
            assert_eq!(mcf.score("temp", "#button"), Some(2));
        });
    }

    #[test]
    fn parkour_button_input_opens_the_map_iron_door_until_release() {
        let mut game = Game::new();
        let id = game.add_player("A".into());
        game.command(id, "/parkour");
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -113.5, y: 59.0, z: 971.5 };
        player.act.use_pending = true;
        player.pending_target = Some(BlockTarget { x: -114, y: 60, z: 969, nx: 0, ny: 0, nz: 0 });
        let closed = game.parkour.get(-114, 58, 968);
        let closed_upper = game.parkour.get(-114, 59, 968);
        std::mem::swap(&mut game.world, &mut game.parkour);
        game.actions(id, None);
        std::mem::swap(&mut game.world, &mut game.parkour);
        assert_ne!(game.parkour.get(-114, 58, 968), closed);
        assert_ne!(game.parkour.get(-114, 59, 968), closed_upper);
        game.parkour_env(|mcf, env| {
            mcf.tick += 30;
            mcf.step_triggers(env);
        });
        assert_eq!(game.parkour.get(-114, 58, 968), closed);
        assert_eq!(game.parkour.get(-114, 59, 968), closed_upper);
    }

    #[test]
    fn level_twenty_seven_second_gold_plate_moves_and_lights_the_lamp() {
        let mut game = Game::new();
        let id = game.add_player("LampRunner".into());
        game.command(id, "/parkour");
        game.parkour_env(|mcf, env| {
            let base = env.world.get(4, 37, 903);
            let lamp = mcf.block_id("redstone_lamp").unwrap();
            let lit_lamp = mcf.block_id("redstone_lamp[lit=true]").unwrap();
            let head = mcf.block_id("piston_head[facing=north,short=false,type=sticky]").unwrap();
            let extended = mcf.block_id("sticky_piston[extended=true,facing=north]").unwrap();
            assert_ne!(lamp, lit_lamp);
            let shroomlight = env.world.get(-4, 34, 891);
            let closed = [41, 42].map(|y| env.world.get(-3, y, 907));
            env.players.get_mut(&id).unwrap().pos = Vec3 { x: 4.5, y: 38.0, z: 897.5 };
            mcf.step_triggers(env);
            let open = [41, 42].map(|y| env.world.get(-3, y, 907));
            for (closed, open) in closed.into_iter().zip(open) { assert_ne!(closed, open); }
            env.players.get_mut(&id).unwrap().pos.z = 896.5;

            for elapsed in 0..=39 {
                let active = (6..38).contains(&elapsed);
                assert_eq!(env.world.get(4, 37, 903), if active { extended } else { base });
                assert_eq!(env.world.get(4, 37, 902), if active { head } else { lamp });
                assert_eq!(env.world.get(4, 37, 901), if active { lit_lamp } else { 0 });
                assert_eq!(env.world.get(-4, 34, 891), shroomlight);
                assert_eq!([41, 42].map(|y| env.world.get(-3, y, 907)), open);
                mcf.tick += 1;
                mcf.step_triggers(env);
            }
        });
    }

    #[test]
    fn level_twenty_seven_gold_plate_extends_and_resets_the_shroomlight_steps() {
        let mut game = Game::new();
        let id = game.add_player("ShroomlightRunner".into());
        game.command(id, "/parkour");
        game.parkour_env(|mcf, env| {
            let light = mcf.block_id("shroomlight").unwrap();
            let head = mcf.block_id("piston_head[facing=south,short=false,type=sticky]").unwrap();
            let extended = mcf.block_id("sticky_piston[extended=true,facing=south]").unwrap();
            let retracted = mcf.block_id("sticky_piston[extended=false,facing=south]").unwrap();
            let pistons = [(-4, 34, 6), (-3, 35, 10), (-2, 36, 14)];

            let player = env.players.get_mut(&id).unwrap();
            player.pos = Vec3 { x: -6.5, y: 34.0, z: 893.5 };
            mcf.step_triggers(env);
            env.players.get_mut(&id).unwrap().pos.z = 894.5;
            for elapsed in 0..=46 {
                for (x, y, start) in pistons {
                    let active = (start..start + 32).contains(&elapsed);
                    assert_eq!(env.world.get(x, y, 890), if active { extended } else { retracted });
                    assert_eq!(env.world.get(x, y, 891), if active { head } else { light });
                    assert_eq!(env.world.get(x, y, 892), if active { light } else { 0 });
                }
                mcf.tick += 1;
                mcf.step_triggers(env);
            }
        });
    }

    #[test]
    fn final_horse_pens_keep_original_ridable_horses() {
        let mut game = Game::new();
        let id = game.add_player("HorseRunner".into());
        game.command(id, "/parkour");
        for _ in 0..240 { game.update(); game.events.clear(); }
        let horses: Vec<_> = game.mcf.ents.iter().filter(|e| e.kind == "horse").collect();
        assert_eq!(horses.len(), 10);
        assert!(game.parkour.in_bounds(-299, 73, 1086));
        assert_eq!(game.parkour.get(-296, 73, 1086), game.mcf.block_id("lantern[hanging=true,waterlogged=false]").unwrap());
        assert!(horses.iter().filter(|e| e.pos.2 < 1040.0).count() >= 6);
        assert!(horses.iter().filter(|e| e.pos.2 > 1055.0).count() >= 4);
        assert!(horses.iter().all(|e| e.pos.1 >= 49.0 && e.pos.1 < 54.0));
        let horse = horses.iter().find(|e| (1036.0..1038.0).contains(&e.pos.2)).unwrap();
        let horse_id = horse.id;
        let (x, y, z) = horse.pos;
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x, y, z: z - 1.7 };
        player.queue.push_back(InputRec {
            seq: game.time + 1,
            use_click: true,
            yaw: 0.0,
            pitch: 0.0,
            ..Default::default()
        });
        game.update();
        assert_eq!(game.players[&id].horse, Some(horse_id));
        let start = game.players[&id].pos;
        for _ in 0..6 {
            game.players.get_mut(&id).unwrap().queue.push_back(InputRec {
                seq: game.time + 1,
                fwd: 1.0,
                yaw: std::f64::consts::PI,
                ..Default::default()
            });
            game.update();
        }
        assert!(game.players[&id].pos.z < start.z - 0.5);
        let y = game.players[&id].pos.y;
        game.players.get_mut(&id).unwrap().queue.push_back(InputRec {
            seq: game.time + 1,
            jump: true,
            ..Default::default()
        });
        game.update();
        assert!(game.players[&id].pos.y > y + 0.5);
        for _ in 0..30 { game.update(); }
        game.players.get_mut(&id).unwrap().queue.push_back(InputRec {
            seq: game.time + 1,
            sneak: true,
            ..Default::default()
        });
        game.update();
        assert_eq!(game.players[&id].horse, None);
    }

    #[test]
    fn level_forty_two_stone_plate_opens_both_iron_door_halves() {
        let mut game = Game::new();
        let id = game.add_player("DoorRunner".into());
        game.command(id, "/parkour");
        game.parkour_env(|mcf, env| {
            let player = env.players.get_mut(&id).unwrap();
            player.pos = Vec3 { x: -112.5, y: 38.0, z: 935.15 };
            mcf.step_triggers(env);
            let door_state = |mcf: &Mcf, half, open| {
                mcf.block_id(&format!("iron_door[facing=east,half={half},hinge=right,open={open},powered=false]")).unwrap()
            };
            for _ in 0..25 {
                mcf.tick += 1;
                mcf.step_triggers(env);
                for (y, half) in [(38, "lower"), (39, "upper")] {
                    assert_eq!(env.world.get(-114, y, 935), door_state(mcf, half, true));
                }
            }
            let player = env.players.get_mut(&id).unwrap();
            // The iron panel used to collide with the player's side when the
            // player was slightly off-center even after the door opened.
            player.pos = Vec3 { x: -113.5, y: 38.0, z: 935.65 };
            let movement = move_entity(env.world, &mut player.pos, false, true, -1.8, 0.0, 0.0, false);
            assert!(!movement.h_collide, "open doorway must allow off-center crossing");
            let movement = move_entity(env.world, &mut player.pos, false, true, 1.8, 0.0, 0.0, false);
            assert!(!movement.h_collide, "doorway must also allow the opposite direction");
            player.pos.x = -121.5;
            for _ in 0..41 {
                mcf.tick += 1;
                mcf.step_triggers(env);
            }
            for (y, half) in [(38, "lower"), (39, "upper")] {
                assert_eq!(env.world.get(-114, y, 935), door_state(mcf, half, false));
            }
        });
    }

    #[test]
    fn level_twenty_two_plate_opens_the_door_and_retracts_the_floor() {
        let mut game = Game::new();
        let id = game.add_player("HiddenRoomRunner".into());
        game.command(id, "/parkour");
        let (cover, closed) = game.parkour_env(|mcf, env| {
            let cover = env.world.get(-116, 51, 906);
            let closed = [52, 53].map(|y| env.world.get(-113, y, 906));
            assert_eq!(Some(cover), mcf.block_id("spruce_planks"));
            env.players.get_mut(&id).unwrap().pos = Vec3 { x: -113.5, y: 52.0, z: 906.5 };
            mcf.step_triggers(env);
            for (y, original) in [52, 53].into_iter().zip(closed) {
                assert_ne!(env.world.get(-113, y, 906), original);
            }
            assert_eq!(env.world.get(-116, 51, 906), cover);
            for _ in 0..18 {
                mcf.tick += 1;
                mcf.step_triggers(env);
            }
            assert_eq!(env.world.get(-116, 51, 906), 0);
            assert_eq!(env.world.get(-117, 51, 906), cover);
            assert_eq!(Some(env.world.get(-118, 51, 906)), mcf.block_id("sticky_piston[extended=false,facing=east]"));
            (cover, closed)
        });

        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -115.5, y: 52.0, z: 906.5 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        std::mem::swap(&mut game.world, &mut game.parkour);
        for _ in 0..12 { game.mv(id); }
        std::mem::swap(&mut game.world, &mut game.parkour);
        assert!(game.players[&id].pos.y < 51.0, "player can drop into the room below");

        game.parkour_env(|mcf, env| {
            for _ in 0..40 {
                mcf.tick += 1;
                mcf.step_triggers(env);
            }
            for (y, original) in [52, 53].into_iter().zip(closed) {
                assert_eq!(env.world.get(-113, y, 906), original);
            }
            assert_eq!(env.world.get(-116, 51, 906), cover);
            assert_eq!(Some(env.world.get(-117, 51, 906)), mcf.block_id("piston_head[facing=east,short=false,type=sticky]"));
            assert_eq!(Some(env.world.get(-118, 51, 906)), mcf.block_id("sticky_piston[extended=true,facing=east]"));
        });
    }

    #[test]
    fn level_twenty_one_button_dispenses_a_ridable_cart_on_the_original_rails() {
        let mut game = Game::new();
        let id = game.add_player("CartRunner".into());
        game.command(id, "/parkour");
        for _ in 0..20 {
            game.update();
        }
        let tags = game.mcf.ptags.entry(id).or_default();
        tags.remove("spawn");
        tags.insert("ingame".into());
        game.mcf.set_score("level", "CartRunner", 21);
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -135.4, y: 55.0, z: 903.4 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        player.on_ground = true;
        player.queue.push_back(InputRec {
            seq: game.time + 1,
            use_click: true,
            target: Some(BlockTarget { x: -136, y: 56, z: 904, nx: 0, ny: 0, nz: -1 }),
            ..Default::default()
        });
        game.update();
        let cart = game.mcf.ents.iter().find(|e| e.kind == "minecart").expect("button dispenses a cart");
        let cart_id = cart.id;
        let launch_pos = cart.pos;
        // Allow time for the cart to appear and for the player to aim at it.
        for _ in 0..80 {
            game.update();
            game.events.clear();
        }
        let cart = game.mcf.ents.iter().find(|e| e.id == cart_id).expect("cart waits for the rider");
        assert_eq!(cart.pos, launch_pos);
        let player = game.players.get_mut(&id).unwrap();
        let eye = player.eye();
        let (dx, dy, dz) = (cart.pos.0 - eye.x, cart.pos.1 + 0.3 - eye.y, cart.pos.2 - eye.z);
        player.queue.push_back(InputRec {
            seq: game.time + 1,
            use_click: true,
            yaw: (-dx).atan2(dz),
            pitch: -dy.atan2(dx.hypot(dz)),
            ..Default::default()
        });
        game.update();
        assert_eq!(game.players[&id].minecart, Some(cart_id));
        let mut reached_bend = false;
        let mut reached_ramp = false;
        for _ in 0..160 {
            game.update();
            let player = &game.players[&id];
            if player.minecart.is_none() {
                break;
            }
            reached_bend |= player.pos.x > -128.0 && player.pos.z < 904.0;
            reached_ramp |= player.pos.y > 57.0 && player.pos.z < 902.0;
            game.events.clear();
        }
        let player = &game.players[&id];
        assert!(reached_bend && reached_ramp);
        assert!(player.minecart.is_none());
        assert_eq!((player.pos.x, player.pos.y, player.pos.z), (-137.5, 59.0, 907.5));
        assert!(game.mcf.ents.iter().all(|e| e.id != cart_id));
    }

    #[test]
    fn level_ninety_nine_lower_dispenser_carries_player_to_house() {
        let mut game = Game::new();
        let id = game.add_player("LowerCartRunner".into());
        game.command(id, "/parkour");
        for _ in 0..20 { game.update(); }
        game.players.get_mut(&id).unwrap().admin = true;
        assert_eq!(game.teleport_to_parkour_level(id, "99"), Ok(99));
        assert_eq!(game.mcf.spawn_of(id), Some((-99.5, 58.0, 1037.5, 50.0, 0.0)));
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -109.5, y: 71.0, z: 1048.5 };
        player.queue.push_back(InputRec {
            seq: game.time + 1,
            use_click: true,
            target: Some(BlockTarget { x: -110, y: 72, z: 1047, nx: 0, ny: 0, nz: 0 }),
            ..Default::default()
        });
        game.update();
        let cart = game.mcf.ents.iter().find(|e| e.kind == "minecart" && e.pos.0 == -109.5 && e.pos.2 == 1047.5)
            .expect("lower level 99 dispenser spawns a cart");
        let cart_id = cart.id;
        game.parkour_env(|mcf, env| {
            assert!(mcf.mount_track_cart(env, id,
                Vec3 { x: -109.5, y: 72.3, z: 1047.5 },
                Vec3 { x: 0.0, y: -1.0, z: 0.0 }));
            assert_eq!(env.players[&id].minecart, Some(cart_id));
            for _ in 0..400 {
                mcf.run_tick(env);
                if env.players[&id].minecart.is_none() { break; }
            }
            let player = &env.players[&id];
            assert_eq!(player.minecart, None);
            assert_eq!((player.pos.x, player.pos.y, player.pos.z), (-109.5, 78.0, 1047.5));
        });
    }

    #[test]
    fn level_ninety_nine_button_dispenses_cart_before_timed_rails_appear() {
        let mut game = Game::new();
        let id = game.add_player("FinalCartRunner".into());
        game.command(id, "/parkour");
        for _ in 0..20 { game.update(); }
        let tags = game.mcf.ptags.entry(id).or_default();
        tags.remove("spawn");
        tags.insert("ingame".into());
        game.mcf.set_score("level", "FinalCartRunner", 99);
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -107.5, y: 119.0, z: 1044.5 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        player.queue.push_back(InputRec {
            seq: game.time + 1,
            use_click: true,
            target: Some(BlockTarget { x: -108, y: 120, z: 1044, nx: 0, ny: 0, nz: 0 }),
            ..Default::default()
        });
        game.update();
        game.parkour_env(|mcf, env| {
            let cart = mcf.ents.iter().find(|e| e.kind == "minecart" && e.pos.0 == -107.5 && e.pos.2 == 1044.5)
                .expect("dispenser creates the cart even before the temporary track exists").id;
            // A player can wait until the original timer expires before boarding.
            for _ in 0..100 { mcf.run_tick(env); }
            assert!(mcf.mount_track_cart(env, id,
                Vec3 { x: -107.5, y: 120.3, z: 1044.5 },
                Vec3 { x: 0.0, y: -1.0, z: 0.0 }));
            assert_eq!(env.players[&id].minecart, Some(cart));
            for _ in 0..150 {
                mcf.run_tick(env);
                if env.players[&id].minecart.is_none() { break; }
            }
            let player = &env.players[&id];
            assert_eq!(player.minecart, None);
            assert_eq!((player.pos.x, player.pos.y, player.pos.z), (-109.5, 126.0, 1043.5));
        });
    }

    #[test]
    fn parkour_post_portal_plate_opens_the_passage_and_ceiling_is_solid() {
        let mut game = Game::new();
        let barrier = game.mcf.block_id("barrier").unwrap();
        assert_eq!(game.parkour.shapes[barrier as usize], vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]);
        assert_eq!(game.parkour.get(33, 58, 916), 0);
        assert_eq!(game.parkour.get(30, 60, 922), game.mcf.block_id("stone_bricks").unwrap());

        let id = game.add_player("PortalRunner".into());
        game.players.get_mut(&id).unwrap().parkour = true;
        game.players.get_mut(&id).unwrap().pos = Vec3 { x: -9.5, y: 42.0, z: 927.5 };
        game.parkour_env(|mcf, env| {
            let stone = mcf.block_id("stone").unwrap();
            mcf.step_triggers(env);
            for y in [42, 43] {
                assert_eq!(env.world.get(-9, y, 927), 0);
                assert_eq!(env.world.get(-9, y, 928), stone);
            }
            env.players.get_mut(&id).unwrap().pos.x = -12.5;
            for _ in 0..21 { mcf.run_tick(env); }
            for y in [42, 43] {
                assert_eq!(env.world.get(-9, y, 927), stone);
            }
        });
    }

    #[test]
    fn parkour_execute_wraps_large_command_results() {
        let mut game = Game::new();
        for name in ["First", "Second"] {
            let id = game.add_player(name.into());
            game.players.get_mut(&id).unwrap().parkour = true;
            game.mcf.set_score("large", name, i32::MAX);
        }
        game.parkour_env(|mcf, env| {
            mcf.run_tick(env);
            let ctx = crate::mcf::Ctx::at((0.0, 0.0, 0.0));
            assert_eq!(mcf.line(env, "execute as @a run scoreboard players get @s large", &ctx), -2);
        });
    }

    #[test]
    fn tplvl_requires_parkour_admin_and_uses_map_checkpoint() {
        let mut game = Game::new();
        let id = game.add_player("LevelAdmin".into());
        assert!(game.teleport_to_parkour_level(id, "29").is_err());
        game.players.get_mut(&id).unwrap().admin = true;
        assert!(game.teleport_to_parkour_level(id, "29").is_err());
        game.command(id, "/parkour");
        assert!(game.teleport_to_parkour_level(id, "999").is_err());
        assert_eq!(game.teleport_to_parkour_level(id, "29"), Ok(29));
        assert_eq!(game.mcf.spawn_of(id), Some((31.5, 57.0, 890.5, 330.0, 0.0)));
        assert_eq!(game.mcf.score("level", "LevelAdmin"), Some(29));
        let pos = game.players[&id].pos;
        assert_eq!((pos.x, pos.y, pos.z), (31.5, 57.0, 890.5));
        for level in [99, 100] {
            assert_eq!(game.teleport_to_parkour_level(id, &level.to_string()), Ok(level));
            assert_eq!(game.mcf.spawn_of(id), Some((-99.5, 58.0, 1037.5, 50.0, 0.0)));
        }
    }

    #[test]
    fn level_twenty_nine_dispenses_cart_and_raises_timed_platform() {
        let mut game = Game::new();
        let id = game.add_player("Level29Runner".into());
        game.command(id, "/parkour");
        for _ in 0..20 { game.update(); }
        let cobble = game.parkour.get(45, 40, 893);
        assert_ne!(cobble, 0);
        game.parkour_env(|mcf, env| {
            mcf.interact(env, id, 47, 58, 907);
            mcf.interact(env, id, 38, 35, 897);
        });
        assert!(game.mcf.ents.iter().any(|e| e.kind == "minecart" && e.pos.0 == 47.5 && e.pos.2 == 907.5));
        for _ in 0..12 { game.update(); }
        for (x, z) in [(45, 893), (46, 893), (45, 894), (46, 894)] {
            assert_eq!(game.parkour.get(x, 41, z), cobble);
        }
        for _ in 0..180 { game.update(); }
        for (x, z) in [(45, 893), (46, 893), (45, 894), (46, 894)] {
            assert_eq!(game.parkour.get(x, 41, z), 0);
            assert_eq!(game.parkour.get(x, 40, z), cobble);
        }
    }

    #[test]
    fn level_nineteen_lever_moves_the_original_fence_gate_in_three_stages() {
        let mut game = Game::new();
        let id = game.add_player("GateRunner".into());
        game.command(id, "/parkour");
        for _ in 0..20 {
            game.update();
        }
        let tags = game.mcf.ptags.entry(id).or_default();
        tags.remove("spawn");
        tags.insert("ingame".into());
        game.mcf.set_score("level", "GateRunner", 19);
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -111.5, y: 57.0, z: 869.5 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        let console = game.mcf.ents.iter()
            .find(|entity| entity.kind == "marker" && entity.name.as_deref() == Some("console"))
            .unwrap().uuid.clone();
        assert_eq!(game.mcf.score("lvl19_timer", &console), None);

        let toggle = |game: &mut Game| {
            let seq = game.time + 1;
            game.players.get_mut(&id).unwrap().queue.push_back(InputRec {
                seq,
                use_click: true,
                target: Some(BlockTarget { x: -112, y: 57, z: 869, nx: 0, ny: 1, nz: 0 }),
                ..Default::default()
            });
            game.update();
        };
        let closed = game.parkour.get(-115, 55, 879);
        let lever_off = game.parkour.get(-112, 57, 869);
        let lever_on = game.mcf.block_id("lever[face=floor,facing=south,powered=true]").unwrap();
        assert_ne!(lever_on, lever_off);

        toggle(&mut game);
        assert_eq!(game.parkour.get(-112, 57, 869), lever_on);
        assert_eq!(game.mcf.score("lvl19_timer", &console), Some(1));
        for tick in 2..=80 {
            game.update();
            if [19, 20, 39, 40, 59, 60, 80].contains(&tick) {
                for (row, opens_at) in [(55, 20), (56, 40), (57, 60)] {
                    let expected = if tick < opens_at { closed } else { 0 };
                    assert_eq!(game.parkour.get(-115, row, 879), expected, "opening tick {tick}, row {row}");
                }
            }
        }

        toggle(&mut game);
        assert_eq!(game.parkour.get(-112, 57, 869), lever_off);
        assert_eq!(game.mcf.score("lvl19_timer", &console), Some(79));
        for tick in (0..79).rev() {
            game.update();
            if [61, 60, 41, 40, 21, 20, 0].contains(&tick) {
                for (row, closes_at) in [(55, 20), (56, 40), (57, 60)] {
                    let expected = if tick <= closes_at { closed } else { 0 };
                    let width = if row == 57 { 879..=879 } else { 878..=880 };
                    for z in width {
                        assert_eq!(game.parkour.get(-115, row, z), expected, "closing tick {tick}, row {row}, z {z}");
                    }
                }
            }
        }
    }

    #[test]
    fn level_fifteen_scaffolding_allows_entering_climbing_and_descending() {
        let mut game = Game::new();
        let id = game.add_player("ScaffoldRunner".into());
        game.command(id, "/parkour");
        // Let the datapack finish its first-join teleport before placing the runner.
        for _ in 0..20 {
            game.update();
        }
        let tags = game.mcf.ptags.entry(id).or_default();
        tags.remove("spawn");
        tags.insert("ingame".into());
        game.mcf.set_score("level", "ScaffoldRunner", 15);
        let step = |game: &mut Game, jump, sneak| {
            let seq = game.time + 1;
            game.players.get_mut(&id).unwrap().queue.push_back(InputRec {
                seq, jump, sneak, ..Default::default()
            });
            game.update();
            game.events.clear();
        };

        let mut pos = Vec3 { x: -17.7, y: 25.2, z: 875.5 };
        let movement = move_entity(&game.parkour, &mut pos, false, false, 1.2, 0.0, 0.0, false);
        assert!(!movement.h_collide);
        assert!((pos.x - (-16.5)).abs() < 1e-6);
        let p = game.players.get_mut(&id).unwrap();
        p.pos = Vec3 { y: 25.0, ..pos };
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        p.on_ground = true;

        for _ in 0..30 {
            step(&mut game, true, false);
        }
        assert!(game.players[&id].pos.y >= 29.0);
        for _ in 0..15 {
            step(&mut game, false, false);
        }
        let p = &game.players[&id];
        assert!((p.pos.y - 29.0).abs() < 1e-6 && p.on_ground, "top height {}, vertical velocity {}, grounded {}", p.pos.y, p.vel.y, p.on_ground);

        for _ in 0..40 {
            step(&mut game, false, true);
        }
        let p = &game.players[&id];
        assert!((p.pos.y - 25.0).abs() < 1e-6 && p.on_ground);
        assert_eq!(p.health, 20.0);
    }

    #[test]
    fn level_fifteen_pressure_plate_starts_the_moving_snake() {
        let mut game = Game::new();
        let id = game.add_player("SnakeRunner".into());
        game.command(id, "/parkour");
        let p = game.players.get_mut(&id).unwrap();
        p.pos = Vec3 { x: -20.5, y: 56.0625, z: 872.5 };
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

        for _ in 0..5 {
            game.update();
        }
        let red = game.mcf.block_id("red_concrete").unwrap();
        assert_eq!(game.parkour.get(-22, 53, 872), red);
        assert!(game.parkour.is_solid(-22, 53, 872));
        game.events.clear();
        let snapshot = crate::serialize::serialize_snapshot(&game, true);
        assert!(snapshot["parkourBlocks"].as_array().unwrap().contains(&serde_json::json!([-22, 53, 872, red])));

        game.players.get_mut(&id).unwrap().pos.x = -19.5;
        for _ in 0..4 {
            game.update();
        }
        assert_eq!(game.parkour.get(-23, 53, 872), red);

        let path: HashSet<_> = game.mcf.ents.iter()
            .filter(|entity| entity.name.as_deref() == Some("snake_15"))
            .map(|entity| (entity.pos.0 as i32, entity.pos.1 as i32, entity.pos.2 as i32))
            .collect();
        let mut lit = HashSet::from([(-22, 53, 872), (-23, 53, 872)]);
        for _ in 0..300 {
            game.update();
            lit.extend(path.iter().copied().filter(|&(x, y, z)| game.parkour.get(x, y, z) == red));
            game.events.clear();
        }
        assert_eq!(path.len(), 48);
        assert_eq!(lit, path);
        assert!(path.iter().all(|&(x, y, z)| game.parkour.get(x, y, z) == 0));
        assert!(path.iter().all(|pos| !game.mcf.diff.contains_key(pos)));
    }

    #[test]
    fn level_fifteen_yellow_plate_opens_a_passable_exit_and_rearms() {
        let mut game = Game::new();
        let id = game.add_player("DoorRunner".into());
        game.command(id, "/parkour");
        let plate_pos = Vec3 { x: -31.5, y: 6.0, z: 873.5 };
        let p = game.players.get_mut(&id).unwrap();
        p.pos = plate_pos;
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        p.on_ground = true;
        let closed = [-32, -31].map(|x| game.parkour.get(x, 3, 884));
        let crosses_door = |world: &World, x: i32| {
            let mut pos = Vec3 { x: x as f64 + 0.5, y: 3.0, z: 883.5 };
            move_entity(world, &mut pos, false, true, 0.0, 0.0, 2.0, false);
            pos.z > 885.0
        };
        assert!([-32, -31].into_iter().all(|x| !crosses_door(&game.parkour, x)));

        for _ in 0..5 {
            game.update();
        }
        for (i, x) in [-32, -31].into_iter().enumerate() {
            assert_ne!(game.parkour.get(x, 3, 884), closed[i]);
            assert!(game.mcf.diff.contains_key(&(x, 4, 884)));
            assert!(crosses_door(&game.parkour, x));
        }
        game.players.get_mut(&id).unwrap().pos.x = -30.5;
        for _ in 0..20 {
            game.update();
        }
        assert!([-32, -31].into_iter().all(|x| crosses_door(&game.parkour, x)));
        for _ in 0..45 {
            game.update();
        }
        assert_eq!([-32, -31].map(|x| game.parkour.get(x, 3, 884)), closed);
        assert!([-32, -31].into_iter().all(|x| !crosses_door(&game.parkour, x)));

        let p = game.players.get_mut(&id).unwrap();
        p.pos = plate_pos;
        p.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        for _ in 0..5 {
            game.update();
        }
        assert!([-32, -31].into_iter().all(|x| crosses_door(&game.parkour, x)));
    }

    #[test]
    fn level_five_stone_button_moves_the_original_gold_footholds_in_sequence() {
        let mut game = Game::new();
        game.parkour_env(|mcf, env| {
            let ctx = crate::mcf::Ctx::at((-52.0, 45.0, 858.0));
            let gold = mcf.block_id("gold_block").unwrap();
            mcf.load(env);
            mcf.interact(env, 1, -52, 45, 858);
            // The original tick function reads the button before its release is processed.
            for tick in 0..=71 {
                mcf.tick = tick;
                mcf.line(env, "function main:levels/level5/tick", &ctx);
                mcf.step_triggers(env);
                for (y, z, delay) in [(43, 854, 18), (42, 849, 34), (43, 846, 50)] {
                    let extended = (delay..delay + 21).contains(&tick);
                    for (rest, pushed) in [(-55, -54), (-49, -50)] {
                        assert_eq!(env.world.get(pushed, y, z), if extended { gold } else { 0 }, "tick {tick}, foothold {pushed} {y} {z}");
                        assert_eq!(env.world.get(rest, y, z) == gold, !extended);
                    }
                }
            }
        });
    }

    #[test]
    fn level_five_lava_returns_the_player_to_the_original_checkpoint() {
        let mut game = Game::new();
        let id = game.add_player("Runner".into());
        game.command(id, "/parkour");
        for _ in 0..20 {
            game.update();
        }
        game.mcf.set_score("level", "Runner", 5);
        game.parkour_env(|mcf, env| {
            let ctx = crate::mcf::Ctx::at((0.0, 0.0, 0.0));
            mcf.line(env, "tag Runner remove spawn", &ctx);
            mcf.line(env, "tag Runner add ingame", &ctx);
            mcf.line(env, "function main:set_spawnpoint", &ctx);
        });
        let checkpoint = game.mcf.spawn_of(id).unwrap();
        assert_eq!((checkpoint.0, checkpoint.1, checkpoint.2), (-52.5, 52.0, 856.5));
        let player = game.players.get_mut(&id).unwrap();
        player.pos = Vec3 { x: -36.5, y: 44.5, z: 858.5 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        game.update();
        assert_eq!(game.players[&id].health, 16.0);
        let snapshot = crate::serialize::serialize_snapshot(&game, true);
        assert_eq!(snapshot["players"][0]["sim"]["burning"], true);
        for _ in 0..100 {
            game.update();
            let player = &game.players[&id];
            if (player.pos.x, player.pos.y, player.pos.z) == (checkpoint.0, checkpoint.1, checkpoint.2) {
                assert_eq!(player.health, 20.0);
                assert_eq!(player.fire, 0);
                let snapshot = crate::serialize::serialize_snapshot(&game, true);
                assert_eq!(snapshot["players"][0]["sim"]["burning"], false);
                return;
            }
        }
        let player = &game.players[&id];
        panic!("lava recovery ended at ({}, {}, {}) with {} health, level {:?}, checkpoint {:?}",
            player.pos.x, player.pos.y, player.pos.z, player.health, game.mcf.score("level", "Runner"), game.mcf.spawn_of(id));
    }

    #[test]
    fn level_eleven_button_lifts_and_retracts_the_birch_step() {
        let mut game = Game::new();
        let id = game.add_player("Runner".into());
        game.command(id, "/parkour");
        game.players.get_mut(&id).unwrap().pos = Vec3 { x: 57.5, y: 41.0, z: 877.5 };
        game.parkour_env(|mcf, env| {
            let birch = env.world.get(57, 40, 877);
            assert_eq!(Some(birch), mcf.block_id("stripped_birch_wood"));
            mcf.interact(env, id, 60, 41, 884);
            for tick in 1..=55 {
                mcf.tick = tick;
                mcf.step_triggers(env);
                let raised = (25..55).contains(&tick);
                assert_eq!(env.world.get(57, 41, 877), if raised { birch } else { 0 }, "tick {tick}");
                assert_eq!(env.world.get(57, 40, 877) == birch, !raised);
            }
            assert_eq!(env.players[&id].pos.y, 42.0);
        });
    }

    #[test]
    fn parkour_datapack_runs_and_commands_work() {
        let mut game = Game::new();
        let a = game.add_player("A".into());
        game.command(a, "/parkour");
        let start = std::time::Instant::now();
        for _ in 0..200 {
            game.update();
        }
        println!("200 ticks {:?} funcs {} ents {} events {}", start.elapsed(), game.mcf.funcs.len(), game.mcf.ents.len(), game.events.len());
        game.parkour_env(|mcf, env| {
            let ctx = crate::mcf::Ctx::at((0.0, 0.0, 0.0));
            mcf.line(env, "scoreboard players set #t temp 5", &ctx);
            mcf.line(env, "execute if score #t temp matches 5 as @a at @s run tag @s add ok", &ctx);
            mcf.line(env, "execute as @a[tag=ok] run scoreboard players add #t temp 1", &ctx);
        });
        assert_eq!(game.mcf.score("temp", "#t"), Some(6));
        let p = game.players.get(&a).unwrap();
        println!("pos {:.1} {:.1} {:.1} effects {:?}", p.pos.x, p.pos.y, p.pos.z, p.effects);
    }

    #[test]
    fn parkour_command_moves_player_to_parkour_world_and_they_land() {
        let mut game = Game::new();
        let a = game.add_player("A".into());
        let b = game.add_player("B".into());
        game.command(a, "/parkour");
        let p = game.players.get(&a).unwrap();
        assert!(p.parkour);
        assert!((p.pos.z - 766.5).abs() < 0.01);
        for _ in 0..60 {
            game.update();
        }
        let p = game.players.get(&a).unwrap();
        assert!(p.on_ground, "y={}", p.pos.y);
        assert!(p.pos.y > 100.0);
        assert!(!game.players.get(&b).unwrap().parkour);
        assert!(game.world.is_solid(0, game.spawn.y as i32 - 1, 0));
        game.command(a, "/hub");
        assert!(!game.players.get(&a).unwrap().parkour);
    }

    #[test]
    fn leaving_with_projectiles_in_flight_keeps_the_arena_ticking() {
        let mut game = Game::new();
        let shooter = game.add_player("Shooter".into());
        let remaining = game.add_player("Remaining".into());
        game.throw_pearl(shooter);
        game.players.get_mut(&shooter).unwrap().bow_ticks = 20;
        game.shoot(shooter);
        assert_eq!(game.arrows.len(), 1);
        assert_eq!(game.pearls.len(), 1);
        game.remove_player(shooter);
        assert!(game.pearls.is_empty() && game.arrows.is_empty());
        game.update();
        assert_eq!(game.time, 1);
        assert!(game.players.contains_key(&remaining));
    }

    #[test]
    fn arena_event_starts_once_at_minute_five_expires_at_seven_and_resets_on_rotation() {
        let mut game = Game::new();
        let start = game.arena_event_start;
        ArenaEvent::update(&mut game.arena_event, start - Duration::from_secs(1), start);
        assert!(game.arena_event.is_none());
        ArenaEvent::update(&mut game.arena_event, start, start);
        let event = game.arena_event.unwrap();
        assert_eq!(crate::serialize::serialize_snapshot(&game, false)["arenaEvent"]["title"], event.title());
        assert!(crate::serialize::serialize_snapshot(&game, true)["arenaEvent"].is_null());
        ArenaEvent::update(&mut game.arena_event, start + Duration::from_secs(119), start);
        assert_eq!(game.arena_event, Some(event));
        ArenaEvent::update(&mut game.arena_event, start + Duration::from_secs(120), start);
        assert!(game.arena_event.is_none());

        game.arena_event = Some(event);
        game.change_map();
        assert!(game.arena_event.is_none());
        assert_eq!(game.next_rotation - game.arena_event_start, Duration::from_secs(300));
    }

    #[test]
    fn arrow_ding_requires_a_direct_hit_and_splash_uses_the_impact_area() {
        let mut game = Game::new();
        game.world = World::new();
        let shooter = game.add_player("Shooter".into());
        let target = game.add_player("Target".into());
        let outside = game.add_player("Outside".into());
        game.players.get_mut(&shooter).unwrap().pos = Vec3 { x: 20.0, y: 30.0, z: 0.5 };
        game.players.get_mut(&target).unwrap().pos = Vec3 { x: 22.5, y: 30.0, z: 0.5 };
        game.players.get_mut(&outside).unwrap().pos = Vec3 { x: 27.6, y: 30.0, z: 0.5 };
        let arrow = || {
            let pos = Vec3 { x: 20.6, y: 31.5, z: 0.5 };
            Projectile { id: 1, pos, prev: pos, vel: Vec3 { x: 5.0, y: 0.0, z: 0.0 },
                owner: shooter, age: 0, stuck: false, stuck_ticks: 0 }
        };
        game.arrows.push(arrow());
        game.update_arrows();
        assert!(game.events.iter().any(|event| event.kind == "arrow_hit_player" && event.id == Some(shooter)));

        game.events.clear();
        game.world.set(24, 31, 0, id_of("stone").into());
        let player = game.players.get_mut(&target).unwrap();
        player.pos = Vec3 { x: 26.8, y: 30.0, z: 1.5 };
        player.vel = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        player.hurt_time = 0;
        player.last_attacker = None;
        game.arena_event = Some(ArenaEvent::SplashArrows);
        game.arrows.push(arrow());
        game.update_arrows();
        assert_eq!(game.players[&target].last_attacker, Some(shooter));
        assert!(game.players[&target].vel.x > 0.0 && game.players[&target].vel.z > 0.0);
        assert!(game.players[&target].vel.x.hypot(game.players[&target].vel.z) > 0.6);
        assert!(game.players[&outside].last_attacker.is_none());
        assert!(game.events.iter().any(|event| event.kind == "arrow_splash"));
        assert!(!game.events.iter().any(|event| event.kind == "arrow_hit_player"));
    }

    #[test]
    fn automatic_rotation_cancels_pearls_and_moves_every_player_to_the_new_surface() {
        let mut game = Game::new();
        let first = game.add_player("First".into());
        let second = game.add_player("Second".into());
        game.throw_pearl(first);
        assert_eq!(game.pearls.len(), 1);
        game.players.get_mut(&second).unwrap().alive = false;
        game.next_rotation = std::time::Instant::now();
        game.update();

        assert_eq!(game.map_revision, 1);
        assert!(game.pearls.is_empty());
        assert!(game.next_rotation.elapsed().is_zero());
        assert!((29..=630).contains(&game.next_rotation.duration_since(std::time::Instant::now()).as_secs()));
        for player in game.players.values() {
            assert!(player.alive);
            assert_eq!(player.pos.x, game.spawn.x);
            assert_eq!(player.pos.z, game.spawn.z);
            assert!(game.world.is_solid(0, player.pos.y.floor() as i32 - 1, 0));
            assert!(!game.world.is_solid(0, player.pos.y.floor() as i32, 0));
        }
        game.change_map();
        assert_eq!(game.map_revision, 2);
    }
}
