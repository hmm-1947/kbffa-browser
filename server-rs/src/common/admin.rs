use crate::stats::SavedStats;
use crate::{account, analytics, moderation, now_ms, Server};
use hmac::{Hmac, Mac};
use sha2::Sha256;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::{HeaderMap, Method, Request, Response};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, OnceLock};

type Resp = Response<Full<Bytes>>;

const DEFAULT_ADMIN_HOST: &str = "adminonlyallowed.rnaserver.me";
const SESSION_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const COOKIE: &str = "kb_admin";
const MAX_FAILS: u32 = 8;
const LOCKOUT_MS: i64 = 15 * 60 * 1000;


fn fails() -> &'static Mutex<HashMap<String, (u32, i64)>> {
    static FAILS: OnceLock<Mutex<HashMap<String, (u32, i64)>>> = OnceLock::new();
    FAILS.get_or_init(Default::default)
}

fn bare_host(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    match host.rsplit_once(':') {
        Some((name, port)) if !name.is_empty() && port.bytes().all(|c| c.is_ascii_digit()) => name.to_owned(),
        _ => host,
    }
}

pub fn is_admin_host(host: &str) -> bool {
    let host = bare_host(host);
    if host == DEFAULT_ADMIN_HOST {
        return true;
    }
    std::env::var("KBFFA_ADMIN_HOSTS").is_ok_and(|extra| {
        extra.split(',').any(|candidate| !candidate.trim().is_empty() && candidate.trim().eq_ignore_ascii_case(&host))
    })
}

pub fn is_local_host(host: &str) -> bool {
    matches!(bare_host(host).as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

fn host_allowed(host: &str) -> bool {
    is_admin_host(host) || is_local_host(host)
}

fn proxied(headers: &HeaderMap) -> bool {
    ["x-forwarded-for", "cf-connecting-ip", "x-real-ip", "forwarded", "x-forwarded-host"].iter().any(|name| headers.contains_key(*name))
}

pub fn client_ip(headers: &HeaderMap, peer: IpAddr) -> String {
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty());
    header("cf-connecting-ip")
        .or_else(|| header("x-forwarded-for").and_then(|v| v.split(',').next()).map(str::trim))
        .or_else(|| header("x-real-ip"))
        .map(|ip| ip.chars().take(64).collect())
        .unwrap_or_else(|| peer.to_string())
}

fn response(status: u16, content_type: &str, body: Bytes, cookie: Option<String>) -> Resp {
    let mut builder = Response::builder()
        .status(status)
        .header("content-type", content_type)
        .header("cache-control", "no-store")
        .header("x-content-type-options", "nosniff")
        .header("x-frame-options", "DENY")
        .header("referrer-policy", "no-referrer");
    if let Some(cookie) = cookie {
        builder = builder.header("set-cookie", cookie);
    }
    builder.body(Full::new(body)).unwrap()
}

fn json_response(status: u16, body: &Value, cookie: Option<String>) -> Resp {
    response(status, "application/json; charset=utf-8", Bytes::from(body.to_string()), cookie)
}

fn error(status: u16, message: &str) -> Resp {
    json_response(status, &json!({"error": message}), None)
}

fn cookie_value(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("cookie")?.to_str().ok()?;
    raw.split(';').find_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == COOKIE).then(|| value.to_owned())
    })
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= (*a.get(i).unwrap_or(&0) ^ *b.get(i).unwrap_or(&0)) as usize;
    }
    diff == 0
}

fn password() -> Option<String> {
    std::env::var("KBFFA_ADMIN_PASSWORD").ok().filter(|p| p.len() >= 10)
}

fn is_local_admin(server: &Server, headers: &HeaderMap, host: &str, peer: IpAddr) -> bool {
    server.accounts.uses_local_storage() && is_local_host(host) && peer.is_loopback() && !proxied(headers)
}

async fn authorize(server: &Server, headers: &HeaderMap, host: &str, peer: IpAddr) -> Result<Option<(String, Option<i64>)>, ()> {
    if is_local_admin(server, headers, host, peer) {
        return Ok(Some(("local-admin".into(), None)));
    }
    let Some(token) = cookie_value(headers) else { return Ok(None) };
    let Some((email, expires)) = read_session(secret(server).await?, &token) else { return Ok(None) };
    if email == "password-login" {
        if password().is_none() {
            return Ok(None);
        }
    } else {
        let Some(key) = moderation::email_key_for_index(&email) else { return Ok(None) };
        if server.accounts.moderation(&key).await.map_err(|_| ())?.admin == Some(false) {
            return Ok(None);
        }
    }
    Ok(Some((email, Some(expires))))
}

