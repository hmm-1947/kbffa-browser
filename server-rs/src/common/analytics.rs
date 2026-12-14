use crate::game::{Game, Player};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const MAX_SESSIONS: usize = 100_000;
const MAX_CHATS: usize = 30_000;
const MAX_CMDS: usize = 20_000;
const MAX_DEATHS: usize = 60_000;
const MAX_SAMPLES: usize = 100_000;
const MAX_LOGINS: usize = 2_000;
const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;
const HEARTBEAT_MS: i64 = 300_000;
const CHECKPOINT_MS: i64 = 30_000;

static STORE: OnceLock<Store> = OnceLock::new();

struct Store {
    inner: Mutex<Inner>,
    started: std::time::Instant,
    started_ms: i64,
    path: PathBuf,
}

#[derive(Clone, Default)]
pub struct Session {
    pub sid: u64,
    pub key: String,
    pub name: String,
    pub email: Option<String>,
    pub srv: String,
    pub guest: bool,
    pub start: i64,
    pub end: Option<i64>,
    last_confirmed: i64,
    pub ip: String,
    pub admin: bool,
    pub new: bool,
    pub kills: i64,
    pub deaths: i64,
}

#[derive(Clone, Default)]
pub struct Profile {
    pub key: String,
    pub name: String,
    pub names: Vec<String>,
    pub email: Option<String>,
    pub uid: Option<String>,
    pub guest: bool,
    pub first_seen: i64,
    pub last_seen: i64,
    pub sessions: u64,
    pub playtime_ms: i64,
    pub ips: Vec<String>,
    pub chats: u64,
    pub cmds: u64,
    pub admin_cmds: u64,
    pub kills_seen: u64,
    pub deaths_seen: u64,
    pub srv: String,
    pub admin: bool,
}

#[derive(Default)]
struct OpenSession {
    sid: u64,
    disconnected_at: Option<i64>,
}

#[derive(Default)]
struct Inner {
    sessions: VecDeque<Session>,
    next_sid: u64,
    open: HashMap<u64, OpenSession>,
    profiles: HashMap<String, Profile>,
    chats: VecDeque<Value>,
    cmds: VecDeque<Value>,
    deaths: VecDeque<Value>,
    samples: VecDeque<(i64, u32, u32)>,
    logins: VecDeque<Value>,
    total_joins: u64,
    total_chats: u64,
    total_cmds: u64,
    total_deaths: u64,
    peak: (u32, i64),
    last_checkpoint: i64,
    pending: Vec<String>,
    uploading: VecDeque<String>,
}

fn push_cap<T>(deque: &mut VecDeque<T>, item: T, cap: usize) {
    deque.push_back(item);
    while deque.len() > cap {
        deque.pop_front();
    }
}

impl Inner {
    fn live_ends(&self, now: i64) -> HashMap<u64, i64> {
        self.open.values().map(|s| (s.sid, s.disconnected_at.unwrap_or(now))).collect()
    }

    fn live_playtime(&self, now: i64) -> HashMap<&str, i64> {
        let mut ends = self.live_ends(now);
        let mut totals = HashMap::new();
        for s in self.sessions.iter().rev() {
            if ends.is_empty() {
                break;
            }
            if let Some(end) = ends.remove(&s.sid) {
                *totals.entry(s.key.as_str()).or_default() += (end - s.start).max(0);
            }
        }
        totals
    }

    fn session_mut(&mut self, sid: u64) -> Option<&mut Session> {
        self.sessions.iter_mut().rev().find(|s| s.sid == sid)
    }

    fn close_open(&mut self) {
        let mut closed = Vec::new();
        let open: HashSet<u64> = self.open.values().map(|s| s.sid).collect();
        for s in self.sessions.iter_mut().filter(|s| s.end.is_none() && !open.contains(&s.sid)) {
            // A legacy join without a leave or checkpoint only establishes the start time.
            let end = s.last_confirmed;
            s.end = Some(end);
            closed.push((s.key.clone(), end - s.start));
        }
        for (key, duration) in closed {
            if let Some(p) = self.profiles.get_mut(&key) {
                p.playtime_ms += duration;
            }
        }
    }

