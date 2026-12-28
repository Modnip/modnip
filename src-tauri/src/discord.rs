//! Posting a loadout to a Discord channel, through a webhook the person made for that channel.
//!
//! Anyone with a webhook's address can post to its channel, so it's kept with the API keys
//! (encrypted), never logged, and never shown in full again.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::share::{self, Shared};

/// The name the webhook is kept under, with the API keys.
pub const KEY: &str = "discord_webhook";

/// A webhook address, checked and tidied: https://discord.com/api/webhooks/<id>/<token>,
/// with the thread it's for, if it names one.
pub fn webhook(input: &str) -> Option<String> {
    let url = reqwest::Url::parse(input.trim()).ok()?;
    let host_ok = matches!(url.host_str()?, "discord.com" | "discordapp.com" | "ptb.discord.com" | "canary.discord.com");
    if url.scheme() != "https" || !host_ok { return None; }
    let parts: Vec<&str> = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    let (id, token) = match parts.as_slice() {
        ["api", "webhooks", id, token] => (*id, *token),
        ["api", version, "webhooks", id, token] if version.starts_with('v') => (*id, *token),
        _ => return None,
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 25 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(id) || token.len() < 20 || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') { return None; }
    let thread = url.query_pairs().find(|(k, v)| k == "thread_id" && digits(v)).map(|(_, v)| format!("?thread_id={v}")).unwrap_or_default();
    Some(format!("https://discord.com/api/webhooks/{id}/{token}{thread}"))
}

/// What went wrong, without the address (it holds the webhook's token).
fn offline(e: reqwest::Error) -> String {
    crate::applog::info("discord", &e.without_url().to_string());
    "Couldn't reach Discord. Check your internet connection.".into()
}

const GONE: &str = "Discord doesn't know that webhook. It may have been deleted. Make a new one in the channel's settings, and paste it in Settings → Discord channel.";

/// Ask Discord about a webhook, without posting anything. Gives its name.
pub async fn check(webhook: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Hook { name: Option<String> }
    let address = webhook.split('?').next().unwrap_or(webhook);
    let res = crate::platforms::client().get(address).timeout(Duration::from_secs(15)).send().await.map_err(offline)?;
    match res.status().as_u16() {
        200 => Ok(res.json::<Hook>().await.ok().and_then(|h| h.name).unwrap_or_default()),
        401 | 404 => Err(GONE.into()),
        code => Err(format!("Discord couldn't check that webhook (error {code}). Try again in a minute.")),
    }
}

/// Text from a loadout, so none of it is read as Discord formatting.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\*_~`|[]()<>#-".contains(c) { out.push('\\'); }
        out.push(c);
    }
    out
}

/// The message: a card with the loadout's description, its mods and a link that opens it.
fn message(s: &Shared, game: &str, link: &str, by: &str, picture: &str) -> Value {
    // Discord takes at most 4096 characters here; long loadouts end in "and … more".
    const MOST: usize = 3400;
    let mut mods = String::new();
    let mut shown = 0;
    for [site, site_game, id, name] in &s.m {
        let line = format!("- [{}]({})\n", plain(if name.is_empty() { id } else { name }), share::page_url(site, site_game, id));
        if shown == 25 || mods.chars().count() + line.chars().count() > MOST - 700 { break; }
        mods.push_str(&line);
        shown += 1;
    }
    if shown < s.m.len() { mods.push_str(&format!("and {} more\n", s.m.len() - shown)); }
    let about = if s.d.is_empty() { String::new() } else { format!("{}\n\n", plain(&s.d)) };
    let mut card = json!({
        "title": s.n.chars().take(200).collect::<String>(),
        "url": link,
        "description": format!("{about}{mods}\n**[Open in Modnip]({link})**"),
        "color": 0x8b78e6,
        "footer": { "text": format!("{game} · {} mod{}", s.m.len(), if s.m.len() == 1 { "" } else { "s" }) },
    });
    if !by.is_empty() {
        card["author"] = json!({ "name": by });
        if picture.starts_with("https://cdn.discordapp.com/") { card["author"]["icon_url"] = picture.into(); }
    }
    json!({
        "username": "Modnip",
        "avatar_url": "https://modnip.app/brand/modnip-icon.png",
        // Names in a loadout never ping anyone.
        "allowed_mentions": { "parse": [] },
        "embeds": [card],
    })
}

