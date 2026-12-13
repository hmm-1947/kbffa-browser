use crate::account::Accounts;
use crate::analytics;
use crate::stats::{SavedStats, StatsStore};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use std::time::Duration;

const EVENTS: &str = "kbffaAnalytics";
const GUESTS: &str = "kbffaGuests";
const FLUSH: Duration = Duration::from_secs(3);
const CHUNK_BYTES: usize = 600_000;
const HOUR_MS: i64 = 3_600_000;

static LOADING: AtomicBool = AtomicBool::new(false);

pub async fn ready() {
    for _ in 0..80 {
        if !LOADING.load(Ordering::Relaxed) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn load(accounts: &Accounts, collection: &str) -> Vec<(String, String)> {
    loop {
        match accounts.blob_list(collection).await {
            Ok(rows) => return rows,
            Err(error) => eprintln!("{collection}: {error}"),
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

pub fn start(accounts: Arc<Accounts>, stats: Arc<StatsStore>) {
    LOADING.store(true, Ordering::Relaxed);
    tokio::spawn(async move {
        let events = load(&accounts, EVENTS).await;
        analytics::replay(events.iter().flat_map(|(_, data)| data.lines()));
        let saved: HashMap<String, SavedStats> = load(&accounts, GUESTS).await.into_iter()
            .filter_map(|(key, data)| Some((key, serde_json::from_str(&data).ok()?)))
            .collect();
        stats.data.lock().await.extend(saved.clone());
        LOADING.store(false, Ordering::Relaxed);
        tokio::spawn(flush_events(accounts.clone()));
        flush_guests(accounts, stats, saved).await;
    });
}

async fn flush_events(accounts: Arc<Accounts>) {
    let instance = rand::random::<u32>();
    let mut id = String::new();
    let mut hour = 0;
    let mut chunk = String::new();
    let mut dirty = false;
    let mut waiting: Vec<String> = Vec::new();
    loop {
        tokio::time::sleep(FLUSH).await;
        waiting.extend(analytics::take_pending());
        let now = crate::now_ms();
        if !dirty && !waiting.is_empty() && (id.is_empty() || now / HOUR_MS != hour || chunk.len() >= CHUNK_BYTES) {
            hour = now / HOUR_MS;
            id = format!("{now:013}-{instance:08x}");
            chunk.clear();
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
        dirty |= taken > 0;
        if dirty {
            match accounts.blob_put(EVENTS, &id, &chunk).await {
                Ok(()) => dirty = false,
                Err(error) => eprintln!("analytics save: {error}"),
            }
        }
    }
}

async fn flush_guests(accounts: Arc<Accounts>, stats: Arc<StatsStore>, mut saved: HashMap<String, SavedStats>) {
    loop {
        tokio::time::sleep(FLUSH).await;
        let changed: Vec<(String, SavedStats)> = stats.data.lock().await.iter()
            .filter(|(key, value)| saved.get(*key) != Some(*value) && !key.contains(['/', '?', '#', '%']))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        for (key, value) in changed {
            let Ok(data) = serde_json::to_string(&value) else { continue };
            match accounts.blob_put(GUESTS, &key, &data).await {
                Ok(()) => {
                    saved.insert(key, value);
                }
                Err(error) => eprintln!("guest stats save: {error}"),
            }
        }
    }
}