    fn apply(&mut self, v: &Value) {
        let t = v["t"].as_i64().unwrap_or(0);
        match v["k"].as_str().unwrap_or("") {
            "join" => {
                let key = v["key"].as_str().unwrap_or("").to_owned();
                if key.is_empty() {
                    return;
                }
                let sid = v["sid"].as_u64().unwrap_or(self.next_sid);
                self.next_sid = self.next_sid.max(sid + 1);
                let name = v["name"].as_str().unwrap_or("").to_owned();
                let email = v["email"].as_str().map(str::to_owned);
                let guest = v["guest"].as_bool().unwrap_or(false);
                let ip = v["ip"].as_str().unwrap_or("").to_owned();
                let srv = v["srv"].as_str().unwrap_or("kbffa").to_owned();
                let admin = v["admin"].as_bool().unwrap_or(false);
                let is_new = !self.profiles.contains_key(&key);
                let profile = self.profiles.entry(key.clone()).or_insert_with(|| Profile {
                    key: key.clone(),
                    first_seen: t,
                    ..Default::default()
                });
                profile.name = name.clone();
                if !profile.names.contains(&name) {
                    profile.names.push(name.clone());
                }
                if email.is_some() {
                    profile.email = email.clone();
                }
                if let Some(uid) = v["uid"].as_str() {
                    profile.uid = Some(uid.to_owned());
                }
                profile.guest = guest;
                profile.first_seen = profile.first_seen.min(t);
                profile.last_seen = profile.last_seen.max(t);
                profile.sessions += 1;
                profile.srv = srv.clone();
                profile.admin = admin;
                if !ip.is_empty() && !profile.ips.contains(&ip) {
                    profile.ips.push(ip.clone());
                    if profile.ips.len() > 10 {
                        profile.ips.remove(0);
                    }
                }
                push_cap(&mut self.sessions, Session {
                    sid, key, name, email, srv, guest, start: t, end: None, ip, admin, new: is_new,
                    last_confirmed: t, kills: 0, deaths: 0,
                }, MAX_SESSIONS);
                self.total_joins += 1;
            }
            "checkpoint" => {
                if let Some(sids) = v["sids"].as_array() {
                    for sid in sids.iter().filter_map(Value::as_u64) {
                        if let Some(s) = self.session_mut(sid) {
                            s.last_confirmed = s.last_confirmed.max(t);
                        }
                    }
                }
            }
            "leave" => {
                let Some(sid) = v["sid"].as_u64() else { return };
                let kills = v["kills"].as_i64().unwrap_or(0);
                let deaths = v["deaths"].as_i64().unwrap_or(0);
                let mut closed = None;
                if let Some(s) = self.session_mut(sid) {
                    if s.end.is_none() {
                        let end = v["end"].as_i64().unwrap_or(t).max(s.start);
                        s.end = Some(end);
                        s.kills = kills;
                        s.deaths = deaths;
                        closed = Some((s.key.clone(), end - s.start, end));
                    }
                }
                if let Some((key, duration, end)) = closed {
                    if let Some(p) = self.profiles.get_mut(&key) {
                        p.playtime_ms += duration;
                        p.last_seen = p.last_seen.max(end);
                    }
                }
            }
            "chat" => {
                if let Some(p) = v["key"].as_str().and_then(|k| self.profiles.get_mut(k)) {
                    p.chats += 1;
                    p.last_seen = p.last_seen.max(t);
                }
                self.total_chats += 1;
                push_cap(&mut self.chats, v.clone(), MAX_CHATS);
            }
            "cmd" => {
                let admin = v["admin"].as_bool().unwrap_or(false);
                if let Some(p) = v["key"].as_str().and_then(|k| self.profiles.get_mut(k)) {
                    p.cmds += 1;
                    if admin {
                        p.admin_cmds += 1;
                    }
                    p.last_seen = p.last_seen.max(t);
                }
                self.total_cmds += 1;
                push_cap(&mut self.cmds, v.clone(), MAX_CMDS);
            }
            "death" => {
                if let Some(p) = v["kkey"].as_str().and_then(|k| self.profiles.get_mut(k)) {
                    p.kills_seen += 1;
                }
                if let Some(p) = v["vkey"].as_str().and_then(|k| self.profiles.get_mut(k)) {
                    p.deaths_seen += 1;
                }
                self.total_deaths += 1;
                push_cap(&mut self.deaths, v.clone(), MAX_DEATHS);
            }
            "sample" => {
                let a = v["a"].as_u64().unwrap_or(0) as u32;
                let p = v["p"].as_u64().unwrap_or(0) as u32;
                if a + p > self.peak.0 {
                    self.peak = (a + p, t);
                }
                push_cap(&mut self.samples, (t, a, p), MAX_SAMPLES);
            }
            "login" => push_cap(&mut self.logins, v.clone(), MAX_LOGINS),
            _ => {}
        }
    }
}

pub fn init(root: &std::path::Path) {
    let path = root.join("data").join("analytics.jsonl");
    let mut inner = Inner { next_sid: crate::now_ms() as u64, ..Inner::default() };
    if let Ok(text)
 = std::fs::read_to_string(&path) {
        for line in text.lines() {
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                inner.apply(&v);
            }
        }
    }
    inner.close_open();
    let _ = STORE.set(Store {
        inner: Mutex::new(inner),
        started: std::time::Instant::now(),
        started_ms: crate::now_ms(),
        path,
    });
}

