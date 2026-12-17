use crate::{now_ms, Server};
use serde_json::json;

const DAY_MS: i64 = 86_400_000;
pub(crate) const MAX_COINS: i64 = 9_007_199_254_740_991;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Rank {
    title: String,
    color: char,
}

impl Rank {
    pub fn display(&self, name: &str) -> String {
        format!("\u{a7}{}({})\u{a7}r {name}", self.color, self.title)
    }

    fn parse(user: &str, title: &[&str], color: &str) -> Result<Self, &'static str> {
        let color = match color.to_ascii_lowercase().as_str() {
            "red" => 'c', "green" => 'a', "blue" => '9', "yellow" => 'e',
            "gold" | "orange" => '6', "aqua" | "cyan" => 'b', "pink" => 'd',
            "purple" => '5', "gray" | "grey" => '7', "white" => 'f',
            _ => return Err("Choose red, green, blue, yellow, gold, aqua, pink, purple, gray, or white."),
        };
        let title = title.join(" ");
        let title = if let Some((prefix, suffix)) = title.strip_prefix('(').and_then(|s| s.split_once(')')) {
            if !suffix.is_empty() && !suffix.eq_ignore_ascii_case(user) {
                return Err("Put only the rank title before the color.");
            }
            prefix
        } else {
            &title
        };
        if title.is_empty() || title.len() > 24
            || !title.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'_' | b'-'))
        {
            return Err("Use a rank title of 1 to 24 letters, numbers, spaces, underscores, or hyphens.");
        }
        Ok(Self { title: title.to_owned(), color })
    }
}

pub fn rainbow(text: &str, bold: bool) -> String {
    const COLORS: [char; 7] = ['c', '6', 'e', 'a', 'b', '9', 'd'];
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if ch == ' ' {
            out.push(ch);
            continue;
        }
        out.push('\u{a7}');
        out.push(COLORS[i % COLORS.len()]);
        if bold {
            out.push('\u{a7}');
            out.push('l');
        }
        out.push(ch);
    }
    out
}

pub fn coin_balance(balance: i64, amount: i64) -> Result<i64, &'static str> {
    balance.checked_add(amount).filter(|balance| *balance <= MAX_COINS)
        .ok_or("The resulting coin balance is too large.")
}

#[derive(Clone, Copy)]
pub enum GameMode { Survival, Creative, Spectator }

