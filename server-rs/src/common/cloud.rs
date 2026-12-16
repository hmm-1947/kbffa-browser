use crate::account::Accounts;
use crate::analytics;
use crate::stats::{SavedStats, StatsStore};
use futures_util::future::join_all;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const EVENTS: &str = "kbffaAnalytics";
const GUESTS: &str = "kbffaGuests";
const INDEX: &str = "index";
const ALL: &str = "all";
const FLUSH: Duration = Duration::from_secs(3);
const STALE: Duration = Duration::from_secs(30);
const WAIT: Duration = Duration::from_secs(3);
const CHUNK_BYTES: usize = 600_000;
const HOUR_MS: i64 = 3_600_000;

#[derive(Default)]
struct State {
    loaded: Option<Instant>,
}

#[derive(Default)]
struct GuestState {
    loaded: Option<Instant>,
    failed_at: Option<Instant>,
    saved: HashMap<String, SavedStats>,
}

static CONTEXT: OnceLock<(Arc<Accounts>, Arc<StatsStore>)> = OnceLock::new();
static STATE: OnceLock<Mutex<State>> = OnceLock::new();
static GUEST_STATE: OnceLock<Mutex<GuestState>> = OnceLock::new();

pub fn start(accounts: Arc<Accounts>, stats: Arc<StatsStore>) {
    if CONTEXT.set((accounts.clone(), stats)).is_ok() {
        tokio::spawn(flush_events(accounts));
    }
}

pub async fn ready() {
    let Some((accounts, _)) = CONTEXT.get() else { return };
    let accounts = accounts.clone();
    let task = tokio::spawn(async move {
        tokio::join!(refresh_events(accounts), refresh_guests());
    });
    let _ = tokio::time::timeout(WAIT, task).await;
}

pub async fn guests_ready() -> bool {
    let task = tokio::spawn(refresh_guests());
    matches!(tokio::time::timeout(WAIT, task).await, Ok(Ok(true)))
}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(Default::default)
}

async fn refresh_events(accounts: Arc<Accounts>) {
    let mut state = state().lock().await;
    if state.loaded.is_some_and(|at| at.elapsed() < STALE) {
        return;
    }
    if let Some(events) = load_events(&accounts).await {
        analytics::replay(events.iter().flat_map(|data| data.lines()));
    }
    state.loaded = Some(Instant::now());
}

async fn refresh_guests() -> bool {
    let Some((accounts, stats)) = CONTEXT.get() else { return true };
    let mut state = GUEST_STATE.get_or_init(Default::default).lock().await;
    if state.loaded.is_some_and(|at| at.elapsed() < STALE) {
        return true;
    }
    if state.failed_at.is_some_and(|at| at.elapsed() < STALE) {
        return false;
    }
    let Some(guests) = load_guests(accounts).await else {
        state.failed_at = Some(Instant::now());
        return false;
    };
    state.failed_at = None;
    let mut data = stats.data.lock().await;
    for (key, value) in guests {
        if data.get(&key).is_none_or(|local| state.saved.get(&key) == Some(local)) {
            data.insert(key.clone(), value.clone());
            state.saved.insert(key, value);
        }
    }
    if state.loaded.is_none() {
        tokio::spawn(flush_guests(accounts.clone(), stats.clone()));
    }
    state.loaded = Some(Instant::now());
    true
}

async fn index(accounts: &Accounts) -> Option<Vec<String>> {
    let text = accounts.blob_get(EVENTS, INDEX).await.ok()?;
    Some(text.map_or_else(Vec::new, |text| text.lines().map(str::to_owned).collect()))
}

async fn load_events(accounts: &Accounts) -> Option<Vec<String>> {
    let ids = index(accounts).await?;
    let chunks = join_all(ids.iter().map(|id| accounts.blob_get(EVENTS, id))).await;
    let chunks: Result<Vec<_>, _> = chunks.into_iter().collect();
    Some(chunks.ok()?.into_iter().flatten().collect())
}

async fn load_guests(accounts: &Accounts) -> Option<HashMap<String, SavedStats>> {
    match accounts.blob_get(GUESTS, ALL).await.ok()? {
        Some(text) => serde_json::from_str(&text).ok(),
        None => Some(HashMap::new()),
    }
}

async fn register(accounts: &Accounts, id: &str) -> bool {
    let Some(mut ids) = index(accounts).await else { return false };
    if ids.iter().any(|known| known == id) {
        return true;
    }
    ids.push(id.to_owned());
    accounts.blob_put(EVENTS, INDEX, &ids.join("\n")).await.is_ok()
}

async fn flush_events(accounts: Arc<Accounts>) {
    let instance = rand::random::<u32>();
    let mut id = String::new();
    let mut hour = 0;
    let mut chunk = String::new();
    let mut dirty = false;
    let mut registered = false;
    let mut waiting: Vec<String> = Vec::new();
    let mut uncommitted = 0;
    loop {
        tokio::time::sleep(FLUSH).await;
        waiting.extend(analytics::take_pending());
        let now = crate::now_ms();
        if !dirty && !waiting.is_empty() && (id.is_empty() || now / HOUR_MS != hour || chunk.len() >= CHUNK_BYTES) {
            hour = now / HOUR_MS;
            id = format!("{now:013}-{instance:08x}");
            chunk.clear();
            registered = false;
        }
        let mut taken = 0;
        for line in &waiting {
            if chunk.len() >= CHUNK_BYTES {
                break;
            }
            chunk.push_str(line);
            chunk.push('\n');
            taken += 1;
        }
        waiting.drain(..taken);
        uncommitted += taken;
        dirty |= taken > 0;
        if !dirty {
            continue;
        }
        // Keep refresh from replaying a snapshot taken before this upload is acknowledged.
        let _state = state().lock().await;
        if accounts.blob_put(EVENTS, &id, &chunk).await.is_ok() {
            if !registered {
                registered = register(&accounts, &id).await;
            }
            dirty = !registered;
            if registered {
                analytics::uploaded(uncommitted);
                uncommitted = 0;
            }
        }
    }
}

async fn flush_guests(accounts: Arc<Accounts>, stats: Arc<StatsStore>) {
    loop {
        tokio::time::sleep(FLUSH).await;
        let mut state = GUEST_STATE.get_or_init(Default::default).lock().await;
        let changed: Vec<(String, SavedStats)> = {
            stats.data.lock().await.iter()
                .filter(|(key, value)| state.saved.get(*key) != Some(*value))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        };
        if changed.is_empty() {
            continue;
        }
        let Some(mut all) = load_guests(&accounts).await else { continue };
        all.extend(changed.iter().cloned());
        let Ok(text) = serde_json::to_string(&all) else { continue };
        if accounts.blob_put(GUESTS, ALL, &text).await.is_ok() {
            state.saved.extend(changed);
        }
    }
}