fn query(uri: &hyper::Uri) -> HashMap<String, String> {
    uri.query().unwrap_or("").split('&').filter_map(|pair| {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k.is_empty() {
            return None;
        }
        Some((crate::urlencoding_decode(&k.replace('+', " "))?, crate::urlencoding_decode(&v.replace('+', " "))?))
    }).collect()
}

fn param<'a>(params: &'a HashMap<String, String>, name: &str) -> &'a str {
    params.get(name).map(String::as_str).unwrap_or("")
}
async fn read_json(req: Request<hyper::body::Incoming>) -> Option<Value> {
    let bytes = Limited::new(req.into_body(), 16 * 1024).collect().await.ok()?.to_bytes();
    serde_json::from_slice(&bytes).ok()
}

fn new_secret() -> String {
    format!("{:032x}{:032x}", rand::random::<u128>(), rand::random::<u128>())
}

async fn shared_secret(server: &Server) -> Result<Vec<u8>, ()> {
    let read = || async { server.accounts.blob_get("kbffaAdmin", "session-secret").await.map_err(|_| ()) };
    if let Some(saved) = read().await?.filter(|s| s.len() >= 32) {
        return Ok(saved.into_bytes());
    }
    server.accounts.blob_put("kbffaAdmin", "session-secret", &new_secret()).await.map_err(|_| ())?;
    read().await?.filter(|s| s.len() >= 32).map(String::into_bytes).ok_or(())
}

async fn secret(server: &Server) -> Result<&'static [u8], ()> {
    static SECRET: tokio::sync::OnceCell<Vec<u8>> = tokio::sync::OnceCell::const_new();
    SECRET.get_or_try_init(|| async {
        if let Some(value) = std::env::var("KBFFA_ADMIN_SECRET").ok().filter(|v| v.len() >= 32).or_else(password) {
            return Ok(value.into_bytes());
        }
        if !server.accounts.uses_local_storage() {
            return shared_secret(server).await;
        }
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/admin-secret");
        if let Ok(saved) = std::fs::read(&path) {
            if saved.len() >= 32 {
                return Ok(saved);
            }
        }
        let fresh = new_secret().into_bytes();
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(&path, &fresh);
        Ok(fresh)
    }).await.map(Vec::as_slice)
}