pub fn replay<'a>(lines: impl Iterator<Item = &'a str>) {
    let Some(store) = STORE.get() else { return };
    let mut events: Vec<Value> = lines.filter_map(|line| serde_json::from_str(line).ok()).collect();
    let mut current = store.inner.lock().unwrap();
    let pending = std::mem::take(&mut current.pending);
    events.extend(current.uploading.iter().chain(&pending)
        .filter_map(|line| serde_json::from_str::<Value>(line).ok()));
    events.sort_by_key(|v| v["t"].as_i64().unwrap_or(0));
    let mut inner = Inner::default();
    for v in &events {
        inner.apply(v);
    }
    inner.open = std::mem::take(&mut current.open);
    inner.last_checkpoint = current.last_checkpoint;
    inner.close_open();
    inner.next_sid = inner.next_sid.max(current.next_sid);
    inner.pending = pending;
    inner.uploading = std::mem::take(&mut current.uploading);
    *current = inner;
}

pub fn take_pending() -> Vec<String> {
    let Some(store) = STORE.get() else { return Vec::new() };
    let mut inner = store.inner.lock().unwrap();
    let pending = std::mem::take(&mut inner.pending);
    inner.uploading.extend(pending.iter().cloned());
    pending
}

pub fn uploaded(count: usize) {
    if let Some(store) = STORE.get() {
        store.inner.lock().unwrap().uploading.drain(..count);
    }
}

pub fn spawn_flush() {
    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let Some(store) = STORE.get() else { return };
            let lines = std::mem::take(&mut store.inner.lock().unwrap().pending);
            if lines.is_empty() {
                continue;
            }
            let mut text = lines.join("\n");
            text.push('\n');
            if let Some(parent) = store.path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            if let Ok(mut file) = tokio::fs::OpenOptions::new().create(true).append(true).open(&store.path).await {
                let _ = file.write_all(text.as_bytes()).await;
            }
        }
    });
}

fn record(v: Value) {
    if let Some(store) = STORE.get() {
        let mut inner = store.inner.lock().unwrap();
        inner.apply(&v);
        inner.pending.push(v.to_string());
    }
}

fn srv_of(p: &Player) -> &'static str {
    if p.parkour { "parkour" } else { "kbffa" }
}

pub fn player_key(p: &Player) -> Option<String> {
    match (&p.account_uid, &p.guest_stats_key) {
        (Some(uid), _) => Some(format!("account-{uid}")),
        (None, Some(guest)) => Some(format!("guest-{guest}")),
        _ => None,
    }
}

pub struct Actor {
    key: Option<String>,
    name: String,
    email: Option<String>,
    admin: bool,
    hidden: bool,
    srv: &'static str,
}

pub fn actor(p: &Player) -> Actor {
    Actor { key: player_key(p), name: p.name.clone(), email: p.verified_email.clone(), admin: p.admin, hidden: p.hidden(), srv: srv_of(p) }
}

pub fn joined(pid: u64, p: &Player, ip: &str) {
    let Some(store) = STORE.get() else { return };
    let Some(key) = player_key(p) else { return };
    let mut inner = store.inner.lock().unwrap();
    let sid = inner.next_sid;
    let v = json!({
        "k": "join", "t": crate::now_ms(), "sid": sid, "key": key, "name": p.name,
        "email": p.verified_email, "uid": p.account_uid, "guest": p.account_uid.is_none(),
        "srv": srv_of(p), "ip": ip, "admin": p.admin,
    });
    inner.apply(&v);
    inner.pending.push(v.to_string());
    inner.open.insert(pid, OpenSession { sid, disconnected_at: None });
}

pub fn detached(pid: u64) {
    let Some(store) = STORE.get() else { return };
    let mut inner = store.inner.lock().unwrap();
    let Some(session) = inner.open.get_mut(&pid) else { return };
    let now = crate::now_ms();
    session.disconnected_at = Some(now);
    let v = json!({"k": "checkpoint", "t": now, "sids": [session.sid]});
    inner.apply(&v);
    inner.pending.push(v.to_string());
}

pub fn resumed(pid: u64) {
    let Some(store) = STORE.get() else { return };
    if let Some(session) = store.inner.lock().unwrap().open.get_mut(&pid) {
        session.disconnected_at = None;
    }
}

pub fn left(pid: u64, p: &Player) {
    let Some(store) = STORE.get() else { return };
    let mut inner = store.inner.lock().unwrap();
    let Some(session) = inner.open.remove(&pid) else { return };
    let now = crate::now_ms();
    let v = json!({"k": "leave", "t": now, "end": session.disconnected_at.unwrap_or(now),
        "sid": session.sid, "kills": p.kills, "deaths": p.deaths});
    inner.apply(&v);
    inner.pending.push(v.to_string());
}