/// Post a loadout. `link` is its modnip.app link.
pub async fn post(webhook: &str, s: &Shared, game: &str, link: &str, by: &str, picture: &str) -> Result<(), String> {
    let mut body = message(s, game, link, by, picture);
    let address = format!("{webhook}{}wait=true", if webhook.contains('?') { '&' } else { '?' });
    for attempt in 0..2 {
        let res = crate::platforms::client().post(&address).timeout(Duration::from_secs(20)).json(&body).send().await.map_err(offline)?;
        let status = res.status().as_u16();
        if res.status().is_success() { return Ok(()); }
        let problem: Value = res.json().await.unwrap_or_default();
        match (status, problem["code"].as_u64()) {
            // A forum channel: every post there needs a title.
            (400, Some(220001)) if attempt == 0 => body["thread_name"] = s.n.chars().take(100).collect::<String>().into(),
            (401 | 404, _) => return Err(GONE.into()),
            (429, _) => return Err("Discord is asking to slow down. Try again in a minute.".into()),
            _ => return Err(format!("Discord didn't take the post (error {status}: {}).", problem["message"].as_str().unwrap_or("no reason given"))),
        }
    }
    Err("Discord didn't take the post.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_discord_webhooks() {
        let token = "abcDEF123-_abcDEF123-_abcDEF";
        let good = format!("https://discord.com/api/webhooks/123456789012345678/{token}");
        assert_eq!(webhook(&format!("  {good}/ ")).as_deref(), Some(good.as_str()));
        assert_eq!(webhook(&good.replace("discord.com/api", "canary.discord.com/api/v10")).as_deref(), Some(good.as_str()));
        assert_eq!(webhook(&good.replace("discord.com", "discordapp.com")).as_deref(), Some(good.as_str()));
        assert_eq!(webhook(&format!("{good}?thread_id=42&x=1")), Some(format!("{good}?thread_id=42")));
        for bad in [good.replace("https", "http"), good.replace("discord.com", "discord.com.evil.example"), good.replace("discord.com", "me@evil.example"),
            "https://discord.com/channels/1/2".into(), format!("https://discord.com/api/webhooks/abc/{token}"), String::new()] {
            assert!(webhook(&bad).is_none(), "{bad}");
        }
    }

    fn sample(mods: usize) -> Shared {
        serde_json::from_value(json!({ "v": 1, "n": "Cozy", "g": "stardew", "d": "For *rain* @everyone",
            "m": (0..mods).map(|i| ["nexus".to_string(), "stardewvalley".into(), i.to_string(), format!("Mod [{i}] {}", "x".repeat(100))]).collect::<Vec<_>>() })).unwrap()
    }

    #[test]
    fn the_card_fits_and_is_plain() {
        let m = message(&sample(300), "Stardew Valley", "https://modnip.app/l/EgswHD7y", "Ann", "https://cdn.discordapp.com/a.png");
        let text = m["embeds"][0]["description"].as_str().unwrap();
        assert!(text.chars().count() <= 4096, "{}", text.chars().count());
        assert!(text.starts_with(r"For \*rain\* @everyone"));
        assert!(text.contains(r"[Mod \[0\] ") && text.contains(" more\n") && text.ends_with("**[Open in Modnip](https://modnip.app/l/EgswHD7y)**"));
        assert_eq!(m["allowed_mentions"]["parse"], json!([]));
        assert_eq!(m["embeds"][0]["author"]["icon_url"], "https://cdn.discordapp.com/a.png");
        let one = message(&sample(1), "Stardew Valley", "https://modnip.app/l/EgswHD7y", "", "");
        assert!(one["embeds"][0].get("author").is_none());
        assert_eq!(one["embeds"][0]["footer"]["text"], "Stardew Valley · 1 mod");
        assert!(!one["embeds"][0]["description"].as_str().unwrap().contains(" more"));
    }
}
