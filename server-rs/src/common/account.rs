use crate::stats::SavedStats;
use crate::local_accounts::LocalAccounts;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{watch, Mutex, OnceCell};

const PROJECT: &str = "kbffa-75b77";
const DOCUMENTS: &str = "projects/kbffa-75b77/databases/(default)/documents";
const API: &str = "https://firestore.googleapis.com/v1";
const SCOPE: &str = "https://www.googleapis.com/auth/datastore";
const AUDIENCE: &str = "//iam.googleapis.com/projects/911876914142/locations/global/workloadIdentityPools/kbffa-vercel/providers/production";
const STATS_CACHE_TTL: Duration = Duration::from_secs(10);
const MODERATION_CACHE_TTL: Duration = Duration::from_secs(5);
type Result<T> = std::result::Result<T, &'static str>;
fn guest_field_key(key: &str) -> String {
    let mut encoded = String::with_capacity(key.len() * 2);
    for byte in key.bytes() { use std::fmt::Write as _; let _ = write!(encoded, "{byte:02x}"); }
    encoded
}

fn guest_field_decode(encoded: &str) -> Option<String> {
    if encoded.len() % 2 != 0 { return None; }
    let bytes = (0..encoded.len()).step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).ok())
        .collect::<Option<Vec<_>>>()?;
    String::from_utf8(bytes).ok()
}
pub(crate) const ADMIN_EMAILS: &[&str] = &[
    "jonathanbiju2010@gmail.com",
    "joshuabijupiravom@gmail.com",
];

fn is_verified_admin(user: &Value) -> bool {
    user["emailVerified"] == true
        && user["email"].as_str().is_some_and(|email| {
            ADMIN_EMAILS.iter().any(|admin| email.eq_ignore_ascii_case(admin))
        })
}

#[derive(Clone)]
pub struct Identity {
    pub uid: String,
    pub verified_admin_email: bool,
    pub verified_email: Option<String>,
}

#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct Moderation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
    pub ban_until: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rank: Option<crate::moderation::Rank>,
}

impl Moderation {
    pub fn is_empty(&self) -> bool { self.admin.is_none() && self.ban_until == 0 && self.rank.is_none() }
}

pub struct Accounts {
    local: Option<LocalAccounts>,
    client: Client,
    api_key: String,
    token: Mutex<Option<(Instant, String)>>,
    adc: OnceCell<Arc<dyn gcp_auth::TokenProvider>>,
    runtime_identity: std::sync::RwLock<Option<String>>,
    verified: std::sync::Mutex<std::collections::HashMap<String, (Instant, Identity)>>,
    profiles: std::sync::Mutex<std::collections::HashMap<String, (Option<String>, i64)>>,
    owners: std::sync::Mutex<std::collections::HashMap<String, (Instant, Option<String>)>>,
    stats_cache: std::sync::Mutex<std::collections::HashMap<String, (Instant, SavedStats)>>,
    moderation_cache: std::sync::Mutex<std::collections::HashMap<String, (Instant, Moderation)>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_verified_allowlisted_emails_get_admin_access() {
        for email in ADMIN_EMAILS {
            assert!(is_verified_admin(&json!({"email": email.to_ascii_uppercase(), "emailVerified": true})));
            assert!(!is_verified_admin(&json!({"email": email, "emailVerified": false})));
        }
        assert!(!is_verified_admin(&json!({"email": "other@example.com", "emailVerified": true})));
    }

