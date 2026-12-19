use std::collections::VecDeque;

use crate::blocks::id_of;
use crate::config::{PLACE_BLOCK, START_ARROWS, START_PEARLS};
use crate::physics::Vec3;

use super::{
    Actions, AirborneCause, BlockTarget, Input, InputRec, BLOCK_PRICE, DEFAULT_HOTBAR,
    KILL_MSG_CATEGORIES, KILL_MSG_PRICE,
};

#[derive(Clone, serde::Serialize)]
pub struct PlayerStats {
    pub kills: i64,
    pub coins: i64,
    pub bounty: i64,
    #[serde(rename = "unlockedBlocks")]
    pub unlocked_blocks: Vec<u8>,
    #[serde(rename = "unlockedKillMsgs")]
    pub unlocked_kill_msgs: Vec<u8>,
    pub deaths: i64,
    #[serde(rename = "maxKillStreak")]
    pub max_kill_streak: i64,
    #[serde(rename = "deathStreak")]
    pub death_streak: i64,
    #[serde(rename = "pearlsThrown")]
    pub pearls_thrown: i64,
    #[serde(rename = "blocksPlaced")]
    pub blocks_placed: i64,
}

impl Default for PlayerStats {
    fn default() -> Self {
        PlayerStats { kills: 0, coins: 0, bounty: 0, unlocked_blocks: Vec::new(), unlocked_kill_msgs: Vec::new(), deaths: 0, max_kill_streak: 0, death_streak: 0, pearls_thrown: 0, blocks_placed: 0 }
    }
}

pub struct Player {
    pub account_uid: Option<String>,
    pub local_admin: bool,
    pub creative: bool,
    pub spectator: bool,
    pub spectator_speed: u8,
    pub spectator_origin: Option<(bool, Vec3)>,
    pub admin: bool,
    pub verified_email: Option<String>,
    pub flying: bool,
    pub invisible: bool,
    pub creative_slots: [u16; 9],
    pub guest_stats_key: Option<String>,
    pub skin: Option<String>,
    pub skin_revision: u32,
    pub progress_key: String,
    pub progress_writer: Option<tokio::sync::watch::Sender<Option<crate::progress::Saved>>>,
    pub account_stats: Option<tokio::sync::watch::Sender<crate::stats::SavedStats>>,
    pub id: u64,
    pub name: String,
    pub rank: Option<crate::moderation::Rank>,
    pub is_bot: bool,
    pub pos: Vec3,
    pub prev: Vec3,
    pub vel: Vec3,
    pub yaw: f64,
    pub pitch: f64,
    pub prev_yaw: f64,
    pub prev_pitch: f64,
    pub on_ground: bool,
    pub h_collide: bool,
    pub swimming: bool,
    pub sprinting: bool,
    pub want_sprint: bool,
    pub sneaking: bool,
    pub chat_typing: bool,
    pub sneak_truce: bool,
    pub input: Input,
    pub act: Actions,
    pub slot: usize,
    pub hotbar: [&'static str; 9],
    pub block: u8,
    pub kill_msg: u8,
    pub jump_ticks: i32,
    pub fall_distance: f64,
    pub step_distance: f64,
    pub hurt_time: i64,
    pub hurt_anim: i32,
    pub kills: i64,
    pub deaths: i64,
    pub kill_streak: i64,
    pub death_streak: i64,
    pub stats: PlayerStats,
    pub pearls: i32,
    pub arrows: i32,
    pub plate: Option<u64>,
    pub bow_ticks: i32,
    pub use_delay: i32,
    pub swing_tick: i64,
    pub last_attacker: Option<u64>,
    pub last_attack_time: i64,
    pub(super) airborne_cause: Option<(AirborneCause, i64, u32)>,
    pub alive: bool,
    pub respawn_at: i64,
    pub action_target: Option<BlockTarget>,
    pub pending_target: Option<BlockTarget>,
    pub queue: VecDeque<InputRec>,
    pub input_ack: i64,
    pub movement_epoch: u32,
    pub starved: u32,
    pub place_seq: i64,
    pub place_ack: i64,
    pub lag_credit: u32,
    pub ping: f64,
    pub parkour: bool,
    pub minecart: Option<u64>,
    pub horse: Option<u64>,
    pub health: f64,
    pub fire: i32,
    pub regen: i32,
    pub effects: Vec<(String, i32, i32)>,
}

impl Player {
    pub fn new(id: u64, name: String, is_bot: bool) -> Self {
        Player {
            id,
            progress_key: name.to_lowercase(),
            name,
            rank: None,
            account_uid: None,
            local_admin: false,
            creative: false,
            spectator: false,
            spectator_speed: 4,
            spectator_origin: None,
            admin: false,
            verified_email: None,
            flying: false,
            invisible: false,
            creative_slots: [0; 9],
            guest_stats_key: None,
            skin: None,
            skin_revision: 0,
            progress_writer: None,
            account_stats: None,
            is_bot,
            pos: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            prev: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            vel: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
            yaw: 0.0,
            pitch: 0.0,
            prev_yaw: 0.0,
            prev_pitch: 0.0,
            on_ground: false,
            h_collide: false,
            swimming: false,
            sprinting: false,
            want_sprint: false,
            sneaking: false,
            chat_typing: false,
            sneak_truce: false,
            input: Input::default(),
            act: Actions::default(),
            slot: 0,
            hotbar: DEFAULT_HOTBAR,
            block: id_of(PLACE_BLOCK),
            kill_msg: 0,
            jump_ticks: 0,
            fall_distance: 0.0,
            step_distance: 0.0,
            hurt_time: 0,
            hurt_anim: 0,
            health: 20.0,
            fire: 0,
            regen: 0,
            kills: 0,
            deaths: 0,
            kill_streak: 0,
            death_streak: 0,
            stats: PlayerStats::default(),
            pearls: START_PEARLS,
            arrows: START_ARROWS,
            plate: None,
            bow_ticks: -1,
            use_delay: 0,
            swing_tick: -100,
            last_attacker: None,
            last_attack_time: -1000,
            airborne_cause: None,
            alive: true,
            respawn_at: 0,
            action_target: None,
            pending_target: None,
            queue: VecDeque::new(),
            input_ack: 0,
            movement_epoch: 0,
            starved: 0,
            place_seq: 0,
            place_ack: 0,
            lag_credit: 0,
            ping: 0.0,
            parkour: false,
            minecart: None,
            horse: None,
            effects: Vec::new(),
        }
    }

