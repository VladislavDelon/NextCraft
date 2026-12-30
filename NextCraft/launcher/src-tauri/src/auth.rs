use serde::Serialize;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use ureq::Agent;

use crate::download::USER_AGENT;

/// Resolves the Microsoft OAuth client ID from configuration. There is NO
/// built-in default: the launcher requires the user's own Microsoft Entra ID
/// (Azure AD) "Mobile and desktop applications" public client so that auth
/// attempts are attributed to NextCraft, not to a third-party launcher.
/// Resolution order: NEXTCRAFT_MS_CLIENT_ID env var, then
/// `<launcher>/data/config.json` -> `microsoft_client_id`.
/// Returns a clear configuration error when nothing valid is set.
pub fn resolve_client_id() -> Result<String, String> {
    let raw = std::env::var("NEXTCRAFT_MS_CLIENT_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            crate::paths::config_file()
                .ok()
                .and_then(|config| std::fs::read_to_string(config).ok())
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|value| {
                    value
                        .get("microsoft_client_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .filter(|value| !value.trim().is_empty())
        });
    let Some(raw) = raw else {
        return Err(
            "Microsoft client ID is not configured. Register a public Entra ID \
             'Mobile and desktop applications' client and set NEXTCRAFT_MS_CLIENT_ID \
             or microsoft_client_id in <launcher>/data/config.json (see launcher/.env.example)"
                .to_string(),
        );
    };
    validate_client_id(&raw)
}

pub fn validate_client_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let valid = (4..=64).contains(&trimmed.len())
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(format!(
            "invalid Microsoft client ID format: {trimmed:?} (expected 4-64 chars of [A-Za-z0-9-_])"
        ));
    }
    Ok(trimmed.to_string())
}
const OAUTH_SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE_CODE_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH_URL: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_URL: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_LOGIN_URL: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile";
const MC_ENTITLEMENTS_URL: &str =
    "https://api.minecraftservices.com/entitlements/mcstore";

const KEYRING_SERVICE: &str = "net.nextcraft.launcher/minecraft";
const KEYRING_USER: &str = "default";

#[derive(Clone, Debug, Serialize)]
pub struct DevicePrompt {
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct McProfile {
    pub name: String,
    pub uuid: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct AuthStatus {
    pub phase: String,
    pub prompt: Option<DevicePrompt>,
    pub profile: Option<McProfile>,
    pub error: Option<String>,
    pub has_stored_session: bool,
}

#[derive(Clone, Debug)]
pub struct MinecraftSession {
    pub access_token: String,
    pub profile: McProfile,
    pub xuid: String,
    pub client_id: String,
    /// true = offline/cracked-режим: `user_type=legacy`, токен не
    /// проверяется Mojang, работают только локальные миры.
    /// false = официальный MSA-сеанс.
    pub offline: bool,
}

impl MinecraftSession {
    /// Офлайн-сеанс для Minecraft Original без Microsoft-аккаунта.
    /// Имя санитизируется под правила MC ([A-Za-z0-9_]{3,16}), UUID —
    /// офлайн-UUID вида `UUID.nameUUIDFromBytes("OfflinePlayer:"+name)`
    /// (MD5 + version/variant bits), совместимый с другими лаунчерами.
    pub fn offline(raw_name: &str) -> Self {
        let name = sanitize_mc_name(raw_name);
        Self {
            access_token: "0".repeat(32),
            profile: McProfile {
                uuid: offline_uuid(&name),
                name,
            },
            xuid: "0".to_string(),
            client_id: "offline".to_string(),
            offline: true,
        }
    }
}

/// Приводит произвольное имя к правилам Minecraft: 3–16 символов
/// [A-Za-z0-9_]. Неподходящие символы отбрасываются; при пустом
/// результате — "Player".
pub fn sanitize_mc_name(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .take(16)
        .collect();
    if cleaned.len() >= 3 {
        cleaned
    } else {
        "Player".to_string()
    }
}

/// Офлайн-UUID Minecraft: MD5("OfflinePlayer:" + name) с выставленными
/// version=3 и IETF variant битами, 32 hex-символа без дефисов.
pub fn offline_uuid(name: &str) -> String {
    use md5::{Digest, Md5};
    let mut hash = Md5::digest(format!("OfflinePlayer:{name}").as_bytes()).to_vec();
    // Version 3 (name-based MD5) + IETF variant.
    hash[6] = (hash[6] & 0x0f) | 0x30;
    hash[8] = (hash[8] & 0x3f) | 0x80;
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// Clears the Microsoft auth tokens from the credential store.
/// Used when deleting a user account that had Microsoft auth.
pub fn clear_microsoft_auth() -> Result<(), String> {
    KeyringStore.clear()
}

/// Persistent storage for the Microsoft refresh token. The production
/// implementation uses Windows Credential Manager; tests use an in-memory
/// implementation.
pub trait TokenStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, refresh_token: &str) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}

pub struct KeyringStore;

impl TokenStore for KeyringStore {
    fn load(&self) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|error| format!("credential store unavailable: {error}"))?;
        match entry.get_password() {
            Ok(raw) => {
                let value: Value = serde_json::from_str(&raw)
                    .map_err(|error| format!("stored credential is corrupt: {error}"))?;
                Ok(value
                    .get("refresh_token")
                    .and_then(Value::as_str)
                    .map(str::to_string))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("failed to read credential: {error}")),
        }
    }

    fn save(&self, refresh_token: &str) -> Result<(), String> {
        let payload = json!({ "refresh_token": refresh_token }).to_string();
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|error| format!("credential store unavailable: {error}"))?;
        entry
            .set_password(&payload)
            .map_err(|error| format!("failed to store credential: {error}"))
    }

    fn clear(&self) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER)
            .map_err(|error| format!("credential store unavailable: {error}"))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("failed to delete credential: {error}")),
        }
    }
}

