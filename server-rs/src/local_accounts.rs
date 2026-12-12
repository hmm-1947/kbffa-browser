use crate::stats::SavedStats;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, io, path::PathBuf};
use tokio::{fs, sync::Mutex};

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Record {
    pub name: String,
    pub changed_at: i64,
    pub stats: SavedStats,
}

pub struct LocalAccounts {
    path: PathBuf,
    rows: Mutex<HashMap<String, Record>>,
}

impl LocalAccounts {
    pub async fn open(path: PathBuf) -> io::Result<Self> {
        let rows = match fs::read(&path).await {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => HashMap::new(),
            Err(err) => return Err(err),
        };
        Ok(Self { path, rows: Mutex::new(rows) })
    }

    pub async fn get(&self, uid: &str) -> Record {
        self.rows.lock().await.get(uid).cloned().unwrap_or_default()
    }

    pub async fn owner(&self, name: &str) -> Option<String> {
        self.rows.lock().await.iter().find_map(|(uid, row)| {
            row.name.eq_ignore_ascii_case(name).then(|| uid.clone())
        })
    }

    pub async fn records(&self) -> HashMap<String, Record> {
        self.rows.lock().await.clone()
    }

    pub async fn claim(&self, uid: &str, old: Option<&str>, name: &str, now: i64) -> Result<(), &'static str> {
        let mut rows = self.rows.lock().await;
        if rows.get(uid).map(|row| row.name.as_str()) != old {
            return Err("Your name changed in another session. Refresh and try again.");
        }
        if rows.iter().any(|(id, row)| id != uid && row.name.eq_ignore_ascii_case(name)) {
            return Err("That name is already taken.");
        }
        let mut updated = rows.clone();
        let row = updated.entry(uid.to_owned()).or_default();
        row.name = name.to_owned();
        row.changed_at = now;
        self.save(&updated).await.map_err(|_| "Could not save your name. Try again.")?;
        *rows = updated;
        Ok(())
    }

    pub async fn record(&self, uid: &str, prior: &SavedStats, next: &SavedStats) -> io::Result<()> {
        let mut rows = self.rows.lock().await;
        let mut updated = rows.clone();
        let stats = &mut updated.get_mut(uid).ok_or(io::ErrorKind::NotFound)?.stats;
        stats.kills += next.kills - prior.kills;
        stats.coins += next.coins - prior.coins;
        for id in &next.unlocked_blocks {
            if !stats.unlocked_blocks.contains(id) { stats.unlocked_blocks.push(*id); }
        }
        stats.deaths += next.deaths - prior.deaths;
        stats.pearls_thrown += next.pearls_thrown - prior.pearls_thrown;
        stats.blocks_placed += next.blocks_placed - prior.blocks_placed;
        stats.death_streak = next.death_streak;
        stats.max_kill_streak = stats.max_kill_streak.max(next.max_kill_streak);
        self.save(&updated).await?;
        *rows = updated;
        Ok(())
    }

    async fn save(&self, rows: &HashMap<String, Record>) -> io::Result<()> {
        let temp = self.path.with_extension("tmp");
        fs::write(&temp, serde_json::to_vec(rows)?).await?;
        fs::rename(temp, &self.path).await
    }
}