    pub(crate) fn visible_to(&self, viewer: Option<&Self>) -> bool {
        viewer.is_some_and(|p| p.id == self.id)
            || if self.spectator { viewer.is_some_and(|p| p.spectator && p.admin) } else { !self.invisible }
    }

    pub(crate) fn hidden(&self) -> bool { self.invisible || self.spectator }

    pub fn display_name(&self) -> String {
        self.rank.as_ref().map_or_else(|| self.name.clone(), |rank| rank.display(&self.name))
    }

    pub fn eye(&self) -> Vec3 {
        let height = if self.minecart.is_some() || self.horse.is_some() { 1.2 } else if self.swimming { 0.4 } else if self.sneaking { 1.54 } else { 1.62 };
        Vec3 { x: self.pos.x, y: self.pos.y + height, z: self.pos.z }
    }

    pub fn buy_block(&mut self, id: u8) -> bool {
        let owned = id == id_of("sandstone") || self.stats.unlocked_blocks.contains(&id);
        if !owned {
            if self.stats.coins < BLOCK_PRICE { return false; }
            self.stats.coins -= BLOCK_PRICE;
            self.stats.unlocked_blocks.push(id);
        }
        self.block = id;
        true
    }

    pub fn buy_kill_msg(&mut self, category: u8) -> bool {
        if category < 1 || category > KILL_MSG_CATEGORIES { return false; }
        if !self.stats.unlocked_kill_msgs.contains(&category) {
            if self.stats.coins < KILL_MSG_PRICE { return false; }
            self.stats.coins -= KILL_MSG_PRICE;
            self.stats.unlocked_kill_msgs.push(category);
        }
        self.kill_msg = category;
        true
    }

    pub fn effect(&self, name: &str) -> Option<i32> {
        self.effects.iter().find(|e| e.0 == name).map(|e| e.2)
    }

    pub fn look(&self) -> Vec3 {
        Self::look_at(self.yaw, self.pitch)
    }

    pub(super) fn look_at(yaw: f64, pitch: f64) -> Vec3 {
        let cp = pitch.cos();
        Vec3 { x: -yaw.sin() * cp, y: -pitch.sin(), z: yaw.cos() * cp }
    }
}
