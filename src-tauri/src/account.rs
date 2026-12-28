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
        Some(_) => Err("That sign-in took too long. Press Sign in with Discord again.".into()),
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
        .map_err(|_| "Couldn't reach modnip.app. Check your internet connection.".to_string())?;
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
        .map_err(|_| "Couldn't reach modnip.app. Check your internet connection.".to_string())?;
    if res.status().is_success() { Ok(()) } else { Err("modnip.app couldn't delete the account. Try again later.".into()) }
}

/// A loadout you've shared, as modnip.app lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
pub struct SharedLink {
    pub id: String,
    pub url: String,
    pub name: String,
    pub game: String,
    pub mods: usize,
    pub description: String,
    /// Kept off your public profile.
    pub hidden: bool,
    /// When it was shared and last changed (milliseconds since 1970); 0 when not known.
    pub shared: u64,
    pub edited: u64,
}

/// Your public profile page on modnip.app.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PublicProfile {
    pub on: bool,
    pub name: String,
    pub url: String,
    pub bio: String,
    /// Your socials there: { youtube: name, …, website: address }. None when modnip.app doesn't have them yet.
    pub links: Option<serde_json::Value>,
    /// The parts of your profile card you chose to show there.
    pub card: Option<serde_json::Value>,
}

/// Ask modnip.app something as the signed-in account.
async fn ask<T: serde::de::DeserializeOwned>(token: &str, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> Result<T, String> {
    let mut req = crate::platforms::client().request(method, format!("{SITE}{path}")).bearer_auth(token).timeout(Duration::from_secs(20));
    if let Some(b) = body { req = req.json(&b); }
    let res = req.send().await.map_err(|_| "Couldn't reach modnip.app. Check your internet connection.".to_string())?;
    let status = res.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err("Your sign-in ended. Sign in with Discord again in Settings → Profile.".into());
    }
    let value: serde_json::Value = res.json().await.map_err(|_| "modnip.app can't do that yet. Try again later.".to_string())?;
    if !status.is_success() {
        return Err(value["error"].as_str().unwrap_or("modnip.app couldn't do that. Try again later.").to_string());
    }
    serde_json::from_value(value).map_err(|_| "modnip.app sent something unexpected.".into())
}

/// Creator signups, and what you've sent in for approval, as modnip.app keeps them (worker/creators.js there).
pub async fn creator_status(token: &str) -> Result<serde_json::Value, String> {
    ask(token, reqwest::Method::GET, "/api/creator", None).await
}

/// The page at Discord that asks to share your linked accounts. Only ever Discord's own address.
pub async fn creator_connect_url(token: &str) -> Result<String, String> {
    let v: serde_json::Value = ask(token, reqwest::Method::POST, "/api/creator/connect", Some(serde_json::json!({}))).await?;
    v["url"].as_str().filter(|u| u.starts_with("https://discord.com/oauth2/authorize?")).map(String::from).ok_or_else(|| "modnip.app sent something unexpected.".into())
}

pub async fn creator_signup(token: &str, about: &str, channel: &str) -> Result<serde_json::Value, String> {
    ask(token, reqwest::Method::POST, "/api/creator/signup", Some(serde_json::json!({ "about": about, "channel": channel }))).await
}

/// Send in one of your shared loadouts for the Creators tab.
pub async fn creator_loadout(token: &str, id: &str, video: &str, summary: &str, minecraft: &str) -> Result<serde_json::Value, String> {
    ask(token, reqwest::Method::POST, "/api/creator/loadout", Some(serde_json::json!({ "id": id, "video": video, "summary": summary, "minecraft": minecraft }))).await
}

/// What can be uploaded, and your published mods (worker/mods.js there).
pub async fn mods(token: &str) -> Result<serde_json::Value, String> {
    ask(token, reqwest::Method::GET, "/api/mods", None).await
}

/// Send in a mod: what it is, then its file.
pub async fn send_mod(token: &str, about: serde_json::Value, file: Vec<u8>) -> Result<(), String> {
    let v: serde_json::Value = ask(token, reqwest::Method::POST, "/api/mods", Some(about)).await?;
    let id = v["id"].as_str().filter(|i| i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or("modnip.app sent something unexpected.")?;
    let res = crate::platforms::client()
        .put(format!("{SITE}/api/mods/{id}/file"))
        .bearer_auth(token)
        .timeout(Duration::from_secs(20 * 60))
        .body(file)
        .send()
        .await
        .map_err(|_| "The upload didn't finish. Check your internet connection and try again.".to_string())?;
    if res.status().is_success() { return Ok(()); }
    let v: serde_json::Value = res.json().await.unwrap_or_default();
    Err(v["error"].as_str().unwrap_or("The upload didn't finish. Try again.").to_string())
}

pub async fn take_down_mod(token: &str, id: &str) -> Result<serde_json::Value, String> {
    if !is_mod_id(id) { return Err("That isn't one of your mods.".into()); }
    ask(token, reqwest::Method::DELETE, &format!("/api/mods/{id}"), None).await
}

pub async fn report_mod(token: &str, id: &str, name: &str, reason: &str) -> Result<serde_json::Value, String> {
    ask(token, reqwest::Method::POST, "/api/mods/report", Some(serde_json::json!({ "mod": id, "name": name, "reason": reason }))).await
}

fn is_mod_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub async fn withdraw_submission(token: &str, id: &str) -> Result<serde_json::Value, String> {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("That isn't one of your submissions.".into()); }
    ask(token, reqwest::Method::DELETE, &format!("/api/submissions/{id}"), None).await
}

pub async fn shared_links(token: &str) -> Result<Vec<SharedLink>, String> {
    #[derive(Deserialize)]
    struct List { loadouts: Vec<SharedLink> }
    Ok(ask::<List>(token, reqwest::Method::GET, "/api/loadouts", None).await?.loadouts)
}

/// A loadout's id is 8 letters and digits, so it can't point anywhere else.
fn link_path(id: &str) -> Result<String, String> {
    if id.len() == 8 && id.bytes().all(|b| b.is_ascii_alphanumeric()) { Ok(format!("/api/loadouts/{id}")) } else { Err("That isn't a shared loadout.".into()) }
}

pub async fn change_link(token: &str, id: &str, change: serde_json::Value) -> Result<SharedLink, String> {
    #[derive(Deserialize)]
    struct One { loadout: SharedLink }
    Ok(ask::<One>(token, reqwest::Method::PATCH, &link_path(id)?, Some(change)).await?.loadout)
}

pub async fn delete_link(token: &str, id: &str) -> Result<(), String> {
    ask::<serde_json::Value>(token, reqwest::Method::DELETE, &link_path(id)?, None).await.map(|_| ())
}

pub async fn public_profile(token: &str) -> Result<PublicProfile, String> {
    ask(token, reqwest::Method::GET, "/api/profile", None).await
}

/// Socials and card stay as they are there when they're None.
pub async fn set_public_profile(token: &str, on: bool, bio: &str, links: Option<serde_json::Value>, card: Option<serde_json::Value>) -> Result<PublicProfile, String> {
    let mut body = serde_json::json!({ "on": on, "bio": bio });
    if let Some(l) = links { body["links"] = l; }
    if let Some(c) = card { body["card"] = c; }
    ask(token, reqwest::Method::PUT, "/api/profile", Some(body)).await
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
