//! Guest profile: a local, persistent player identity used when no
//! Microsoft account is signed in. Stored in `<data>/guest.json` — inside
//! the portable data root, never in %APPDATA%.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paths;

const DEFAULT_NAME: &str = "Player";
const MAX_NAME_LEN: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestProfile {
    pub name: String,
    pub created_at: String,
}

fn guest_file() -> Result<PathBuf, String> {
    // The guest display name belongs to the active user — each account can
    // have its own in-game name.
    match crate::users::active_user_root() {
        Ok(root) => Ok(root.join("guest.json")),
        Err(_) => Ok(paths::data_root()?.join("guest.json")),
    }
}

fn unix_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("unix:{secs}")
}

pub fn validate_guest_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("имя гостя не может быть пустым".to_string());
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(format!("имя гостя слишком длинное (максимум {MAX_NAME_LEN} символов)"));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err("имя гостя содержит недопустимые символы".to_string());
    }
    Ok(name.to_string())
}

/// Returns the stored guest profile, creating the default one on first run.
/// Guest mode is automatic: this never fails hard — a corrupt file falls
/// back to the default profile.
pub fn get_profile() -> GuestProfile {
    let file = match guest_file() {
        Ok(f) => f,
        Err(_) => return default_profile(),
    };
    if file.is_file() {
        if let Ok(text) = fs::read_to_string(&file) {
            if let Ok(profile) = serde_json::from_str::<GuestProfile>(&text) {
                if !profile.name.trim().is_empty() {
                    return profile;
                }
            }
        }
    }
    let profile = default_profile();
    save_profile(&profile).ok();
    profile
}

fn default_profile() -> GuestProfile {
    GuestProfile {
        name: match crate::users::current_user() {
            Ok(Some(user)) if !user.is_guest => default_name(&user.username),
            _ => DEFAULT_NAME.to_string(),
        },
        created_at: unix_now(),
    }
}

/// A new account plays under its login when Minecraft accepts it as a name.
fn default_name(login: &str) -> String {
    let valid = (3..=16).contains(&login.len())
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if valid { login } else { DEFAULT_NAME }.to_string()
}

fn save_profile(profile: &GuestProfile) -> Result<(), String> {
    let file = guest_file()?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create {}: {e}", parent.display()))?;
    }
    fs::write(&file, serde_json::to_string_pretty(profile).unwrap())
        .map_err(|e| format!("write {}: {e}", file.display()))
}

pub fn set_name(raw: &str) -> Result<GuestProfile, String> {
    let name = validate_guest_name(raw)?;
    let mut profile = get_profile();
    profile.name = name;
    save_profile(&profile)?;
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_account_uses_login_only_when_minecraft_accepts_it() {
        assert_eq!(default_name("Second_2"), "Second_2");
        assert_eq!(default_name("ab"), DEFAULT_NAME);
        assert_eq!(default_name("Влад"), DEFAULT_NAME);
        assert_eq!(default_name("a.b-c"), DEFAULT_NAME);
    }

    #[test]
    fn validates_names() {
        assert_eq!(validate_guest_name("  Steve  ").unwrap(), "Steve");
        assert!(validate_guest_name("").is_err());
        assert!(validate_guest_name("   ").is_err());
        assert!(validate_guest_name(&"x".repeat(40)).is_err());
        assert!(validate_guest_name("a\nb").is_err());
    }
}
