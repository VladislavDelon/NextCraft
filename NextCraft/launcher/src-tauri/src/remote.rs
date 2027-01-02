//! Client for the NextCraft account service (registration and login).

use std::time::Duration;

use serde_json::{json, Value};

const API_URL: &str = "https://nextcraft-api.vladdelon2-0.workers.dev";

/// The public site address — shared with `open_url` and the UI link.
pub const SITE_URL: &str = API_URL;

pub enum RemoteError {
    /// The server could not be reached.
    Offline,
    /// The server answered with an error message meant for the user.
    Rejected(String),
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build()
}

fn bearer(request: ureq::Request, token: Option<&str>) -> ureq::Request {
    match token {
        Some(token) => request.set("Authorization", &format!("Bearer {token}")),
        None => request,
    }
}

fn rejected(resp: ureq::Response) -> RemoteError {
    let message = resp
        .into_json::<Value>()
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "сервер вернул ошибку".to_string());
    RemoteError::Rejected(message)
}

fn get(path: &str, token: &str) -> Result<Value, RemoteError> {
    let request = bearer(agent().get(&format!("{API_URL}{path}")), Some(token));
    match request.call() {
        Ok(resp) => resp.into_json().map_err(|_| RemoteError::Offline),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

fn post(path: &str, body: Value) -> Result<Value, RemoteError> {
    post_with(path, body, None)
}

fn post_with(path: &str, body: Value, token: Option<&str>) -> Result<Value, RemoteError> {
    let request = bearer(agent().post(&format!("{API_URL}{path}")), token);
    match request.send_json(body) {
        Ok(resp) => resp.into_json().map_err(|_| RemoteError::Offline),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

/// What the account service returns after a successful sign-in or registration.
pub struct Session {
    /// The login exactly as the server stored it.
    pub login: String,
    pub token: String,
    pub skin_model: String,
}

fn session(value: &Value, login: &str) -> Session {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    Session {
        login: text("login").unwrap_or(login).to_string(),
        token: text("token").unwrap_or_default().to_string(),
        skin_model: match text("skinModel") {
            Some("alex") => "alex".to_string(),
            _ => "steve".to_string(),
        },
    }
}

pub fn register(login: &str, password: &str) -> Result<Session, RemoteError> {
    post("/api/register", json!({ "login": login, "password": password })).map(|v| session(&v, login))
}

pub fn login(login: &str, password: &str) -> Result<Session, RemoteError> {
    post("/api/login", json!({ "login": login, "password": password })).map(|v| session(&v, login))
}

pub fn set_skin_model(token: &str, model: &str) -> Result<(), RemoteError> {
    post_with("/api/skin-model", json!({ "model": model }), Some(token)).map(|_| ())
}

/// Uploads the player's skin PNG to the account.
pub fn upload_skin(token: &str, png: &[u8]) -> Result<(), RemoteError> {
    let request = bearer(agent().put(&format!("{API_URL}/api/skin")), Some(token))
        .set("Content-Type", "image/png");
    match request.send_bytes(png) {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

/// Downloads the skin stored on the account. `Ok(None)` when there is none.
pub fn download_skin(token: &str) -> Result<Option<Vec<u8>>, RemoteError> {
    let request = bearer(agent().get(&format!("{API_URL}/api/skin")), Some(token));
    match request.call() {
        Ok(resp) => {
            let mut bytes = Vec::new();
            use std::io::Read;
            resp.into_reader()
                .read_to_end(&mut bytes)
                .map(|_| Some(bytes))
                .map_err(|_| RemoteError::Offline)
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

/// Removes the skin stored on the account. Kept for the future "remove skin"
/// action; the launcher UI only replaces skins for now.
#[allow(dead_code)]
pub fn delete_skin(token: &str) -> Result<(), RemoteError> {
    let request = bearer(agent().delete(&format!("{API_URL}/api/skin")), Some(token));
    match request.call() {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

/// Sends playtime deltas; each entry is `{ ref, name, seconds }` and adds to the
/// stored total for the account.
pub fn report_playtime(token: &str, entries: Value) -> Result<(), RemoteError> {
    post_with("/api/playtime", entries, Some(token)).map(|_| ())
}

pub fn delete_account(login: &str, password: &str) -> Result<(), RemoteError> {
    post("/api/delete-account", json!({ "login": login, "password": password })).map(|_| ())
}

pub fn change_password(login: &str, password: &str, new_password: &str) -> Result<(), RemoteError> {
    post(
        "/api/change-password",
        json!({ "login": login, "password": password, "newPassword": new_password }),
    )
    .map(|_| ())
}

// ---------------------------------------------------------------- friends

/// { friends: [{login,since}], incoming: [...], outgoing: [...] }
pub fn list_friends(token: &str) -> Result<Value, RemoteError> {
    get("/api/friends", token)
}

fn friend_action(token: &str, action: &str, login: &str) -> Result<(), RemoteError> {
    post_with(&format!("/api/friends/{action}"), json!({ "login": login }), Some(token)).map(|_| ())
}

pub fn friend_request(token: &str, login: &str) -> Result<(), RemoteError> {
    friend_action(token, "request", login)
}

pub fn friend_accept(token: &str, login: &str) -> Result<(), RemoteError> {
    friend_action(token, "accept", login)
}

pub fn friend_decline(token: &str, login: &str) -> Result<(), RemoteError> {
    friend_action(token, "decline", login)
}

pub fn friend_remove(token: &str, login: &str) -> Result<(), RemoteError> {
    friend_action(token, "remove", login)
}

pub fn friend_invite(token: &str, login: &str, text: &str) -> Result<(), RemoteError> {
    post_with("/api/friends/invite", json!({ "login": login, "text": text }), Some(token)).map(|_| ())
}

/// { invites: [{id, fromLogin, text, sentAt}] }
pub fn list_invites(token: &str) -> Result<Value, RemoteError> {
    get("/api/invites", token)
}

// ---------------------------------------------------------------- capes

pub fn upload_cape(token: &str, png: &[u8]) -> Result<(), RemoteError> {
    let request = bearer(agent().put(&format!("{API_URL}/api/cape")), Some(token))
        .set("Content-Type", "image/png");
    match request.send_bytes(png) {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

pub fn download_cape(token: &str) -> Result<Option<Vec<u8>>, RemoteError> {
    let request = bearer(agent().get(&format!("{API_URL}/api/cape")), Some(token));
    match request.call() {
        Ok(resp) => {
            let mut bytes = Vec::new();
            use std::io::Read;
            resp.into_reader()
                .read_to_end(&mut bytes)
                .map(|_| Some(bytes))
                .map_err(|_| RemoteError::Offline)
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}

pub fn delete_cape(token: &str) -> Result<(), RemoteError> {
    let request = bearer(agent().delete(&format!("{API_URL}/api/cape")), Some(token));
    match request.call() {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(_, resp)) => Err(rejected(resp)),
        Err(_) => Err(RemoteError::Offline),
    }
}