    #[tokio::test]
    async fn guests_and_invalid_tokens_are_distinct() {
        let service = Accounts::new();
        assert!(matches!(service.identity(&Value::Null).await, Ok(None)));
        assert!(service.identity(&json!("invalid")).await.is_err());
        let claims = URL_SAFE_NO_PAD.encode(br#"{"aud":"another-project"}"#);
        assert!(service
            .identity(&json!(format!("x.{claims}.x")))
            .await
            .is_err());
    }

    #[tokio::test]
    async fn firestore_reads_recover_from_interrupted_body_and_service_error() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            for response in [
                "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{",
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
            ] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(stream.read_u8().await.unwrap());
                }
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.shutdown().await.unwrap();
            }
        });
        let mut accounts = Accounts::new();
        accounts.client = Client::builder().no_proxy().timeout(Duration::from_secs(2)).build().unwrap();
        *accounts.token.lock().await = Some((Instant::now() + Duration::from_secs(30), "test".to_owned()));
        let result = accounts.read_firestore(accounts.client.get(url), "test", true, "read failed").await;
        assert_eq!(result, Ok(Some(json!({}))));
        server.await.unwrap();
    }

    #[tokio::test]
    async fn local_accounts_keep_names_and_stats_across_restarts() {
        let path = std::env::temp_dir().join(format!("kbffa-account-test-{:032x}.json", rand::random::<u128>()));
        let local = LocalAccounts::open(path.clone()).await.unwrap();
        local.claim("google-1", None, "PlayerOne", 12).await.unwrap();
        assert!(local.claim("google-2", None, "playerone", 13).await.is_err());
        let initial = SavedStats::default();
        let next = SavedStats { kills: 3, max_kill_streak: 2, ..SavedStats::default() };
        local.record("google-1", &initial, &next).await.unwrap();
        local.grant_coins("google-1", 25).await.unwrap();
        local.moderate("account-google-1", Some(true), Some(4321), None).await.unwrap();
        let reopened = LocalAccounts::open(path.clone()).await.unwrap();
        assert_eq!(reopened.owner("PLAYERONE").await.as_deref(), Some("google-1"));
        assert_eq!(reopened.get("google-1").await.stats.kills, 3);
        assert_eq!(reopened.get("google-1").await.stats.coins, 25);
        let state = reopened.get("account-google-1").await.moderation;
        assert_eq!(state.admin, Some(true));
        assert_eq!(state.ban_until, 4321);
        assert_eq!(Accounts::parse_stats(&json!({"name":{"stringValue":"PlayerOne"}})).unwrap().kills, 0);
        tokio::fs::remove_file(path).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "uses the linked Firebase project and a temporary parkour save"]
    async fn firestore_restores_parkour_after_disconnect() {
        let service = Arc::new(Accounts::new());
        let key = format!("test-{:032x}", rand::random::<u128>());
        let mut saved = crate::progress::Saved::default();
        saved.pos = Some((-42.2, 53.2, 860.5, 1.0, 0.2));
        saved.spawn = Some((-52.5, 52.0, 856.5, 270.0, 0.0));
        saved.scores.insert("level".into(), 5);
        saved.revision = 2;
        let writer = service.parkour_writer(key.clone());
        writer.send_replace(Some(saved.clone()));
        drop(writer);
        let fresh = Accounts::new();
        tokio::time::timeout(Duration::from_secs(25), async {
            while fresh.parkour_save(&key).await.unwrap().is_none() {
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }).await.unwrap();
        service.write_parkour(&key, &crate::progress::Saved::default()).await.unwrap();
        let restored = fresh.parkour_save(&key).await.unwrap();
        service.client.delete(format!("{API}/{DOCUMENTS}/kbffaParkour/{key}"))
            .bearer_auth(service.bearer().await.unwrap()).send().await.unwrap().error_for_status().unwrap();
        assert!(restored == Some(saved));
    }

    #[tokio::test]
    #[ignore = "uses the linked Firebase project and a temporary stats record"]
    async fn firestore_saves_and_restores_across_sessions() {
        let service = Arc::new(Accounts::new());
        let uid = format!("integration-{:032x}", rand::random::<u128>());
        let mut expected = service.load(&uid).await.unwrap();
        assert_eq!(expected.kills, 0);
        for (name, kills) in [("FirstName", 2), ("NewName", 5)] {
            let writer = service.record(uid.clone(), name.into(), expected.clone());
            expected.kills = kills;
            expected.max_kill_streak = 2;
            writer.send_replace(expected.clone());
            drop(writer);
            tokio::time::timeout(Duration::from_secs(25), async {
                loop {
                    if service.load(&uid).await.unwrap() == expected {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            })
            .await
            .unwrap();
        }
        let path = format!("{DOCUMENTS}/kbffaPlayers/{uid}");
        let token = service.bearer().await.unwrap();
        let sessions: Value = service
            .client
            .get(format!("{API}/{path}/sessions"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        for s in sessions["documents"].as_array().unwrap() {
            let child = s["name"].as_str().unwrap();
            assert!(child.starts_with(&format!("{path}/sessions/")));
            service
                .client
                .delete(format!("{API}/{child}"))
                .bearer_auth(&token)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap();
        }
        service
            .client
            .delete(format!("{API}/{path}"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }
}

impl Accounts {
    pub fn new() -> Self {
        let config: Value =
            serde_json::from_str(include_str!("../../../src/common/firebase-config.json")).unwrap();
        Self {
            local: None,
            client: Client::builder()
                .timeout(Duration::from_secs(8))
                .build()
                .unwrap(),
            api_key: config["apiKey"].as_str().unwrap().to_owned(),
            token: Mutex::new(None),
            adc: OnceCell::new(),
            runtime_identity: Default::default(),
            verified: Default::default(),
            profiles: Default::default(),
            owners: Default::default(),
            stats_cache: Default::default(),
            moderation_cache: Default::default(),
        }
    }

    pub async fn for_server(root: &std::path::Path) -> std::io::Result<Self> {
        let mut accounts = Self::new();
        let cloud = std::env::var_os("VERCEL").is_some()
            || std::env::var_os("VERCEL_OIDC_TOKEN").is_some()
            || std::env::var_os("GOOGLE_APPLICATION_CREDENTIALS").is_some()
            || std::env::var("KBFFA_LOCAL_FIREBASE_CLI").as_deref() == Ok("1");
        if !cloud {
            let data = root.join("data");
            tokio::fs::create_dir_all(&data).await?;
            accounts.local = Some(LocalAccounts::open(data.join("accounts.json")).await?);
        }
        Ok(accounts)
    }

    pub fn token_expiry(token: &Value) -> Option<i64> {
        let payload = token.as_str()?.split('.').nth(1)?;
        let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        claims["exp"].as_i64()?.checked_mul(1000).filter(|expiry| *expiry > crate::now_ms())
    }

    pub async fn identity(&self, token: &Value) -> Result<Option<Identity>> {
        if token.is_null() {
            return Ok(None);
        }
        let invalid = "Google session expired or invalid. Sign in again.";
        Self::token_expiry(token).ok_or(invalid)?;
        let token = token.as_str().ok_or(invalid)?;
        if let Some((until, identity)) = self.verified.lock().unwrap().get(token) {
            if *until > Instant::now() {
                return Ok(Some(identity.clone()));
            }
        }
        let payload = token.split('.').nth(1).ok_or(invalid)?;
        let claims: Value =
            serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).map_err(|_| invalid)?)
                .map_err(|_| invalid)?;
        if claims["aud"] != PROJECT
            || claims["iss"] != format!("https://securetoken.google.com/{PROJECT}")
            || claims["firebase"]["sign_in_provider"] != "google.com"
        {
            return Err(invalid);
        }
        // Firebase validates the original signed token before its UID is trusted.
        let response = self
            .client
            .post("https://identitytoolkit.googleapis.com/v1/accounts:lookup")
            .query(&[("key", &self.api_key)])
            .json(&json!({"idToken":token}))
            .send()
            .await
            .map_err(|_| "Cannot reach Google sign-in. Try again.")?
            .error_for_status()
            .map_err(|_| invalid)?;
        let user: Value = response.json().await.map_err(|_| invalid)?;
        let user = &user["users"][0];
        let uid = user["localId"].as_str().ok_or(invalid)?;
        if user["disabled"] == true
            || claims["sub"] != uid
            || uid.is_empty()
            || uid.len() > 128
            || uid.contains(['/', '?', '#', '%'])
            || uid.starts_with('.')
        {
            return Err(invalid);
        }
        let ttl = claims["exp"].as_u64().map(|exp| exp.saturating_sub(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(u64::MAX))).unwrap_or(0).min(600);
        let mut verified = self.verified.lock().unwrap();
        if verified.len() > 5000 {
            verified.retain(|_, (until, _)| *until > Instant::now());
        }
        let identity = Identity {
            uid: uid.to_owned(),
            verified_admin_email: is_verified_admin(user),
            verified_email: (user["emailVerified"] == true).then(|| user["email"].as_str()).flatten().map(str::to_ascii_lowercase),
        };
        verified.insert(token.to_owned(), (Instant::now() + Duration::from_secs(ttl), identity.clone()));
        Ok(Some(identity))
    }

    pub fn observe_request(&self, headers: &hyper::HeaderMap) {
        if std::env::var_os("VERCEL").is_some() {
            if let Some(token) = headers
                .get("x-vercel-oidc-token")
                .and_then(|v| v.to_str().ok())
            {
                self.runtime_identity
                    .write()
                    .unwrap()
                    .replace(token.to_owned());
            }
        }
    }

    async fn bearer(&self) -> Result<String> {
        let unavailable = "Account storage is unavailable. Try again.";
        let mut cached = self.token.lock().await;
        if let Some((until, token)) = cached.as_ref() {
            if *until > Instant::now() {
                return Ok(token.clone());
            }
        }
        let subject = self
            .runtime_identity
            .read()
            .unwrap()
            .clone()
            .or_else(|| std::env::var("VERCEL_OIDC_TOKEN").ok());
        if let Some(subject) = subject {
            let payload = subject
                .split('.')
                .nth(1)
                .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .ok_or(unavailable)?;
            let audience = if payload["iss"] == "https://oidc.vercel.com" {
                format!("{AUDIENCE}-global")
            } else {
                AUDIENCE.to_owned()
            };
            let response: Value = self.client.post("https://sts.googleapis.com/v1/token").json(&json!({
                "audience":audience, "grantType":"urn:ietf:params:oauth:grant-type:token-exchange",
                "requestedTokenType":"urn:ietf:params:oauth:token-type:access_token",
                "subjectTokenType":"urn:ietf:params:oauth:token-type:jwt","subjectToken":subject,"scope":SCOPE
            })).send().await.map_err(|_| unavailable)?.error_for_status().map_err(|_| unavailable)?
                .json().await.map_err(|_| unavailable)?;
            let token = response["access_token"]
                .as_str()
                .ok_or(unavailable)?
                .to_owned();
            let ttl = response["expires_in"]
                .as_u64()
                .unwrap_or(60)
                .saturating_sub(30);
            *cached = Some((Instant::now() + Duration::from_secs(ttl), token.clone()));
            return Ok(token);
        }
        if (cfg!(debug_assertions) || std::env::var("KBFFA_LOCAL_FIREBASE_CLI").as_deref() == Ok("1"))
            && std::env::var_os("VERCEL").is_none()
            && std::env::var_os("GOOGLE_APPLICATION_CREDENTIALS").is_none()
        {
            let helper = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../scripts/firebase-dev-token.cjs");
            if let Ok(output) = tokio::process::Command::new("node")
                .arg(helper)
                .output()
                .await
            {
                if output.status.success() {
                    let token = String::from_utf8(output.stdout).map_err(|_| unavailable)?;
                    if !token.is_empty() {
                        *cached = Some((Instant::now() + Duration::from_secs(60), token.clone()));
                        return Ok(token);
                    }
                }
            }
        }
        let provider = self
            .adc
            .get_or_try_init(gcp_auth::provider)
            .await
            .map_err(|_| unavailable)?;
        Ok(provider
            .token(&[SCOPE])
            .await
            .map_err(|_| unavailable)?
            .as_str()
            .to_owned())
    }

    async fn document(&self, path: &str) -> Result<Option<Value>> {
        let error = "Could not load saved stats. Try again.";
        let collection = path.split('/').rev().nth(1).unwrap_or("unknown");
        self.read_firestore(self.client.get(format!("{API}/{path}")), collection, true, error).await
    }

    async fn read_firestore(
        &self,
        request: RequestBuilder,
        collection: &str,
        missing_ok: bool,
        error: &'static str,
    ) -> Result<Option<Value>> {
        let mut token = self.bearer().await?;
        let mut refreshed = false;
        let retry_delays = [200, 600, 1500];
        for attempt in 0..=retry_delays.len() {
            let response = request.try_clone().ok_or(error)?
                .bearer_auth(&token)
                .send()
                .await;
            let transient = match response {
                Ok(response) if missing_ok && response.status() == StatusCode::NOT_FOUND => return Ok(None),
                Ok(response) if response.status().is_success() => match response.bytes().await {
                    Ok(body) => return serde_json::from_slice(&body).map(Some).map_err(|_| error),
                    Err(_) => {
                        eprintln!("firestore read {collection}: response body error");
                        true
                    }
                },
                Ok(response) => {
                    let status = response.status();
                    eprintln!("firestore read {collection}: {status}");
                    if status == StatusCode::TOO_MANY_REQUESTS && response.json::<Value>().await.ok()
                        .is_some_and(|body| body["error"]["message"] == "Quota exceeded.")
                    {
                        return Err(error);
                    }
                    if status == StatusCode::UNAUTHORIZED && !refreshed && attempt < retry_delays.len() {
                        {
                            let mut cached = self.token.lock().await;
                            if cached.as_ref().is_some_and(|(_, current)| *current == token) {
                                *cached = None;
                            }
                        }
                        token = self.bearer().await?;
                        refreshed = true;
                        continue;
                    }
                    status == StatusCode::TOO_MANY_REQUESTS
                        || status == StatusCode::REQUEST_TIMEOUT
                        || status.is_server_error()
                }
                Err(err) => {
                    eprintln!("firestore read {collection}: request error");
                    err.is_connect() || err.is_timeout() || err.is_request()
                }
            };
            if !transient || attempt == retry_delays.len() {
                return Err(error);
            }
            tokio::time::sleep(Duration::from_millis(retry_delays[attempt])).await;
        }
        Err(error)
    }

    pub async fn load(&self, uid: &str) -> Result<SavedStats> {
        if let Some(local) = &self.local {
            return Ok(local.get(uid).await.stats);
        }
        if let Some((at, stats)) = self.stats_cache.lock().unwrap().get(uid) {
            if at.elapsed() < STATS_CACHE_TTL { return Ok(stats.clone()); }
        }
        let Some(doc) = self
            .document(&format!("{DOCUMENTS}/kbffaPlayers/{uid}"))
            .await?
        else {
            let stats = SavedStats::default();
            self.stats_cache.lock().unwrap().insert(uid.to_owned(), (Instant::now(), stats.clone()));
            return Ok(stats);
        };
        let stats = Self::parse_stats(&doc["fields"])?;
        self.stats_cache.lock().unwrap().insert(uid.to_owned(), (Instant::now(), stats.clone()));
        Ok(stats)
    }

    fn parse_stats(fields: &Value) -> Result<SavedStats> {
        let mut values = serde_json::to_value(SavedStats::default()).unwrap();
        for (key, value) in values.as_object_mut().unwrap() {
            if fields[key].is_null() {
                continue;
            }
            if key == "unlockedBlocks" || key == "unlockedKillMsgs" {
                let ids: Vec<u8> = fields[key]["arrayValue"]["values"].as_array().into_iter().flatten()
                    .filter_map(|entry| entry["integerValue"].as_str()?.parse().ok()).collect();
                *value = json!(ids);
                continue;
            }
            let n = fields[key]["integerValue"]
                .as_str()
                .and_then(|x| x.parse::<i64>().ok())
                .ok_or("Invalid saved stats.")?;
            *value = json!(n);
        }
        serde_json::from_value(values).map_err(|_| "Invalid saved stats.")
    }

    pub async fn profile(&self, uid: &str) -> Result<(Option<String>, i64)> {
        if let Some(local) = &self.local {
            let row = local.get(uid).await;
            return Ok(((!row.name.is_empty()).then_some(row.name), row.changed_at));
        }
        if let Some(p) = self.profiles.lock().unwrap().get(uid) {
            return Ok(p.clone());
        }
        let doc = self
            .document(&format!("{DOCUMENTS}/kbffaPlayers/{uid}"))
            .await?;
        let fields = doc.as_ref().map(|d| &d["fields"]);
        let at = fields
            .and_then(|f| f["nameChangedAt"]["integerValue"].as_str())
            .and_then(|s| s.parse::<i64>().ok());
        let name = at
            .and(fields.and_then(|f| f["name"]["stringValue"].as_str()))
            .map(str::to_owned);
        let result = (name, at.unwrap_or(0));
        self.profiles.lock().unwrap().insert(uid.to_owned(), result.clone());
        Ok(result)
    }

    pub async fn name_owner(&self, name: &str) -> Result<Option<String>> {
        if let Some(local) = &self.local {
            return Ok(local.owner(name).await);
        }
        if std::env::var("KBFFA_OFFLINE").as_deref() == Ok("1") && std::env::var_os("VERCEL").is_none() {
            return Ok(None);
        }
        let key = name.to_lowercase();
        if let Some((until, owner)) = self.owners.lock().unwrap().get(&key) {
            if *until > Instant::now() {
                return Ok(owner.clone());
            }
        }
        let owner = self
            .document(&format!("{DOCUMENTS}/kbffaNames/{key}"))
            .await?
            .and_then(|d| d["fields"]["uid"]["stringValue"].as_str().map(str::to_owned));
        self.owners.lock().unwrap().insert(key, (Instant::now() + Duration::from_secs(300), owner.clone()));
        Ok(owner)
    }

    pub async fn claim_name(&self, uid: &str, old: Option<&str>, name: &str, now: i64, verified_admin_email: bool) -> Result<()> {
        if old.is_some_and(|old| old.eq_ignore_ascii_case("JonuMon")) && !name.eq_ignore_ascii_case("JonuMon") {
            return Err("The JonuMon admin name is reserved.");
        }
        if name.eq_ignore_ascii_case("JonuMon")
            && !verified_admin_email
            && !std::env::var("KBFFA_ADMIN_UID").ok().is_some_and(|admin| admin == uid)
        {
            return Err("The JonuMon admin name is reserved.");
        }
        if let Some(local) = &self.local {
            return local.claim(uid, old, name, now).await;
        }
        let failed = "Could not save your name. Try again.";
        let key = name.to_lowercase();
        let mut writes = Vec::new();
        if old.map(str::to_lowercase).as_deref() != Some(key.as_str()) {
            writes.push(json!({"update":{"name":format!("{DOCUMENTS}/kbffaNames/{key}"),"fields":{"uid":{"stringValue":uid}}},"currentDocument":{"exists":false}}));
            if let Some(old) = old {
                writes.push(json!({"delete":format!("{DOCUMENTS}/kbffaNames/{}", old.to_lowercase())}));
            }
        }
        writes.push(json!({"update":{"name":format!("{DOCUMENTS}/kbffaPlayers/{uid}"),"fields":{"name":{"stringValue":name},"nameChangedAt":{"integerValue":now.to_string()}}},"updateMask":{"fieldPaths":["name","nameChangedAt"]}}));
        let r = self
            .client
            .post(format!("{API}/{DOCUMENTS}:commit"))
            .bearer_auth(self.bearer().await?)
            .json(&json!({"writes":writes}))
            .send()
            .await
            .map_err(|_| failed)?;
        if r.status().is_success() {
            let long = Instant::now() + Duration::from_secs(3600);
            let mut owners = self.owners.lock().unwrap();
            if let Some(old) = old {
                if old.to_lowercase() != key {
                    owners.insert(old.to_lowercase(), (long, None));
                }
            }
            owners.insert(key, (long, Some(uid.to_owned())));
            drop(owners);
            self.profiles.lock().unwrap().insert(uid.to_owned(), (Some(name.to_owned()), now));
            Ok(())
        } else if r.status().as_u16() == 409 {
            Err("That name is already taken.")
        } else {
            Err(failed)
        }
    }

    async fn list_document_page(&self, collection: &str, page: &str, failed: &'static str) -> Result<Value> {
        let request = self.client.get(format!("{API}/{DOCUMENTS}/{collection}"))
            .query(&[("pageSize", "300"), ("pageToken", page)]);
        self.read_firestore(request, collection, false, failed).await?.ok_or(failed)
    }

    pub async fn email_admin_overrides(&self) -> Result<Vec<(String, bool)>> {
        if let Some(local) = &self.local {
            return Ok(local.records().await.into_iter().filter_map(|(key, row)| {
                key.starts_with("email-").then_some((key, row.moderation.admin?))
            }).collect());
        }
        let failed = "Could not load the admin email list. Try again.";
        let index_path = format!("{DOCUMENTS}/kbffaModeration/admin-email-index");
        if let Ok(Some(index)) = self.document(&index_path).await {
            if let Some(value) = index["fields"]["emails"]["stringValue"].as_str() {
                if let Ok(emails) = serde_json::from_str::<std::collections::BTreeMap<String, bool>>(value) {
                    return Ok(emails.into_iter().filter_map(|(email, admin)| {
                        crate::moderation::email_key_for_index(&email).map(|key| (key, admin))
                    }).collect());
                }
            }
        }
        let mut page = String::new();
        let mut overrides = Vec::new();
        loop {
            let body = match self.list_document_page("kbffaModeration", &page, failed).await {
                Ok(body) => body,
                // Collection listing may be disabled for the production identity. The
                // command can still show built-in and online admins in that case.
                Err(_) => return Ok(Vec::new()),
            };
            overrides.extend(body["documents"].as_array().into_iter().flatten().filter_map(|doc| {
                let key = doc["name"].as_str()?.rsplit('/').next()?;
                let admin = doc["fields"]["admin"]["booleanValue"].as_bool()?;
                key.starts_with("email-").then(|| (key.to_owned(), admin))
            }));
            let Some(next) = body["nextPageToken"].as_str().filter(|page| !page.is_empty()) else { break };
            page = next.to_owned();
        }
        let mut emails = std::collections::BTreeMap::new();
        for (key, admin) in &overrides {
            if let Some(email) = crate::moderation::email_from_key_for_index(key) {
                emails.insert(email, *admin);
            }
        }
        if !emails.is_empty() {
            if let (Ok(value), Ok(token)) = (serde_json::to_string(&emails), self.bearer().await) {
                let _ = self.client.patch(&index_path)
                    .bearer_auth(&token)
                    .query(&[("updateMask.fieldPaths", "emails")])
                    .json(&json!({"fields":{"emails":{"stringValue":value}}}))
                    .send().await;
            }
        }
        Ok(overrides)
    }

    pub async fn leaderboard(&self) -> Result<Vec<(String, String, SavedStats)>> {
        if let Some(local) = &self.local {
            return Ok(local.records().await.into_iter().filter(|(_, row)| !row.name.is_empty())
                .map(|(uid, row)| (uid, row.name, row.stats)).collect());
        }
        let failed = "Could not load the leaderboard. Try again.";
        let mut page = String::new();
        let mut rows = Vec::new();
        loop {
            let body = self.list_document_page("kbffaPlayers", &page, failed).await?;
            for doc in body["documents"].as_array().into_iter().flatten() {
                let fields = &doc["fields"];
                if let (Some(path), Some(name)) = (doc["name"].as_str(), fields["name"]["stringValue"].as_str()) {
                    if let Ok(stats) = Self::parse_stats(fields) {
                        rows.push((path.rsplit('/').next().unwrap_or_default().to_owned(), name.to_owned(), stats));
                    }
                }
            }
            let Some(next) = body["nextPageToken"].as_str().filter(|page| !page.is_empty()) else { break };
            page = next.to_owned();
        }
        Ok(rows)
    }

    pub async fn blob_get(&self, collection: &str, id: &str) -> Result<Option<String>> {
        let Some(doc) = self.document(&format!("{DOCUMENTS}/{collection}/{id}")).await? else {
            return Ok(None);
        };
        Ok(doc["fields"]["data"]["stringValue"].as_str().map(str::to_owned))
    }

    pub async fn blob_put(&self, collection: &str, id: &str, data: &str) -> Result<()> {
        let failed = "Could not save data. Try again.";
        self.client.patch(format!("{API}/{DOCUMENTS}/{collection}/{id}"))
            .bearer_auth(self.bearer().await?)
            .json(&json!({"fields":{"data":{"stringValue":data}}}))
            .send().await.map_err(|_| failed)?
            .error_for_status().map_err(|error| {
                eprintln!("firestore write {collection}: {:?}", error.status());
                failed
            })?;
        Ok(())
    }

    pub async fn guest_stats_get(&self) -> Result<HashMap<String, SavedStats>> {
        let Some(doc) = self.document(&format!("{DOCUMENTS}/kbffaGuests/all")).await? else {
            return Ok(HashMap::new());
        };
        let fields = &doc["fields"];
        let mut all = fields["data"]["stringValue"].as_str()
            .and_then(|text| serde_json::from_str::<HashMap<String, SavedStats>>(text).ok())
            .unwrap_or_default();
        for (field, value) in fields.as_object().into_iter().flatten() {
            let Some(encoded) = field.strip_prefix("g_") else { continue };
            let Some(key) = guest_field_decode(encoded) else { continue };
            if let Some(text) = value["stringValue"].as_str() {
                if let Ok(stats) = serde_json::from_str(text) { all.insert(key, stats); }
            }
        }
        Ok(all)
    }

    pub async fn guest_stats_put(&self, changed: &[(String, SavedStats)]) -> Result<()> {
        if changed.is_empty() { return Ok(()); }
        let failed = "Could not save guest stats. Try again.";
        let mut fields = serde_json::Map::new();
        let mut masks = Vec::with_capacity(changed.len());
        for (key, stats) in changed {
            let field = format!("g_{}", guest_field_key(key));
            masks.push(("updateMask.fieldPaths", field.clone()));
            fields.insert(field, json!({"stringValue":serde_json::to_string(stats).map_err(|_| failed)?}));
        }
        self.client.patch(format!("{API}/{DOCUMENTS}/kbffaGuests/all"))
            .bearer_auth(self.bearer().await?)
            .query(&masks)
            .json(&json!({"fields":fields}))
            .send().await.map_err(|_| failed)?
            .error_for_status().map_err(|error| {
                eprintln!("firestore write kbffaGuests: {:?}", error.status());
                failed
            })?;
        Ok(())
    }

    pub fn uses_local_storage(&self) -> bool {
        self.local.is_some()
    }

    pub async fn moderation(&self, key: &str) -> Result<Moderation> {
        if let Some(local) = &self.local {
            return Ok(local.get(key).await.moderation);
        }
        if let Some((at, moderation)) = self.moderation_cache.lock().unwrap().get(key) {
            if at.elapsed() < MODERATION_CACHE_TTL { return Ok(moderation.clone()); }
        }
        let Some(doc) = self.document(&format!("{DOCUMENTS}/kbffaModeration/{key}")).await? else {
            let moderation = Moderation::default();
            self.moderation_cache.lock().unwrap().insert(key.to_owned(), (Instant::now(), moderation.clone()));
            return Ok(moderation);
        };
        let fields = &doc["fields"];
        let moderation = Moderation {
            admin: fields["admin"]["booleanValue"].as_bool(),
            ban_until: fields["banUntil"]["integerValue"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0),
            rank: fields["rank"]["stringValue"].as_str().and_then(|text| serde_json::from_str(text).ok()),
        };
        self.moderation_cache.lock().unwrap().insert(key.to_owned(), (Instant::now(), moderation.clone()));
        Ok(moderation)
    }

    pub async fn update_moderation(&self, key: &str, admin: Option<bool>, ban_until: Option<i64>, rank: Option<&crate::moderation::Rank>) -> Result<()> {
        let error = "Could not save the moderation change.";
        if let Some(local) = &self.local {
            return local.moderate(key, admin, ban_until, rank).await.map_err(|_| error);
        }
        let mut request = self.client.patch(format!("{API}/{DOCUMENTS}/kbffaModeration/{key}"))
            .bearer_auth(self.bearer().await?);
        let mut fields = serde_json::Map::new();
        if let Some(admin) = admin {
            request = request.query(&[("updateMask.fieldPaths", "admin")]);
            fields.insert("admin".into(), json!({"booleanValue": admin}));
        }
        if let Some(until) = ban_until {
            request = request.query(&[("updateMask.fieldPaths", "banUntil")]);
            fields.insert("banUntil".into(), json!({"integerValue": until.to_string()}));
        }
        if let Some(rank) = rank {
            request = request.query(&[("updateMask.fieldPaths", "rank")]);
            fields.insert("rank".into(), json!({"stringValue": serde_json::to_string(rank).map_err(|_| error)?}));
        }
        request.json(&json!({"fields": fields})).send().await
            .and_then(|response| response.error_for_status()).map_err(|_| error)?;
        self.moderation_cache.lock().unwrap().remove(key);
        if let Some(admin) = admin {
            if let Some(email) = crate::moderation::email_from_key_for_index(key) {
                let token = match self.bearer().await { Ok(token) => token, Err(_) => return Ok(()) };
                let index_path = format!("{DOCUMENTS}/kbffaModeration/admin-email-index");
                let mut emails = self.document(&index_path).await.ok().flatten()
                    .and_then(|doc| doc["fields"]["emails"]["stringValue"].as_str()
                        .and_then(|value| serde_json::from_str::<std::collections::BTreeMap<String, bool>>(value).ok()))
                    .unwrap_or_default();
                emails.insert(email, admin);
                if let Ok(value) = serde_json::to_string(&emails) {
                    let _ = self.client.patch(index_path)
                        .bearer_auth(token)
                        .query(&[("updateMask.fieldPaths", "emails")])
                        .json(&json!({"fields":{"emails":{"stringValue":value}}}))
                        .send().await;
                }
            }
        }
        Ok(())
    }

    pub async fn grant_coins(&self, uid: &str, amount: i64) -> Result<()> {
        if let Some(local) = &self.local { return local.grant_coins(uid, amount).await; }
        let path = format!("{DOCUMENTS}/kbffaPlayers/{uid}");
        let doc = self.document(&path).await?.ok_or("Registered player not found.")?;
        let stats = Self::parse_stats(&doc["fields"])?;
        let balance = crate::moderation::coin_balance(stats.coins, amount)?;
        let version = doc["updateTime"].as_str().ok_or("Could not read the account version.")?;
        self.client.patch(format!("{API}/{path}"))
            .bearer_auth(self.bearer().await?)
            .query(&[("updateMask.fieldPaths", "coins"), ("currentDocument.updateTime", version)])
            .json(&json!({"fields":{"coins":{"integerValue":balance.to_string()}}}))
            .send().await.and_then(|response| response.error_for_status())
            .map_err(|_| "Could not confirm the coin grant. Check the balance before retrying.")?;
        Ok(())
    }

    pub async fn parkour_save(&self, key: &str) -> Result<Option<crate::progress::Saved>> {
        if self.uses_local_storage() {
            return Ok(None);
        }
        let doc = self.document(&format!("{DOCUMENTS}/kbffaParkour/{key}")).await?;
        doc.map(|d| Self::decode_parkour(&d)).transpose()
    }

    fn decode_parkour(doc: &Value) -> Result<crate::progress::Saved> {
        let text = doc["fields"]["save"]["stringValue"].as_str().ok_or("Invalid parkour save.")?;
        serde_json::from_str(text).map_err(|_| "Invalid parkour save.")
    }

    async fn write_parkour(&self, key: &str, saved: &crate::progress::Saved) -> Result<()> {
        let path = format!("{DOCUMENTS}/kbffaParkour/{key}");
        let prior = self.document(&path).await?;
        let condition = if let Some(doc) = prior {
            if Self::decode_parkour(&doc)?.revision >= saved.revision { return Ok(()); }
            json!({"updateTime": doc["updateTime"]})
        } else {
            json!({"exists": false})
        };
        let fields = json!({"save":{"stringValue":serde_json::to_string(saved).map_err(|_| "Invalid parkour save.")?}});
        self.client.post(format!("{API}/{DOCUMENTS}:commit")).bearer_auth(self.bearer().await?)
            .json(&json!({"writes":[{"update":{"name":path,"fields":fields},"currentDocument":condition}]}))
            .send().await.and_then(|r| r.error_for_status()).map_err(|_| "Could not save parkour progress.")?;
        Ok(())
    }

    pub fn parkour_writer(self: &Arc<Self>, key: String) -> watch::Sender<Option<crate::progress::Saved>> {
        let (tx, mut rx) = watch::channel(None);
        let service = self.clone();
        tokio::spawn(async move {
            let checkpoint = |save: &crate::progress::Saved| (save.spawn, save.scores.get("level").copied());
            let mut last_checkpoint = None;
            while rx.changed().await.is_ok() {
                // Save new checkpoints promptly and batch ordinary movement.
                // Closing the session wakes the writer for its final save.
                let _ = tokio::time::timeout(Duration::from_secs(20), rx.wait_for(|save| {
                    save.as_ref().is_some_and(|save| Some(checkpoint(save)) != last_checkpoint)
                })).await;
                let mut delay = 3;
                loop {
                    let latest = rx.borrow_and_update().clone();
                    let Some(saved) = latest else { break };
                    if service.write_parkour(&key, &saved).await.is_ok() {
                        last_checkpoint = Some(checkpoint(&saved));
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(60);
                }
            }
        });
        tx
    }

    pub fn record(
        self: &Arc<Self>,
        uid: String,
        _name: String,
        initial: SavedStats,
    ) -> watch::Sender<SavedStats> {
        let (tx, mut rx) = watch::channel(initial.clone());
        let service = self.clone();
        tokio::spawn(async move {
            let path = format!("{DOCUMENTS}/kbffaPlayers/{uid}");
            let checkpoint = format!("{path}/sessions/{:032x}", rand::random::<u128>());
            let mut prior = initial;
            let mut version = None;
            let mut sequence = 0u64;
            while rx.changed().await.is_ok() {
                // Coalesce rapid kills, deaths and rewards into one atomic commit.
                tokio::time::sleep(Duration::from_secs(3)).await;
                let next = rx.borrow_and_update().clone();
                if prior == next {
                    continue;
                }
                if let Some(local) = &service.local {
                    while let Err(err) = local.record(&uid, &prior, &next).await {
                        eprintln!("Retrying local account stats save: {err}");
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                    prior = next;
                    continue;
                }
                sequence += 1;
                let mut transforms: Vec<_> = [
                    ("coins", next.coins - prior.coins), ("kills", next.kills - prior.kills), ("deaths", next.deaths - prior.deaths),
                    ("pearlsThrown", next.pearls_thrown - prior.pearls_thrown),
                    ("bounty", next.bounty - prior.bounty),
                    ("blocksPlaced", next.blocks_placed - prior.blocks_placed),
                ].into_iter().map(|(field, delta)| json!({"fieldPath":field,"increment":{"integerValue":delta.to_string()}}))
                    .chain(std::iter::once(json!({"fieldPath":"maxKillStreak","maximum":{"integerValue":next.max_kill_streak.to_string()}}))).collect();
                let unlocked: Vec<_> = next.unlocked_blocks.iter().filter(|id| !prior.unlocked_blocks.contains(id))
                    .map(|id| json!({"integerValue": id.to_string()})).collect();
                if !unlocked.is_empty() {
                    transforms.push(json!({"fieldPath":"unlockedBlocks","appendMissingElements":{"values":unlocked}}));
                }
                let unlocked_msgs: Vec<_> = next.unlocked_kill_msgs.iter().filter(|id| !prior.unlocked_kill_msgs.contains(id))
                    .map(|id| json!({"integerValue": id.to_string()})).collect();
                if !unlocked_msgs.is_empty() {
                    transforms.push(json!({"fieldPath":"unlockedKillMsgs","appendMissingElements":{"values":unlocked_msgs}}));
                }
                let batch = json!({"writes":[
                    {"update":{"name":path,"fields":{"deathStreak":{"integerValue":next.death_streak.to_string()}}},
                     "updateMask":{"fieldPaths":["deathStreak"]},"updateTransforms":transforms},
                    {"update":{"name":checkpoint,"fields":{"sequence":{"integerValue":sequence.to_string()}}},
                     "currentDocument":version.as_ref().map_or(json!({"exists":false}), |v: &String|json!({"updateTime":v}))}
                ]});
                let mut delay = 1;
                loop {
                    if let Ok(token) = service.bearer().await {
                        if let Ok(r) = service
                            .client
                            .post(format!("{API}/{DOCUMENTS}:commit"))
                            .bearer_auth(token)
                            .json(&batch)
                            .send()
                            .await
                        {
                            if r.status().is_success() {
                                if let Ok(body) = r.json::<Value>().await {
                                    if let Some(t) = body["writeResults"][1]["updateTime"].as_str()
                                    {
                                        version = Some(t.to_owned());
                                        break;
                                    }
                                }
                            }
                        }
                        // A lost response can follow a successful atomic commit. Check before retrying.
                        if let Ok(Some(doc)) = service.document(&checkpoint).await {
                            if doc["fields"]["sequence"]["integerValue"] == sequence.to_string() {
                                if let Some(t) = doc["updateTime"].as_str() {
                                    version = Some(t.to_owned());
                                    break;
                                }
                            }
                        }
                    }
                    eprintln!("Retrying Firebase stats save");
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(30);
                }
                service.stats_cache.lock().unwrap().insert(uid.clone(), (Instant::now(), next.clone()));
                prior = next;
            }
        });
        tx
    }
}
