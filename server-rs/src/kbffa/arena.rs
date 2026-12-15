use super::*;

pub(super) const ROTATION_SECS: f64 = 600.0;

fn clock_secs() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn rotation_remaining(clock: f64) -> Duration {
    Duration::from_secs_f64(ROTATION_SECS - clock % ROTATION_SECS)
}

pub(super) struct MapVote {
    id: u64,
    eligible: HashSet<u64>,
    ballots: HashMap<u64, bool>,
    deadline: Instant,
}

fn required_map_votes(players: usize) -> usize {
    (players * 3).div_ceil(5)
}

impl Game {
    pub fn align_to_clock(&mut self) {
        let clock = clock_secs();
        self.map_revision = ((clock / ROTATION_SECS) as u64).saturating_sub(1);
        self.change_map();
        self.next_rotation = Instant::now() + rotation_remaining(clock);
        self.arena_event_start = self.next_rotation - arena_event::START_DELAY;
    }

    pub(crate) fn change_map(&mut self) {
        self.map_vote = None;
        self.arena_event = None;
        self.clear_bot_banter();
        self.map_revision += 1;
        self.attack_history.clear();
        let (name, spawn) = build_map(&mut self.world, self.map_revision as usize);
        self.spawn_platform = Self::find_spawn_platform(&self.world, &spawn);
        self.apply_arena_edits();
        self.spawn = spawn;
        let now = Instant::now();
        self.next_rotation = now + Duration::from_secs(600);
        self.arena_event_start = now + arena_event::START_DELAY;
        self.placed.clear();
        self.arrows.clear();
        self.pearls.clear();
        self.plates.clear();
        let mut players = std::mem::take(&mut self.players);
        for player in players.values_mut() {
            if let Some((false, _)) = player.spectator_origin {
                player.spectator_origin = Some((false, self.spawn));
            }
            if player.parkour {
                continue;
            }
            self.respawn(player);
            player.pos.x = self.spawn.x;
            player.pos.z = self.spawn.z;
            player.prev = player.pos;
            player.plate = None;
            player.queue.clear();
            player.act = Actions::default();
            player.input = Input::default();
            player.pending_target = None;
            player.action_target = None;
        }
        self.players = players;
        self.world_chat(false, format!("Map changed to {name}"));
    }

    fn arena_voter(player: &Player) -> bool {
        !player.parkour && !player.is_bot && !player.hidden()
    }

    pub(super) fn check_map_vote(&mut self) {
        let Some(vote) = &self.map_vote else { return; };
        let reason = if Instant::now() >= vote.deadline {
            "Map vote expired."
        } else if self.players.values().filter(|p| Self::arena_voter(p)).count() != vote.eligible.len()
            || vote.eligible.iter().any(|id| !self.players.get(id).is_some_and(Self::arena_voter))
        {
            "Map vote canceled because the arena roster changed. Use /changemap to start a new one."
        } else {
            return;
        };
        self.map_vote = None;
        self.world_chat(false, reason.into());
    }

