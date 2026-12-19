mod common;
mod kbffa;
mod parkour;

use common::{account, admin, analytics, blocks, cloud, config, game, local_accounts, moderation, notify, physics, raycast, serialize, stats, world};
use parkour::{mcf, progress};

use futures_util::{SinkExt, StreamExt};
use http_body_util::Full;
use hyper::body::Bytes;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, Mutex, RwLock};

use game::Game;
use stats::{SavedStats, StatsStore};

const VALID_NAME_MAX: usize = 16;

fn guest_profile(token: &Value, lan_guest_only: bool) -> Option<(&str, String)> {
    let token = token.as_str().filter(|key| key.len() == 32 && key.bytes().all(|ch| ch.is_ascii_hexdigit()))?;
    let namespace = if lan_guest_only { "lan-guest" } else { "guest" };
    Some((namespace, token.to_ascii_lowercase()))
}

fn valid_name(name: &str) -> bool {
    if name.is_empty() || name.len() > VALID_NAME_MAX {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !first.is_ascii_alphabetic() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

const NAME_COOLDOWN_MS: i64 = 24 * 60 * 60 * 1000;
const RESUME_GRACE: std::time::Duration = std::time::Duration::from_secs(120);
const KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
const KEEPALIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

async fn name_online(server: &Server, name: &str, except: Option<&str>) -> bool {
    let game = server.game.lock().await;
    game.players.values().any(|p| p.name.eq_ignore_ascii_case(name) && !except.is_some_and(|e| e.eq_ignore_ascii_case(&p.name)))
}

async fn send_error(tx: &mpsc::Sender<Arc<str>>, message: &str) {
    let _ = tx.send(json!({"type":"error","message":message}).to_string().into()).await;
}

struct ClientSession {
    next_parkour_sync_ms: i64,
    player_id: u64,
    expires_at_ms: Option<i64>,
    resume_token: String,
    detached_until: Option<tokio::time::Instant>,
}

struct Server {
    accounts: Arc<account::Accounts>,
    root: PathBuf,
    game: Mutex<Game>,
    moderation_gate: RwLock<()>,
    clients: Mutex<HashMap<u64, ClientSession>>,
    outboxes: Mutex<HashMap<u64, mpsc::Sender<Arc<str>>>>,
    detached: Mutex<HashMap<String, ClientSession>>,
    stats: Arc<StatsStore>,
    next_conn_id: AtomicU64,
}

impl Server {
    async fn save_player_stats(&self, p: &game::Player) {
        if p.account_stats.is_none() && p.guest_stats_key.is_none() { return; }
        let current = SavedStats::from(&p.stats);
        if let Some(writer) = &p.account_stats {
            writer.send_if_modified(|previous| {
                if *previous == current { false } else { *previous = current.clone(); true }
            });
        }
        let key = p.guest_stats_key.clone().unwrap_or_else(|| p.name.to_lowercase());
        let mut data = self.stats.data.lock().await;
        let entry = data.entry(key).or_default();
        if *entry != current {
            *entry = current;
            self.stats.mark_dirty();
        }
    }

    async fn remove_player(&self, id: u64) {
        let mut game = self.game.lock().await;
        if let Some(player) = game.players.get(&id) {
            self.save_player_stats(player).await;
            analytics::left(id, player);
        }
        game.remove_player(id);
    }

    async fn detach(self: &Arc<Self>, conn_id: u64) {
        let token = {
            // Joining also locks the game before the client registry.
            let mut game = self.game.lock().await;
            let mut clients = self.clients.lock().await;
            let Some(mut session) = clients.remove(&conn_id) else { return; };
            if session.expires_at_ms.is_some_and(|expires| expires <= now_ms()) {
                drop(clients);
                drop(game);
                self.remove_player(session.player_id).await;
                return;
            }
            if let Some(p) = game.players.get_mut(&session.player_id) {
                analytics::detached(session.player_id);
                p.input = Default::default();
                p.act = Default::default();
                p.queue.clear();
                p.chat_typing = false;
                p.sneak_truce = false;
            }
            let token = session.resume_token.clone();
            session.detached_until = Some(tokio::time::Instant::now() + RESUME_GRACE);
            self.detached.lock().await.insert(token.clone(), session);
            token
        };
        let server = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RESUME_GRACE).await;
            let expired = {
                let mut detached = server.detached.lock().await;
                let due = detached.get(&token).and_then(|session| session.detached_until)
                    .is_some_and(|until| until <= tokio::time::Instant::now());
                if due { detached.remove(&token) } else { None }
            };
            if let Some(session) = expired {
                server.remove_player(session.player_id).await;
            }
        });
    }

    async fn take_session(&self, token: &str) -> Option<ClientSession> {
        if token.is_empty() { return None; }
        let mut clients = self.clients.lock().await;
        if let Some(session) = self.detached.lock().await.remove(token) {
            return Some(session);
        }
        let old = clients.iter().find_map(|(&conn, session)| (session.resume_token == token).then_some(conn))?;
        self.outboxes.lock().await.remove(&old);
        clients.remove(&old)
    }

    async fn list_servers(&self) -> Value {
        let game = self.game.lock().await;
        let parkour = game.players.values().filter(|p| p.parkour && !p.hidden()).count();
        let arena = game.players.values().filter(|p| !p.parkour && !p.hidden()).count();
        json!([
            { "id": "kbffa", "name": "KBFFA", "players": arena },
            { "id": "parkour", "name": "Parkour Paradise 3", "players": parkour }
        ])
    }

    async fn leaderboard(&self) -> Result<Value, &'static str> {
        let mut scores: HashMap<_, _> = self.accounts.leaderboard().await?.into_iter()
            .map(|(uid, name, stats)| (uid, (name, stats, false))).collect();
        let game = self.game.lock().await;
        for player in game.players.values() {
            if let Some(uid) = player.account_uid.as_ref().filter(|_| !player.hidden()) {
                scores.insert(uid.clone(), (player.name.clone(), SavedStats::from(&player.stats), true));
            }
        }
        let mut rows: Vec<_> = scores.into_values().collect();
        rows.sort_by(|a, b| b.1.kills.cmp(&a.1.kills)
            .then_with(|| b.1.max_kill_streak.cmp(&a.1.max_kill_streak))
            .then_with(|| a.0.cmp(&b.0)));
        Ok(json!(rows.into_iter().take(100).enumerate().map(|(index, (name, stats, online))| {
            let mut row = serde_json::to_value(stats).unwrap();
            row["name"] = json!(name);
            row["online"] = json!(online);
            row["rank"] = json!(index + 1);
            row
        }).collect::<Vec<_>>()))
    }
}