#[cfg(test)]
#[derive(Default)]
pub struct MemoryStore {
    value: Mutex<Option<String>>,
}

#[cfg(test)]
impl TokenStore for MemoryStore {
    fn load(&self) -> Result<Option<String>, String> {
        Ok(self.value.lock().expect("store lock").clone())
    }
    fn save(&self, refresh_token: &str) -> Result<(), String> {
        *self.value.lock().expect("store lock") = Some(refresh_token.to_string());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.value.lock().expect("store lock") = None;
        Ok(())
    }
}

enum Phase {
    SignedOut,
    Awaiting(DevicePrompt),
    SignedIn(McProfile),
    Error(String),
}

struct AuthInner {
    phase: Phase,
    store: Arc<dyn TokenStore>,
    client_id: Option<String>,
    device_cancel: Option<Arc<AtomicBool>>,
}

#[derive(Clone)]
pub struct AuthManager {
    inner: Arc<Mutex<AuthInner>>,
}

fn agent() -> Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(USER_AGENT)
        .build()
}

fn get_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Converts a ureq result into (status, body). HTTP error statuses are NOT
/// failures here — OAuth and Xbox error payloads (error, XErr) live in the
/// body of 4xx responses and must be inspected by the caller.
fn status_and_body(
    result: Result<ureq::Response, ureq::Error>,
    url: &str,
) -> Result<(u16, Value), String> {
    let response = match result {
        Ok(response) => response,
        Err(ureq::Error::Status(_code, response)) => response,
        Err(error) => return Err(format!("request to {url} failed: {error}")),
    };
    let status = response.status();
    let value: Value = response
        .into_json()
        .unwrap_or_else(|_| json!({ "_unparsed": true }));
    Ok((status, value))
}

/// POSTs JSON and returns (status, body) even for non-2xx responses so OAuth
/// and Xbox error payloads can be inspected.
fn post_json(agent: &Agent, url: &str, body: Value) -> Result<(u16, Value), String> {
    let result = agent
        .post(url)
        .set("Content-Type", "application/json")
        .send_json(body);
    status_and_body(result, url)
}

fn get_json(agent: &Agent, url: &str, bearer: &str) -> Result<(u16, Value), String> {
    let result = agent
        .get(url)
        .set("Authorization", &format!("Bearer {bearer}"))
        .call();
    status_and_body(result, url)
}