    pub(crate) fn map_vote_command(&mut self, id: u64, text: &str) -> Option<Option<&'static str>> {
        let mut words = text.split_whitespace();
        if !words.next()?.eq_ignore_ascii_case("/changemap") { return None; }
        if words.next().is_some() { return Some(Some("Usage: /changemap")); }
        let Some(player) = self.players.get(&id) else { return Some(None); };
        if player.admin && player.creative {
            self.change_map();
            return Some(None);
        }
        if !Self::arena_voter(player) {
            return Some(Some("Map votes are available to visible players in the KBFFA arena."));
        }
        self.check_map_vote();
        if self.map_vote.is_some() {
            return Some(Some("A map vote is already open."));
        }
        let eligible: HashSet<_> = self.players.values().filter(|p| Self::arena_voter(p)).map(|p| p.id).collect();
        if eligible.len() == 1 {
            self.change_map();
            return Some(None);
        }
        let required = required_map_votes(eligible.len());
        let name = &self.players[&id].name;
        self.world_chat(false, format!("Map vote started by {name}. {required} yes votes required in 30 seconds."));
        self.next_vote_id += 1;
        self.map_vote = Some(MapVote {
            id: self.next_vote_id,
            eligible,
            ballots: HashMap::new(),
            deadline: Instant::now() + Duration::from_secs(30),
        });
        Some(None)
    }

    pub(crate) fn open_map_vote(&self) -> Option<u64> {
        self.map_vote.as_ref().map(|vote| vote.id)
    }

    pub(crate) fn cast_map_vote(&mut self, id: u64, vote_id: u64, yes: bool) -> Option<&'static str> {
        self.check_map_vote();
        let Some(vote) = self.map_vote.as_mut().filter(|vote| vote.id == vote_id) else {
            return Some("That map vote has ended.");
        };
        if !vote.eligible.contains(&id) { return Some("You cannot vote in this map vote."); }
        if vote.ballots.contains_key(&id) { return Some("You already voted."); }
        vote.ballots.insert(id, yes);
        let count = vote.ballots.values().filter(|&&yes| yes).count();
        let required = required_map_votes(vote.eligible.len());
        let remaining = vote.eligible.len() - vote.ballots.len();
        if count + remaining < required {
            self.map_vote = None;
            self.world_chat(false, "Map vote failed. At least 60% of the arena must vote yes.".into());
            return None;
        }
        self.world_chat(false, format!("\u{a7}eMap vote: {count}/{required} yes required."));
        if count >= required { self.change_map(); }
        None
    }

    pub(super) fn tick_arena_rotation(&mut self) {
        if std::time::Instant::now() >= self.next_rotation {
            self.change_map();
            let mut remaining = rotation_remaining(clock_secs());
            if remaining < Duration::from_secs(30) {
                remaining += Duration::from_secs(ROTATION_SECS as u64);
            }
            self.next_rotation = Instant::now() + remaining;
        }
    }

    pub(crate) fn load_arena_edits(&mut self, json: &str) -> serde_json::Result<()> {
        let saves: Vec<SavedArenaEdits> = serde_json::from_str(json)?;
        for save in saves {
            let edits = self.arena_edits.entry(save.arena).or_default();
            for block in save.blocks {
                if (block.id == 0 || crate::kbffa::maps::arena_palette().contains(&block.id))
                    && (-self.world.ox..self.world.sx - self.world.ox).contains(&block.x)
                    && (0..self.world.sy).contains(&block.y)
                    && (-self.world.oz..self.world.sz - self.world.oz).contains(&block.z)
                {
                    edits.insert((block.x, block.y, block.z), block.id);
                }
            }
        }
        self.apply_arena_edits();
        Ok(())
    }

    pub(super) fn apply_arena_edits(&mut self) {
        if let Some(edits) = self.arena_edits.get(&crate::kbffa::maps::arena_index(self.map_revision)) {
            for (&(x, y, z), &block) in edits { self.world.set(x, y, z, block); }
        }
    }

    pub(crate) fn arena_edits_json(&self) -> serde_json::Result<String> {
        let mut saves: Vec<_> = self.arena_edits.iter().map(|(&arena, edits)| {
            let mut blocks: Vec<_> = edits.iter().map(|(&(x, y, z), &id)| ArenaBlockEdit { x, y, z, id }).collect();
            blocks.sort_unstable_by_key(|block| (block.x, block.y, block.z));
            SavedArenaEdits { arena, blocks }
        }).collect();
        saves.sort_unstable_by_key(|save| save.arena);
        serde_json::to_string_pretty(&saves)
    }

    pub fn arena_edit_positions(&self) -> impl Iterator<Item = &(i32, i32, i32)> {
        self.arena_edits.get(&crate::kbffa::maps::arena_index(self.map_revision))
            .into_iter().flat_map(|edits| edits.keys())
    }
}