fn signer(key: &[u8], payload: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("hmac key");
    mac.update(payload.as_bytes());
    mac
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

fn read_session(key: &[u8], token: &str) -> Option<(String, i64)> {
    let (payload, signature) = token.rsplit_once('.')?;
    signer(key, payload).verify_slice(&from_hex(signature)?).ok()?;
    let (expires, email) = payload.split_once('.')?;
    let expires = expires.parse::<i64>().ok()?;
    if expires <= now_ms() {
        return None;
    }
    Some((String::from_utf8(from_hex(email)?).ok()?, expires))
}

fn new_session(key: &[u8], email: &str, host: &str) -> String {
    let payload = format!("{}.{}", now_ms() + SESSION_MS, to_hex(email.as_bytes()));
    let token = format!("{payload}.{}", to_hex(&signer(key, &payload).finalize().into_bytes()));
    let secure = if is_local_host(host) { "" } else { "; Secure" };
    let cookie = format!("{COOKIE}={token}; HttpOnly; SameSite=Strict; Path=/{secure}; Max-Age={}", SESSION_MS / 1000);
    cookie
}

async fn login(server: &Server, req: Request<hyper::body::Incoming>, host: &str, ip: &str) -> Resp {
    let now = now_ms();
    if fails().lock().unwrap().get(ip).is_some_and(|(count, until)| *count >= MAX_FAILS && *until > now) {
        return error(429, "Too many failed attempts. Try again later.");
    }
    let Some(body) = read_json(req).await else { return error(400, "Invalid request.") };
    let fail = |email: &str, method: &str, message: &str| {
        let mut map = fails().lock().unwrap();
        let entry = map.entry(ip.to_owned()).or_insert((0, 0));
        if entry.1 < now { *entry = (0, 0); }
        entry.0 += 1;
        entry.1 = now + LOCKOUT_MS;
        drop(map);
        analytics::panel_login(email, false, ip, method);
        error(403, message)
    };
    let unavailable = "Sign-in storage is busy. Please try again.";
    let Ok(key) = secret(server).await else { return error(503, unavailable) };
    if let Some(token) = body["idToken"].as_str() {
        let identity = match server.accounts.identity(&json!(token)).await {
            Ok(Some(identity)) => identity,
            Ok(None) => return fail("", "google", "Sign in with Google."),
            Err(message) => return error(401, message),
        };
        let Some(email) = identity.verified_email.clone() else {
            return fail("", "google", "This Google account has no verified email.");
        };
        let legacy_key = moderation::key(Some(identity.uid.as_str()), None);
        let (legacy, by_email) = tokio::join!(
            server.accounts.moderation(&legacy_key),
            moderation::account_admin(&server.accounts, &identity.uid, Some(email.as_str()), identity.verified_admin_email, false),
        );
        let Ok(mut admin) = by_email else { return error(503, unavailable) };
        if !admin {
            let Ok(legacy) = legacy else { return error(503, unavailable) };
            if legacy.admin == Some(true) {
                let Ok(granted) = moderation::account_admin(&server.accounts, &identity.uid, Some(email.as_str()), identity.verified_admin_email, true).await else {
                    return error(503, unavailable);
                };
                admin = granted;
            }
        }
        if !admin {
            return fail(&email, "google", "This Google account is not an administrator.");
        }
        let cookie = new_session(key, &email, host);
        fails().lock().unwrap().remove(ip);
        analytics::panel_login(&email, true, ip, "google");
        return json_response(200, &json!({"ok": true, "email": email}), Some(cookie));
    }
    if let (Some(given), Some(expected)) = (body["password"].as_str(), password()) {
        if !constant_eq(given.as_bytes(), expected.as_bytes()) {
            return fail("password", "password", "Wrong password.");
        }
        let cookie = new_session(key, "password-login", host);
        fails().lock().unwrap().remove(ip);
        analytics::panel_login("password-login", true, ip, "password");
        return json_response(200, &json!({"ok": true, "email": "password-login"}), Some(cookie));
    }
    error(400, "Invalid request.")
}

fn stats_json(stats: &SavedStats) -> Value {
    json!({
        "kills": stats.kills, "deaths": stats.deaths,
        "kd": if stats.deaths > 0 { stats.kills as f64 / stats.deaths as f64 } else { stats.kills as f64 },
        "coins": stats.coins, "bounty": stats.bounty, "maxStreak": stats.max_kill_streak,
        "pearls": stats.pearls_thrown, "blocks": stats.blocks_placed,
        "blocksUnlocked": stats.unlocked_blocks.len(), "killMsgsUnlocked": stats.unlocked_kill_msgs.len(),
    })
}

fn guest_label(key: &str) -> String {
    let token = key.rsplit(':').next().unwrap_or("");
    if token.len() == 32 && token.bytes().all(|c| c.is_ascii_hexdigit()) {
        let bytes: Vec<u8> = (0..16).filter_map(|i| u8::from_str_radix(&token[i * 2..i * 2 + 2], 16).ok()).collect();
        let name: Vec<u8> = bytes.iter().copied().take_while(|b| *b != 0).collect();
        if name.len() >= 3 && bytes[name.len()..].iter().all(|b| *b == 0) && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_') {
            return String::from_utf8_lossy(&name).into_owned();
        }
    }
    format!("Guest {}", &token[..token.len().min(6)])
}

struct LiveRow {
    stats: SavedStats,
    invisible: bool,
}

async fn live_map(server: &Server) -> HashMap<String, LiveRow> {
    let game = server.game.lock().await;
    game.players.values().filter(|p| !p.is_bot).filter_map(|p| {
        let key = analytics::player_key(p)?;
        Some((key, LiveRow { stats: SavedStats::from(&p.stats), invisible: p.hidden() }))
    }).collect()
}

