//! Local NextCraft user accounts.
//!
//! Users are entirely local — no Microsoft auth, no network. Each user owns
//! an isolated directory `data/users/<id>/` containing their instances,
//! modpacks, stats, backups and settings. Shared data (libraries, assets,
//! versions, natives, java runtimes, downloads) stays at the data root.
//!
//! Passwords are stored as salted PBKDF2-HMAC-SHA256 hashes
//! (`pbkdf2$<iterations>$<salt_hex>$<hash_hex>`); plaintext is never
//! persisted. The built-in `guest` user has no password.
//!
//! The active user is recorded in `data/users/current.json`. Switching
//! users takes effect immediately — every command resolves the active
//! user root at call time.

use std::fs;
use std::path::{Path, PathBuf};

use pbkdf2::pbkdf2_hmac;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::paths;

pub const GUEST_ID: &str = "guest";
const PBKDF2_ITERATIONS: u32 = 120_000;
const SALT_LEN: usize = 16;
const HASH_LEN: usize = 32;
const MIN_PASSWORD_LEN: usize = 6;
const MAX_PASSWORD_LEN: usize = 128;

/// Per-user subdirectories created under `data/users/<id>/`.
const USER_SUBDIRS: &[&str] = &[
    "instances",       // Game instances (Minecraft versions, loaders)
    "modpacks",        // Custom modpacks
    "stats",           // Statistics
    "stats/sessions",  // Session data
    "backups",         // World backups
    "worlds",          // World data
    "engine/worlds",   // NextCraft Engine worlds
    "engine/logs",     // NextCraft Engine logs
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub is_guest: bool,
    pub created_at: String,
    /// `None` for the guest account.
    #[serde(default)]
    pub password_hash: Option<String>,
    /// Microsoft auth tokens stored for this user (if any).
    #[serde(default)]
    pub has_microsoft_auth: bool,
    /// Registered on the NextCraft account service (the password is also
    /// cached locally so the account can sign in without internet).
    #[serde(default)]
    pub online: bool,
    /// Player model of the skin: `steve` (4 px arms) or `alex` (3 px arms).
    #[serde(default = "default_skin_model")]
    pub skin_model: String,
    /// Session token of the account service (online accounts only).
    #[serde(default)]
    pub token: Option<String>,
    /// The model was changed while the service was unreachable and still has to be uploaded.
    #[serde(default)]
    pub skin_dirty: bool,
    /// The skin image changed locally and still has to be uploaded.
    #[serde(default)]
    pub skin_image_dirty: bool,
}

fn default_skin_model() -> String {
    "steve".to_string()
}

pub fn valid_skin_model(model: &str) -> bool {
    matches!(model, "steve" | "alex")
}

