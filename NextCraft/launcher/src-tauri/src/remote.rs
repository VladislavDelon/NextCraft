//! Client for the NextCraft account service (registration and login).

use std::time::Duration;

use serde_json::{json, Value};

const API_URL: &str = "https://nextcraft-api.vladdelon2-0.workers.dev";

pub enum RemoteError {
    /// The server could not be reached.
    Offline,
    /// The server answered with an error message meant for the user.
    Rejected(String),
}

fn post(path: &str, body: Value) -> Result<Value, RemoteError> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .build();
    match agent.post(&format!("{API_URL}{path}")).send_json(body) {
        Ok(resp) => resp.into_json().map_err(|_| RemoteError::Offline),
        Err(ureq::Error::Status(_, resp)) => {
            let message = resp
                .into_json::<Value>()
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| "сервер вернул ошибку".to_string());
            Err(RemoteError::Rejected(message))
        }
        Err(_) => Err(RemoteError::Offline),
    }
}

/// Registers an account; returns the login exactly as the server stored it.
pub fn register(login: &str, password: &str) -> Result<String, RemoteError> {
    post("/api/register", json!({ "login": login, "password": password })).map(|v| {
        v.get("login").and_then(Value::as_str).unwrap_or(login).to_string()
    })
}

pub fn login(login: &str, password: &str) -> Result<String, RemoteError> {
    post("/api/login", json!({ "login": login, "password": password })).map(|v| {
        v.get("login").and_then(Value::as_str).unwrap_or(login).to_string()
    })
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
