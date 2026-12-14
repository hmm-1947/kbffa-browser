use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const COOLDOWN: Duration = Duration::from_secs(600);

fn due(key: &str) -> bool {
    static SENT: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    let mut sent = SENT.get_or_init(Default::default).lock().unwrap();
    sent.retain(|_, at| at.elapsed() < COOLDOWN);
    if sent.contains_key(key) {
        return false;
    }
    sent.insert(key.to_owned(), Instant::now());
    true
}

fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

pub fn player_joined(key: &str, name: &str, parkour: bool, online: usize) {
    let (Some(phone), Some(apikey)) = (setting("KBFFA_WHATSAPP_PHONE"), setting("KBFFA_WHATSAPP_APIKEY")) else { return };
    if !due(key) {
        return;
    }
    let mode = if parkour { "Parkour" } else { "KBFFA" };
    let text = format!("{name} joined {mode}. Players online: {online}");
    tokio::spawn(async move {
        let sent = reqwest::Client::new()
            .get("https://api.callmebot.com/whatsapp.php")
            .query(&[("phone", phone.as_str()), ("text", text.as_str()), ("apikey", apikey.as_str())])
            .timeout(Duration::from_secs(20))
            .send()
            .await;
        match sent {
            Ok(response) if response.status().is_success() => {}
            Ok(response) => eprintln!("whatsapp notification: {}", response.status()),
            Err(error) => eprintln!("whatsapp notification: {}", error.without_url()),
        }
    });
}