pub fn chat(a: &Actor, msg: &str) {
    record(json!({
        "k": "chat", "t": crate::now_ms(), "key": a.key, "name": a.name, "msg": msg,
        "srv": a.srv, "admin": a.admin, "hidden": a.hidden,
    }));
}

pub fn command(actor: &Actor, text: &str, ok: bool, result: &str) {
    let result: String = result.chars().filter(|c| *c != '\u{a7}').take(500).collect();
    record(json!({
        "k": "cmd", "t": crate::now_ms(), "key": actor.key, "name": actor.name, "email": actor.email,
        "cmd": text.chars().take(256).collect::<String>(), "ok": ok, "res": result,
        "admin": actor.admin, "srv": actor.srv,
    }));
}

pub fn panel_login(email: &str, ok: bool, ip: &str, method: &str) {
    record(json!({"k": "login", "t": crate::now_ms(), "email": email, "ok": ok, "ip": ip, "method": method}));
}

pub fn tick(g: &Game) {
    let Some(store) = STORE.get() else { return };
    for e in g.events.iter().filter(|e| e.kind == "death") {
        let victim = e.victim.and_then(|id| g.players.get(&id));
        let killer = e.killer.and_then(|id| g.players.get(&id));
        record(json!({
            "k": "death", "t": crate::now_ms(),
            "vkey": victim.and_then(player_key), "victim": e.victim_name,
            "kkey": killer.and_then(player_key), "killer": e.killer_name,
            "srv": victim.map_or("kbffa", srv_of),
        }));
    }
    let arena = g.players.values().filter(|p| !p.parkour && !p.is_bot).count() as u32;
    let parkour = g.players.values().filter(|p| p.parkour).count() as u32;
    let now = crate::now_ms();
    {
        let mut inner = store.inner.lock().unwrap();
        if now - inner.last_checkpoint >= CHECKPOINT_MS {
            inner.last_checkpoint = now;
            let sids: Vec<_> = inner.open.values().filter(|s| s.disconnected_at.is_none()).map(|s| s.sid).collect();
            if !sids.is_empty() {
                let v = json!({"k": "checkpoint", "t": now, "sids": sids});
                inner.apply(&v);
                inner.pending.push(v.to_string());
            }
        }
    }
    let needed = match store.inner.lock().unwrap().samples.back() {
        Some(&(t, a, p)) => a != arena || p != parkour || now - t >= HEARTBEAT_MS,
        None => true,
    };
    if needed {
        record(json!({"k": "sample", "t": now, "a": arena, "p": parkour}));
    }
}

pub fn open_info() -> HashMap<u64, (i64, String)> {
    let Some(store) = STORE.get() else { return HashMap::new() };
    let mut inner = store.inner.lock().unwrap();
    let open: Vec<(u64, u64)> = inner.open.iter().map(|(pid, session)| (*pid, session.sid)).collect();
    open.into_iter().filter_map(|(pid, sid)| {
        inner.session_mut(sid).map(|s| (pid, (s.start, s.ip.clone())))
    }).collect()
}

pub fn uptime() -> (u64, i64) {
    STORE.get().map_or((0, 0), |s| (s.started.elapsed().as_secs(), s.started_ms))
}

pub fn profile_json(p: &Profile) -> Value {
    json!({
        "key": p.key, "name": p.name, "names": p.names, "email": p.email, "uid": p.uid,
        "guest": p.guest, "firstSeen": p.first_seen, "lastSeen": p.last_seen, "sessions": p.sessions,
        "playtimeMs": p.playtime_ms, "ips": p.ips, "chats": p.chats, "cmds": p.cmds,
        "adminCmds": p.admin_cmds, "srv": p.srv, "admin": p.admin,
    })
}

pub fn profiles() -> Vec<Profile> {
    let Some(store) = STORE.get() else { return Vec::new() };
    let inner = store.inner.lock().unwrap();
    let live = inner.live_playtime(crate::now_ms());
    inner.profiles.values().cloned().map(|mut p| {
        p.playtime_ms += live.get(p.key.as_str()).copied().unwrap_or(0);
        p
    }).collect()
}

pub fn profile(key: &str) -> Option<Profile> {
    STORE.get()?.inner.lock().unwrap().profiles.get(key).cloned()
}

pub fn logins() -> Value {
    let Some(store) = STORE.get() else { return json!([]) };
    let inner = store.inner.lock().unwrap();
    Value::Array(inner.logins.iter().rev().take(200).cloned().collect())
}

fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn day_label(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

struct Local {
    day: i64,
    hour: usize,
    weekday: usize,
}

fn local(t: i64, tz: i64) -> Local {
    let lt = t + tz * 60_000;
    Local {
        day: lt.div_euclid(DAY_MS),
        hour: (lt.rem_euclid(DAY_MS) / HOUR_MS) as usize,
        weekday: (lt.div_euclid(DAY_MS) + 4).rem_euclid(7) as usize,
    }
}

fn top_counts(map: HashMap<String, (String, u64)>, n: usize) -> Value {
    let mut rows: Vec<_> = map.into_iter().collect();
    rows.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then_with(|| a.1 .0.cmp(&b.1 .0)));
    Value::Array(rows.into_iter().take(n).map(|(key, (name, count))| json!({"key": key, "name": name, "count": count})).collect())
}

pub fn overview(tz: i64, days: i64) -> Value {
    let Some(store) = STORE.get() else { return json!({}) };
    let inner = store.inner.lock().unwrap();
    let now = crate::now_ms();
    let days = days.clamp(1, 120);
    let today = local(now, tz).day;
    let first_day = today - (days - 1);
    let start_ms = first_day * DAY_MS - tz * 60_000;
    let n = days as usize;

    let mut by_hour = [0u64; 24];
    let mut by_weekday = [0u64; 7];
    let mut heat = [[0u64; 24]; 7];
    let mut deaths_by_hour = [0u64; 24];
    let mut daily_joins = vec![0u64; n];
    let mut daily_new = vec![0u64; n];
    let mut daily_unique: Vec<HashSet<&str>> = vec![HashSet::new(); n];
    let mut durations: Vec<i64> = Vec::new();
    let mut hist = [0u64; 7];
    let (mut joins_range, mut new_range, mut guest_joins, mut arena_joins) = (0u64, 0u64, 0u64, 0u64);
    let (mut j24, mut j7) = (0u64, 0u64);
    let mut u24: HashSet<&str> = HashSet::new();
    let mut u7: HashSet<&str> = HashSet::new();
    let mut n24 = 0u64;
    let mut ranged_players: HashSet<&str> = HashSet::new();

    for s in inner.sessions.iter() {
        if now - s.start <= DAY_MS {
            j24 += 1;
            u24.insert(&s.key);
            if s.new { n24 += 1; }
        }
        if now - s.start <= 7 * DAY_MS {
            j7 += 1;
            u7.insert(&s.key);
        }
        if s.start < start_ms {
            continue;
        }
        let l = local(s.start, tz);
        let idx = (l.day - first_day) as usize;
        if idx >= n {
            continue;
        }
        by_hour[l.hour] += 1;
        by_weekday[l.weekday] += 1;
        heat[l.weekday][l.hour] += 1;
        daily_joins[idx] += 1;
        daily_unique[idx].insert(&s.key);
        ranged_players.insert(&s.key);
        joins_range += 1;
        if s.new { new_range += 1; daily_new[idx] += 1; }
        if s.guest { guest_joins += 1; }
        if s.srv == "kbffa" { arena_joins += 1; }
        if let Some(end) = s.end {
            let d = (end - s.start).max(0);
            durations.push(d);
            let minutes = d / 60_000;
            let bucket = match minutes { 0 => 0, 1..=4 => 1, 5..=14 => 2, 15..=29 => 3, 30..=59 => 4, 60..=119 => 5, _ => 6 };
            hist[bucket] += 1;
        }
    }
    durations.sort_unstable();
    let avg = if durations.is_empty() { 0 } else { durations.iter().sum::<i64>() / durations.len() as i64 };
    let median = durations.get(durations.len() / 2).copied().unwrap_or(0);
    let longest = durations.last().copied().unwrap_or(0);

    let mut killers: HashMap<String, (String, u64)> = HashMap::new();
    let mut victims: HashMap<String, (String, u64)> = HashMap::new();
    let mut deaths_range = 0u64;
    for d in inner.deaths.iter().filter(|d| d["t"].as_i64().unwrap_or(0) >= start_ms) {
        deaths_range += 1;
        deaths_by_hour[local(d["t"].as_i64().unwrap_or(0), tz).hour] += 1;
        if let (Some(k), Some(name)) = (d["kkey"].as_str(), d["killer"].as_str()) {
            killers.entry(k.to_owned()).or_insert_with(|| (name.to_owned(), 0)).1 += 1;
        }
        if let (Some(k), Some(name)) = (d["vkey"].as_str(), d["victim"].as_str()) {
            victims.entry(k.to_owned()).or_insert_with(|| (name.to_owned(), 0)).1 += 1;
        }
    }

    let carry = inner.samples.iter().rev().find(|s| s.0 < start_ms).map_or((0, 0), |s| (s.1, s.2));
    let step = ((now - start_ms) / 360).max(60_000);
    let mut buckets: BTreeMap<i64, (u32, u32, u32, u32)> = BTreeMap::new();
    let mut range_peak = (0u32, 0i64);
    for &(t, a, p) in inner.samples.iter().filter(|s| s.0 >= start_ms) {
        let e = buckets.entry(t.div_euclid(step)).or_insert((0, 0, 0, 0));
        e.0 = e.0.max(a);
        e.1 = e.1.max(p);
        e.2 = a;
        e.3 = p;
        if a + p > range_peak.0 { range_peak = (a + p, t); }
    }
    let mut series = Vec::new();
    let (mut last_a, mut last_p) = carry;
    for b in (start_ms.div_euclid(step))..=(now.div_euclid(step)) {
        match buckets.get(&b) {
            Some(&(ma, mp, la, lp)) => {
                series.push(json!([b * step, ma.max(last_a), mp.max(last_p)]));
                last_a = la;
                last_p = lp;
            }
            None => series.push(json!([b * step, last_a, last_p])),
        }
    }

    let daily: Vec<Value> = (0..n).map(|i| json!({
        "day": day_label(first_day + i as i64), "joins": daily_joins[i],
        "unique": daily_unique[i].len(), "new": daily_new[i],
    })).collect();

    let live = inner.live_playtime(now);
    let mut by_playtime: Vec<_> = inner.profiles.values().map(|p| {
        (p, p.playtime_ms + live.get(p.key.as_str()).copied().unwrap_or(0))
    }).collect();
    by_playtime.sort_by_key(|&(_, ms)| std::cmp::Reverse(ms));
    let playtime: Vec<Value> = by_playtime.iter().take(8).map(|(p, ms)| json!({"key": p.key, "name": p.name, "ms": ms})).collect();
    let mut by_chats: Vec<&Profile> = inner.profiles.values().filter(|p| p.chats > 0).collect();
    by_chats.sort_by(|a, b| b.chats.cmp(&a.chats));
    let chatters: Vec<Value> = by_chats.iter().take(8).map(|p| json!({"key": p.key, "name": p.name, "count": p.chats})).collect();
    let mut by_sessions: Vec<&Profile> = inner.profiles.values().collect();
    by_sessions.sort_by(|a, b| b.sessions.cmp(&a.sessions));
    let frequent: Vec<Value> = by_sessions.iter().take(8).map(|p| json!({"key": p.key, "name": p.name, "count": p.sessions})).collect();

    let peak_hour = by_hour.iter().enumerate().max_by_key(|(_, c)| **c).map_or(0, |(h, _)| h);
    let peak_weekday = by_weekday.iter().enumerate().max_by_key(|(_, c)| **c).map_or(0, |(d, _)| d);
    let accounts = inner.profiles.values().filter(|p| !p.guest).count();
    let admin_cmds = inner.cmds.iter().filter(|c| c["admin"].as_bool() == Some(true)).count();

    let recent_joins: Vec<Value> = inner.sessions.iter().rev().take(12).map(|s| json!({
        "t": s.start, "key": s.key, "name": s.name, "srv": s.srv, "guest": s.guest, "new": s.new,
        "online": s.end.is_none(), "email": s.email,
    })).collect();
    let recent_chat: Vec<Value> = inner.chats.iter().rev().take(10).cloned().collect();
    let recent_admin_cmds: Vec<Value> = inner.cmds.iter().rev().filter(|c| c["admin"].as_bool() == Some(true)).take(8).cloned().collect();

    json!({
        "now": now, "tz": tz, "days": days,
        "totals": {
            "players": inner.profiles.len(), "accounts": accounts, "guests": inner.profiles.len() - accounts,
            "joins": inner.total_joins, "chats": inner.total_chats, "commands": inner.total_cmds,
            "adminCommands": admin_cmds, "deaths": inner.total_deaths,
        },
        "windows": {
            "joins24h": j24, "unique24h": u24.len(), "new24h": n24, "joins7d": j7, "unique7d": u7.len(),
            "joinsRange": joins_range, "newRange": new_range, "returningRange": joins_range - new_range,
            "uniqueRange": ranged_players.len(), "guestJoins": guest_joins, "accountJoins": joins_range - guest_joins,
            "arenaJoins": arena_joins, "parkourJoins": joins_range - arena_joins, "deathsRange": deaths_range,
        },
        "peak": {"allTime": inner.peak.0, "allTimeAt": inner.peak.1, "range": range_peak.0, "rangeAt": range_peak.1,
            "joinHour": peak_hour, "joinHourCount": by_hour[peak_hour], "joinWeekday": peak_weekday,
            "joinWeekdayCount": by_weekday[peak_weekday]},
        "session": {"avgMs": avg, "medianMs": median, "longestMs": longest, "count": durations.len(), "histogram": hist},
        "byHour": by_hour, "byWeekday": by_weekday, "heatmap": heat, "deathsByHour": deaths_by_hour,
        "daily": daily, "concurrency": series,
        "top": {"playtime": playtime, "chatters": chatters, "frequent": frequent,
            "killers": top_counts(killers, 8), "victims": top_counts(victims, 8)},
        "recent": {"joins": recent_joins, "chat": recent_chat, "adminCommands": recent_admin_cmds},
    })
}