async fn merged_players(server: &Server) -> Vec<Value> {
    let registered: HashMap<String, (String, SavedStats)> = server.accounts.leaderboard().await.unwrap_or_default()
        .into_iter().map(|(uid, name, stats)| (format!("account-{uid}"), (name, stats))).collect();
    let guests = server.stats.data.lock().await.clone();
    let live = live_map(server).await;

    let mut out: HashMap<String, Value> = HashMap::new();
    for profile in analytics::profiles() {
        out.insert(profile.key.clone(), analytics::profile_json(&profile));
    }
    for (key, (name, _)) in &registered {
        out.entry(key.clone()).or_insert_with(|| json!({
            "key": key, "name": name, "names": [name], "email": null, "uid": key.strip_prefix("account-"),
            "guest": false, "firstSeen": null, "lastSeen": null, "sessions": 0, "playtimeMs": 0,
            "ips": [], "chats": 0, "cmds": 0, "adminCmds": 0, "srv": null, "admin": false,
        }));
    }
    let mut guest_stats: HashMap<String, SavedStats> = HashMap::new();
    for (token, stats) in guests {
        if token.starts_with("guest:") || token.starts_with("lan-guest:") {
            let key = format!("guest-{token}");
            let used = stats.kills + stats.deaths + stats.blocks_placed + stats.pearls_thrown + stats.coins > 0;
            if used || out.contains_key(&key) {
                out.entry(key.clone()).or_insert_with(|| json!({
                    "key": key, "name": guest_label(&token), "names": [guest_label(&token)], "email": null, "uid": null,
                    "guest": true, "firstSeen": null, "lastSeen": null, "sessions": 0, "playtimeMs": 0,
                    "ips": [], "chats": 0, "cmds": 0, "adminCmds": 0, "srv": null, "admin": false,
                }));
            }
            guest_stats.insert(key, stats);
        }
    }

    let mut rows: Vec<Value> = out.into_iter().map(|(key, mut row)| {
        let (stats, online, invisible) = if let Some(l) = live.get(&key) {
            (l.stats.clone(), true, l.invisible)
        } else if let Some((_, s)) = registered.get(&key) {
            (s.clone(), false, false)
        } else {
            (guest_stats.get(&key).cloned().unwrap_or_default(), false, false)
        };
        row["stats"] = stats_json(&stats);
        row["online"] = json!(online);
        row["invisible"] = json!(invisible);
        row
    }).collect();
    rows.sort_by(|a, b| {
        b["lastSeen"].as_i64().unwrap_or(0).cmp(&a["lastSeen"].as_i64().unwrap_or(0))
            .then_with(|| b["stats"]["kills"].as_i64().cmp(&a["stats"]["kills"].as_i64()))
    });
    rows
}

async fn server_info(server: &Server) -> Value {
    let (uptime, started) = analytics::uptime();
    let connections = server.clients.lock().await.len();
    let detached = server.detached.lock().await.len();
    let game = server.game.lock().await;
    let arena = game.players.values().filter(|p| !p.parkour && !p.is_bot).count();
    let parkour = game.players.values().filter(|p| p.parkour).count();
    json!({
        "uptimeSec": uptime, "startedAt": started, "online": arena + parkour, "kbffa": arena, "parkour": parkour,
        "connections": connections, "detached": detached, "mapRevision": game.map_revision,
        "nextRotationSec": game.next_rotation.saturating_duration_since(std::time::Instant::now()).as_secs(),
        "arenaVersion": crate::kbffa::maps::arena_version(), "tick": game.time, "tps": crate::config::TPS,
        "arrows": game.arrows.len(), "pearls": game.pearls.len(), "plates": game.plates.len(),
        "placedBlocks": game.placed.len(),
        "storage": if server.accounts.uses_local_storage() { "Local files" } else { "Firestore" },
    })
}

async fn live(server: &Server) -> Value {
    let info = server_info(server).await;
    let open = analytics::open_info();
    let game = server.game.lock().await;
    let now = now_ms();
    let mut players: Vec<Value> = game.players.iter().filter(|(_, p)| !p.is_bot).map(|(id, p)| {
        let (since, ip) = open.get(id).cloned().unwrap_or((now, String::new()));
        let mode = if p.spectator { "spectator" } else if p.creative { "creative" } else { "survival" };
        json!({
            "id": id, "key": analytics::player_key(p), "name": p.name, "email": p.verified_email,
            "guest": p.account_uid.is_none(), "srv": if p.parkour { "parkour" } else { "kbffa" },
            "admin": p.admin, "invisible": p.hidden(), "mode": mode, "alive": p.alive,
            "ping": p.ping, "health": p.health, "kills": p.kills, "deaths": p.deaths,
            "streak": p.kill_streak, "coins": p.stats.coins, "bounty": p.stats.bounty,
            "pos": [p.pos.x.round(), p.pos.y.round(), p.pos.z.round()],
            "since": since, "ip": ip,
        })
    }).collect();
    players.sort_by(|a, b| a["name"].as_str().unwrap_or("").to_lowercase().cmp(&b["name"].as_str().unwrap_or("").to_lowercase()));
    json!({"server": info, "players": players, "now": now})
}