fn socket_message(text: &str, encoder: Option<&mut flate2::write::GzEncoder<Vec<u8>>>) -> Option<tokio_tungstenite::tungstenite::Message> {
    use std::io::Write;
    use tokio_tungstenite::tungstenite::Message;
    let Some(encoder) = encoder else { return Some(Message::Text(text.to_owned())); };
    encoder.write_all(text.as_bytes()).ok()?;
    encoder.write_all(b"\n").ok()?;
    encoder.flush().ok()?;
    Some(Message::Binary(std::mem::take(encoder.get_mut())))
}

async fn handle_ws(server: Arc<Server>, ws_stream: tokio_tungstenite::WebSocketStream<hyper_util::rt::TokioIo<hyper::upgrade::Upgraded>>, lan_guest_only: bool, local_admin: bool, ip: String, compress: bool) {
    let (mut write, mut read) = ws_stream.split();
    let conn_id = server.next_conn_id.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel::<Arc<str>>(4);
    server.outboxes.lock().await.insert(conn_id, tx.clone());

    let mut send_task = tokio::spawn(async move {
        let mut encoder = compress.then(|| flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default()));
        while let Some(msg) = rx.recv().await {
            let Some(message) = socket_message(&msg, encoder.as_mut()) else { break; };
            if !matches!(tokio::time::timeout(std::time::Duration::from_secs(30), write.send(message)).await, Ok(Ok(()))) {
                break;
            }
        }
    });

    let _ = tx.send(json!({ "type": "servers", "servers": server.list_servers().await }).to_string().into()).await;

    let mut window = std::time::Instant::now();
    let (mut messages, mut control_messages) = (0, 0);
    let mut keepalive_clock = tokio::time::interval(KEEPALIVE_INTERVAL);
    keepalive_clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut pending_keepalive: Option<(i64, tokio::time::Instant)> = None;
    let mut latency: Option<f64> = None;

    loop {
        let expires = server.clients.lock().await.get(&conn_id).and_then(|session| session.expires_at_ms);
        let remaining = expires.map(|expires| expires - now_ms());
        if remaining.is_some_and(|ms| ms <= 0) { break; }
        let receive = async {
            if let Some(ms) = remaining {
                tokio::time::timeout(std::time::Duration::from_millis(ms as u64), read.next()).await.ok().flatten()
            } else {
                read.next().await
            }
        };
        let next = tokio::select! {
            next = receive => next,
            _ = &mut send_task => break,
            _ = keepalive_clock.tick() => {
                match pending_keepalive {
                    Some((_, sent)) if sent.elapsed() >= KEEPALIVE_TIMEOUT => break,
                    Some(_) => {}
                    None => {
                        let id = now_ms();
                        pending_keepalive = Some((id, tokio::time::Instant::now()));
                        let _ = tx.try_send(json!({ "type": "keepalive", "id": id }).to_string().into());
                    }
                }
                continue;
            }
        };

        let Some(Ok(tokio_tungstenite::tungstenite::Message::Text(text))) = next else {
            if matches!(next, Some(Ok(tokio_tungstenite::tungstenite::Message::Ping(_) | tokio_tungstenite::tungstenite::Message::Pong(_)))) { continue; }
            break;
        };
        if window.elapsed().as_secs() >= 1 {
            window = std::time::Instant::now();
            (messages, control_messages) = (0, 0);
        }
        messages += 1;
        if messages > 100 { break; }
        let Ok(m) = serde_json::from_str::<Value>(&text) else { continue; };
        if m["type"] == "keepalive" {
            if let Some((id, sent)) = pending_keepalive {
                if m["id"].as_i64() == Some(id) {
                    let rtt = sent.elapsed().as_secs_f64() * 1000.0;
                    let smoothed = latency.map_or(rtt, |l| (l * 3.0 + rtt) / 4.0);
                    latency = Some(smoothed);
                    pending_keepalive = None;
                    let player_id = server.clients.lock().await.get(&conn_id).map(|session| session.player_id);
                    if let Some(player_id) = player_id {
                        if let Some(p) = server.game.lock().await.players.get_mut(&player_id) {
                            p.ping = smoothed.clamp(0.0, 9999.0).round();
                        }
                    }
                }
            }
            continue;
        }

        if m["type"] != "input" {
            control_messages += 1;
            if control_messages > 12 { break; }
        }
        if lan_guest_only && !m["idToken"].is_null() {
            send_error(&tx, "Sign-in requires HTTPS. You can join this LAN game as a guest.").await;
            continue;
        }
        handle_message(&server, conn_id, &tx, m, lan_guest_only, local_admin, &ip).await;
    }

    server.detach(conn_id).await;
    server.outboxes.lock().await.remove(&conn_id);
    send_task.abort();
}