fn contains_ci(hay: &str, needle: &str) -> bool {
    needle.is_empty() || hay.to_lowercase().contains(needle)
}

pub fn chat_query(q: &str, key: &str, srv: &str, before: i64, limit: usize) -> Value {
    let Some(store) = STORE.get() else { return json!({"items": [], "total": 0}) };
    let inner = store.inner.lock().unwrap();
    let q = q.to_lowercase();
    let mut total = 0usize;
    let mut items = Vec::new();
    for c in inner.chats.iter().rev() {
        let t = c["t"].as_i64().unwrap_or(0);
        if (!key.is_empty() && c["key"].as_str() != Some(key))
            || (!srv.is_empty() && c["srv"].as_str() != Some(srv))
            || !(contains_ci(c["msg"].as_str().unwrap_or(""), &q) || contains_ci(c["name"].as_str().unwrap_or(""), &q))
        {
            continue;
        }
        total += 1;
        if (before == 0 || t < before) && items.len() < limit {
            items.push(c.clone());
        }
    }
    json!({"items": items, "total": total, "stored": inner.chats.len(), "all": inner.total_chats})
}

const MODERATION_WORDS: [&str; 10] = ["/ban", "/tempban", "/pardon", "/kick", "/admin", "/deadmin", "/rank", "/give", "/bounty", "/gamemode"];