async fn player_detail(server: &Server, key: &str, tz: i64) -> Option<Value> {
    let base = merged_players(server).await.into_iter().find(|row| row["key"] == key)?;
    let history = analytics::player_history(key, tz).unwrap_or_else(|| json!({
        "sessions": [], "chats": [], "commands": [], "fights": [],
        "joinsByHour": vec![0u64; 24], "activity": [], "combat": {"kills": 0, "deaths": 0, "topVictims": [], "topKillers": []},
    }));
    let state = server.accounts.moderation(key).await.ok();
    let now = now_ms();
    let moderation_state = state.map(|state| json!({
        "admin": state.admin, "banUntil": state.ban_until,
        "banned": state.ban_until > now, "permanent": state.ban_until == i64::MAX,
        "rank": state.rank.as_ref().and_then(|rank| serde_json::to_value(rank).ok()),
    }));
    let live_now = {
        let game = server.game.lock().await;
        game.players.values().find(|p| analytics::player_key(p).as_deref() == Some(key)).map(|p| json!({
            "srv": if p.parkour { "parkour" } else { "kbffa" }, "ping": p.ping, "health": p.health,
            "alive": p.alive, "streak": p.kill_streak, "pearls": p.pearls,
            "pos": [p.pos.x.round(), p.pos.y.round(), p.pos.z.round()],
        }))
    };
    Some(json!({"player": base, "history": history, "moderation": moderation_state, "live": live_now}))
}

async fn admins(server: &Server) -> Value {
    let mut set: BTreeMap<String, Vec<&'static str>> = BTreeMap::new();
    for email in account::ADMIN_EMAILS {
        set.entry((*email).to_owned()).or_default().push("built-in");
    }
    let mut online_emails: HashSet<String> = HashSet::new();
    {
        let game = server.game.lock().await;
        for p in game.players.values() {
            if let Some(email) = &p.verified_email {
                online_emails.insert(email.to_lowercase());
                if p.admin && !p.local_admin {
                    set.entry(email.clone()).or_default().push("online admin");
                }
            }
        }
    }
    let mut revoked = Vec::new();
    for (key, admin) in server.accounts.email_admin_overrides().await.unwrap_or_default() {
        if let Some(email) = moderation::email_from_key_for_index(&key) {
            if admin {
                let sources = set.entry(email).or_default();
                if !sources.contains(&"granted") { sources.push("granted"); }
            } else {
                set.remove(&email);
                revoked.push(email);
            }
        }
    }
    let profiles = analytics::profiles();
    let rows: Vec<Value> = set.into_iter().map(|(email, sources)| {
        let profile = profiles.iter().find(|p| p.email.as_deref().is_some_and(|e| e.eq_ignore_ascii_case(&email)));
        json!({
            "email": email, "sources": sources, "online": online_emails.contains(&email.to_lowercase()),
            "name": profile.map(|p| p.name.clone()), "key": profile.map(|p| p.key.clone()),
            "lastSeen": profile.map(|p| p.last_seen), "sessions": profile.map(|p| p.sessions),
            "adminCmds": profile.map(|p| p.admin_cmds),
        })
    }).collect();
    json!({"admins": rows, "revoked": revoked, "panelLogins": analytics::logins()})
}

async fn bans(server: &Server) -> Value {
    let actions = analytics::moderation_actions();
    let mut latest: Vec<(String, Value)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for action in &actions {
        let text = action["cmd"].as_str().unwrap_or("");
        let mut words = text.split_whitespace();
        let command = words.next().unwrap_or("").to_lowercase();
        if !matches!(command.as_str(), "/ban" | "/tempban" | "/pardon") { continue; }
        let Some(target) = words.next() else { continue };
        if seen.insert(target.to_lowercase()) {
            latest.push((target.to_owned(), action.clone()));
        }
        if latest.len() >= 60 { break; }
    }
    let profiles = analytics::profiles();
    let now = now_ms();
    let mut rows = Vec::new();
    for (target, action) in latest {
        let profile = profiles.iter().find(|p| p.names.iter().any(|n| n.eq_ignore_ascii_case(&target)));
        let key = match profile {
            Some(p) => Some(p.key.clone()),
            None => server.accounts.name_owner(&target).await.ok().flatten().map(|uid| format!("account-{uid}")),
        };
        let until = match &key {
            Some(key) => server.accounts.moderation(key).await.map(|m| m.ban_until).unwrap_or(0),
            None => 0,
        };
        rows.push(json!({
            "name": target, "key": key, "email": profile.and_then(|p| p.email.clone()),
            "banUntil": until, "active": until > now, "permanent": until == i64::MAX,
            "lastCommand": action["cmd"], "by": action["name"], "byEmail": action["email"], "at": action["t"],
        }));
    }
    let active = rows.iter().filter(|r| r["active"] == true).count();
    json!({"bans": rows, "active": active, "actions": actions.into_iter().take(300).collect::<Vec<_>>()})
}

