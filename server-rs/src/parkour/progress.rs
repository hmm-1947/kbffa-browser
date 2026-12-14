use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Saved {
    pub revision: u64,
    pub velocity: Option<(f64, f64, f64)>,
    pub pos: Option<(f64, f64, f64, f64, f64)>,
    pub spawn: Option<(f64, f64, f64, f64, f64)>,
    pub tags: Vec<String>,
    pub mode: Option<String>,
    pub elytra: bool,
    pub scores: HashMap<String, i32>,
}

#[derive(Default)]
pub struct Progress {
    path: Option<PathBuf>,
    pub data: HashMap<String, Saved>,
    pub dirty: bool,
}

pub type Shared = Arc<Mutex<Progress>>;

pub fn load(root: &Path) -> Shared {
    let path = root.join("data").join("parkour-progress.json");
    let data = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    Arc::new(Mutex::new(Progress { path: Some(path), data, dirty: false }))
}

pub fn spawn_save_loop(shared: Shared) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let out = {
                let mut p = shared.lock().unwrap();
                if !std::mem::take(&mut p.dirty) {
                    continue;
                }
                p.path.clone().zip(serde_json::to_string(&p.data).ok())
            };
            if let Some((path, text)) = out {
                if let Some(parent) = path.parent() {
                    let _ = tokio::fs::create_dir_all(parent).await;
                }
                let temp = path.with_extension("tmp");
                if tokio::fs::write(&temp, text).await.is_ok() {
                    let _ = tokio::fs::rename(&temp, &path).await;
                }
            }
        }
    });
}