pub enum Command<'a> {
    Help,
    Admins,
    GameMode(GameMode),
    Invis,
    Bots(bool),
    Give(&'a str, i64),
    GivePearls(&'a str, i32),
    Bounty(&'a str, i64),
    Kick(&'a str),
    Ban(&'a str, i64),
    Admin(&'a str, bool),
    Pardon(&'a str),
    Teleport(&'a str, Option<&'a str>),
    Rank(&'a str, Rank),
}

impl<'a> Command<'a> {
    pub fn parse(text: &'a str) -> Option<Result<Self, &'static str>> {
        let mut words = text.split_whitespace();
        let command = words.next()?.to_ascii_lowercase();
        let args: Vec<_> = words.collect();
        Some(match (command.as_str(), args.as_slice()) {
            ("/help", []) => Ok(Self::Help),
            ("/help", _) => Err("Usage: /help"),
            ("/admins", []) => Ok(Self::Admins),
            ("/admins", _) => Err("Usage: /admins"),
            ("/gamemode", [mode]) if mode.eq_ignore_ascii_case("creative") => Ok(Self::GameMode(GameMode::Creative)),
            ("/gamemode", [mode]) if mode.eq_ignore_ascii_case("survival") => Ok(Self::GameMode(GameMode::Survival)),
            ("/gamemode", [mode]) if mode.eq_ignore_ascii_case("spectator") => Ok(Self::GameMode(GameMode::Spectator)),
            ("/gamemode", _) => Err("Usage: /gamemode <survival|creative|spectator>"),
            ("/tp", [target]) => Ok(Self::Teleport(target, None)),
            ("/tp", [source, target]) => Ok(Self::Teleport(source, Some(target))),
            ("/tp", _) => Err("Usage: /tp [player to move] <destination player>"),
            ("/pardon", [name]) => Ok(Self::Pardon(name)),
            ("/pardon", _) => Err("Usage: /pardon <user>"),
            ("/invis", []) => Ok(Self::Invis),
            ("/invis", _) => Err("Usage: /invis"),
            ("/bot", [mode]) if mode.eq_ignore_ascii_case("on") => Ok(Self::Bots(true)),
            ("/bot", [mode]) if mode.eq_ignore_ascii_case("off") => Ok(Self::Bots(false)),
            ("/bot", _) => Err("Usage: /bot <on|off>"),
            ("/give", [coin, name, amount]) if coin.eq_ignore_ascii_case("coin") => {
                amount.parse().ok().filter(|amount| (1..=MAX_COINS).contains(amount))
                    .map(|amount| Self::Give(name, amount))
                    .ok_or("Coin amount must be a positive whole number within the supported range.")
            }
            ("/give", [item, name, amount]) if item.eq_ignore_ascii_case("enderpearl") => {
                amount.parse::<i32>().ok().filter(|&amount| amount > 0)
                    .map(|amount| Self::GivePearls(name, amount))
                    .ok_or("Ender pearl amount must be a positive whole number within the supported range.")
            }
            ("/give", _) => Err("Usage: /give <coin|enderpearl> <user> <amount>"),
            ("/bounty", [action, name, amount]) if action.eq_ignore_ascii_case("add") => {
                amount.parse().ok().filter(|amount| (1..=MAX_COINS).contains(amount))
                    .map(|amount| Self::Bounty(name, amount))
                    .ok_or("Bounty amount must be a positive whole number within the supported range.")
            }
            ("/bounty", _) => Err("Usage: /bounty add <user> <amount>"),
            ("/kick", [name]) => Ok(Self::Kick(name)),
            ("/kick", _) => Err("Usage: /kick <user>"),
            ("/ban", [name]) => Ok(Self::Ban(name, i64::MAX)),
            ("/ban", _) => Err("Usage: /ban <user>"),
            ("/tempban", [name, days]) => days.parse::<i64>().ok().filter(|days| *days > 0)
                .and_then(|days| days.checked_mul(DAY_MS))
                .and_then(|duration| now_ms().checked_add(duration))
                .map(|until| Self::Ban(name, until))
                .ok_or("Ban duration must be a positive whole number of days within the supported range."),
            ("/tempban", _) => Err("Usage: /tempban <user> <days>"),
            ("/admin" | "/deadmin", [email]) if email_key_for_index(email).is_some() => Ok(Self::Admin(email, command == "/admin")),
            ("/admin", _) => Err("Usage: /admin <email>"),
            ("/deadmin", _) => Err("Usage: /deadmin <email>"),
            ("/rank", [user, title @ .., color]) => Rank::parse(user, title, color)
                .map(|rank| Self::Rank(user, rank)),
            ("/rank", _) => Err("Usage: /rank <user> <rank title> <color>"),
            _ => return None,
        })
    }
}

pub fn key(uid: Option<&str>, guest: Option<&str>) -> String {
    if let Some(uid) = uid { return format!("account-{uid}"); }
    format!("guest-{}", guest.expect("joined guests have a profile key"))
}

pub fn ban_message(until: i64) -> String {
    if until == i64::MAX { return "You are permanently banned.".into(); }
    let days = (until.saturating_sub(now_ms()).max(1) - 1) / DAY_MS + 1;
    format!("You are temporarily banned. Days remaining: {days}.")
}

pub(crate) fn email_key_for_index(email: &str) -> Option<String> {
    let (name, domain) = email.split_once('@')?;
    if email.len() > 254 || name.is_empty() || !domain.contains('.') ||
        !name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c)) ||
        !domain.bytes().all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)) {
        return None;
    }
    let encoded: String = email.bytes().map(|c| format!("{:02x}", c.to_ascii_lowercase())).collect();
    Some(format!("email-{encoded}"))
}

pub(crate) fn email_from_key_for_index(key: &str) -> Option<String> {
    let encoded = key.strip_prefix("email-")?.as_bytes();
    if encoded.len() % 2 != 0 { return None; }
    let bytes = encoded.chunks_exact(2).map(|pair| {
        u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()
    }).collect::<Option<Vec<_>>>()?;
    let email = String::from_utf8(bytes).ok()?;
    (email_key_for_index(&email).as_deref() == Some(key)).then_some(email)
}

fn command_help(admin: bool) -> String {
    let mut lines = vec![
        "/help - Show the commands you can use.",
        "/changemap - Change maps if alone, or start a vote with other players.",
        "/bounty add <player> <amount> - Spend coins to reward whoever defeats the player.",
        "/kbffa - Join the KBFFA arena.",
        "/parkour - Join Parkour.",
    ];
    if admin {
        lines.extend([
            "/changemap (Creative) - Rotate the arena map immediately.",
            "/bot <on|off> - Enable or disable arena bots.",
            "/gamemode <survival|creative|spectator> - Change your game mode.",
            "/tp <player> - Teleport yourself to a player in Creative.",
            "/tp <player> <destination> - Move a player to another player in Creative.",
            "/tplvl <level> - Teleport to a level checkpoint while in Parkour.",
            "/admin <email> - Grant admin access to a verified email.",
            "/deadmin <email> - Revoke admin access for an email.",
            "/admins - List admin email addresses privately.",
            "/ban <player> - Permanently ban a player.",
            "/tempban <player> <days> - Ban a player for a set number of days.",
            "/pardon <player> - Lift a ban.",
            "/kick <player> - Remove a player from the server.",
            "/give coin <player> <amount> - Grant coins to a player.",
            "/give enderpearl <player> <amount> - Give ender pearls to an online player.",
            "/rank <player> <title> <color> - Set a player's chat rank.",
            "/invis - Toggle your invisibility.",
            "/hub or /lobby - Return to the KBFFA arena.",
        ]);
    }
    let mut output = vec!["\u{a7}c\u{a7}lCommands\u{a7}r".to_owned()];
    output.extend(lines.into_iter().map(|line| {
        let (command, description) = line.split_once(" - ").unwrap_or((line, ""));
        format!("\u{a7}6{command}\u{a7}r \u{a7}7-\u{a7}r {description}")
    }));
    output.join("\n")
}

pub async fn account_admin(
    accounts: &crate::account::Accounts, uid: &str, email: Option<&str>,
    verified_admin_email: bool, legacy_admin: bool,
) -> Result<bool, &'static str> {
    let Some(key) = email.and_then(email_key_for_index) else { return Ok(false); };
    let configured = std::env::var("KBFFA_ADMIN_UID").ok().as_deref() == Some(uid);
    Ok(accounts.moderation(&key).await?.admin.unwrap_or(verified_admin_email || configured || legacy_admin))
}

fn find_player(game: &crate::game::Game, name: &str, viewer: Option<u64>) -> Option<u64> {
    game.players.values().find(|player| {
        player.name.eq_ignore_ascii_case(name)
            && viewer.is_none_or(|id| player.visible_to(game.players.get(&id)))
    }).map(|player| player.id)
}

async fn remove(server: &Server, player_id: u64, message: &str) {
    let conn_id = {
        let mut clients = server.clients.lock().await;
        let conn = clients.iter().find_map(|(&conn, session)| (session.player_id == player_id).then_some(conn));
        if let Some(conn) = conn { clients.remove(&conn); }
        conn
    };
    server.remove_player(player_id).await;
    if let Some(conn) = conn_id {
        let tx = server.outboxes.lock().await.get(&conn).cloned();
        if let Some(tx) = tx {
            let notice = json!({"type":"moderation_removed","message":message}).to_string().into();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), tx.send(notice)).await;
        }
    }
}

pub async fn execute(server: &Server, actor: u64, command: Command<'_>) -> Result<String, String> {
    let _gate = server.moderation_gate.write().await;
    let admin = {
        let game = server.game.lock().await;
        game.players.get(&actor).ok_or("You are no longer in the game.")?.admin
    };
    if let Command::Help = command { return Ok(command_help(admin)); }
    if let Command::Bounty(name, amount) = command {
        let mut game = server.game.lock().await;
        let target = find_player(&game, name, Some(actor)).ok_or("That player is not online.")?;
        if target == actor { return Err("Choose another player for the bounty.".into()); }
        let payer = game.players.get_mut(&actor).ok_or("You are no longer in the game.")?;
        if payer.stats.coins < amount { return Err("You do not have enough coins for that bounty.".into()); }
        let target_player = &game.players[&target];
        let bounty = coin_balance(target_player.stats.bounty, amount)
            .map_err(|_| "That player's bounty would be too large.")?;
        let name = target_player.name.clone();
        let payer_name = game.players[&actor].name.clone();
        game.players.get_mut(&actor).unwrap().stats.coins -= amount;
        game.players.get_mut(&target).unwrap().stats.bounty = bounty;
        server.save_player_stats(&game.players[&actor]).await;
        server.save_player_stats(&game.players[&target]).await;
        game.announce_bounty(Some(actor), target, format!(
            "\u{a7}c{payer_name}\u{a7}f added \u{a7}c{amount}\u{a7}f coins to \u{a7}a{name}\u{a7}f's bounty. Total: \u{a7}c{bounty}\u{a7}f coins."
        ));
        return Ok(format!("Added {amount} coins to {name}'s bounty. Total bounty: {bounty} coins."));
    }
    if !admin { return Err("Only administrators can use this command.".into()); }
    if let Command::Bots(enabled) = command {
        let mut game = server.game.lock().await;
        if enabled {
            game.enable_bots();
        } else {
            game.disable_bots();
        }
        return Ok(if enabled { "Arena bots enabled." } else { "Arena bots disabled." }.into());
    }
    if let Command::Admins = command {
        let mut emails: std::collections::BTreeSet<_> =
            crate::account::ADMIN_EMAILS.iter().map(|email| (*email).to_owned()).collect();
        let overrides = server.accounts.email_admin_overrides().await?;
        {
            let game = server.game.lock().await;
            emails.extend(game.players.values().filter(|player| player.admin && !player.local_admin)
                .filter_map(|player| player.verified_email.clone()));
        }
        for (key, admin) in overrides {
            if let Some(email) = email_from_key_for_index(&key) {
                if admin { emails.insert(email); } else { emails.remove(&email); }
            }
        }
        if emails.is_empty() { return Ok("No email addresses have admin access.".into()); }
        let entries = emails.into_iter().map(|email| format!("\u{a7}b{email}\u{a7}r")).collect::<Vec<_>>();
        return Ok(format!("\u{a7}c\u{a7}lAdmin email addresses\u{a7}r\n{}", entries.join("\n")));
    }

    if let Command::GameMode(mode) = command {
        server.game.lock().await.set_game_mode(actor, mode);
        return Ok(match mode {
            GameMode::Creative => "Game mode: Creative. Double-tap jump to fly.",
            GameMode::Survival => "Game mode: Survival.",
            GameMode::Spectator => "Game mode: Spectator. Scroll to adjust flight speed.",
        }.into());
    }
    if let Command::Teleport(first, second) = command {
        let mut game = server.game.lock().await;
        if !game.players.get(&actor).is_some_and(|p| p.creative) {
            return Err("Teleport commands require creative mode.".into());
        }
        let first = find_player(&game, first, Some(actor)).ok_or("Player not found.")?;
        let (source, target) = match second {
            Some(name) => (first, find_player(&game, name, Some(actor)).ok_or("Destination player not found.")?),
            None => (actor, first),
        };
        let source_name = game.players[&source].name.clone();
        let target_name = game.players[&target].name.clone();
        game.teleport_to_player(source, target)?;
        return Ok(format!("Teleported {source_name} to {target_name}."));
    }
    if let Command::Admin(email, grant) = command {
        let email = email.to_ascii_lowercase();
        let key = email_key_for_index(&email).ok_or("Enter a valid email address.")?;
        server.accounts.update_moderation(&key, Some(grant), None, None).await?;
        let affected = {
            let mut game = server.game.lock().await;
            let affected: Vec<_> = game.players.values().filter(|p| p.verified_email.as_deref() == Some(&email))
                .map(|p| (p.id, p.local_admin || grant)).collect();
            for &(id, admin) in &affected { game.set_admin(id, admin); }
            affected
        };
        let clients = server.clients.lock().await;
        let outboxes = server.outboxes.lock().await;
        for (id, admin) in affected {
            for (&conn, _) in clients.iter().filter(|(_, session)| session.player_id == id) {
                if let Some(tx) = outboxes.get(&conn) {
                    let _ = tx.try_send(json!({"type":"admin_status","admin":admin}).to_string().into());
                }
            }
        }
        return Ok(if grant { format!("Granted administrator access to {email}.") }
            else { format!("Revoked administrator access for {email}.") });
    }
    if let Command::Invis = command {
        let mut game = server.game.lock().await;
        let player = game.players.get_mut(&actor).ok_or("You are no longer in the game.")?;
        player.invisible = !player.invisible;
        let invisible = player.invisible;
        if invisible {
            player.last_attacker = None;
            player.plate = None;
            game.arrows.retain(|arrow| arrow.owner != actor);
            game.pearls.retain(|pearl| pearl.owner != actor);
            game.plates.retain(|plate| plate.owner != actor);
        }
        return Ok(if invisible { "Invisibility: ON" } else { "Invisibility: OFF" }.into());
    }

    let target = match command {
        Command::Give(target, _) | Command::GivePearls(target, _) | Command::Kick(target) | Command::Ban(target, _)
        | Command::Pardon(target) | Command::Rank(target, _) => target,
        _ => unreachable!(),
    };
    let online = {
        let game = server.game.lock().await;
        find_player(&game, target, None).map(|id| {
            let p = &game.players[&id];
            (p.id, p.account_uid.clone(), p.guest_stats_key.clone(), p.name.clone())
        })
    };
    match command {
        Command::GivePearls(_, amount) => {
            let (id, _, _, name) = online.ok_or("That player is not online.")?;
            let mut game = server.game.lock().await;
            let player = game.players.get_mut(&id).filter(|p| p.alive).ok_or("The recipient must be alive.")?;
            player.pearls = player.pearls.checked_add(amount).ok_or("The resulting ender pearl count is too large.")?;
            Ok(format!("Gave {amount} ender pearls to {name}."))
        }
        Command::Give(_, amount) => {
            if let Some((id, _, _, name)) = online {
                let mut game = server.game.lock().await;
                let player = game.players.get_mut(&id).ok_or("The recipient left the game.")?;
                player.stats.coins = coin_balance(player.stats.coins, amount)?;
                server.save_player_stats(player).await;
                return Ok(format!("Gave {amount} coins to {name}."));
            }
            let uid = server.accounts.name_owner(target).await?.ok_or("Player not found.")?;
            server.accounts.grant_coins(&uid, amount).await?;
            Ok(format!("Gave {amount} coins to {target}."))
        }
        Command::Kick(_) => {
            let (id, _, _, name) = online.ok_or("That player is not online.")?;
            remove(server, id, "You were kicked from the game.").await;
            Ok(format!("Kicked {name}."))
        }
        Command::Ban(_, until) => {
            let (id, account, guest, name) = if let Some((id, account, guest, name)) = online {
                (Some(id), account, guest, name)
            } else {
                let account = server.accounts.name_owner(target).await?.ok_or("Player not found.")?;
                (None, Some(account), None, target.to_owned())
            };
            let key = key(account.as_deref(), guest.as_deref());
            let until = until.max(server.accounts.moderation(&key).await?.ban_until);
            server.accounts.update_moderation(&key, None, Some(until), None).await?;
            if let Some(id) = id {
                if guest.is_some() {
                    server.game.lock().await.recent_guest_bans.insert(name.to_ascii_lowercase(), key);
                }
                remove(server, id, &ban_message(until)).await;
            }
            Ok(format!("Banned {name}."))
        }
        Command::Pardon(_) => {
            let recent = server.game.lock().await.recent_guest_bans.get(&target.to_ascii_lowercase()).cloned();
            let key = if let Some((_, Some(uid), _, _)) = online {
                key(Some(&uid), None)
            } else if let Some(recent) = recent {
                recent
            } else {
                let uid = server.accounts.name_owner(target).await?.ok_or("No ban found for that player.")?;
                key(Some(&uid), None)
            };
            if server.accounts.moderation(&key).await?.ban_until <= now_ms() {
                return Err("That player has no active ban.".into());
            }
            server.accounts.update_moderation(&key, None, Some(0), None).await?;
            server.game.lock().await.recent_guest_bans.retain(|_, stored| stored != &key);
            Ok(format!("Pardoned {target}."))
        }
        Command::Rank(_, rank) => {
            let (id, key) = match online {
                Some((id, account, guest, _)) => (Some(id), key(account.as_deref(), guest.as_deref())),
                None => {
                    let uid = server.accounts.name_owner(target).await?.ok_or("Player not found.")?;
                    (None, key(Some(&uid), None))
                }
            };
            server.accounts.update_moderation(&key, None, None, Some(&rank)).await?;
            if let Some(id) = id {
                if let Some(player) = server.game.lock().await.players.get_mut(&id) {
                    player.rank = Some(rank);
                }
            }
            Ok(format!("Updated the rank for {target}."))
        }
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_admins_can_use_privileged_commands_in_either_game_mode() {
        let mut game = crate::game::Game::new();
        let admin = game.add_player("Admin".into());
        let guest = game.add_player("Guest".into());
        let player = game.players.get_mut(&admin).unwrap();
        player.account_uid = Some("admin-uid".into());
        player.admin = true;
        let root = std::env::temp_dir().join(format!("kbffa-admin-mode-{:032x}", rand::random::<u128>()));
        let server = Server {
            accounts: std::sync::Arc::new(crate::account::Accounts::new()),
            stats: crate::stats::StatsStore::load(&root).await,
            root,
            game: tokio::sync::Mutex::new(game),
            moderation_gate: Default::default(),
            clients: Default::default(),
            outboxes: Default::default(),
            detached: Default::default(),
            next_conn_id: Default::default(),
        };

        assert!(execute(&server, guest, Command::GameMode(GameMode::Creative)).await.is_err());
        assert!(execute(&server, guest, Command::Invis).await.is_err());
        assert!(execute(&server, guest, Command::Bots(true)).await.is_err());
        execute(&server, admin, Command::Bots(true)).await.unwrap();
        server.game.lock().await.run_bot();
        assert_eq!(server.game.lock().await.players.values().filter(|p| p.is_bot).count(), 6);
        assert!(execute(&server, guest, Command::Bots(false)).await.is_err());
        execute(&server, admin, Command::Bots(false)).await.unwrap();
        server.game.lock().await.run_bot();
        assert!(!server.game.lock().await.players.values().any(|p| p.is_bot));
        assert!(execute(&server, admin, Command::Give("Admin", 5)).await.is_ok());
        assert_eq!(execute(&server, admin, Command::Invis).await.unwrap(), "Invisibility: ON");
        {
            let mut game = server.game.lock().await;
            game.command(admin, "hidden chat");
            let public = crate::serialize::serialize_snapshot(&game, false);
            let own = crate::serialize::serialize_snapshot_for(&game, false, Some(admin));
            assert!(!public["players"].as_array().unwrap().iter().any(|p| p["id"] == admin));
            assert!(own["players"].as_array().unwrap().iter().any(|p| p["id"] == admin));
            assert!(!public["events"].as_array().unwrap().iter().any(|e| e["text"] == "<Admin> hidden chat"));
            assert!(own["events"].as_array().unwrap().iter().any(|e| e["text"] == "<Admin> hidden chat"));
        }
        assert!(execute(&server, admin, Command::GameMode(GameMode::Creative)).await.is_ok());
        assert!(server.game.lock().await.players[&admin].creative);
        assert!(execute(&server, admin, Command::GameMode(GameMode::Survival)).await.is_ok());
        assert!(server.game.lock().await.players[&admin].invisible);
        assert_eq!(execute(&server, admin, Command::Invis).await.unwrap(), "Invisibility: OFF");
        server.game.lock().await.players.get_mut(&guest).unwrap().admin = true;
        assert!(execute(&server, guest, Command::GameMode(GameMode::Creative)).await.is_ok());
        assert!(execute(&server, guest, Command::Give("Admin", 5)).await.is_ok());
        let game = server.game.lock().await;
        assert!(!game.players[&admin].invisible);
        assert_eq!(game.players[&admin].stats.coins, 10);
        drop(game);

        server.game.lock().await.players.get_mut(&guest).unwrap().admin = false;
        assert!(execute(&server, guest, Command::GivePearls("Guest", 4)).await.is_err());
        assert!(execute(&server, guest, Command::Bounty("Admin", 1)).await.is_err());
        server.game.lock().await.players.get_mut(&guest).unwrap().stats.coins = 9;
        execute(&server, guest, Command::Bounty("Admin", 6)).await.unwrap();
        assert!(execute(&server, guest, Command::Bounty("Admin", 4)).await.is_err());
        assert!(execute(&server, guest, Command::Bounty("Guest", 1)).await.is_err());
        execute(&server, guest, Command::Bounty("Admin", 2)).await.unwrap();
        let starting_pearls = server.game.lock().await.players[&guest].pearls;
        execute(&server, admin, Command::GivePearls("Guest", 4)).await.unwrap();
        let game = server.game.lock().await;
        assert_eq!(game.players[&guest].stats.coins, 1);
        assert_eq!(game.players[&admin].stats.coins, 10);
        assert_eq!(game.players[&admin].stats.bounty, 8);
        assert_eq!(game.players[&guest].pearls, starting_pearls + 4);
        for parkour in [false, true] {
            let snapshot = crate::serialize::serialize_snapshot(&game, parkour);
            let additions = snapshot["events"].as_array().unwrap().iter().filter(|event| {
                event["type"] == "chat"
                    && event["sound"] == "bounty_xp"
                    && event["text"] == "\u{a7}cGuest\u{a7}f added \u{a7}c2\u{a7}f coins to \u{a7}aAdmin\u{a7}f's bounty. Total: \u{a7}c8\u{a7}f coins."
            }).count();
            assert_eq!(additions, 1);
        }
        let snapshot = crate::serialize::serialize_snapshot(&game, false);
        assert!(snapshot["players"].as_array().unwrap().iter().any(|p| {
            p["id"] == admin && p["displayName"].as_str().is_some_and(|name| name.contains("[Bounty: 8]"))
        }));
    }

    #[tokio::test]
    async fn email_grants_revoke_live_modes_and_recent_guest_bans_can_be_pardoned() {
        let root = std::env::temp_dir().join(format!("kbffa-moderation-{:032x}", rand::random::<u128>()));
        let accounts = crate::account::Accounts::for_server(&root).await.unwrap();
        assert!(accounts.uses_local_storage());
        let mut game = crate::game::Game::new();
        let owner = game.add_player("Owner".into());
        let member = game.add_player("Member".into());
        let guest = game.add_player("Guest".into());
        game.players.get_mut(&owner).unwrap().admin = true;
        game.players.get_mut(&member).unwrap().verified_email = Some("member@gmail.com".into());
        game.players.get_mut(&guest).unwrap().guest_stats_key = Some("guest-test".into());
        let server = Server {
            accounts: std::sync::Arc::new(accounts),
            stats: crate::stats::StatsStore::load(&root).await,
            root: root.clone(),
            game: tokio::sync::Mutex::new(game),
            moderation_gate: Default::default(),
            clients: Default::default(),
            outboxes: Default::default(),
            detached: Default::default(),
            next_conn_id: Default::default(),
        };

        let player_help = execute(&server, guest, Command::Help).await.unwrap();
        assert!(player_help.contains("/changemap"));
        assert!(!player_help.contains("/admins"));
        assert!(execute(&server, guest, Command::Admins).await.is_err());
        assert!(execute(&server, owner, Command::Help).await.unwrap().contains("/admins"));
        execute(&server, owner, Command::Admin("Member@gmail.com", true)).await.unwrap();
        assert!(execute(&server, owner, Command::Admins).await.unwrap().lines().any(|email| email.contains("member@gmail.com")));
        execute(&server, member, Command::GameMode(GameMode::Spectator)).await.unwrap();
        assert!(server.game.lock().await.players[&member].spectator);
        execute(&server, owner, Command::Admin("member@gmail.com", false)).await.unwrap();
        assert!(!execute(&server, owner, Command::Admins).await.unwrap().lines().any(|email| email.contains("member@gmail.com")));
        assert!(!server.game.lock().await.players[&member].spectator);
        assert!(!account_admin(&server.accounts, "member-uid", Some("member@gmail.com"), true, true).await.unwrap());
        assert!(execute(&server, member, Command::GameMode(GameMode::Creative)).await.is_err());

        execute(&server, owner, Command::Ban("Guest", i64::MAX)).await.unwrap();
        assert!(!server.game.lock().await.players.contains_key(&guest));
        execute(&server, owner, Command::Pardon("Guest")).await.unwrap();
        assert_eq!(server.accounts.moderation("guest-guest-test").await.unwrap().ban_until, 0);
        drop(server);
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[test]
    fn commands_check_names_arguments_and_positive_amounts() {
        assert!(matches!(Command::parse("/give coin JonuMon 15"), Some(Ok(Command::Give("JonuMon", 15)))));
        assert!(matches!(Command::parse("/give coin JonuMon -1"), Some(Err(_))));
        assert!(matches!(Command::parse("/tempban Guest 0"), Some(Err(_))));
        assert!(matches!(Command::parse("/tempban Guest 9223372036854775807"), Some(Err(_))));
        assert!(matches!(Command::parse("/admin JonuMon"), Some(Err(_))));
        let Some(Ok(Command::Rank("User", rank))) = Command::parse("/rank User (Gold Member)User yellow") else {
            panic!("rank command was rejected");
        };
        assert_eq!(rank.display("User"), "\u{a7}e(Gold Member)\u{a7}r User");
        assert!(matches!(Command::parse("/rank User VIP rainbow"), Some(Err(_))));
        assert!(Command::parse("/parkour").is_none());
        assert!(coin_balance(MAX_COINS, 1).is_err());
    }
}