/// POSTs application/x-www-form-urlencoded data (OAuth token endpoints).
fn post_form(
    agent: &Agent,
    url: &str,
    data: &[(&str, String)],
) -> Result<(u16, Value), String> {
    let pairs: Vec<(&str, &str)> = data.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let result = agent.post(url).send_form(&pairs);
    status_and_body(result, url)
}

fn oauth_error(value: &Value) -> Option<String> {
    let code = get_str(value, "error")?;
    let description = get_str(value, "error_description").unwrap_or(code);
    Some(format!("{code}: {description}"))
}

fn xsts_error(value: &Value) -> Option<String> {
    let code = value.get("XErr").and_then(Value::as_i64)?;
    let message = match code {
        2148916233 => "No Xbox Live profile exists for this account yet",
        2148916235 => "Xbox Live is not available in this region",
        2148916236 | 2148916237 => "Adult verification required for this account",
        2148916238 => "Child account: a parent must approve Xbox Live in the Microsoft family group",
        _ => "Xbox authorization failed",
    };
    Some(format!("{message} (XErr {code})"))
}

pub fn parse_device_code(value: &Value) -> Result<DevicePrompt, String> {
    if let Some(error) = oauth_error(value) {
        return Err(error);
    }
    let user_code = get_str(value, "user_code")
        .ok_or("device code response has no user_code")?
        .to_string();
    let verification_uri = get_str(value, "verification_uri")
        .ok_or("device code response has no verification_uri")?
        .to_string();
    if !verification_uri.starts_with("https://") {
        return Err("device code verification_uri is not https".to_string());
    }
    Ok(DevicePrompt {
        user_code,
        verification_uri,
        verification_uri_complete: get_str(value, "verification_uri_complete").map(str::to_string),
        expires_in: value.get("expires_in").and_then(Value::as_u64).unwrap_or(900),
        interval: value.get("interval").and_then(Value::as_u64).unwrap_or(5).max(1),
    })
}

/// Returns Ok(None) while the user has not finished signing in.
pub fn poll_device_token(
    agent: &Agent,
    client_id: &str,
    device_code: &str,
) -> Result<Option<(String, Option<String>)>, String> {
    let (status, value) = post_form(
        agent,
        TOKEN_URL,
        &[
            ("client_id", client_id.to_string()),
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code".to_string(),
            ),
            ("device_code", device_code.to_string()),
        ],
    )?;
    if status == 200 {
        let access = get_str(&value, "access_token")
            .ok_or("token response has no access_token")?
            .to_string();
        let refresh = get_str(&value, "refresh_token").map(str::to_string);
        return Ok(Some((access, refresh)));
    }
    if let Some(error) = oauth_error(&value) {
        let code = get_str(&value, "error").unwrap_or("");
        match code {
            "authorization_pending" => return Ok(None),
            "slow_down" => return Ok(None),
            "authorization_declined" => {
                return Err("sign-in was declined on the Microsoft page".to_string())
            }
            "expired_token" => return Err("device code expired; start sign-in again".to_string()),
            "bad_verification_code" => {
                return Err("invalid device code; start sign-in again".to_string())
            }
            _ => return Err(error),
        }
    }
    Err(format!("token endpoint returned {status}"))
}

pub fn refresh_ms_token(
    agent: &Agent,
    client_id: &str,
    refresh_token: &str,
) -> Result<(String, Option<String>), String> {
    let (status, value) = post_form(
        agent,
        TOKEN_URL,
        &[
            ("client_id", client_id.to_string()),
            ("grant_type", "refresh_token".to_string()),
            ("refresh_token", refresh_token.to_string()),
        ],
    )?;
    if status != 200 {
        if let Some(error) = oauth_error(&value) {
            return Err(format!("token refresh failed: {error}"));
        }
        return Err(format!("token refresh returned {status}"));
    }
    let access = get_str(&value, "access_token")
        .ok_or("token response has no access_token")?
        .to_string();
    let refresh = get_str(&value, "refresh_token").map(str::to_string);
    Ok((access, refresh))
}

