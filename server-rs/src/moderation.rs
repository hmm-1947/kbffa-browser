use crate::{now_ms, Server};
use serde_json::json;

const DAY_MS: i64 = 86_400_000;
const MAX_COINS: i64 = 9_007_199_254_740_991;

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

pub fn coin_balance(balance: i64, amount: i64) -> Result<i64, &'static str> {
    balance.checked_add(amount).filter(|balance| *balance <= MAX_COINS)
        .ok_or("The resulting coin balance is too large.")
}

pub enum Command<'a> {
    GameMode(bool),
    Invis,
    Give(&'a str, i64),
    Kick(&'a str),
    Ban(&'a str, i64),
    Admin(&'a str),
    Rank(&'a str, Rank),
}

impl<'a> Command<'a> {
    pub fn parse(text: &'a str) -> Option<Result<Self, &'static str>> {
        let mut words = text.split_whitespace();
        let command = words.next()?.to_ascii_lowercase();
        let args: Vec<_> = words.collect();
        Some(match (command.as_str(), args.as_slice()) {
            ("/gamemode", [mode]) if mode.eq_ignore_ascii_case("creative") => Ok(Self::GameMode(true)),
            ("/gamemode", [mode]) if mode.eq_ignore_ascii_case("survival") => Ok(Self::GameMode(false)),
            ("/gamemode", _) => Err("Usage: /gamemode creative or /gamemode survival"),
            ("/invis", []) => Ok(Self::Invis),
            ("/invis", _) => Err("Usage: /invis"),
            ("/give", [coin, name, amount]) if coin.eq_ignore_ascii_case("coin") => {
                amount.parse().ok().filter(|amount| (1..=MAX_COINS).contains(amount))
                    .map(|amount| Self::Give(name, amount))
                    .ok_or("Coin amount must be a positive whole number within the supported range.")
            }
            ("/give", _) => Err("Usage: /give coin <user> <amount>"),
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
            ("/admin", [name]) => Ok(Self::Admin(name)),
            ("/admin", _) => Err("Usage: /admin <user>"),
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

pub fn owner(uid: &str, name: &str) -> bool {
    let configured_admin = std::env::var("KBFFA_ADMIN_UID").ok();
    configured_admin.as_deref() == Some(uid)
        || (configured_admin.is_none() && name.eq_ignore_ascii_case("JonuMon"))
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
    let (uid, name, verified_admin_email, local_admin) = {
        let game = server.game.lock().await;
        let player = game.players.get(&actor).ok_or("You are no longer in the game.")?;
        (player.account_uid.clone(), player.name.clone(), player.verified_admin_email, player.local_admin)
    };
    if !local_admin && !verified_admin_email {
        let uid = uid.as_deref().ok_or("Only signed-in administrators can use this command.")?;
        if !owner(uid, &name) && !server.accounts.moderation(&key(Some(uid), None)).await?.admin {
            return Err("Only administrators can use this command.".into());
        }
    }

    if let Command::GameMode(creative) = command {
        let mut game = server.game.lock().await;
        let player = game.players.get_mut(&actor).ok_or("You are no longer in the game.")?;
        if player.creative != creative {
            player.creative = creative;
            player.flying = false;
            player.act = Default::default();
            player.bow_ticks = -1;
        }
        return Ok(if creative { "Game mode: Creative. Double-tap jump to fly." } else { "Game mode: Survival." }.into());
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
        Command::Give(target, _) | Command::Kick(target) | Command::Ban(target, _)
        | Command::Admin(target) | Command::Rank(target, _) => target,
        Command::GameMode(_) | Command::Invis => unreachable!(),
    };
    let online = {
        let game = server.game.lock().await;
        let lookup = |p: &crate::game::Player| {
            (p.id, p.account_uid.clone(), p.guest_stats_key.clone(), p.name.clone())
        };
        if let Some(player) = game.players.values().find(|p| {
            p.name.eq_ignore_ascii_case(target)
                || (target.starts_with('#') && p.guest_stats_key.is_some()
                    && p.name.rsplit_once(' ').is_some_and(|(_, suffix)| suffix.strip_suffix(']') == Some(target)))
        }) {
            Some(lookup(player))
        } else {
            let mut guests = game.players.values().filter(|p| {
                p.guest_stats_key.is_some() && p.name.split_once(" [Guest #")
                    .is_some_and(|(alias, _)| alias.eq_ignore_ascii_case(target))
            });
            let first = guests.next().map(lookup);
            if guests.next().is_some() { return Err("More than one guest uses that name. Use their guest number, such as #12.".into()); }
            first
        }
    };
    match command {
        Command::GameMode(_) | Command::Invis => unreachable!(),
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
            if let Some(id) = id { remove(server, id, &ban_message(until)).await; }
            Ok(format!("Banned {name}."))
        }
        Command::Admin(_) => {
            let (id, uid) = match online {
                Some((id, account, _, _)) => (Some(id), account.ok_or("Administrators must have a signed-in account.")?),
                None => (None, server.accounts.name_owner(target).await?.ok_or("Registered player not found.")?),
            };
            server.accounts.update_moderation(&key(Some(&uid), None), Some(true), None, None).await?;
            if let Some(id) = id {
                let conn = server.clients.lock().await.iter()
                    .find_map(|(&conn, session)| (session.player_id == id).then_some(conn));
                if let Some(conn) = conn {
                    if let Some(tx) = server.outboxes.lock().await.get(&conn) {
                        let _ = tx.try_send(json!({"type":"admin_status","admin":true}).to_string().into());
                    }
                }
            }
            Ok(format!("{target} is now an administrator."))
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
        player.verified_admin_email = true;
        let root = std::env::temp_dir().join(format!("kbffa-admin-mode-{:032x}", rand::random::<u128>()));
        let server = Server {
            accounts: std::sync::Arc::new(crate::account::Accounts::new()),
            stats: crate::stats::StatsStore::load(&root).await,
            root,
            game: tokio::sync::Mutex::new(game),
            moderation_gate: Default::default(),
            clients: Default::default(),
            outboxes: Default::default(),
            next_conn_id: Default::default(),
        };

        assert!(execute(&server, guest, Command::GameMode(true)).await.is_err());
        assert!(execute(&server, guest, Command::Invis).await.is_err());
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
        assert!(execute(&server, admin, Command::GameMode(true)).await.is_ok());
        assert!(server.game.lock().await.players[&admin].creative);
        assert!(execute(&server, admin, Command::GameMode(false)).await.is_ok());
        assert!(server.game.lock().await.players[&admin].invisible);
        assert_eq!(execute(&server, admin, Command::Invis).await.unwrap(), "Invisibility: OFF");
        server.game.lock().await.players.get_mut(&guest).unwrap().local_admin = true;
        assert!(execute(&server, guest, Command::GameMode(true)).await.is_ok());
        assert!(execute(&server, guest, Command::Give("Admin", 5)).await.is_ok());
        let game = server.game.lock().await;
        assert!(!game.players[&admin].invisible);
        assert_eq!(game.players[&admin].stats.coins, 10);
    }

    #[test]
    fn commands_check_names_arguments_and_positive_amounts() {
        assert!(matches!(Command::parse("/give coin JonuMon 15"), Some(Ok(Command::Give("JonuMon", 15)))));
        assert!(matches!(Command::parse("/give coin JonuMon -1"), Some(Err(_))));
        assert!(matches!(Command::parse("/tempban Guest 0"), Some(Err(_))));
        assert!(matches!(Command::parse("/tempban Guest 9223372036854775807"), Some(Err(_))));
        assert!(matches!(Command::parse("/admin JonuMon"), Some(Ok(Command::Admin("JonuMon")))));
        let Some(Ok(Command::Rank("User", rank))) = Command::parse("/rank User (Gold Member)User yellow") else {
            panic!("rank command was rejected");
        };
        assert_eq!(rank.display("User"), "\u{a7}e(Gold Member)\u{a7}r User");
        assert!(matches!(Command::parse("/rank User VIP rainbow"), Some(Err(_))));
        assert!(Command::parse("/parkour").is_none());
        assert!(coin_balance(MAX_COINS, 1).is_err());
    }
}