pub fn command_query(admin_only: bool, q: &str, key: &str, limit: usize) -> Value {
    let Some(store) = STORE.get() else { return json!({"items": [], "total": 0}) };
    let inner = store.inner.lock().unwrap();
    let q = q.to_lowercase();
    let mut total = 0usize;
    let mut items = Vec::new();
    let mut usage: HashMap<String, u64> = HashMap::new();
    let mut per_admin: HashMap<String, (String, u64)> = HashMap::new();
    for c in inner.cmds.iter().rev() {
        if admin_only && c["admin"].as_bool() != Some(true) { continue; }
        if !key.is_empty() && c["key"].as_str() != Some(key) { continue; }
        let text = c["cmd"].as_str().unwrap_or("");
        if !(contains_ci(text, &q) || contains_ci(c["name"].as_str().unwrap_or(""), &q)) { continue; }
        total += 1;
        let word = text.split_whitespace().next().unwrap_or("").to_lowercase();
        *usage.entry(word).or_default() += 1;
        let who = c["email"].as_str().or(c["name"].as_str()).unwrap_or("?").to_owned();
        per_admin.entry(who).or_insert_with(|| (c["name"].as_str().unwrap_or("?").to_owned(), 0)).1 += 1;
        if items.len() < limit { items.push(c.clone()); }
    }
    let mut usage: Vec<_> = usage.into_iter().collect();
    usage.sort_by(|a, b| b.1.cmp(&a.1));
    let mut who: Vec<_> = per_admin.into_iter().collect();
    who.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
    json!({
        "items": items, "total": total,
        "usage": usage.into_iter().take(12).map(|(c, n)| json!({"cmd": c, "count": n})).collect::<Vec<_>>(),
        "actors": who.into_iter().take(12).map(|(e, (n, c))| json!({"email": e, "name": n, "count": c})).collect::<Vec<_>>(),
    })
}

pub fn moderation_actions() -> Vec<Value> {
    let Some(store) = STORE.get() else { return Vec::new() };
    let inner = store.inner.lock().unwrap();
    inner.cmds.iter().rev().filter(|c| {
        c["admin"].as_bool() == Some(true) && c["ok"].as_bool() == Some(true)
            && MODERATION_WORDS.contains(&c["cmd"].as_str().unwrap_or("").split_whitespace().next().unwrap_or("").to_lowercase().as_str())
    }).take(2000).cloned().collect()
}

pub fn kills_query(key: &str, limit: usize) -> Value {
    let Some(store) = STORE.get() else { return json!({"items": [], "total": 0}) };
    let inner = store.inner.lock().unwrap();
    let mut items = Vec::new();
    let mut total = 0usize;
    for d in inner.deaths.iter().rev() {
        if !key.is_empty() && d["kkey"].as_str() != Some(key) && d["vkey"].as_str() != Some(key) { continue; }
        total += 1;
        if items.len() < limit { items.push(d.clone()); }
    }
    json!({"items": items, "total": total, "all": inner.total_deaths})
}