async fn handle_message(server: &Arc<Server>, conn_id: u64, tx: &mpsc::Sender<Arc<str>>, m: Value, lan_guest_only: bool, local_admin: bool, ip: &str) {
    let mtype = m.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if mtype == "renew_session" {
        let renewed = async {
            let player_id = server.clients.lock().await.get(&conn_id)?.player_id;
            let current_uid = server.game.lock().await.players.get(&player_id)?.account_uid.clone()?;
            let token = &m["idToken"];
            let expires = account::Accounts::token_expiry(token)?;
            let identity = server.accounts.identity(token).await.ok()??;
            if identity.uid != current_uid { return None; }
            let _moderation = server.moderation_gate.read().await;
            let legacy = server.accounts.moderation(&moderation::key(Some(&current_uid), None)).await.ok()?;
            let admin = moderation::account_admin(&server.accounts, &current_uid, identity.verified_email.as_deref(),
                identity.verified_admin_email, legacy.admin == Some(true)).await.ok()?;
            {
                let mut game = server.game.lock().await;
                let player = game.players.get_mut(&player_id)?;
                player.verified_email = identity.verified_email;
                let admin = admin || player.local_admin;
                game.set_admin(player_id, admin);
                let _ = tx.try_send(json!({"type":"admin_status","admin":admin}).to_string().into());
            }
            let mut clients = server.clients.lock().await;
            let session = clients.get_mut(&conn_id).filter(|session| session.player_id == player_id)?;
            session.expires_at_ms = Some(expires);
            Some(expires)
        }.await;
        let _ = tx.send(json!({"type": "session_renewed", "expiresAt": renewed}).to_string().into()).await;
        return;
    }
    let mut account = None;
    let mut verified_admin_email = false;
    let mut verified_email = None;
    let mut saved = SavedStats::default();
    if matches!(mtype, "join" | "list" | "profile" | "rename") && m.get("idToken").is_some() {
        let result = async {
            if let Some(identity) = server.accounts.identity(&m["idToken"]).await? {
                verified_admin_email = identity.verified_admin_email;
                verified_email = identity.verified_email;
                account = Some(identity.uid);
            }
            if let Some(uid) = &account {
                if mtype == "list" {
                    saved = server.accounts.load(uid).await?;
                }
            }

            Ok::<_, &str>(())
        }.await;
        if let Err(message) = result {
            let _ = tx.send(json!({"type":"error","message":message}).to_string().into()).await;
            return;
        }
    }

    if mtype == "list" {
        if account.is_none() && m["personal"] == true {
            if let Some((namespace, token)) = guest_profile(&m["guestStats"], lan_guest_only) {
                if !cloud::guests_ready().await {
                    return send_error(tx, "Guest stats are temporarily unavailable. Try again shortly.").await;
                }
                let key = format!("{namespace}:{token}");
                saved = server.stats.data.lock().await.get(&key).cloned().unwrap_or_default();
            }
        }
        let stats = (m["personal"] == true || account.is_some()).then_some(saved);
        let _ = tx.send(json!({ "type": "servers", "servers": server.list_servers().await, "stats": stats }).to_string().into()).await;
        return;
    }

    if mtype == "profile" || mtype == "rename" {
        let Some(uid) = &account else { return send_error(tx, "Sign in with Google first.").await; };
        let (mut current, mut at) = match server.accounts.profile(uid).await {
            Ok(v) => v,
            Err(e) => return send_error(tx, e).await,
        };
        if mtype == "rename" {
            let name = m["name"].as_str().unwrap_or("").trim().to_string();
            let now = now_ms();
            if !valid_name(&name) {
                return send_error(tx, "Name must start with a letter and use only letters, numbers, or _.").await;
            }
            if current.is_some() && now < at + NAME_COOLDOWN_MS {
                return send_error(tx, "You can only change your name once every day.").await;
            }
            if name_online(server, &name, current.as_deref()).await {
                return send_error(tx, "That name is being used by another player.").await;
            }
            match server.accounts.name_owner(&name).await {
                Ok(Some(owner)) if &owner != uid => return send_error(tx, "That name is already taken.").await,
                Err(e) => return send_error(tx, e).await,
                _ => {}
            }
            if let Err(e) = server.accounts.claim_name(uid, current.as_deref(), &name, now, verified_admin_email).await {
                return send_error(tx, e).await;
            }
            current = Some(name);
            at = now;
        }
        let next = if current.is_some() { at + NAME_COOLDOWN_MS } else { 0 };
        let _ = tx.send(json!({"type":"profile","name":current,"nextChange":next,"now":now_ms()}).to_string().into()).await;
        return;
    }

    if mtype == "all_stats" {
        let response = match server.leaderboard().await {
            Ok(players) => json!({ "type": "all_stats", "players": players }),
            Err(error) => json!({ "type": "all_stats", "error": error }),
        };
        let _ = tx.send(response.to_string().into()).await;
        return;
    }

    if mtype == "resume" {
        if server.clients.lock().await.contains_key(&conn_id) { return; }
        let _moderation = server.moderation_gate.read().await;
        if let Some(mut session) = server.take_session(m["resume"].as_str().unwrap_or("")).await {
            let player_id = session.player_id;
            let expired = session.expires_at_ms.is_some_and(|expires| expires <= now_ms());
            let mut g = server.game.lock().await;
            if expired {
                drop(g);
                server.remove_player(player_id).await;
            } else if g.players.contains_key(&player_id) {
                use base64::{engine::general_purpose::STANDARD, Engine};
                let parkour = g.players[&player_id].parkour;
                if m["parkour"].as_bool() == Some(parkour) &&
                    (parkour || m["mapRevision"].as_u64() == Some(g.map_revision)) {
                    if let (Some(epoch), Some(first), Some(encoded)) = (
                        m["movementEpoch"].as_u64().and_then(|n| u32::try_from(n).ok()),
                        m["firstSeq"].as_i64(),
                        m["movement"].as_str(),
                    ) {
                        if let Ok(bytes) = STANDARD.decode(encoded) {
                            g.recover_movement(player_id, epoch, first, &bytes);
                        }
                    }
                }
                let resumed = json!({"type":"resumed","expiresAt":session.expires_at_ms,"snapshotAfter":g.time}).to_string().into();
                let _ = tx.try_send(resumed);
                g.sync_parkour_player(player_id);
                analytics::resumed(player_id);
                drop(g);
                session.detached_until = None;
                server.clients.lock().await.insert(conn_id, session);
                return;
            }
        }
        let _ = tx.send(json!({"type":"resume_failed"}).to_string().into()).await;
        return;
    }

    if mtype == "join" {
        if server.clients.lock().await.contains_key(&conn_id) {
            return send_error(tx, "This connection has already joined.").await;
        }
        let server_id = m.get("server").and_then(Value::as_str).unwrap_or("");
        if !matches!(server_id, "kbffa" | "parkour") {
            return send_error(tx, "That server is unavailable.").await;
        }
        let (name, progress_key, expires_at_ms, guest_stats_key) = if let Some(uid) = account.as_deref() {
            let Some(expires) = account::Accounts::token_expiry(&m["idToken"]) else {
                return send_error(tx, "Google session expired. Sign in again.").await;
            };
            let name = match server.accounts.profile(uid).await {
                Ok((Some(name), _)) => name,
                Ok((None, _)) => {
                    let name = m["name"].as_str().unwrap_or("");
                    if !valid_name(name) {
                        return send_error(tx, "Name must start with a letter and use only letters, numbers, or _.").await;
                    }
                    if let Err(e) = server.accounts.claim_name(uid, None, name, now_ms(), verified_admin_email).await {
                        return send_error(tx, e).await;
                    }
                    name.to_owned()
                }
                Err(e) => return send_error(tx, e).await,
            };
            match server.accounts.name_owner(&name).await {
                Ok(Some(owner)) if owner == uid => {}
                Ok(_) => return send_error(tx, "This account does not own that player name.").await,
                Err(e) => return send_error(tx, e).await,
            }
            (name, format!("account-{uid}"), Some(expires), None)
        } else {
            let alias = m["name"].as_str().unwrap_or("");
            if !valid_name(alias) {
                return send_error(tx, "Name must start with a letter and use only letters, numbers, or _.").await;
            }
            if alias.eq_ignore_ascii_case("JonuMon") {
                return send_error(tx, "The JonuMon admin name is reserved.").await;
            }
            let Some((namespace, token)) = guest_profile(&m["guestStats"], lan_guest_only) else {
                return send_error(tx, "Guest profile missing. Refresh the page and try again.").await;
            };
            (alias.to_owned(), format!("{namespace}-token-{token}"), None, Some(format!("{namespace}:{token}")))
        };
        if guest_stats_key.is_some() && !cloud::guests_ready().await {
            return send_error(tx, "Guest stats are temporarily unavailable. Try again shortly.").await;
        }
        let _moderation = server.moderation_gate.read().await;
        let key = moderation::key(account.as_deref()
, guest_stats_key.as_deref());
        let account_stats = async {
            match account.as_deref() {
                Some(uid) => server.accounts.load(uid).await,
                None => Ok(SavedStats::default()),
            }
        };
        let guest_name_registered = async {
            if account.is_some() { return false; }
            let alias = m["name"].as_str().unwrap_or("");
            matches!(server.accounts.name_owner(alias).await, Ok(Some(_)))
        };
        let player_data = async {
            tokio::try_join!(account_stats, server.accounts.parkour_save(&progress_key))
        };
        let (state, player_data, guest_name_registered) =
            tokio::join!(server.accounts.moderation(&key), player_data, guest_name_registered);
        if guest_name_registered {
            return send_error(tx, "That name is registered. Sign in or choose a different guest name.").await;
        }
        let state = match state {
            Ok(state) if state.ban_until > now_ms() => {
                return send_error(tx, &moderation::ban_message(state.ban_until)).await;
            }
            Err(error) => return send_error(tx, error).await,
            Ok(state) => state,
        };
        let admin = match account.as_deref() {
            Some(uid) if !local_admin => match moderation::account_admin(&server.accounts, uid, verified_email.as_deref(),
                verified_admin_email, state.admin == Some(true)).await {
                    Ok(admin) => admin,
                    Err(error) => return send_error(tx, error).await,
                },
            _ => local_admin,
        };
        let cloud = match player_data {
            Ok((stats, cloud)) => { saved = stats; cloud }
            Err(error) => return send_error(tx, error).await,
        };
        {
            let mut g = server.game.lock().await;
            {
                let mut detached = server.detached.lock().await;
                let stale: Vec<_> = detached.iter().filter(|(_, session)| g.players.get(&session.player_id).is_some_and(|p|
                    (account.is_some() && p.account_uid == account) || (guest_stats_key.is_some() && p.guest_stats_key == guest_stats_key)))
                    .map(|(token, session)| (token.clone(), session.player_id)).collect();
                for (token, id) in stale {
                    detached.remove(&token);
                    if let Some(p) = g.players.get(&id) {
                        server.save_player_stats(p).await;
                        analytics::left(id, p);
                    }
                    g.remove_player(id);
                }
            }
            if g.players.values().any(|p| p.name.eq_ignore_ascii_case(&name) || (account.is_some() && p.account_uid == account) || (guest_stats_key.is_some() && p.guest_stats_key == guest_stats_key)) {
                drop(g);
                return send_error(tx, "This account or player name is already playing.").await;
            }
            if let Some(key) = &guest_stats_key {
                saved = server.stats.data.lock().await.get(key).cloned().unwrap_or_default();
            }
            let id = g.add_player(name.clone());
            let writer = (!server.accounts.uses_local_storage())
                .then(|| server.accounts.parkour_writer(progress_key.clone()));
            {
                let mut store = g.progress.lock().unwrap();
                let local = store.data.get(&progress_key).cloned();
                let latest = local.into_iter().chain(cloud.clone()).max_by_key(|s| s.revision);
                if let Some(saved) = latest {
                    if let Some(writer) = writer.as_ref().filter(|_| cloud.as_ref() != Some(&saved)) {
                        writer.send_replace(Some(saved.clone()));
                    }
                    if store.data.get(&progress_key) != Some(&saved) {
                        store.data.insert(progress_key.clone(), saved);
                        store.dirty = true;
                    }
                }
            }
            if let Some(p) = g.players.get_mut(&id) {
                p.progress_key = progress_key;
                p.rank = state.rank;
                p.verified_email = verified_email;
                p.admin = admin;
                p.local_admin = local_admin;
                p.guest_stats_key = guest_stats_key;
                p.progress_writer = writer;
                if let Some(uid) = &account {
                    p.account_uid = Some(uid.clone());
                    p.account_stats = Some(server.accounts.record(uid.clone(), name.clone(), saved.clone()));
                }
                p.stats.kills = saved.kills;
                p.stats.coins = saved.coins;
                p.stats.bounty = saved.bounty;
                p.stats.unlocked_blocks = saved.unlocked_blocks.clone();
                p.stats.unlocked_kill_msgs = saved.unlocked_kill_msgs.clone();
                p.stats.deaths = saved.deaths;
                p.stats.max_kill_streak = saved.max_kill_streak;
                p.stats.death_streak = saved.death_streak;
                p.stats.pearls_thrown = saved.pearls_thrown;
                p.stats.blocks_placed = saved.blocks_placed;
                p.kills = saved.kills;
                p.deaths = saved.deaths;
                p.death_streak = saved.death_streak;
            }
            if server_id == "parkour" { g.command(id, "/parkour"); }
            let resume_token = format!("{:032x}", rand::random::<u128>());
            let joined = json!({ "type": "joined", "resume": resume_token, "server": server_id, "playerId": id, "name": name,
                "accountId": account, "stats": saved, "admin": admin, "expiresAt": expires_at_ms,
                "arenaVersion": crate::kbffa::maps::arena_version() }).to_string().into();
            if tx.try_send(joined).is_err() {
                g.remove_player(id);
                return;
            }
            if let Some(p) = g.players.get(&id) {
                analytics::joined(id, p, ip);
                if !admin {
                    if let Some(key) = analytics::player_key(p) {
                        notify::player_joined(&key, &p.name, p.parkour, g.players.values().filter(|other| !other.is_bot).count());
                    }
                }
            }
            server.clients.lock().await.insert(conn_id, ClientSession { player_id: id, expires_at_ms, next_parkour_sync_ms: 0, resume_token, detached_until: None });
        }
        return;
    }

    let player_id = {
        let mut clients = server.clients.lock().await;
        let Some(session) = clients.get_mut(&conn_id) else { return; };
        if mtype == "parkour_sync" {
            let now = now_ms();
            if now < session.next_parkour_sync_ms { return; }
            session.next_parkour_sync_ms = now + 1000;
        }
        session.player_id
    };
    if mtype == "leave" {
        server.clients.lock().await.remove(&conn_id);
        server.remove_player(player_id).await;
        return;
    }
    if mtype == "parkour_sync" {
        server.game.lock().await.sync_parkour_player(player_id);
        return;
    }
    if mtype == "map_vote" {
        if let (Some(vote), Some(yes)) = (m["vote"].as_u64(), m["yes"].as_bool()) {
            let message = server.game.lock().await.cast_map_vote(player_id, vote, yes);
            if let Some(message) = message {
                let _ = tx.try_send(json!({"type":"command_result","message":message}).to_string().into());
            }
        }
        return;
    }
    if mtype == "chat" {
        if let Some(text) = m["text"].as_str() {
            let text: String = text.chars().take(256).filter(|c| *c != '\u{a7}').collect();
            let actor = server.game.lock().await.players.get(&player_id).map(analytics::actor);
            let vote = {
                let _moderation = server.moderation_gate.read().await;
                server.game.lock().await.map_vote_command(player_id, &text)
            };
            if let Some(reply) = vote {
                if let Some(a) = &actor { analytics::command(a, &text, true, reply.as_deref().unwrap_or("")); }
                if let Some(message) = reply {
                    let _ = tx.try_send(json!({"type":"command_result","message":message}).to_string().into());
                }
            } else if let Some(command) = moderation::Command::parse(&text) {
                let (ok, message) = match command {
                    Ok(command) => match moderation::execute(server, player_id, command).await {
                        Ok(message) => (true, message),
                        Err(error) => (false, error),
                    },
                    Err(usage) => (false, usage.to_owned()),
                };
                if let Some(a) = &actor { analytics::command(a, &text, ok, &message); }
                let result = json!({"type":"command_result","message":message}).to_string().into();
                let _ = tokio::time::timeout(std::time::Duration::from_secs(1), tx.send(result)).await;
            } else {
                let mut game = server.game.lock().await;
                if let Some(player) = game.players.get(&player_id) {
                    let command = text.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                    if command == "/tplvl" {
                        let args = text.trim_start().split_once(char::is_whitespace).map_or("", |(_, args)| args);
                        let (ok, message) = match game.teleport_to_parkour_level(player_id, args) {
                            Ok(level) => (true, format!("Teleported to Parkour level {level}.")),
                            Err(error) => (false, error.to_owned()),
                        };
                        if let Some(a) = &actor { analytics::command(a, &text, ok, &message); }
                        let _ = tx.try_send(json!({"type":"command_result","message":message}).to_string().into());
                        return;
                    }
                    if !command.starts_with('/') || matches!(command.as_str(), "/kbffa" | "/parkour")
                        || (player.admin && matches!(command.as_str(), "/hub" | "/lobby")) {
                        game.command(player_id, &text);
                        if let Some(a) = &actor {
                            if command.starts_with('/') { analytics::command(a, &text, true, ""); } else { analytics::chat(a, &text); }
                        }
                    } else {
                        if let Some(a) = &actor { analytics::command(a, &text, false, "Unknown command."); }
                        let _ = tx.try_send(json!({"type":"command_result","message":"Unknown command."}).to_string().into());
                    }
                }
            }
        }
        return;
    }
    let mut g = server.game.lock().await;
    if mtype == "map_editor" {
        let Some(player) = g.players.get(&player_id).filter(|player| player.creative) else { return; };
        let parkour = player.parkour;
        if m["parkour"].as_bool() != Some(parkour)
            || (!parkour && m["mapRevision"].as_u64() != Some(g.map_revision)) { return; }
        let slot = m["slot"].as_u64().filter(|&slot| slot < 9).map_or(player.slot, |slot| slot as usize);
        let selected = match m["action"].as_str() {
            Some("palette") => {
                let message = json!({"type":"editor_palette","parkour":parkour,"blocks":g.editor_palette(parkour)});
                drop(g);
                let _ = tx.try_send(message.to_string().into());
                return;
            }
            Some("select") => m["block"].as_u64().and_then(|id| u16::try_from(id).ok())
                .and_then(|block| g.select_editor_block(player_id, block, slot)),
            Some(action @ ("pick" | "break" | "place" | "replace")) => {
                m["yaw"].as_f64().zip(m["pitch"].as_f64())
                    .and_then(|(yaw, pitch)| g.edit_map(player_id, action, yaw, pitch, slot))
            }
            _ => None,
        };
        drop(g);
        if let Some((slot, block)) = selected {
            let result = json!({"type":"editor_selection","slot":slot,"block":block,"parkour":parkour}).to_string().into();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), tx.send(result)).await;
        }
        return;
    }
    if mtype == "get_skin" {
        let target = m["playerId"].as_u64().and_then(|id| g.players.get(&id));
        let requester = g.players.get(&player_id);
        if let (Some(target), Some(requester)) = (target, requester) {
            if target.parkour == requester.parkour && target.visible_to(Some(requester)) {
                let response = json!({
                    "type": "skin", "playerId": target.id,
                    "revision": target.skin_revision, "pixels": target.skin
                });
                drop(g);
                let _ = tx.send(response.to_string().into()).await;
            }
        }
        return;
    }
    if mtype == "input" && m.get("mapRevision").and_then(Value::as_u64) != Some(g.map_revision) {
        return;
    }
    let p = match g.players.get_mut(&player_id) {
        Some(p) => p,
        None => return,
    };

    if mtype == "set_skin" {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let skin = match m.get("pixels") {
            Some(Value::Null) => None,
            Some(Value::String(data)) if data.len() == 21848 => {
                if !STANDARD.decode(data).is_ok_and(|bytes| bytes.len() == 64 * 64 * 4) {
                    return;
                }
                Some(data.clone())
            }
            _ => return,
        };
        if p.skin != skin {
            p.skin = skin;
            p.skin_revision = p.skin_revision.wrapping_add(1).max(1);
        }
        return;
    }

    if mtype == "input" {
        let num = |k: &str, d: f64| m.get(k).and_then(|v| v.as_f64()).filter(|v| v.is_finite()).unwrap_or(d);
        let flag = |k: &str| m.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let int = |k: &str| m.get(k).and_then(|v| v.as_i64());
        let target = match m.get("target") {
            Some(t) if t.is_object() => {
                let c = |k: &str| i32::try_from(t.get(k)?.as_i64()?).ok();
                match (c("x"), c("y"), c("z")) {
                    (Some(x), Some(y), Some(z)) => Some(game::BlockTarget {
                        x,
                        y,
                        z,
                        nx: c("nx").unwrap_or(0).clamp(-1, 1),
                        ny: c("ny").unwrap_or(0).clamp(-1, 1),
                        nz: c("nz").unwrap_or(0).clamp(-1, 1),
                    }),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(seq) = int("seq").filter(|seq| (1..=9_007_199_254_740_991).contains(seq)) else { return; };
        if seq <= p.queue.back().map_or(p.input_ack, |r| r.seq) { return; }
        let half_pi = std::f64::consts::PI / 2.0;
        let attack = flag("attack");
        let attack_view = m.get("attackView").filter(|_| attack).and_then(|view| {
            let number = |key: &str| view[key].as_f64().filter(|n| n.is_finite());
            Some(game::AttackView {
                tick: view["tick"].as_i64()?,
                blend: number("blend")?.clamp(0.0, 1.0),
                yaw: number("yaw")?.rem_euclid(std::f64::consts::TAU),
                pitch: number("pitch")?.clamp(-half_pi, half_pi),
            })
        });
        let rec = game::InputRec {
            seq,
            fwd: num("fwd", 0.0).clamp(-1.0, 1.0),
            strafe: num("strafe", 0.0).clamp(-1.0, 1.0),
            jump: flag("jump"),
            toggle_flight: flag("toggleFlight"),
            spectator_speed: int("spectatorSpeed").map_or(p.spectator_speed, |speed| speed.clamp(0, 10) as u8),
            sneak: flag("sneak"),
            chat_typing: flag("chatTyping"),
            swim: flag("swim"),
            yaw: num("yaw", p.yaw).rem_euclid(std::f64::consts::TAU),
            pitch: num("pitch", p.pitch).clamp(-half_pi, half_pi),
            slot: match int("slot") {
                Some(s) if (0..9).contains(&s) => s as usize,
                _ => p.slot,
            },
            sprint: flag("sprint"),
            stop_sprint: flag("stopSprint"),
            attack,
            attack_view,
            use_held: flag("useHeld"),
            use_click: flag("useClick"),
            place_seq: int("placeSeq").unwrap_or(p.place_seq),
            target,
        };
        while p.queue.len() >= 4 + p.lag_credit as usize {
            p.queue.pop_front();
        }
        p.queue.push_back(rec);
    }

    if p.spectator { return; }
    if mtype == "loadout" {
        if let Some(h) = m.get("hotbar").and_then(|v| v.as_str()).and_then(game::parse_hotbar) {
            p.hotbar = h;
            p.bow_ticks = -1;
        }
        if let Some(b) = m.get("block").and_then(|v| v.as_str()).and_then(game::choose_block) {
            if b == crate::blocks::id_of("sandstone") || p.stats.unlocked_blocks.contains(&b) {
                p.block = b;
            }
        }
        if let Some(c) = m.get("killMsg").and_then(Value::as_u64) {
            if c == 0 || p.stats.unlocked_kill_msgs.contains(&(c as u8)) {
                p.kill_msg = c as u8;
            }
        }
    }
    if mtype == "buy_kill_msg" {
        if let Some(c) = m.get("category").and_then(Value::as_u64).filter(|&c| c <= 255) {
            if p.buy_kill_msg(c as u8) {
                server.save_player_stats(p).await;
                let _ = tx.try_send(json!({"type":"kill_msg_purchase","category":c,"stats":p.stats}).to_string().into());
            } else {
                let _ = tx.try_send(json!({"type":"kill_msg_purchase","error":format!("You need {} coins.", game::KILL_MSG_PRICE)}).to_string().into());
            }
        }
    }
    if mtype == "buy_block" {
        if let Some(name) = m.get("block").and_then(Value::as_str) {
            if let Some(id) = game::choose_block(name) {
                if p.buy_block(id) {
                    server.save_player_stats(p).await;
                    let _ = tx.try_send(json!({"type":"block_purchase","block":name,"stats":p.stats}).to_string().into());
                } else {
                    let _ = tx.try_send(json!({"type":"block_purchase","error":"You need 100 coins."}).to_string().into());
                }
            }
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

// Returns whether the connection is confined to the opt-in LAN guest mode.
fn websocket_access(headers: &hyper::HeaderMap, peer: std::net::IpAddr, lan_host: Option<&str>) -> Option<bool> {
    let host = headers.get("host")?.to_str().ok()?;
    let origin: hyper::Uri = headers.get("origin")?.to_str().ok()?.parse().ok()?;
    let authority = origin.authority()?;
    if !authority.as_str().eq_ignore_ascii_case(host) || origin.path() != "/" || origin.query().is_some() {
        return None;
    }
    if lan_host == Some(host) {
        return (origin.scheme_str() == Some("http")
            && matches!(peer, std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_loopback()))
            .then_some(true);
    }
    match origin.scheme_str() {
        Some("https") => Some(false),
        Some("http") if peer.is_loopback() && matches!(authority.host(), "localhost" | "127.0.0.1" | "[::1]") => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn configured_lan_origin_only_allows_private_peers_in_guest_mode() {
        let host = "192.168.1.20:3000";
        let mut headers = hyper::HeaderMap::new();
        headers.insert("host", host.parse().unwrap());
        headers.insert("origin", "http://192.168.1.20:3000".parse().unwrap());
        let private = "192.168.1.25".parse().unwrap();
        assert_eq!(websocket_access(&headers, private, Some(host)), Some(true));
        assert_eq!(websocket_access(&headers, private, None), None);
        assert_eq!(websocket_access(&headers, "203.0.113.5".parse().unwrap(), Some(host)), None);
        headers.insert("origin", "https://192.168.1.20:3000".parse().unwrap());
        assert_eq!(websocket_access(&headers, private, Some(host)), None);
    }

    #[test]
    fn websocket_requires_a_matching_secure_origin_or_loopback() {
        for (host, origin, allowed) in [
            ("localhost:3000", Some("http://localhost:3000"), true),
            ("game.example", Some("https://game.example"), true),
            ("game.example", Some("https://other.example"), false),
            ("game.example", Some("http://game.example"), false),
            ("game.example", None, false),
        ] {
            let mut headers = hyper::HeaderMap::new();
            headers.insert("host", host.parse().unwrap());
            if let Some(origin) = origin { headers.insert("origin", origin.parse().unwrap()); }
            assert_eq!(websocket_access(&headers, "127.0.0.1".parse().unwrap(), None).is_some(), allowed, "{host}: {origin:?}");
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn disconnect_waiting_for_game_does_not_block_the_client_registry() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut game = Game::new();
    let player_id = game.add_player("DisconnectingPlayer".into());
    let server = Arc::new(Server {
        accounts: Arc::new(account::Accounts::new()),
        stats: StatsStore::load(&root).await,
        root,
        game: Mutex::new(game),
        moderation_gate: RwLock::new(()),
        clients: Mutex::new(HashMap::from([(1, ClientSession {
            player_id,
            expires_at_ms: None,
            next_parkour_sync_ms: 0,
            resume_token: "test-session".into(),
            detached_until: None,
        })])),
        outboxes: Mutex::new(HashMap::new()),
        detached: Mutex::new(HashMap::new()),
        next_conn_id: AtomicU64::new(2),
    });
    let game = server.game.lock().await;
    let mut disconnect = std::pin::pin!(server.detach(1));
    assert!(futures_util::poll!(&mut disconnect).is_pending());
    assert!(server.clients.try_lock().is_ok());
    drop(game);
    disconnect.await;
    assert_eq!(server.take_session("test-session").await.unwrap().player_id, player_id);
}

async fn serve_static(root: PathBuf, req: Request<hyper::body::Incoming>) -> Result<Response<Full<Bytes>>, std::io::Error> {
    let url_path = req.uri().path();
    let host = req.headers().get("host").and_then(|value| value.to_str().ok()).unwrap_or("");
    let admin_host = admin::is_admin_host(host);
    let local_host = admin::is_local_host(host);
    if local_host && url_path == "/admin" {
        return Ok(Response::builder().status(301).header("location", "/admin/").body(Full::new(Bytes::new())).unwrap());
    }
    let home = if matches!(host, "rnaserver.me" | "www.rnaserver.me") { "home.html" } else { "index.html" };
    let admin_rel;
    let rel = if admin_host {
        admin_rel = if url_path == "/" { "admin/index.html".to_owned() } else { format!("admin/{}", url_path.trim_start_matches('/')) };
        admin_rel.as_str()
    } else if local_host && matches!(url_path, "/admin" | "/admin/") {
        "admin/index.html"
    } else if url_path == "/" {
        home
    } else {
        url_path.trim_start_matches('/')
    };
    let decoded = percent_decode(rel);
    if decoded.split('/').any(|part| part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']))
        || (decoded.starts_with("admin/") && !admin_host && !local_host) {
        return Ok(Response::builder().status(404).body(Full::new(Bytes::new())).unwrap());
    }
    let use_disk = cfg!(debug_assertions) || std::env::var_os("VERCEL").is_none();
    let bytes = if use_disk {
        let file = if decoded == "index.html" || decoded.starts_with("src/") {
            root.join(&decoded)
        } else {
            root.join("public").join(&decoded)
        };
        tokio::fs::read(file).await.ok().map(Bytes::from)
    } else {
        None
    };
    match bytes.or_else(|| bundled_asset(&decoded).map(Bytes::from_static)) {
        Some(bytes) => {
            let mime = mime_guess::from_path(&decoded).first_or_octet_stream();
            let mut builder = Response::builder().status(200).header("content-type", mime.to_string());
            let mut bytes = bytes;
            if decoded.starts_with("admin/") {
                builder = builder.header("cache-control", "no-store").header("x-frame-options", "DENY")
                    .header("x-content-type-options", "nosniff").header("referrer-policy", "no-referrer");
            } else if !use_disk && matches!(*req.method(), hyper::Method::GET | hyper::Method::HEAD) {
                // Release assets are fixed for the lifetime of a Vercel deployment.
                builder = builder
                    .header("cache-control", "public, max-age=0, must-revalidate")
                    .header("vercel-cdn-cache-control", "public, s-maxage=31536000");
                if let Some(gzip) = bundled_gzip(&decoded) {
                    builder = builder.header("vary", "Accept-Encoding");
                    if accepts_gzip(req.headers()) {
                        builder = builder.header("content-encoding", "gzip");
                        bytes = Bytes::from_static(gzip);
                    }
                }
            }
            builder = builder.header("content-length", bytes.len());
            if req.method() == hyper::Method::HEAD {
                bytes = Bytes::new();
            }
            Ok(builder.body(Full::new(bytes)).unwrap())
        }
        None => Ok(Response::builder().status(404).header("vercel-cdn-cache-control", "public, s-maxage=3600").body(Full::new(Bytes::from("File not found"))).unwrap()),
    }
}

fn accepts_gzip(headers: &hyper::HeaderMap) -> bool {
    headers.get_all(hyper::header::ACCEPT_ENCODING).iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|entry| {
            let (coding, weight) = entry.split_once(';').unwrap_or((entry, "q=1"));
            coding.trim().eq_ignore_ascii_case("gzip")
                && weight.trim().split_once('=').is_some_and(|(key, value)| {
                    key.trim().eq_ignore_ascii_case("q")
                        && value.trim().parse::<f32>().is_ok_and(|q| q > 0.0 && q <= 1.0)
                })
        })
}

fn percent_decode(s: &str) -> String {
    let path_only = s.split('?').next().unwrap_or(s);
    match urlencoding_decode(path_only) {
        Some(d) => d,
        None => path_only.to_string(),
    }
}

fn urlencoding_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let byte = u8::from_str_radix(hex, 16).ok()?;
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[tokio::main]
async fn main() {
    let root = std::env::var_os("KBFFA_ROOT").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
    });
    let stats = StatsStore::load(&root).await;
    stats.spawn_save_loop();
    analytics::init(&root);
    let progress = progress::load(&root);
    progress::spawn_save_loop(progress.clone());

    let mut game = Game::new();
    game.enable_bots();
    game.progress = progress;
    let arena_edits_path = root.join("data").join("arena-edits.json");
    let arena_edits = match tokio::fs::read_to_string(&arena_edits_path).await {
        Ok(edits) => edits,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => include_str!("../../data/arena-edits.json").to_owned(),
        Err(error) => panic!("Could not read arena edits: {error}"),
    };
    game.load_arena_edits(&arena_edits).expect("read saved arena edits");
    game.align_to_clock();
    game.run_bot();
    let save_arena_edits = std::env::var_os("VERCEL").is_none();

    let server = Arc::new(Server {
        accounts: Arc::new(account::Accounts::for_server(&root).await.expect("open account storage")),
        root: root.clone(),
        game: Mutex::new(game),
        moderation_gate: RwLock::new(()),
        clients: Mutex::new(HashMap::new()),
        outboxes: Mutex::new(HashMap::new()),
        detached: Mutex::new(HashMap::new()),
        stats,
        next_conn_id: AtomicU64::new(1),
    });

    if server.accounts.uses_local_storage() {
        analytics::spawn_flush();
    } else {
        cloud::start(server.accounts.clone(), server.stats.clone());
    }

    {
        let server = server.clone();
        tokio::spawn(async move {
            let mut interval
 = tokio::time::interval(tokio::time::Duration::from_millis(config::TICK_MS));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                {
                    let snapshot_values;
                    let private_snapshots: HashMap<u64, Arc<str>>;
                    let parkour_ids: std::collections::HashSet<u64>;
                    {
                        let mut g = server.game.lock().await;
                        g.update();
                        if save_arena_edits && g.arena_edits_dirty && g.time % config::TPS as i64 == 0 {
                            let result = async {
                                let json = g.arena_edits_json().map_err(std::io::Error::other)?;
                                let temp = arena_edits_path.with_extension("tmp");
                                tokio::fs::write(&temp, json + "\n").await?;
                                tokio::fs::rename(temp, &arena_edits_path).await
                            }.await;
                            match result {
                                Ok(()) => g.arena_edits_dirty = false,
                                Err(error) => eprintln!("Could not save arena edits: {error}"),
                            }
                        }
                        for p in g.players.values_mut() {
                            p.stats.kills = p.kills;
                            p.stats.deaths = p.deaths;
                            p.stats.death_streak = p.death_streak;
                        }
                        for p in g.players.values() {
                            server.save_player_stats(p).await;
                        }
                        analytics::tick(&g);
                        if g.players.values().all(|player| player.is_bot) {
                            g.events.clear();
                            continue;
                        }
                        parkour_ids = g.players.values().filter(|p| p.parkour).map(|p| p.id).collect();
                        snapshot_values = [false, true].map(|w| Arc::<str>::from(serialize::serialize_snapshot(&g, w).to_string()));
                        private_snapshots = g.players.values().filter(|p| p.hidden())
                            .map(|p| (p.id, Arc::from(serialize::serialize_snapshot_for(&g, p.parkour, Some(p.id)).to_string())))
                            .collect();
                        g.events.clear();
                    }
                    let clients = server.clients.lock().await;
                    let outboxes = server.outboxes.lock().await;
                    for (conn_id, session) in clients.iter() {
                        if let Some(tx) = outboxes.get(conn_id) {
                            let snapshot = private_snapshots.get(&session.player_id)
                                .unwrap_or(&snapshot_values[parkour_ids.contains(&session.player_id) as usize]);
                            let _ = tx.try_send(snapshot.clone());
                        }
                    }
                }
            }
        });
    }

    let addr: SocketAddr = format!("0.0.0.0:{}", std::env::var("PORT").unwrap_or_else(|_| "3000".to_string())).parse().unwrap();
    let listener = TcpListener::bind(addr).await.unwrap();
    println!("KBFFA multiplayer server listening on http://localhost:{}", addr.port());

    loop {
        let (stream, peer) = listener.accept().await.unwrap();
        let _ = stream.set_nodelay(true);
        let io = TokioIo::new(stream);
        let server = server.clone();
        tokio::spawn(async move {
            let service = service_fn(move |req: Request<hyper::body::Incoming>| {
                let server = server.clone();
                async move {
                    server.accounts.observe_request(req.headers());
                    if req.uri().path().starts_with("/admin-api/") {
                        return admin::handle(server.clone(), req, peer.ip()).await;
                    }
                    if req.uri().path() == "/account/keepalive" {
                        return Ok::<_, std::io::Error>(Response::builder().status(204).header("cache-control","no-store").body(Full::new(Bytes::new())).unwrap());
                    }
                    if req.uri().path() == "/ws" && hyper_tungstenite::is_upgrade_request(&req) {
                        let client_ip = admin::client_ip(req.headers(), peer.ip());
                        let compress = req.uri().query() == Some("z=2");
                        let lan_host = std::env::var("KBFFA_LAN_HOST").ok();
                        let Some(lan_guest_only) = websocket_access(req.headers(), peer.ip(), lan_host.as_deref()) else {
                            return Ok(Response::builder().status(403).body(Full::new(Bytes::new())).unwrap());
                        };
                        let localhost = peer.ip().is_loopback()
                            && req.headers().get("origin").and_then(|value| value.to_str().ok())
                                .and_then(|origin| origin.parse::<hyper::Uri>().ok())
                                .and_then(|origin| origin.host().map(|host| {
                                    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
                                }))
                                .unwrap_or(false);
                        let local_admin = server.accounts.uses_local_storage()
                            && (localhost || (lan_guest_only
                                && std::env::var("KBFFA_LOCAL_ADMIN").as_deref() == Ok("1")));
                        match hyper_tungstenite::upgrade(req, Some(tokio_tungstenite::tungstenite::protocol::WebSocketConfig { max_message_size: Some(24 * 1024), max_frame_size: Some(24 * 1024), ..Default::default() })) {
                            Ok((response, ws_fut)) => {
                                let server = server.clone();
                                tokio::spawn(async move {
                                    if let Ok(ws_stream) = ws_fut.await {
                                        handle_ws(server, ws_stream, lan_guest_only, local_admin, client_ip, compress).await;
                                    }
                                });
                                Ok::<_, std::io::Error>(response.map(|_| Full::new(Bytes::new())))
                            }
                            Err(_) => Ok(Response::builder().status(400).body(Full::new(Bytes::new())).unwrap()),
                        }
                    } else {
                        serve_static(server.root.clone(), req).await
                    }
                }
            });
            let _ = http1::Builder::new().serve_connection(io, service).with_upgrades().await;
        });
    }
}