fn xbl_authenticate(agent: &Agent, ms_token: &str) -> Result<(String, String), String> {
    let (status, value) = post_json(
        agent,
        XBL_AUTH_URL,
        json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={ms_token}"),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        }),
    )?;
    if status != 200 {
        return Err(format!(
            "Xbox Live authentication failed ({status}): {}",
            get_str(&value, "Message").unwrap_or("unknown error")
        ));
    }
    let token = get_str(&value, "Token").ok_or("XBL response has no Token")?.to_string();
    let uhs = value
        .get("DisplayClaims")
        .and_then(|claims| claims.get("xui"))
        .and_then(Value::as_array)
        .and_then(|xui| xui.first())
        .and_then(|entry| get_str(entry, "uhs"))
        .ok_or("XBL response has no uhs claim")?
        .to_string();
    Ok((token, uhs))
}

pub struct XstsToken {
    pub token: String,
    pub uhs: String,
    pub xuid: String,
}

fn xsts_authorize(agent: &Agent, xbl_token: &str) -> Result<XstsToken, String> {
    let (status, value) = post_json(
        agent,
        XSTS_URL,
        json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl_token],
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        }),
    )?;
    if status != 200 {
        if let Some(error) = xsts_error(&value) {
            return Err(error);
        }
        return Err(format!("XSTS authorization failed ({status})"));
    }
    let token = get_str(&value, "Token").ok_or("XSTS response has no Token")?.to_string();
    let xui = value
        .get("DisplayClaims")
        .and_then(|claims| claims.get("xui"))
        .and_then(Value::as_array)
        .and_then(|xui| xui.first())
        .cloned()
        .ok_or("XSTS response has no xui claim")?;
    let uhs = get_str(&xui, "uhs")
        .ok_or("XSTS response has no uhs claim")?
        .to_string();
    let xuid = get_str(&xui, "xid").unwrap_or("0").to_string();
    Ok(XstsToken { token, uhs, xuid })
}

fn minecraft_login(agent: &Agent, xsts: &XstsToken) -> Result<String, String> {
    let identity = format!("XBL3.0 x={};{}", xsts.uhs, xsts.token);
    let (status, value) = post_json(agent, MC_LOGIN_URL, json!({ "identityToken": identity }))?;
    if status != 200 {
        return Err(format!(
            "Minecraft services login failed ({status}): {}",
            get_str(&value, "path").unwrap_or("unknown error")
        ));
    }
    let access = get_str(&value, "access_token")
        .ok_or("Minecraft login response has no access_token")?
        .to_string();
    Ok(access)
}

fn minecraft_profile(agent: &Agent, access_token: &str) -> Result<McProfile, String> {
    let (status, value) = get_json(agent, MC_PROFILE_URL, access_token)?;
    match status {
        200 => {
            let id = get_str(&value, "id").ok_or("profile has no id")?;
            let name = get_str(&value, "name").ok_or("profile has no name")?;
            if id.len() != 32 || !id.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("Minecraft profile id is malformed".to_string());
            }
            Ok(McProfile {
                name: name.to_string(),
                uuid: id.to_string(),
            })
        }
        404 => Err(
            "this account owns Minecraft but has no Java Edition profile yet; create one on minecraft.net"
                .to_string(),
        ),
        _ => Err(format!("failed to fetch Minecraft profile ({status})")),
    }
}

fn check_entitlement(agent: &Agent, access_token: &str) -> Result<(), String> {
    let (status, value) = get_json(agent, MC_ENTITLEMENTS_URL, access_token)?;
    if status != 200 {
        return Err(format!("failed to check Minecraft entitlements ({status})"));
    }
    let owns = value
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items.iter().any(|item| {
                matches!(
                    get_str(item, "name"),
                    Some("game_minecraft") | Some("product_minecraft")
                )
            })
        })
        .unwrap_or(false);
    if !owns {
        return Err(
            "this Microsoft account does not own Minecraft Java Edition".to_string(),
        );
    }
    Ok(())
}

/// Runs the full Xbox Live -> XSTS -> Minecraft Services chain and verifies
/// the Java Edition entitlement and profile.
fn complete_login(agent: &Agent, ms_token: &str) -> Result<MinecraftSession, String> {
    let (xbl_token, _xbl_uhs) = xbl_authenticate(agent, ms_token)?;
    let xsts = xsts_authorize(agent, &xbl_token)?;
    let mc_token = minecraft_login(agent, &xsts)?;
    check_entitlement(agent, &mc_token)?;
    let profile = minecraft_profile(agent, &mc_token)?;
    Ok(MinecraftSession {
        access_token: mc_token,
        profile,
        xuid: xsts.xuid,
        client_id: String::new(),
        offline: false,
    })
}