/// Skin model of the user owning `user_root` (defaults to `steve`).
pub fn skin_model_of(user_root: &Path) -> String {
    fs::read(user_root.join("user.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<UserRecord>(&bytes).ok())
        .map(|record| record.skin_model)
        .filter(|model| valid_skin_model(model))
        .unwrap_or_else(default_skin_model)
}

/// Public view — never exposes the password hash.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub is_guest: bool,
    pub created_at: String,
    pub online: bool,
    pub skin_model: String,
}

impl From<&UserRecord> for UserInfo {
    fn from(u: &UserRecord) -> Self {
        Self {
            id: u.id.clone(),
            username: u.username.clone(),
            is_guest: u.is_guest,
            created_at: u.created_at.clone(),
            online: u.online,
            skin_model: u.skin_model.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct CurrentSession {
    user_id: String,
}

// ---------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------

pub fn users_dir(data_root: &Path) -> PathBuf {
    data_root.join("users")
}

fn user_dir(data_root: &Path, id: &str) -> PathBuf {
    users_dir(data_root).join(id)
}

fn user_file(data_root: &Path, id: &str) -> PathBuf {
    user_dir(data_root, id).join("user.json")
}

fn current_file(data_root: &Path) -> PathBuf {
    users_dir(data_root).join("current.json")
}

/// Marker written once the one-time legacy-data migration has run.
fn migration_marker(data_root: &Path) -> PathBuf {
    data_root.join(".l16-users-migrated")
}

fn ensure_user_dirs(root: &Path) -> Result<(), String> {
    for rel in USER_SUBDIRS {
        fs::create_dir_all(root.join(rel))
            .map_err(|e| format!("create {}: {e}", root.join(rel).display()))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Password hashing (PBKDF2-HMAC-SHA256, salted)
// ---------------------------------------------------------------------------

fn hash_password(password: &str) -> Result<String, String> {
    let mut salt = [0u8; SALT_LEN];
    let uuid_bytes = uuid::Uuid::new_v4();
    salt.copy_from_slice(&uuid_bytes.as_bytes()[..SALT_LEN]);
    let mut dk = [0u8; HASH_LEN];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, PBKDF2_ITERATIONS, &mut dk);
    Ok(format!(
        "pbkdf2${PBKDF2_ITERATIONS}${}${}",
        hex_encode(&salt),
        hex_encode(&dk)
    ))
}

fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2" {
        return false;
    }
    let Ok(iterations) = parts[1].parse::<u32>() else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (hex_decode(parts[2]), hex_decode(parts[3])) else {
        return false;
    };
    let mut dk = vec![0u8; expected.len()];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, iterations, &mut dk);
    dk == expected
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("odd hex length".to_string());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

pub fn validate_username(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if !(2..=24).contains(&name.chars().count()) {
        return Err("имя пользователя: 2–24 символа".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(
            "имя пользователя: только буквы, цифры, '_', '-' и '.'".to_string(),
        );
    }
    Ok(name.to_string())
}

fn validate_password(raw: &str) -> Result<String, String> {
    let len = raw.chars().count();
    if !(MIN_PASSWORD_LEN..=MAX_PASSWORD_LEN).contains(&len) {
        return Err(format!(
            "пароль: от {MIN_PASSWORD_LEN} до {MAX_PASSWORD_LEN} символов"
        ));
    }
    Ok(raw.to_string())
}

// ---------------------------------------------------------------------------
// CRUD
// ---------------------------------------------------------------------------

fn load_user(data_root: &Path, id: &str) -> Result<UserRecord, String> {
    let path = user_file(data_root, id);
    let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn save_user(data_root: &Path, user: &UserRecord) -> Result<(), String> {
    let dir = user_dir(data_root, &user.id);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let bytes = serde_json::to_vec_pretty(user).map_err(|e| e.to_string())?;
    fs::write(user_file(data_root, &user.id), bytes)
        .map_err(|e| format!("write user.json: {e}"))
}

fn guest_record() -> UserRecord {
    UserRecord {
        id: GUEST_ID.to_string(),
        username: "Гость".to_string(),
        is_guest: true,
        created_at: "builtin".to_string(),
        password_hash: None,
        has_microsoft_auth: false,
        online: false,
        skin_model: default_skin_model(),
        token: None,
        skin_dirty: false,
        skin_image_dirty: false,
    }
}

/// The guest record as stored on disk (it keeps the chosen skin model).
fn guest_stored(data_root: &Path) -> UserRecord {
    load_user(data_root, GUEST_ID).unwrap_or_else(|_| guest_record())
}

/// Ensures the guest account exists on disk.
fn ensure_guest(data_root: &Path) -> Result<(), String> {
    let guest = guest_record();
    if !user_file(data_root, GUEST_ID).exists() {
        save_user(data_root, &guest)?;
        ensure_user_dirs(&user_dir(data_root, GUEST_ID))?;
    }
    Ok(())
}

pub fn list_users() -> Result<Vec<UserInfo>, String> {
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    let mut out = Vec::new();
    let dir = users_dir(&root);
    if dir.is_dir() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("read users dir: {e}"))? {
            let entry = entry.map_err(|e| e.to_string())?;
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let id = entry.file_name().to_string_lossy().to_string();
            if id == GUEST_ID {
                out.push(UserInfo::from(&guest_stored(&root)));
                continue;
            }
            if let Ok(user) = load_user(&root, &id) {
                out.push(UserInfo::from(&user));
            }
        }
    }
    out.sort_by(|a, b| {
        b.is_guest
            .cmp(&a.is_guest)
            .then(a.username.to_lowercase().cmp(&b.username.to_lowercase()))
    });
    Ok(out)
}

/// `true` when no real (non-guest) user exists yet — the frontend shows
/// the first-run onboarding in that case.
pub fn needs_setup() -> Result<bool, String> {
    Ok(list_users()?.iter().all(|u| u.is_guest))
}

#[allow(dead_code)]
pub fn create_user(username: &str, password: &str) -> Result<UserInfo, String> {
    create_user_with(username, password, false)
}

fn create_user_with(username: &str, password: &str, online: bool) -> Result<UserInfo, String> {
    let root = paths::data_root()?;
    let username = validate_username(username)?;
    let password = validate_password(password)?;
    ensure_guest(&root)?;

    // Usernames are unique case-insensitively.
    for existing in list_users()? {
        if existing.username.eq_ignore_ascii_case(&username) {
            return Err(format!("пользователь «{username}» уже существует"));
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let record = UserRecord {
        id: id.clone(),
        username,
        is_guest: false,
        created_at: chrono::Utc::now().to_rfc3339(),
        password_hash: Some(hash_password(&password)?),
        has_microsoft_auth: false,
        online,
        skin_model: default_skin_model(),
        token: None,
        skin_dirty: false,
        skin_image_dirty: false,
    };
    save_user(&root, &record)?;
    ensure_user_dirs(&user_dir(&root, &id))?;
    Ok(UserInfo::from(&record))
}

const MIN_ONLINE_PASSWORD_LEN: usize = 8;

fn find_local(root: &Path, username: &str) -> Result<Option<UserRecord>, String> {
    let found = list_users()?
        .into_iter()
        .find(|u| !u.is_guest && u.username.eq_ignore_ascii_case(username));
    found.map(|u| load_user(root, &u.id)).transpose()
}

/// Registration: on the account service when it is reachable, otherwise a
/// local-only account is created so the launcher stays usable offline.
pub fn register_account(username: &str, password: &str) -> Result<UserInfo, String> {
    use crate::remote::{self, RemoteError};
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    let username = username.trim();
    if find_local(&root, username)?.is_some() {
        return Err(format!("пользователь «{username}» уже существует"));
    }
    if password.chars().count() < MIN_ONLINE_PASSWORD_LEN {
        return Err(format!("пароль: не короче {MIN_ONLINE_PASSWORD_LEN} символов"));
    }
    match remote::register(username, password) {
        Ok(session) => {
            let info = create_user_with(&session.login, password, true)?;
            let mut record = load_user(&root, &info.id)?;
            record.token = Some(session.token).filter(|t| !t.is_empty());
            record.skin_model = session.skin_model;
            save_user(&root, &record)?;
            Ok(UserInfo::from(&record))
        }
        Err(RemoteError::Rejected(message)) => Err(message),
        Err(RemoteError::Offline) => create_user_with(username, password, false),
    }
}

/// Sign-in: the account service decides when it is reachable (and the local
/// copy of the password is refreshed); without internet the cached local
/// password is checked instead.
pub fn login_account(username: &str, password: &str) -> Result<UserInfo, String> {
    use crate::remote::{self, RemoteError};
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    let username = username.trim();
    let local = find_local(&root, username)?;
    if matches!(&local, Some(record) if !record.online) {
        return login(username, password);
    }
    match remote::login(username, password) {
        Ok(session) => {
            let mut record = match local {
                Some(mut record) => {
                    let current = record.password_hash.as_deref().unwrap_or_default();
                    if !verify_password(password, current) {
                        record.password_hash = Some(hash_password(password)?);
                    }
                    record
                }
                None => {
                    let info = create_user_with(&session.login, password, true)?;
                    load_user(&root, &info.id)?
                }
            };
            record.token = Some(session.token.clone()).filter(|t| !t.is_empty());
            // A model changed offline wins and is uploaded now; otherwise the server's value is used.
            if record.skin_dirty && record.token.is_some() {
                if remote::set_skin_model(&session.token, &record.skin_model).is_ok() {
                    record.skin_dirty = false;
                }
            } else {
                record.skin_model = session.skin_model;
            }
            save_user(&root, &record)?;
            set_current(&root, &record.id)?;
            maybe_migrate(&root, &user_dir(&root, &record.id))?;
            sync_account_data();
            Ok(UserInfo::from(&record))
        }
        Err(RemoteError::Rejected(message)) => Err(message),
        Err(RemoteError::Offline) if local.is_some() => login(username, password),
        Err(RemoteError::Offline) => Err(
            "нет подключения к интернету, а на этом компьютере такого аккаунта нет".to_string(),
        ),
    }
}

pub fn login(username: &str, password: &str) -> Result<UserInfo, String> {
    let root = paths::data_root()?;
    let username = username.trim();
    ensure_guest(&root)?;
    let users = list_users()?;
    let target = users
        .iter()
        .find(|u| u.username.eq_ignore_ascii_case(username))
        .ok_or_else(|| "неверное имя пользователя или пароль".to_string())?;
    if target.is_guest {
        return Err("гостевая учётная запись не требует пароля".to_string());
    }
    let record = load_user(&root, &target.id)?;
    let stored = record
        .password_hash
        .as_deref()
        .ok_or_else(|| "у учётной записи нет пароля".to_string())?;
    if !verify_password(password, stored) {
        return Err("неверное имя пользователя или пароль".to_string());
    }
    set_current(&root, &record.id)?;
    maybe_migrate(&root, &user_dir(&root, &record.id))?;
    Ok(UserInfo::from(&record))
}

/// Changes the login of a local account; the current password is required.
pub fn rename_user(user_id: &str, password: &str, new_username: &str) -> Result<UserInfo, String> {
    let root = paths::data_root()?;
    if user_id == GUEST_ID {
        return Err("у гостя нет логина".to_string());
    }
    let username = validate_username(new_username)?;
    if list_users()?
        .iter()
        .any(|u| u.id != user_id && u.username.to_lowercase() == username.to_lowercase())
    {
        return Err(format!("пользователь «{username}» уже существует"));
    }
    let mut record = load_user(&root, user_id)?;
    if record.online {
        return Err("логин аккаунта NextCraft привязан к серверу и не меняется".to_string());
    }
    let stored = record.password_hash.as_deref().unwrap_or_default();
    if !verify_password(password, stored) {
        return Err("неверный текущий пароль".to_string());
    }
    record.username = username;
    save_user(&root, &record)?;
    Ok(UserInfo::from(&record))
}

/// Guest mode: selects (creating on demand) the built-in guest account.
pub fn login_guest() -> Result<UserInfo, String> {
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    set_current(&root, GUEST_ID)?;
    maybe_migrate(&root, &user_dir(&root, GUEST_ID))?;
    Ok(UserInfo::from(&guest_record()))
}

/// Stores the skin model of an account; online accounts also tell the service (or
/// remember to do it at the next sign-in when there is no connection).
pub fn set_skin_model(user_id: &str, model: &str) -> Result<UserInfo, String> {
    if !valid_skin_model(model) {
        return Err("форма скина: steve или alex".to_string());
    }
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    let mut record = load_user(&root, user_id)?;
    record.skin_model = model.to_string();
    record.skin_dirty = false;
    if record.online {
        let uploaded = record
            .token
            .as_deref()
            .map(|token| crate::remote::set_skin_model(token, model).is_ok())
            .unwrap_or(false);
        record.skin_dirty = !uploaded;
    }
    save_user(&root, &record)?;
    Ok(UserInfo::from(&record))
}

pub fn logout() -> Result<(), String> {
    let root = paths::data_root()?;
    let _ = fs::remove_file(current_file(&root));
    Ok(())
}

// ---------------------------------------------------------------------------
// Account sync (best-effort, online accounts only)
// ---------------------------------------------------------------------------

const MAX_SKIN_BYTES: usize = 256 * 1024;
const PLAYTIME_SYNC_FILE: &str = "stats/playtime-sync.json";
const MAX_PLAYTIME_DELTA: u64 = 31_536_000;

/// Pushes pending account data (skin image, playtime) and pulls a skin that is
/// only on the server. Never fails — this must not block login or gameplay.
/// Returns `true` when the server copy replaced the local skin file.
pub fn sync_account_data() -> bool {
    let Ok(data) = paths::data_root() else { return false };
    let Ok(Some(info)) = current_user() else { return false };
    if info.is_guest {
        return false;
    }
    let Ok(mut record) = load_user(&data, &info.id) else { return false };
    if !record.online || record.token.as_deref().unwrap_or("").is_empty() {
        return false;
    }
    let user_root = user_dir(&data, &info.id);
    let skin_updated = sync_skin_image(&user_root, &mut record);
    sync_playtime(&user_root, &record);
    let _ = save_user(&data, &record);
    skin_updated
}

/// Called after the skin file was written locally: marks it dirty and uploads
/// it right away. Best-effort.
pub fn on_skin_image_changed() {
    let Ok(data) = paths::data_root() else { return };
    let Ok(Some(info)) = current_user() else { return };
    let Ok(mut record) = load_user(&data, &info.id) else { return };
    if !record.online {
        return;
    }
    record.skin_image_dirty = true;
    let _ = sync_skin_image(&user_dir(&data, &info.id), &mut record);
    let _ = save_user(&data, &record);
}

/// Returns `true` when the server copy replaced the local skin file.
fn sync_skin_image(user_root: &Path, record: &mut UserRecord) -> bool {
    let Some(token) = record.token.clone().filter(|t| !t.is_empty()) else {
        return false;
    };
    let path = crate::extras::skin_path(user_root);
    let local = fs::read(&path).ok().filter(|png| png.len() <= MAX_SKIN_BYTES);
    let remote = match crate::remote::download_skin(&token) {
        Ok(remote) => remote,
        Err(_) => return false,
    };
    match (local, remote) {
        (None, None) => false,
        (None, Some(png)) => {
            let _ = fs::write(&path, png);
            true
        }
        (Some(png), None) => {
            if crate::remote::upload_skin(&token, &png).is_ok() {
                record.skin_image_dirty = false;
            }
            false
        }
        (Some(png), Some(remote)) if png == remote => {
            record.skin_image_dirty = false;
            false
        }
        (Some(png), Some(remote)) => {
            if record.skin_image_dirty {
                if crate::remote::upload_skin(&token, &png).is_ok() {
                    record.skin_image_dirty = false;
                }
                false
            } else {
                let _ = fs::write(&path, remote);
                true
            }
        }
    }
}

fn sync_playtime(user_root: &Path, record: &UserRecord) {
    let Some(token) = record.token.as_deref().filter(|_| record.online) else {
        return;
    };
    let Ok(stats) = crate::sessions::collect_stats(user_root) else {
        return;
    };
    let file = user_root.join(PLAYTIME_SYNC_FILE);
    let mut synced: std::collections::BTreeMap<String, u64> = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let store = crate::instances::InstanceStore::new(user_root.join("instances"));
    let entries: Vec<serde_json::Value> = stats
        .by_ref
        .iter()
        .filter_map(|entry| {
            let sent = synced.get(&entry.ref_id).copied().unwrap_or(0);
            let delta = entry.play_seconds.saturating_sub(sent).min(MAX_PLAYTIME_DELTA);
            if delta == 0 {
                return None;
            }
            let name: String = store
                .get(&entry.ref_id)
                .map(|i| i.name)
                .unwrap_or_else(|_| entry.ref_id.clone())
                .chars()
                .take(80)
                .collect();
            Some(serde_json::json!({
                "ref": entry.ref_id,
                "name": name,
                "seconds": delta,
            }))
        })
        .collect();
    if entries.is_empty() {
        return;
    }
    if crate::remote::report_playtime(token, serde_json::json!({ "entries": entries })).is_err() {
        return;
    }
    for entry in &stats.by_ref {
        synced.insert(entry.ref_id.clone(), entry.play_seconds);
    }
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&file, serde_json::to_vec(&synced).unwrap_or_default());
}

/// Switches the active user without a password (used by the user switcher).
pub fn switch_user(user_id: &str) -> Result<UserInfo, String> {
    let root = paths::data_root()?;
    ensure_guest(&root)?;
    if user_id == GUEST_ID {
        set_current(&root, GUEST_ID)?;
        maybe_migrate(&root, &user_dir(&root, GUEST_ID))?;
        return Ok(UserInfo::from(&guest_stored(&root)));
    }
    let record = load_user(&root, user_id)?;
    set_current(&root, user_id)?;
    maybe_migrate(&root, &user_dir(&root, user_id))?;
    sync_account_data();
    Ok(UserInfo::from(&record))
}

pub fn current_user() -> Result<Option<UserInfo>, String> {
    let root = paths::data_root()?;
    let file = current_file(&root);
    if !file.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(&file).map_err(|e| format!("read current.json: {e}"))?;
    let session: CurrentSession =
        serde_json::from_slice(&bytes).map_err(|e| format!("parse current.json: {e}"))?;
    if session.user_id == GUEST_ID {
        ensure_guest(&root)?;
        return Ok(Some(UserInfo::from(&guest_stored(&root))));
    }
    match load_user(&root, &session.user_id) {
        Ok(record) => Ok(Some(UserInfo::from(&record))),
        // Stale session (user deleted): act as logged out.
        Err(_) => {
            let _ = fs::remove_file(&file);
            Ok(None)
        }
    }
}

fn set_current(data_root: &Path, user_id: &str) -> Result<(), String> {
    let dir = users_dir(data_root);
    fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let bytes = serde_json::to_vec_pretty(&CurrentSession {
        user_id: user_id.to_string(),
    })
    .map_err(|e| e.to_string())?;
    fs::write(current_file(data_root), bytes).map_err(|e| format!("write current.json: {e}"))
}

pub fn change_password(
    user_id: &str,
    current_password: &str,
    new_password: &str,
) -> Result<(), String> {
    let root = paths::data_root()?;
    let mut record = load_user(&root, user_id)?;
    if record.is_guest {
        return Err("у гостевой учётной записи нет пароля".to_string());
    }
    let stored = record
        .password_hash
        .clone()
        .ok_or_else(|| "у учётной записи нет пароля".to_string())?;
    if !verify_password(current_password, &stored) {
        return Err("текущий пароль неверен".to_string());
    }
    let new_password = validate_password(new_password)?;
    if record.online {
        if new_password.chars().count() < MIN_ONLINE_PASSWORD_LEN {
            return Err(format!("пароль: не короче {MIN_ONLINE_PASSWORD_LEN} символов"));
        }
        crate::remote::change_password(&record.username, current_password, &new_password).map_err(
            |e| match e {
                crate::remote::RemoteError::Rejected(message) => message,
                crate::remote::RemoteError::Offline => {
                    "для смены пароля нужен интернет".to_string()
                }
            },
        )?;
    }
    record.password_hash = Some(hash_password(&new_password)?);
    save_user(&root, &record)
}

/// Deletes an account everywhere: on the account service (password
/// required) and, if that succeeds, from this computer too.
pub fn delete_account_everywhere(user_id: &str, password: &str) -> Result<(), String> {
    let root = paths::data_root()?;
    let record = load_user(&root, user_id)?;
    if !record.online {
        return Err("этот аккаунт существует только на этом компьютере".to_string());
    }
    if current_user()?.map(|u| u.id == user_id).unwrap_or(false) {
        return Err("нельзя удалить текущего пользователя — сначала переключитесь".to_string());
    }
    crate::remote::delete_account(&record.username, password).map_err(|e| match e {
        crate::remote::RemoteError::Rejected(message) => message,
        crate::remote::RemoteError::Offline => "для полного удаления нужен интернет".to_string(),
    })?;
    delete_user(user_id, &record.username)
}

/// Deletes a local account. The guest account cannot be deleted. The user's
/// whole data directory is removed — the UI requires typing the username to
/// confirm, since this is irreversible. Microsoft auth tokens are also cleared
/// if the user had them.
pub fn delete_user(user_id: &str, confirm_username: &str) -> Result<(), String> {
    let root = paths::data_root()?;
    if user_id == GUEST_ID {
        return Err("гостевую учётную запись нельзя удалить".to_string());
    }
    let record = load_user(&root, user_id)?;
    if !record.username.eq_ignore_ascii_case(confirm_username.trim()) {
        return Err("имя пользователя не совпадает — удаление отменено".to_string());
    }
    if current_user()?.map(|u| u.id == user_id).unwrap_or(false) {
        return Err("нельзя удалить текущего пользователя — сначала переключитесь".to_string());
    }

    // Clear Microsoft auth tokens if this user had them
    if record.has_microsoft_auth {
        // Note: Microsoft auth tokens are stored globally in keyring, not per-user.
        // We clear them when deleting a user that had Microsoft auth to ensure
        // their auth data is fully removed. Users can re-auth with their Microsoft account.
        let _ = crate::auth::clear_microsoft_auth();
    }

    // Delete the user's entire data directory (instances, modpacks, stats, backups, worlds, etc.)
    fs::remove_dir_all(user_dir(&root, user_id))
        .map_err(|e| format!("delete user dir: {e}"))?;
    Ok(())
}

/// Marks the current user as having Microsoft auth (after successful sign-in).
pub fn mark_microsoft_auth() -> Result<(), String> {
    let root = paths::data_root()?;
    let user = current_user()?.ok_or_else(|| "no current user".to_string())?;
    if user.is_guest {
        return Ok(()); // Guest accounts don't store Microsoft auth
    }
    let mut record = load_user(&root, &user.id)?;
    record.has_microsoft_auth = true;
    save_user(&root, &record)
}

// ---------------------------------------------------------------------------
// Active user root + legacy migration
// ---------------------------------------------------------------------------

/// Root of the active user's private data (`data/users/<id>/`).
/// Falls back to the guest account when a session exists but points nowhere.
pub fn active_user_root() -> Result<PathBuf, String> {
    let data = paths::data_root()?;
    let user = current_user()?.ok_or_else(|| {
        "сначала войдите в учётную запись или выберите режим гостя".to_string()
    })?;
    let root = user_dir(&data, &user.id);
    ensure_user_dirs(&root)?;
    Ok(root)
}

/// All existing user roots — used by process-state recovery at startup,
/// before any user session is selected.
pub fn all_user_roots() -> Result<Vec<PathBuf>, String> {
    let data = paths::data_root()?;
    let mut out = Vec::new();
    let dir = users_dir(&data);
    if dir.is_dir() {
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                out.push(entry.path());
            }
        }
    }
    Ok(out)
}

/// Per-user settings file (`data/users/<id>/settings.json`).
pub fn user_settings_path(user_root: &Path) -> PathBuf {
    user_root.join("settings.json")
}

pub fn load_user_settings(user_root: &Path) -> serde_json::Value {
    fs::read(user_settings_path(user_root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| serde_json::json!({}))
}

pub fn save_user_settings(user_root: &Path, settings: &serde_json::Value) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(user_settings_path(user_root), bytes)
        .map_err(|e| format!("write settings.json: {e}"))
}

// ---------------------------------------------------------------------------
// One-time migration of pre-L16 data into the first active user
// ---------------------------------------------------------------------------

/// Top-level directories that belong to a single user (everything else —
/// libraries, assets, versions, natives, java, downloads — is shared).
const LEGACY_USER_DIRS: &[&str] = &["instances", "modpacks", "stats", "backups"];
/// `data/engine/{worlds,logs}` are per-user; `data/engine/bin` stays shared.
const LEGACY_ENGINE_SUBDIRS: &[&str] = &["worlds", "logs"];
/// Loose user files at the data root.
const LEGACY_USER_FILES: &[&str] = &["guest.json"];

fn dir_has_content(path: &Path) -> bool {
    path.is_dir()
        && fs::read_dir(path)
            .map(|mut it| it.next().is_some())
            .unwrap_or(false)
}

/// Moves legacy single-user data into `user_root`. Runs once per data root
/// (marker file). A small backup of lightweight metadata is copied to
/// `data/_migration-backup-<ts>/` first; bulk directories are moved with a
/// same-volume rename, which is atomic and trivially reversible.
pub fn maybe_migrate(data_root: &Path, user_root: &Path) -> Result<(), String> {
    if migration_marker(data_root).is_file() {
        return Ok(());
    }

    let mut pending_dirs: Vec<(PathBuf, PathBuf)> = Vec::new();
    for name in LEGACY_USER_DIRS {
        let src = data_root.join(name);
        if dir_has_content(&src) {
            pending_dirs.push((src, user_root.join(name)));
        }
    }
    for name in LEGACY_ENGINE_SUBDIRS {
        let src = data_root.join("engine").join(name);
        if dir_has_content(&src) {
            pending_dirs.push((src, user_root.join("engine").join(name)));
        }
    }
    let pending_files: Vec<(PathBuf, PathBuf)> = LEGACY_USER_FILES
        .iter()
        .map(|name| (data_root.join(name), user_root.join(name)))
        .filter(|(src, _)| src.is_file())
        .collect();

    if pending_dirs.is_empty() && pending_files.is_empty() {
        fs::write(migration_marker(data_root), b"done")
            .map_err(|e| format!("write migration marker: {e}"))?;
        return Ok(());
    }

    // Backup lightweight metadata before touching anything.
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let backup = data_root.join(format!("_migration-backup-{stamp}"));
    let _ = fs::create_dir_all(&backup);
    for name in ["stats", "guest.json", "config.json"] {
        let src = data_root.join(name);
        if src.is_dir() {
            let _ = copy_dir_recursive(&src, &backup.join(name));
        } else if src.is_file() {
            let _ = fs::copy(&src, backup.join(name));
        }
    }
    let manifest = serde_json::json!({
        "migrated_at": chrono::Utc::now().to_rfc3339(),
        "target_user_root": user_root.display().to_string(),
        "moved_dirs": pending_dirs.iter().map(|(s, d)| serde_json::json!({
            "from": s.display().to_string(),
            "to": d.display().to_string(),
        })).collect::<Vec<_>>(),
        "moved_files": pending_files.iter().map(|(s, d)| serde_json::json!({
            "from": s.display().to_string(),
            "to": d.display().to_string(),
        })).collect::<Vec<_>>(),
        "backup": backup.display().to_string(),
    });
    let _ = fs::write(
        backup.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap_or_default(),
    );

    // Move directories (same volume → rename is atomic). When the
    // destination already exists (placeholder dirs from ensure_user_dirs),
    // merge child-by-child instead of failing.
    for (src, dst) in &pending_dirs {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        move_into(src, dst)?;
    }
    for (src, dst) in &pending_files {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        fs::rename(src, dst)
            .map_err(|e| format!("migrate {} -> {}: {e}", src.display(), dst.display()))?;
    }

    fs::write(migration_marker(data_root), b"done")
        .map_err(|e| format!("write migration marker: {e}"))?;
    Ok(())
}

/// Moves `src` onto `dst`, merging recursively when both are directories
/// (placeholder dirs created by ensure_user_dirs). Any real file conflict
/// aborts the migration — nothing is overwritten.
fn move_into(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    if !dst.exists() {
        return fs::rename(src, dst)
            .map_err(|e| format!("migrate {} -> {}: {e}", src.display(), dst.display()));
    }
    if src.is_dir() && dst.is_dir() {
        for child in fs::read_dir(src)
            .map_err(|e| format!("read {}: {e}", src.display()))?
            .flatten()
        {
            move_into(&child.path(), &dst.join(child.file_name()))?;
        }
        fs::remove_dir(src).map_err(|e| format!("remove emptied {}: {e}", src.display()))?;
        return Ok(());
    }
    Err(format!(
        "migration conflict: {} already exists in user data",
        dst.display()
    ))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("create {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let s = entry.path();
        let d = dst.join(entry.file_name());
        if s.is_dir() {
            copy_dir_recursive(&s, &d)?;
        } else if s.is_file() {
            fs::copy(&s, &d).map_err(|e| format!("copy {}: {e}", s.display()))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Friends and capes (account service)
// ---------------------------------------------------------------------------

fn remote_err(e: crate::remote::RemoteError) -> String {
    match e {
        crate::remote::RemoteError::Offline => "нет связи с сервером".to_string(),
        crate::remote::RemoteError::Rejected(message) => message,
    }
}

/// Bearer token of the active user; only online accounts have one.
fn online_token() -> Result<String, String> {
    let root = paths::data_root()?;
    let info = current_user()?.ok_or_else(|| "нет активного пользователя".to_string())?;
    let record = load_user(&root, &info.id)?;
    if !record.online {
        return Err("друзья и приглашения доступны для аккаунтов NextCraft".to_string());
    }
    record
        .token
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "нет активной сессии — войдите заново".to_string())
}

pub fn friends_list() -> Result<serde_json::Value, String> {
    crate::remote::list_friends(&online_token()?).map_err(remote_err)
}

pub fn friend_request(login: &str) -> Result<(), String> {
    crate::remote::friend_request(&online_token()?, login.trim()).map_err(remote_err)
}

pub fn friend_accept(login: &str) -> Result<(), String> {
    crate::remote::friend_accept(&online_token()?, login.trim()).map_err(remote_err)
}

pub fn friend_decline(login: &str) -> Result<(), String> {
    crate::remote::friend_decline(&online_token()?, login.trim()).map_err(remote_err)
}

pub fn friend_remove(login: &str) -> Result<(), String> {
    crate::remote::friend_remove(&online_token()?, login.trim()).map_err(remote_err)
}

pub fn friend_invite(login: &str, text: &str) -> Result<(), String> {
    crate::remote::friend_invite(&online_token()?, login.trim(), text.trim()).map_err(remote_err)
}

pub fn invites_list() -> Result<serde_json::Value, String> {
    crate::remote::list_invites(&online_token()?).map_err(remote_err)
}

/// Stores a cape PNG locally (the skin-model mod reads it at game start) and
/// uploads it to the account when online, like the skin sync does.
pub fn set_cape(png: &[u8]) -> Result<(), String> {
    if png.len() < 40 || png.len() > MAX_SKIN_BYTES || !png.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        return Err("плащ должен быть PNG-файлом".to_string());
    }
    let path = crate::extras::cape_path(&active_user_root()?);
    fs::write(&path, png).map_err(|e| format!("write cape.png: {e}"))?;
    if let Ok(token) = online_token() {
        let _ = crate::remote::upload_cape(&token, png);
    }
    Ok(())
}

/// Whether the active account owns the cape feature (bought in the shop).
pub fn cape_unlocked() -> Result<bool, String> {
    Ok(crate::extras::cape_unlocked(&active_user_root()?))
}

/// Marks the cape feature as owned; the shop calls this after a purchase.
pub fn unlock_cape() -> Result<(), String> {
    crate::extras::unlock_cape_feature(&active_user_root()?).map_err(|e| e.to_string())
}

pub fn clear_cape() -> Result<(), String> {
    let path = crate::extras::cape_path(&active_user_root()?);
    let _ = fs::remove_file(&path);
    if let Ok(token) = online_token() {
        let _ = crate::remote::delete_cape(&token);
    }
    Ok(())
}

/// The active user's cape bytes; pulls the server copy when none is local.
pub fn player_cape() -> Result<Option<Vec<u8>>, String> {
    let user_root = active_user_root()?;
    let path = crate::extras::cape_path(&user_root);
    if let Ok(png) = fs::read(&path) {
        if !png.is_empty() {
            return Ok(Some(png));
        }
    }
    let Ok(token) = online_token() else {
        return Ok(None);
    };
    match crate::remote::download_cape(&token) {
        Ok(Some(png)) => {
            let _ = fs::write(&path, &png);
            Ok(Some(png))
        }
        _ => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn setup() -> (tempfile::TempDir, std::sync::MutexGuard<'static, ()>) {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("NEXTCRAFT_DATA_DIR", tmp.path());
        (tmp, guard)
    }

    #[test]
    fn skin_model_is_stored_per_account() {
        let (_tmp, _guard) = setup();
        let user = create_user("Steve", "secret123").unwrap();
        assert_eq!(user.skin_model, "steve");
        assert!(set_skin_model(&user.id, "slim").is_err());
        assert!(set_skin_model(&user.id, "ALEX").is_err());
        let changed = set_skin_model(&user.id, "alex").unwrap();
        assert_eq!(changed.skin_model, "alex");
        assert_eq!(login("steve", "secret123").unwrap().skin_model, "alex");
        assert_eq!(switch_user(&user.id).unwrap().skin_model, "alex");
        assert_eq!(current_user().unwrap().unwrap().skin_model, "alex");

        // The guest keeps its own choice too.
        assert_eq!(login_guest().unwrap().skin_model, "steve");
        set_skin_model(GUEST_ID, "alex").unwrap();
        assert_eq!(switch_user(GUEST_ID).unwrap().skin_model, "alex");
        assert_eq!(switch_user(&user.id).unwrap().skin_model, "alex");
        let second = create_user("Second", "secret123").unwrap();
        assert_eq!(second.skin_model, "steve", "other accounts are not affected");
    }

    /// Talks to the real account service: `cargo test -- --ignored online_account_flow`.
    #[test]
    #[ignore]
    fn online_account_flow() {
        let name = format!("t{}", &uuid::Uuid::new_v4().simple().to_string()[..10]);
        let (_tmp_a, _guard_a) = setup();
        let made = register_account(&name, "password-one").unwrap();
        assert!(made.online);
        set_skin_model(&made.id, "alex").unwrap();
        assert!(register_account(&name, "password-one").is_err());
        drop(_guard_a);

        // A second computer: empty data dir, same credentials.
        let (_tmp_b, _guard_b) = setup();
        assert!(login_account(&name, "wrong-pass").is_err());
        let there = login_account(&name.to_uppercase(), "password-one").unwrap();
        assert!(there.online);
        assert_eq!(there.skin_model, "alex", "the model follows the account to another computer");
        assert!(login(&name, "password-one").is_ok());
        change_password(&there.id, "password-one", "password-two").unwrap();
        assert!(login_account(&name, "password-one").is_err());
        assert!(login_account(&name, "password-two").is_ok());
        assert!(rename_user(&there.id, "password-two", "Другое").is_err());

        login_guest().unwrap();
        assert!(delete_account_everywhere(&there.id, "nope-nope").is_err());
        delete_account_everywhere(&there.id, "password-two").unwrap();
        assert!(find_local(&paths::data_root().unwrap(), &name).unwrap().is_none());
        assert!(login_account(&name, "password-two").is_err());
    }

    #[test]
    fn create_login_and_isolation() {
        let (_tmp, _guard) = setup();
        let user = create_user("Steve", "secret123").unwrap();
        assert!(!user.is_guest);
        assert!(needs_setup().unwrap() == false);

        // Login works, wrong password rejected.
        let logged = login("steve", "secret123").unwrap();
        assert_eq!(logged.id, user.id);
        assert!(login("steve", "wrong").is_err());

        // Active root is per-user and isolated.
        let root_a = active_user_root().unwrap();
        assert!(root_a.ends_with(&user.id));
        assert!(root_a.join("instances").is_dir());

        // Second user gets a different root.
        let user2 = create_user("Alex", "password1").unwrap();
        switch_user(&user2.id).unwrap();
        let root_b = active_user_root().unwrap();
        assert_ne!(root_a, root_b);
        switch_user(&user.id).unwrap();
        assert_eq!(active_user_root().unwrap(), root_a);

        logout().unwrap();
        assert!(current_user().unwrap().is_none());
        assert!(active_user_root().is_err());
    }

    #[test]
    fn guest_mode_works_without_password() {
        let (_tmp, _guard) = setup();
        let guest = login_guest().unwrap();
        assert!(guest.is_guest);
        assert!(active_user_root().unwrap().ends_with(GUEST_ID));
        // Guest cannot login with a password flow.
        assert!(login("Гость", "x").is_err());
    }

    #[test]
    fn migration_moves_legacy_data_once() {
        let (tmp, _guard) = setup();
        let data = tmp.path().to_path_buf();
        // Simulate legacy layout.
        fs::create_dir_all(data.join("instances/abc/minecraft/saves/w")).unwrap();
        fs::write(data.join("instances/abc/instance.json"), b"{}").unwrap();
        fs::write(data.join("guest.json"), b"{}").unwrap();
        fs::create_dir_all(data.join("stats/sessions")).unwrap();
        fs::write(data.join("stats/sessions/s.json"), b"{}").unwrap();
        fs::create_dir_all(data.join("engine/worlds")).unwrap();
        fs::write(data.join("engine/worlds/w.dat"), b"x").unwrap();
        // Shared data must NOT move.
        fs::create_dir_all(data.join("libraries")).unwrap();
        fs::write(data.join("libraries/lib.jar"), b"j").unwrap();

        let guest_root = user_dir(&data, GUEST_ID);
        ensure_user_dirs(&guest_root).unwrap();
        maybe_migrate(&data, &guest_root).unwrap();

        assert!(guest_root.join("instances/abc/instance.json").is_file());
        assert!(guest_root.join("stats/sessions/s.json").is_file());
        assert!(guest_root.join("guest.json").is_file());
        assert!(guest_root.join("engine/worlds/w.dat").is_file());
        assert!(data.join("libraries/lib.jar").is_file());
        assert!(!data.join("instances").exists());
        // Backup exists with stats copy.
        let backups: Vec<_> = fs::read_dir(&data)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("_migration-backup-"))
            .collect();
        assert_eq!(backups.len(), 1);

        // Second run is a no-op.
        maybe_migrate(&data, &guest_root).unwrap();
    }
}
