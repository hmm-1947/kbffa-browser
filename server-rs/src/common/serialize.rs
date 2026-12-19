use serde::Serialize;
use serde_json::{json, Value};

use crate::game::Game;

#[derive(Serialize)]
struct Vec3Out {
    x: f64,
    y: f64,
    z: f64,
}

pub fn serialize_snapshot(game: &Game, parkour: bool) -> Value {
    serialize_snapshot_for(game, parkour, None)
}

pub fn serialize_snapshot_for(game: &Game, parkour: bool, viewer: Option<u64>) -> Value {
    let viewer_player = viewer.and_then(|id| game.players.get(&id));
    let visible = |id| game.players.get(&id).is_none_or(|p| p.visible_to(viewer_player));
    let blocks: Vec<Value> = game
        .placed
        .keys()
        .chain(game.arena_edit_positions().filter(|pos| !game.placed.contains_key(pos)))
        .filter(|_| !parkour)
        .map(|&(x, y, z)| {
            json!({ "x": x, "y": y, "z": z, "id": game.world.get(x, y, z) })
        })
        .collect();

    let plates: Vec<Value> = game
        .plates
        .iter()
        .filter(|pl| !parkour && visible(pl.owner))
        .map(|pl| json!({ "id": format!("plate-{}", pl.id), "x": pl.x, "y": pl.y, "z": pl.z, "owner": pl.owner, "expire": pl.expire }))
        .collect();

    let arrows: Vec<Value> = game
        .arrows
        .iter()
        .filter(|a| !parkour && visible(a.owner))
        .map(|a| {
            json!({
                "id": format!("arrow-{}", a.id),
                "pos": Vec3Out { x: a.pos.x, y: a.pos.y, z: a.pos.z },
                "prev": Vec3Out { x: a.prev.x, y: a.prev.y, z: a.prev.z },
                "vel": Vec3Out { x: a.vel.x, y: a.vel.y, z: a.vel.z },
                "owner": a.owner,
                "stuck": a.stuck
            })
        })
        .collect();

    let pearls: Vec<Value> = game
        .pearls
        .iter()
        .filter(|pr| !parkour && visible(pr.owner))
        .map(|pr| {
            json!({
                "id": format!("pearl-{}", pr.id),
                "pos": Vec3Out { x: pr.pos.x, y: pr.pos.y, z: pr.pos.z },
                "prev": Vec3Out { x: pr.prev.x, y: pr.prev.y, z: pr.prev.z },
                "vel": Vec3Out { x: pr.vel.x, y: pr.vel.y, z: pr.vel.z },
                "owner": pr.owner
            })
        })
        .collect();

    let players: Vec<Value> = game
        .players
        .values()
        .filter(|p| p.parkour == parkour && visible(p.id))
        .map(|p| {
            let display_name = if p.stats.bounty > 0 {
                Some(format!("{} \u{a7}e[Bounty: {}]\u{a7}r", p.display_name(), p.stats.bounty))
            } else {
                p.rank.as_ref().map(|rank| rank.display(&p.name))
            };
            let mut effects = std::borrow::Cow::Borrowed(&p.effects);
            if let Some((kind, amp)) = game.arena_event.filter(|_| !p.parkour).and_then(|event| event.effect()) {
                // Each snapshot refreshes the arena effect for client prediction.
                // Keep any longer-lived player effect in the authoritative state.
                if p.effect(kind).is_none_or(|existing| existing <= amp) {
                    let effects = effects.to_mut();
                    effects.retain(|effect| effect.0 != kind);
                    effects.push((kind.into(), 20, amp));
                }
            }
            let sim = json!({ "ws": p.want_sprint, "jt": p.jump_ticks, "hc": p.h_collide, "eff": effects, "flying": p.flying, "spectator": p.spectator, "burning": p.fire > 0 });
            let mut player = json!({
                "id": p.id,
                "name": p.name,
                "creativeSlots": p.creative.then_some(p.creative_slots),
                "invisible": p.hidden(),
                "displayName": display_name,
                "pos": Vec3Out { x: p.pos.x, y: p.pos.y, z: p.pos.z },
                "prev": Vec3Out { x: p.prev.x, y: p.prev.y, z: p.prev.z },
                "vel": Vec3Out { x: p.vel.x, y: p.vel.y, z: p.vel.z },
                "yaw": p.yaw,
                "pitch": p.pitch,
                "prevYaw": p.prev_yaw,
                "prevPitch": p.prev_pitch,
                "alive": p.alive,
                "sneaking": p.sneaking,
                "swimming": p.swimming,
                "sprinting": p.sprinting,
                "slot": p.slot,
                "heldItem": p.hotbar[p.slot],
                "heldBlock": crate::blocks::BLOCK_DEFS[p.block as usize].name,
                "bowTicks": p.bow_ticks,
                "skinRevision": p.skin_revision,
                "isBot": p.is_bot,
                "minecart": p.minecart,
                "pearls": p.pearls,
                "arrows": p.arrows,
                "kills": p.kills,
                "killStreak": p.kill_streak,
                "deaths": p.deaths,
                "hurtAnim": p.hurt_anim,
                "swingTick": p.swing_tick,
                "onGround": p.on_ground,
                "stats": p.stats,
                "ping": p.ping,
                "parkour": p.parkour,
                "level": game.mcf.score("level", &p.name),
                "health": p.health,
                "inputAck": p.input_ack,
                "movementEpoch": p.movement_epoch,
                "placeAck": p.place_ack,
                "sim": sim
            });
            player["horse"] = json!(p.horse);
            player
        })
        .collect();

    let events: Vec<_> = game
        .events
        .iter()
        .filter(|e| {
            if e.private && e.to != viewer { return false; }
            if [e.id, e.victim, e.killer, e.to].into_iter().flatten().any(|id| !visible(id)) {
                return false;
            }
            e.global || e.world.unwrap_or_else(|| {
                e.kind.starts_with("pk_")
                    || e.id.or(e.victim).or(e.to).and_then(|i| game.players.get(&i)).map(|p| p.parkour).unwrap_or(false)
            }) == parkour
        })
        .collect();

    json!({
        "type": "snapshot",
        "mapRevision": game.map_revision,
        "mapVote": if parkour || viewer_player.is_some_and(|p| p.hidden()) { None } else { game.open_map_vote() },
        "arenaEvent": game.arena_event.filter(|_| !parkour).map(|event| json!({
            "kind": event,
            "title": event.title(),
        })),
        "mapSeconds": game.next_rotation.saturating_duration_since(std::time::Instant::now()).as_secs_f64().ceil() as u64,
        "time": game.time,
        "blocks": blocks,
        "parkourBlocks": parkour.then(|| game.mcf.diff.iter()
            .map(|(&(x, y, z), &id)| (x, y, z, id)).collect::<Vec<_>>()),
        "plates": plates,
        "arrows": arrows,
        "pearls": pearls,
        "players": players,
        "events": events
    })
}