pub async fn handle(server: Arc<Server>, req: Request<hyper::body::Incoming>, peer: IpAddr) -> Result<Resp, std::io::Error> {
    let headers = req.headers().clone();
    let host = headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    if !host_allowed(&host) {
        return Ok(response(404, "text/plain", Bytes::new(), None));
    }
    let ip = client_ip(&headers, peer);
    let path = req.uri().path().to_owned();
    let method = req.method().clone();

    if path == "/admin-api/config" && method == Method::GET {
        let firebase: Value = serde_json::from_str(include_str!("../../../src/common/firebase-config.json")).unwrap_or_default();
        let local = is_local_admin(&server, &headers, &host, peer);
        return Ok(json_response(200, &json!({"firebase": firebase, "passwordLogin": password().is_some(), "local": local}), None));
    }
    if path == "/admin-api/login" && method == Method::POST {
        return Ok(login(&server, req, &host, &ip).await);
    }
    if path == "/admin-api/logout" && method == Method::POST {
        let secure = if is_local_host(&host) { "" } else { "; Secure" };
        let cookie = format!("{COOKIE}=; HttpOnly; SameSite=Strict; Path=/{secure}; Max-Age=0");
        return Ok(json_response(200, &json!({"ok": true}), Some(cookie)));
    }

    let (user, expires) = match authorize(&server, &headers, &host, peer).await {
        Ok(Some(user)) => user,
        Ok(None) => return Ok(error(401, "Not signed in.")),
        Err(()) => return Ok(error(503, "Sign-in storage is busy. Please try again.")),
    };
    if method != Method::GET {
        return Ok(error(405, "Method not allowed."));
    }
    if path == "/admin-api/me" {
        let cookie = if expires.is_some_and(|expires| expires - now_ms() <= SESSION_MS / 2) {
            let Ok(key) = secret(&server).await else { return Ok(error(503, "Sign-in storage is busy. Please try again.")) };
            Some(new_session(key, &user, &host))
        } else {
            None
        };
        return Ok(json_response(200, &json!({"email": user}), cookie));
    }
    crate::cloud::ready().await;
    let params = query(req.uri());

    let number = |name: &str, default: i64| params.get(name).and_then(|v| v.parse::<i64>().ok()).unwrap_or(default);
    let tz = number("tz", 0).clamp(-840, 840);
    let limit = number("limit", 100).clamp(1, 1000) as usize;

    let body = match path.as_str() {
        "/admin-api/overview" => {
            let mut overview = analytics::overview(tz, number("days", 30));
            overview["server"] = server_info(&server).await;
            overview
        }
        "/admin-api/live" => live(&server).await,
        "/admin-api/players" => {
            let players = merged_players(&server).await;
            json!({"count": players.len(), "players": players})
        }
        "/admin-api/player" => match player_detail(&server, param(&params, "key"), tz).await {
            Some(detail) => detail,
            None => return Ok(error(404, "Player not found.")),
        },
        "/admin-api/chat" => analytics::chat_query(&param(&params, "q").to_lowercase(), param(&params, "key"), param(&params, "srv"), number("before", 0), limit),
        "/admin-api/commands" => analytics::command_query(param(&params, "admin") == "1", &param(&params, "q").to_lowercase(), param(&params, "key"), limit),
        "/admin-api/kills" => analytics::kills_query(param(&params, "key"), limit),
        "/admin-api/admins" => admins(&server).await,
        "/admin-api/bans" => bans(&server).await,
        _ => return Ok(error(404, "Unknown endpoint.")),
    };
    Ok(json_response(200, &body, None))
}