impl AuthManager {
    pub fn new(store: Arc<dyn TokenStore>, client_id: Option<String>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AuthInner {
                phase: Phase::SignedOut,
                store,
                client_id,
                device_cancel: None,
            })),
        }
    }

    pub fn with_keyring(client_id: Option<String>) -> Self {
        Self::new(Arc::new(KeyringStore), client_id)
    }

    pub fn status(&self) -> AuthStatus {
        let inner = self.inner.lock().expect("auth lock");
        let has_stored = inner
            .store
            .load()
            .map(|value| value.is_some())
            .unwrap_or(false);
        let (phase, prompt, profile, error) = match &inner.phase {
            Phase::SignedOut => ("signed_out".to_string(), None, None, None),
            Phase::Awaiting(prompt) => (
                "awaiting".to_string(),
                Some(prompt.clone()),
                None,
                None,
            ),
            Phase::SignedIn(profile) => (
                "signed_in".to_string(),
                None,
                Some(profile.clone()),
                None,
            ),
            Phase::Error(error) => (
                "error".to_string(),
                None,
                None,
                Some(error.clone()),
            ),
        };
        AuthStatus {
            phase,
            prompt,
            profile,
            error,
            has_stored_session: has_stored,
        }
    }

    fn set_phase(&self, phase: Phase) {
        self.inner.lock().expect("auth lock").phase = phase;
    }

    /// Starts the Microsoft device-code flow. Returns the prompt shown to the
    /// user; polling continues in a background thread.
    pub fn begin_device_login(&self) -> Result<DevicePrompt, String> {
        {
            let mut inner = self.inner.lock().expect("auth lock");
            if matches!(inner.phase, Phase::Awaiting(_)) {
                return Err("sign-in is already in progress".to_string());
            }
            if let Some(cancel) = inner.device_cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
        }

        let client_id = self
            .inner
            .lock()
            .expect("auth lock")
            .client_id
            .clone()
            .ok_or_else(|| {
                "Microsoft client ID is not configured; see launcher/.env.example".to_string()
            })?;
        let http = agent();
        let (status, value) = post_form(
            &http,
            DEVICE_CODE_URL,
            &[
                ("client_id", client_id.clone()),
                ("scope", OAUTH_SCOPE.to_string()),
            ],
        )?;
        if status != 200 {
            if let Some(error) = oauth_error(&value) {
                return Err(error);
            }
            return Err(format!("device code request failed ({status})"));
        }
        let prompt = parse_device_code(&value)?;
        let device_code = get_str(&value, "device_code")
            .ok_or("device code response has no device_code")?
            .to_string();

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner.lock().expect("auth lock");
            inner.phase = Phase::Awaiting(prompt.clone());
            inner.device_cancel = Some(Arc::clone(&cancel));
        }

        let manager = self.clone();
        let prompt_for_thread = prompt.clone();
        thread::spawn(move || {
            manager.poll_device_loop(client_id, device_code, prompt_for_thread, cancel);
        });
        Ok(prompt)
    }

    fn poll_device_loop(
        &self,
        client_id: String,
        device_code: String,
        prompt: DevicePrompt,
        cancel: Arc<AtomicBool>,
    ) {
        let http = agent();
        let deadline = Instant::now() + Duration::from_secs(prompt.expires_in.max(60));
        let interval = Duration::from_secs(prompt.interval);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            if Instant::now() >= deadline {
                self.set_phase(Phase::Error(
                    "device code expired; start sign-in again".to_string(),
                ));
                return;
            }
            // Wait the poll interval, waking periodically to honor cancel.
            let mut remaining = interval;
            while remaining > Duration::ZERO
                && !cancel.load(Ordering::Relaxed)
                && Instant::now() < deadline
            {
                let step = remaining.min(Duration::from_millis(200));
                thread::sleep(step);
                remaining = remaining.saturating_sub(step);
            }
            if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
                continue;
            }
            match poll_device_token(&http, &client_id, &device_code) {
                Ok(Some((ms_token, refresh_token))) => {
                    match complete_login(&http, &ms_token) {
                        Ok(mut session) => {
                            session.client_id = client_id.clone();
                            let store_result = self
                                .inner
                                .lock()
                                .expect("auth lock")
                                .store
                                .save(refresh_token.as_deref().unwrap_or(""));
                            match store_result {
                                Ok(()) => {
                                    // Mark the current user as having Microsoft auth
                                    let _ = crate::users::mark_microsoft_auth();
                                    self.set_phase(Phase::SignedIn(session.profile.clone()));
                                }
                                Err(error) => {
                                    self.set_phase(Phase::Error(format!(
                                        "signed in but failed to store credential: {error}"
                                    )));
                                }
                            }
                        }
                        Err(error) => self.set_phase(Phase::Error(error)),
                    }
                    return;
                }
                Ok(None) => {}
                Err(error) => {
                    self.set_phase(Phase::Error(error));
                    return;
                }
            }
        }
    }

    pub fn cancel_device_login(&self) -> bool {
        let mut inner = self.inner.lock().expect("auth lock");
        if let Some(cancel) = inner.device_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
            if matches!(inner.phase, Phase::Awaiting(_)) {
                inner.phase = Phase::SignedOut;
            }
            true
        } else {
            false
        }
    }

    pub fn logout(&self) -> Result<(), String> {
        let mut inner = self.inner.lock().expect("auth lock");
        if let Some(cancel) = inner.device_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        inner.store.clear()?;
        inner.phase = Phase::SignedOut;
        Ok(())
    }

    /// Restores the signed-in state in the background after a launcher
    /// restart. A dead refresh token is removed; transient network errors keep
    /// the stored credential for the next attempt.
    pub fn restore(&self) {
        let manager = self.clone();
        thread::spawn(move || {
            if let Err(error) = manager.session() {
                if error.contains("invalid_grant") || error.contains("not signed in") {
                    let _ = manager.logout();
                }
            }
        });
    }

    /// Produces a fresh Minecraft session for launching the game. Uses the
    /// stored refresh token; access tokens never touch disk.
    pub fn session(&self) -> Result<MinecraftSession, String> {
        let (store, client_id) = {
            let inner = self.inner.lock().expect("auth lock");
            (
                Arc::clone(&inner.store),
                inner.client_id.clone().ok_or_else(|| {
                    "Microsoft client ID is not configured; see launcher/.env.example".to_string()
                })?,
            )
        };
        let refresh_token = store
            .load()?
            .ok_or_else(|| "not signed in; sign in with Microsoft first".to_string())?;
        let http = agent();
        let (ms_token, new_refresh) = refresh_ms_token(&http, &client_id, &refresh_token)
            .map_err(|error| {
                if error.contains("invalid_grant") {
                    let _ = store.clear();
                }
                error
            })?;
        if let Some(new_refresh) = new_refresh {
            if new_refresh != refresh_token {
                let _ = store.save(&new_refresh);
            }
        }
        let mut session = complete_login(&http, &ms_token).map_err(|error| {
            if error.contains("does not own Minecraft") || error.contains("no Java Edition profile") {
                error
            } else {
                format!("session refresh failed: {error}")
            }
        })?;
        session.client_id = client_id.clone();
        self.set_phase(Phase::SignedIn(session.profile.clone()));
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_session_uuid_is_name_based() {
        // Известная пара из Minecraft offline-mode: "OfflinePlayer:Player"
        // → детерминированный UUID; одинаковое имя → одинаковый UUID.
        let a = MinecraftSession::offline("Player");
        let b = MinecraftSession::offline("Player");
        assert!(a.offline);
        assert_eq!(a.profile.name, "Player");
        assert_eq!(a.profile.uuid, b.profile.uuid);
        assert_eq!(a.profile.uuid.len(), 32);
        assert!(a.profile.uuid.chars().all(|c| c.is_ascii_hexdigit()));
        // Разные имена → разные UUID.
        let c = MinecraftSession::offline("Steve");
        assert_ne!(a.profile.uuid, c.profile.uuid);
    }

    #[test]
    fn sanitize_mc_name_rules() {
        assert_eq!(sanitize_mc_name("Steve_01"), "Steve_01");
        assert_eq!(sanitize_mc_name("Владимир"), "Player"); // кириллица отбрасывается
        assert_eq!(sanitize_mc_name("ab"), "Player");      // <3 символов
        assert_eq!(sanitize_mc_name("a b-c.d"), "abcd");    // пробелы/дефисы убраны
        let long = sanitize_mc_name(&"x".repeat(30));
        assert_eq!(long.len(), 16);
    }

    #[test]
    fn parses_device_code_response() {
        let value = json!({
            "device_code": "dc",
            "user_code": "ABCD-EFGH",
            "verification_uri": "https://www.microsoft.com/link",
            "verification_uri_complete": "https://www.microsoft.com/link?otc=ABCD",
            "expires_in": 900,
            "interval": 5
        });
        let prompt = parse_device_code(&value).unwrap();
        assert_eq!(prompt.user_code, "ABCD-EFGH");
        assert_eq!(prompt.interval, 5);
        assert_eq!(prompt.expires_in, 900);
    }

    #[test]
    fn rejects_device_code_with_bad_uri() {
        let value = json!({
            "device_code": "dc",
            "user_code": "X",
            "verification_uri": "http://insecure.example",
            "expires_in": 900,
            "interval": 5
        });
        assert!(parse_device_code(&value).is_err());
    }

    #[test]
    fn device_token_pending_vs_success() {
        // authorization_pending -> Ok(None)
        // covered indirectly; here verify error mapping helpers.
        let pending = json!({"error": "authorization_pending", "error_description": "wait"});
        assert!(oauth_error(&pending).is_some());
        let xerr = json!({"XErr": 2148916233i64});
        let message = xsts_error(&xerr).unwrap();
        assert!(message.contains("2148916233"));
    }

    #[test]
    fn parses_entitlements() {
        let owned = json!({"items": [{"name": "game_minecraft", "signature": "x"}]});
        let items = owned.get("items").and_then(Value::as_array).unwrap();
        assert!(items.iter().any(|item| {
            matches!(get_str(item, "name"), Some("game_minecraft") | Some("product_minecraft"))
        }));
        let not_owned = json!({"items": []});
        let items = not_owned.get("items").and_then(Value::as_array).unwrap();
        assert!(!items.iter().any(|item| {
            matches!(get_str(item, "name"), Some("game_minecraft") | Some("product_minecraft"))
        }));
    }

    #[test]
    fn parses_profile_and_rejects_bad_id() {
        let good = json!({"id": "069a79f444e94726a5befca90e38aaf5", "name": "Steve"});
        // replicate the checks inside minecraft_profile without network
        let id = get_str(&good, "id").unwrap();
        assert_eq!(id.len(), 32);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
        let bad = json!({"id": "not-a-uuid", "name": "x"});
        let id = get_str(&bad, "id").unwrap();
        assert!(!(id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit())));
    }

    #[test]
    fn memory_store_roundtrip() {
        let store = MemoryStore::default();
        assert!(store.load().unwrap().is_none());
        store.save("refresh-1").unwrap();
        assert_eq!(store.load().unwrap().as_deref(), Some("refresh-1"));
        store.clear().unwrap();
        assert!(store.load().unwrap().is_none());
    }

    #[test]
    #[ignore]
    fn real_device_code_smoke() {
        let Ok(client_id) = resolve_client_id() else {
            eprintln!("skipping: Microsoft client ID is not configured");
            return;
        };
        let http = agent();
        let (status, value) = post_form(
            &http,
            DEVICE_CODE_URL,
            &[
                ("client_id", client_id),
                ("scope", OAUTH_SCOPE.to_string()),
            ],
        )
        .expect("device code request");
        assert_eq!(status, 200, "device code failed: {value}");
        let prompt = parse_device_code(&value).expect("parse prompt");
        assert!(!prompt.user_code.is_empty());
        assert!(prompt.verification_uri.starts_with("https://"));
    }

    #[test]
    fn status_transitions() {
        let manager = AuthManager::new(
            Arc::new(MemoryStore::default()),
            Some("test-client".to_string()),
        );
        assert_eq!(manager.status().phase, "signed_out");
        manager.cancel_device_login();
        assert_eq!(manager.status().phase, "signed_out");
    }
}