pub fn player_history(key: &str, tz: i64) -> Option<Value> {
    let store = STORE.get()?;
    let inner = store.inner.lock().unwrap();
    let mut profile = inner.profiles.get(key)?.clone();
    let now = crate::now_ms();
    let live_ends = inner.live_ends(now);
    let mine: Vec<&Session> = inner.sessions.iter().filter(|s| s.key == key).collect();
    let mut hours = [0u64; 24];
    let mut activity: BTreeMap<i64, i64> = BTreeMap::new();
    let mut session_lengths = Vec::with_capacity(mine.len());
    for s in &mine {
        hours[local(s.start, tz).hour] += 1;
        let end = s.end.unwrap_or_else(|| live_ends.get(&s.sid).copied().unwrap_or(s.last_confirmed));
        let duration = (end - s.start).max(0);
        session_lengths.push(duration);
        if s.end.is_none() {
            profile.playtime_ms += duration;
        }
        let mut t = s.start;
        while t < end {
            let l = local(t, tz);
            let day_end = (l.day + 1) * DAY_MS - tz * 60_000;
            let slice_end = end.min(day_end);
            *activity.entry(l.day).or_default() += slice_end - t;
            t = slice_end;
        }
    }
    let today = local(now, tz).day;
    let activity: Vec<Value> = (today - 29..=today).map(|d| json!({"day": day_label(d), "ms": activity.get(&d).copied().unwrap_or(0)})).collect();
    let sessions: Vec<Value> = mine.iter().zip(session_lengths).rev().take(200).map(|(s, duration)| json!({
        "start": s.start, "end": s.end, "srv": s.srv, "ip": s.ip, "name": s.name, "email": s.email,
        "kills": s.kills, "deaths": s.deaths, "online": s.end.is_none(), "durationMs": duration,
    })).collect();
    let chats: Vec<Value> = inner.chats.iter().rev().filter(|c| c["key"].as_str() == Some(key)).take(200).cloned().collect();
    let cmds: Vec<Value> = inner.cmds.iter().rev().filter(|c| c["key"].as_str() == Some(key)).take(200).cloned().collect();
    let mut rivals: HashMap<String, (String, u64)> = HashMap::new();
    let mut prey: HashMap<String, (String, u64)> = HashMap::new();
    let (mut kills, mut deaths) = (0u64, 0u64);
    let mut fights = Vec::new();
    for d in inner.deaths.iter().rev() {
        let killed_by_me = d["kkey"].as_str() == Some(key);
        let died = d["vkey"].as_str() == Some(key);
        if !killed_by_me && !died { continue; }
        if killed_by_me {
            kills += 1;
            if let (Some(k), Some(n)) = (d["vkey"].as_str(), d["victim"].as_str()) {
                prey.entry(k.to_owned()).or_insert_with(|| (n.to_owned(), 0)).1 += 1;
            }
        }
        if died {
            deaths += 1;
            if let (Some(k), Some(n)) = (d["kkey"].as_str(), d["killer"].as_str()) {
                rivals.entry(k.to_owned()).or_insert_with(|| (n.to_owned(), 0)).1 += 1;
            }
        }
        if fights.len() < 200 { fights.push(d.clone()); }
    }
    Some(json!({
        "profile": profile_json(&profile),
        "sessions": sessions, "chats": chats, "commands": cmds, "fights": fights,
        "joinsByHour": hours, "activity": activity,
        "combat": {"kills": kills, "deaths": deaths, "topVictims": top_counts(prey, 5), "topKillers": top_counts(rivals, 5)},
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_sessions_use_only_their_own_checkpoints() {
        let mut inner = Inner::default();
        for event in [
            json!({"k": "join", "t": 1_000, "sid": 1, "key": "legacy"}),
            json!({"k": "join", "t": 2_000, "sid": 2, "key": "interrupted"}),
            json!({"k": "checkpoint", "t": 122_000, "sids": [2]}),
            json!({"k": "sample", "t": 16 * HOUR_MS, "a": 1}),
            json!({"k": "join", "t": 16 * HOUR_MS, "sid": 3, "key": "live"}),
        ] {
            inner.apply(&event);
        }
        inner.open.insert(1, OpenSession { sid: 3, disconnected_at: None });
        inner.close_open();
        assert_eq!(inner.profiles["legacy"].playtime_ms, 0);
        assert_eq!(inner.profiles["interrupted"].playtime_ms, 120_000);
        assert_eq!(inner.live_playtime(16 * HOUR_MS + 120_000)["live"], 120_000);
    }

    #[test]
    fn leave_uses_the_disconnect_time_and_supports_legacy_events() {
        let mut inner = Inner::default();
        for event in [
            json!({"k": "join", "t": 1_000, "sid": 1, "key": "player"}),
            json!({"k": "leave", "t": 241_000, "end": 121_000, "sid": 1}),
            json!({"k": "join", "t": 300_000, "sid": 2, "key": "player"}),
            json!({"k": "leave", "t": 360_000, "sid": 2}),
        ] {
            inner.apply(&event);
        }
        inner.close_open();
        assert_eq!(inner.profiles["player"].playtime_ms, 180_000);
    }
}
