//! Sign in with Discord, through modnip.app.
//!
//! Modnip opens modnip.app/auth/discord/start in the browser with a random value of its own.
//! modnip.app sends the person to Discord, and back through a modnip://signin link carrying a
//! one-time code and that same value, which Modnip swaps for a session. The session token is
//! kept with the API keys (encrypted); only the Discord name and picture are kept in settings.

use std::hash::{BuildHasher, Hasher};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub const SITE: &str = "https://modnip.app";
/// The key the session is kept under, with the API keys.
pub const SESSION_KEY: &str = "modnip_session";

/// Who you're signed in as.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub username: String,
    /// Their Discord picture's address (cdn.discordapp.com).
    pub avatar: String,
}

/// The sign-in this copy of Modnip started, and when: only it can be finished, within 15 minutes.
static PENDING: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// 32 random URL-safe characters, from the system's random seed.
fn random_value() -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(32);
    while out.len() < 32 {
        // Each RandomState is seeded from the operating system's randomness.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(Instant::now().elapsed().as_nanos());
        let mut n = h.finish();
        for _ in 0..8 {
            out.push(ABC[(n & 63) as usize] as char);
            n >>= 6;
        }
    }
    out
}

/// The address to open in the browser to start signing in.
pub fn start_url() -> String {
    let value = random_value();
    *PENDING.lock().unwrap() = Some((value.clone(), Instant::now()));
    format!("{SITE}/auth/discord/start?app={value}")
}

/// The sign-in a modnip://signin link finishes is the one this copy started, and not too old.
pub fn take_pending(app: &str) -> Result<(), String> {
    let mut pending = PENDING.lock().unwrap();
    match pending.as_ref() {
        Some((value, at)) if value == app && at.elapsed() < Duration::from_secs(15 * 60) => {
            *pending = None;
            Ok(())
        }
        Some(_) => Err("That sign-in was started somewhere else, or took too long. Press Sign in with Discord again.".into()),
        None => Err("Press Sign in with Discord in Settings → Profile first.".into()),
    }
}

#[derive(Deserialize)]
struct Exchanged {
    token: Option<String>,
    user: Option<Account>,
    error: Option<String>,
}

/// Swap the one-time code from the link for a session.
pub async fn exchange(code: &str, app: &str) -> Result<(String, Account), String> {
    let res = crate::platforms::client()
        .post(format!("{SITE}/api/auth/exchange"))
        .timeout(Duration::from_secs(20))
        .json(&serde_json::json!({ "code": code, "app": app }))
        .send()
        .await
        .map_err(|_| "Couldn't reach modnip.app to finish signing in. Check your internet connection.".to_string())?;
    let body: Exchanged = res.json().await.map_err(|_| "modnip.app sent something unexpected.".to_string())?;
    match (body.token, body.user, body.error) {
        (Some(t), Some(u), _) if !t.is_empty() && !u.id.is_empty() => Ok((t, u)),
        (_, _, Some(e)) => Err(e),
        _ => Err("Signing in didn't finish. Try again.".into()),
    }
}

/// Who a session belongs to now (their Discord name or picture may have changed). None if it ended.
pub async fn me(token: &str) -> Result<Option<Account>, String> {
    #[derive(Deserialize)]
    struct Me { user: Option<Account> }
    let res = crate::platforms::client()
        .get(format!("{SITE}/api/auth/me"))
        .bearer_auth(token)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(None);
    }
    Ok(res.json::<Me>().await.map_err(|e| e.to_string())?.user)
}

/// End the session on modnip.app (best effort: it's forgotten here either way).
pub async fn sign_out(token: &str) {
    let _ = crate::platforms::client()
        .post(format!("{SITE}/api/auth/signout"))
        .bearer_auth(token)
        .timeout(Duration::from_secs(15))
        .send()
        .await;
}

/// Delete the account on modnip.app: its sessions, and its name and picture on shared loadouts.
pub async fn delete(token: &str) -> Result<(), String> {
    let res = crate::platforms::client()
        .post(format!("{SITE}/api/account/delete"))
        .bearer_auth(token)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|_| "Couldn't reach modnip.app. Check your internet connection and try again.".to_string())?;
    if res.status().is_success() { Ok(()) } else { Err("modnip.app couldn't delete the account. Try again later.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sign_in_started_here_can_finish() {
        let a = random_value();
        let b = random_value();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b, "random each time");
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        let url = start_url();
        let value = url.split("app=").nth(1).unwrap().to_string();
        assert!(take_pending("someone-else").is_err());
        // A wrong value doesn't use up the real one.
        assert!(take_pending(&value).is_ok());
        assert!(take_pending(&value).is_err(), "only once");
    }
}
