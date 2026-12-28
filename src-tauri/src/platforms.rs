//! Searching and downloading from mod sites: Nexus Mods, CurseForge, Thunderstore and Modrinth.
//! (BeatSaver, for Beat Saber songs, is in beatsaver.rs.)

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::games::Source;

const USER_AGENT: &str = concat!("Modnip/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub source: String,
    /// Identifies the mod to `download_url` (mod id, or Thunderstore's full name).
    pub id: String,
    pub name: String,
    pub author: String,
    pub summary: String,
    pub downloads: u64,
    pub image: Option<String>,
    pub page_url: String,
    pub version: String,
    /// The app can download and add it directly.
    pub can_install: bool,
    /// Why it can't, when it can't.
    pub install_note: Option<String>,
    /// Minecraft: where the mod is needed ("client", "server", "both" or "either").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    /// Minecraft: "mod", "resourcepack" or "shader".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Likes, endorsements or thumbs up, as the site counts them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub likes: Option<u64>,
    /// When it was last updated (ISO 8601), when the site says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<String>,
    /// The site's categories, and Minecraft loaders.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Beat Saber: a short clip of the song.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A date the site gave, if it looks like one.
fn date_of(v: &Value) -> Option<String> {
    v.as_str().filter(|d| d.len() >= 10 && d.as_bytes()[4] == b'-').map(str::to_string)
}

/// Category names from a list of strings or of objects with a name, without loaders when those are shown apart.
fn names_of(v: &Value, key: Option<&str>) -> Vec<String> {
    v.as_array().into_iter().flatten()
        .filter_map(|x| match key { Some(k) => x[k].as_str(), None => x.as_str() })
        .map(str::to_string)
        .take(6)
        .collect()
}

/// Where a Modrinth project is needed, from its client_side and server_side.
pub(crate) fn modrinth_side(p: &Value) -> String {
    crate::minecraft::side_of(p["client_side"].as_str().unwrap_or(""), p["server_side"].as_str().unwrap_or("")).to_string()
}

pub(crate) fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent(USER_AGENT).timeout(Duration::from_secs(30)).build().unwrap()
}

/// Modrinth asks apps to name themselves and where they come from.
pub(crate) fn modrinth_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("Modnip/modnip/", env!("CARGO_PKG_VERSION"), " (github.com/Modnip/modnip)"))
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap()
}

pub(crate) fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub(crate) fn err(e: impl std::fmt::Display) -> String {
    format!("The mod site didn't answer as expected: {e}")
}

// Nexus Mods

fn nexus_request(req: reqwest::RequestBuilder, key: Option<&str>) -> reqwest::RequestBuilder {
    let req = req.header("Application-Name", "Modnip").header("Application-Version", env!("CARGO_PKG_VERSION"));
    match key {
        Some(k) => req.header("apikey", k),
        None => req,
    }
}

/// Checks a Nexus key. Returns (account name, is premium).
pub async fn nexus_validate(key: &str) -> Result<(String, bool), String> {
    let resp = nexus_request(client().get("https://api.nexusmods.com/v1/users/validate.json"), Some(key))
        .send()
        .await
        .map_err(err)?;
    if !resp.status().is_success() {
        return Err("Nexus Mods didn't accept that key.".into());
    }
    let v: Value = resp.json().await.map_err(err)?;
    Ok((s(&v["name"]), v["is_premium"].as_bool().unwrap_or(false)))
}

pub(crate) async fn nexus_graphql(query: &str, variables: Value) -> Result<Value, String> {
    let body = json!({ "query": query, "variables": variables });
    let resp = nexus_request(client().post("https://api.nexusmods.com/v2/graphql"), None)
        .json(&body)
        .send()
        .await
        .map_err(err)?;
    let v: Value = resp.json().await.map_err(err)?;
    if let Some(e) = v["errors"].get(0) {
        return Err(err(s(&e["message"])));
    }
    Ok(v)
}

/// Search a game's mods. An empty search lists the most endorsed mods.
async fn nexus_search(domain: &str, query: &str, premium: bool) -> Result<Vec<SearchResult>, String> {
    const FIELDS: &str = "nodes { modId name summary author version downloads pictureUrl endorsements updatedAt category }";
    let v = if query.trim().is_empty() {
        let gql = format!("query($domain: String!) {{ mods(filter: {{ gameDomainName: [{{ value: $domain }}] }}, sort: [{{ endorsements: {{ direction: DESC }} }}], count: 25) {{ {FIELDS} }} }}");
        nexus_graphql(&gql, json!({ "domain": domain })).await?
    } else {
        let gql = format!("query($domain: String!, $name: String!) {{ mods(filter: {{ gameDomainName: [{{ value: $domain }}], name: [{{ value: $name, op: WILDCARD }}] }}, sort: [{{ endorsements: {{ direction: DESC }} }}], count: 25) {{ {FIELDS} }} }}");
        nexus_graphql(&gql, json!({ "domain": domain, "name": query })).await?
    };
    let nodes = v["data"]["mods"]["nodes"].as_array().cloned().unwrap_or_default();
    Ok(nodes.iter().map(|m| nexus_result(domain, m, premium)).collect())
}

fn nexus_result(domain: &str, m: &Value, premium: bool) -> SearchResult {
    let id = m["modId"].as_u64().unwrap_or_default().to_string();
    SearchResult {
        source: "nexus".into(),
        page_url: format!("https://www.nexusmods.com/{domain}/mods/{id}"),
        id,
        name: s(&m["name"]),
        author: s(&m["author"]),
        summary: s(&m["summary"]),
        downloads: m["downloads"].as_u64().unwrap_or_default(),
        image: m["pictureUrl"].as_str().map(str::to_string),
        version: s(&m["version"]),
        can_install: premium,
        install_note: (!premium).then(|| {
            "Nexus only allows downloads from other apps for Premium accounts. Open it on Nexus to download.".into()
        }),
        side: None,
        kind: None,
        likes: m["endorsements"].as_u64(),
        updated: date_of(&m["updatedAt"]),
        tags: m["category"].as_str().map(|c| vec![c.to_string()]).unwrap_or_default(),
        preview: None,
    }
}

/// Look up Nexus mods by their numbers, in one request.
async fn nexus_by_ids(domain: &str, ids: &[String], premium: bool) -> Result<Vec<SearchResult>, String> {
    let list: Vec<Value> = ids.iter().filter_map(|i| i.parse::<u64>().ok()).map(|i| json!({ "gameDomain": domain, "modId": i })).collect();
    if list.is_empty() { return Ok(Vec::new()) }
    let gql = "query($ids: [CompositeDomainWithIdInput!]!) { legacyModsByDomain(ids: $ids) { nodes { modId name summary author version downloads pictureUrl endorsements updatedAt category } } }";
    let v = nexus_graphql(gql, json!({ "ids": list })).await?;
    let nodes = v["data"]["legacyModsByDomain"]["nodes"].as_array().cloned().unwrap_or_default();
    Ok(nodes.iter().map(|m| nexus_result(domain, m, premium)).collect())
}

/// `id` is a mod id (its main file is used) or "modId:fileId" for an exact file.
async fn nexus_download_url(domain: &str, id: &str, key: &str) -> Result<String, String> {
    if let Some((mod_id, file_id)) = id.split_once(':') {
        return nexus_file_link(domain, mod_id, file_id, key).await;
    }
    let mod_id = id;
    let files: Value = nexus_request(
        client().get(format!("https://api.nexusmods.com/v1/games/{domain}/mods/{mod_id}/files.json?category=main")),
        Some(key),
    )
    .send()
    .await
    .map_err(err)?
    .json()
    .await
    .map_err(err)?;
    let list = files["files"].as_array().cloned().unwrap_or_default();
    let file = list
        .iter()
        .find(|f| f["is_primary"].as_bool() == Some(true))
        .or_else(|| list.iter().max_by_key(|f| f["uploaded_timestamp"].as_u64().unwrap_or_default()))
        .ok_or("This mod has no main file to download.")?;
    let file_id = file["file_id"].as_u64().unwrap_or_default().to_string();
    nexus_file_link(domain, mod_id, &file_id, key).await
}

async fn nexus_file_link(domain: &str, mod_id: &str, file_id: &str, key: &str) -> Result<String, String> {
    let resp = nexus_request(
        client().get(format!(
            "https://api.nexusmods.com/v1/games/{domain}/mods/{mod_id}/files/{file_id}/download_link.json"
        )),
        Some(key),
    )
    .send()
    .await
    .map_err(err)?;
    if resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Err("Nexus only allows downloads from other apps for Premium accounts.".into());
    }
    let links: Value = resp.json().await.map_err(err)?;
    links[0]["URI"].as_str().map(str::to_string).ok_or_else(|| "Nexus didn't give a download link.".into())
}

/// What a Nexus "Mod Manager Download" link points at, and where to download it.
pub struct NxmDownload {
    pub url: String,
    pub mod_name: String,
    pub version: String,
}

/// Turn an nxm:// link into a download. The link's one-time key and expiry are what let
/// free accounts download through an app; the user's own API key is still needed.
pub async fn nexus_nxm(link: &crate::nxm::Link, api_key: &str) -> Result<NxmDownload, String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if link.expires < now {
        return Err("This download link has expired. Click Mod Manager Download on Nexus again.".into());
    }
    let base = format!("https://api.nexusmods.com/v1/games/{}/mods/{}", link.domain, link.mod_id);
    let get = |url: String| nexus_request(client().get(url), Some(api_key)).send();
    let resp = get(format!("{base}/files/{}/download_link.json?key={}&expires={}", link.file_id, link.key, link.expires)).await.map_err(err)?;
    match resp.status() {
        reqwest::StatusCode::UNAUTHORIZED => return Err("Nexus didn't accept your API key. Check it in Settings → Mod sites.".into()),
        reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::GONE => {
            return Err("Nexus refused this download link. It may have expired or been used already; click Mod Manager Download again.".into())
        }
        _ => {}
    }
    let links: Value = resp.error_for_status().map_err(err)?.json().await.map_err(err)?;
    let url = links[0]["URI"].as_str().map(str::to_string).ok_or("Nexus didn't give a download link.")?;
    // Name and version are only for the mod list; a failure here doesn't stop the download.
    let file: Value = match get(format!("{base}/files/{}.json", link.file_id)).await {
        Ok(r) => r.json().await.unwrap_or_default(),
        Err(_) => Value::Null,
    };
    let info: Value = match get(format!("{base}.json")).await {
        Ok(r) => r.json().await.unwrap_or_default(),
        Err(_) => Value::Null,
    };
    let mod_name = [s(&info["name"]), s(&file["name"])].into_iter().find(|n| !n.is_empty()).unwrap_or_else(|| format!("Nexus mod {}", link.mod_id));
    Ok(NxmDownload { url, mod_name, version: s(&file["version"]) })
}

// CurseForge

/// Stands for CurseForge's WoW Forever flavor, whose id is looked up by name.
pub const CF_FOREVER: u32 = 0;
/// CurseForge's game id for Minecraft. Its files are picked by Minecraft version and loader,
/// not by a flavor.
pub const CF_MINECRAFT: u32 = 432;

/// CurseForge's id for a game flavor. Fixed ids pass through; CF_FOREVER is found in
/// CurseForge's list of WoW flavors by name, so it keeps working if they renumber.
pub async fn curseforge_flavor(game_id: u32, version_type: u32, key: &str) -> Result<u32, String> {
    if version_type != CF_FOREVER || game_id == CF_MINECRAFT {
        return Ok(version_type);
    }
    static FOUND: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    if let Some(id) = FOUND.get() {
        return Ok(*id);
    }
    let v = curseforge_get(&format!("/v1/games/{game_id}/version-types"), key).await?;
    let id = v["data"]
        .as_array()
        .and_then(|types| types.iter().find(|t| {
            let text = format!("{} {}", t["name"].as_str().unwrap_or(""), t["slug"].as_str().unwrap_or("")).to_lowercase();
            text.contains("forever")
        }))
        .and_then(|t| t["id"].as_u64())
        .ok_or("CurseForge doesn't list a WoW Forever flavor yet.")? as u32;
    let _ = FOUND.set(id);
    Ok(id)
}

/// Where people without a CurseForge key of their own ask: modnip.app adds Modnip's key there, so
/// the key is never in the app. An empty key means this, here and in KeyInfo.
const CF_SHARED: &str = "https://modnip.app/api/curseforge";

pub(crate) async fn curseforge_get(path: &str, key: &str) -> Result<Value, String> {
    curseforge_ask(path, key, None).await
}

pub(crate) async fn curseforge_post(path: &str, key: &str, body: Value) -> Result<Value, String> {
    curseforge_ask(path, key, Some(body)).await
}

async fn curseforge_ask(path: &str, key: &str, body: Option<Value>) -> Result<Value, String> {
    let request = |site: &str| {
        let url = format!("{site}{path}");
        match &body { Some(b) => client().post(url).json(b), None => client().get(url) }.header("Accept", "application/json")
    };
    if !key.is_empty() {
        let resp = request(CF_API).header("x-api-key", key).send().await.map_err(err)?;
        if !cf_refused(resp.status()) {
            let status = resp.status();
            if !status.is_success() { return Err(curseforge_refusal(status.as_u16(), &resp.text().await.unwrap_or_default())); }
            return resp.json().await.map_err(err);
        }
        crate::applog::info("curseforge", "CurseForge refused the saved key, so Modnip asked through modnip.app.");
    }
    let resp = request(CF_SHARED).send().await.map_err(err)?;
    let status = resp.status();
    if !status.is_success() { return Err(shared_refusal(status.as_u16(), &resp.text().await.unwrap_or_default())); }
    resp.json().await.map_err(err)
}

const CF_API: &str = "https://api.curseforge.com";

fn cf_refused(status: reqwest::StatusCode) -> bool { matches!(status.as_u16(), 401 | 403) }

/// Why modnip.app couldn't get something from CurseForge.
fn shared_refusal(code: u16, body: &str) -> String {
    match code {
        // Only modnip.app's own "not found" is JSON; anything else means it can't ask CurseForge yet.
        404 if body.trim_start().starts_with('{') => "CurseForge doesn't have that mod or file (HTTP 404).".into(),
        403 => "The author only allows downloads from CurseForge itself.".into(),
        429 => "Too many CurseForge requests. Try again in a minute.".into(),
        _ => format!("CurseForge isn't available right now (HTTP {code}). Try again later, or add your own key in Settings → Mod sites."),
    }
}

/// Turns a failed CurseForge reply into a message that says why.
pub(crate) fn curseforge_refusal(code: u16, body: &str) -> String {
    let detail: String = body.trim().chars().filter(|c| !c.is_control()).take(160).collect();
    let why = match code {
        401 | 403 => "CurseForge refused the API key",
        404 => "CurseForge couldn't find what Modnip asked for",
        429 => "CurseForge is limiting requests right now; try again in a minute",
        500..=599 => "CurseForge's server had a problem; try again later",
        _ => "CurseForge returned an error",
    };
    if detail.is_empty() || detail.starts_with('<') { format!("{why} (HTTP {code}).") } else { format!("{why} (HTTP {code}): {detail}") }
}

/// Tries a key on CurseForge itself, never through modnip.app.
async fn curseforge_check(path: &str, key: &str) -> Result<(), String> {
    let resp = client().get(format!("{CF_API}{path}")).header("x-api-key", key).header("Accept", "application/json").send().await.map_err(err)?;
    let status = resp.status();
    if status.is_success() { return Ok(()); }
    Err(curseforge_refusal(status.as_u16(), &resp.text().await.unwrap_or_default()))
}

/// Checks a key with CurseForge's simplest call: the list of games the key can use.
pub async fn curseforge_validate(key: &str) -> Result<(), String> {
    if key.is_empty() { return Err("Paste a CurseForge API key first.".into()); }
    curseforge_check("/v1/games?index=0&pageSize=1", key).await.map_err(|e| {
        if !e.starts_with("CurseForge refused") {
            e
        } else if !looks_like_curseforge_key(key) {
            format!("{e} That doesn't look like a CurseForge API key: keys start with $2a$10$ and are about 60 characters. Copy it from API keys in the CurseForge console, not an account or organization ID.")
        } else {
            // CurseForge gives no reason for a refused key, so list what's likely.
            format!("{e} The key looks right, so it may be cut short, deleted or replaced, or from a different CurseForge account. Open API keys in the CurseForge console, copy the key there with its copy button, and paste it again.")
        }
    })?;
    // Some keys can read CurseForge but aren't allowed to search mods, which Modnip needs, so
    // try one small search (World of Warcraft addons) before calling the key good.
    curseforge_check("/v1/mods/search?gameId=1&pageSize=1", key).await.map_err(|e| {
        if e.starts_with("CurseForge refused") { CURSEFORGE_NO_SEARCH.to_string() } else { e }
    })
}

/// A key that works for CurseForge's basic calls but is refused for mod search.
pub(crate) const CURSEFORGE_NO_SEARCH: &str = "CurseForge doesn't let this key search mods (HTTP 403). You don't need one: leave this empty and Modnip uses its own.";

/// CurseForge API keys are bcrypt-style strings: "$2a$10$" and about 60 characters.
fn looks_like_curseforge_key(key: &str) -> bool {
    key.starts_with("$2") && key.len() >= 50
}

async fn curseforge_search(game_id: u32, version_type: u32, query: &str, key: &str) -> Result<Vec<SearchResult>, String> {
    let q: String = url_encode(query);
    let v = curseforge_get(
        &format!(
            "/v1/mods/search?gameId={game_id}&gameVersionTypeId={version_type}&searchFilter={q}&sortField=2&sortOrder=desc&pageSize=25"
        ),
        key,
    )
    .await?;
    let mods = v["data"].as_array().cloned().unwrap_or_default();
    Ok(mods.iter().map(|m| curseforge_result(m, version_type)).collect())
}

/// Look up one CurseForge mod by the short name in its page address (curseforge.com/wow/addons/<slug>).
async fn curseforge_by_slug(game_id: u32, version_type: u32, slug: &str, key: &str) -> Result<Option<SearchResult>, String> {
    let v = curseforge_get(&format!("/v1/mods/search?gameId={game_id}&slug={}&pageSize=10", url_encode(slug)), key).await?;
    let mods = v["data"].as_array().cloned().unwrap_or_default();
    Ok(mods.iter().find(|m| m["slug"].as_str() == Some(slug)).map(|m| curseforge_result(m, version_type)))
}

/// A CurseForge mod's number, from the short name in its page address.
pub async fn curseforge_id_for_slug(game_id: u32, slug: &str, key: &str) -> Result<Option<String>, String> {
    Ok(curseforge_by_slug(game_id, 0, slug, key).await?.map(|r| r.id.split(':').next().unwrap_or_default().to_string()))
}

/// The file to offer for a game flavor, from a mod's index: its newest release, as CurseForge's
/// own Download button gives, or its newest beta or alpha when it has no release.
pub(crate) fn curseforge_latest(m: &Value, version_type: u32) -> Option<Value> {
    m["latestFilesIndexes"].as_array()?.iter()
        .filter(|f| f["gameVersionTypeId"].as_u64() == Some(version_type as u64))
        .max_by_key(|f| (f["releaseType"].as_u64() == Some(1), f["fileId"].as_u64()))
        .cloned()
}

fn curseforge_result(m: &Value, version_type: u32) -> SearchResult {
    let allowed = m["allowModDistribution"].as_bool() != Some(false);
    let file = curseforge_latest(m, version_type);
    let file_id = file.as_ref().and_then(|f| f["fileId"].as_u64());
    let install_note = if !allowed {
        Some("The author only allows downloads from CurseForge itself.".into())
    } else if file_id.is_none() {
        Some("It has no version for this game yet.".into())
    } else {
        None
    };
    SearchResult {
        source: "curseforge".into(),
        id: format!("{}:{}", m["id"].as_u64().unwrap_or_default(), file_id.unwrap_or_default()),
        name: s(&m["name"]),
        author: m["authors"].get(0).map(|a| s(&a["name"])).unwrap_or_default(),
        summary: s(&m["summary"]),
        downloads: m["downloadCount"].as_f64().unwrap_or_default() as u64,
        image: m["logo"]["thumbnailUrl"].as_str().map(str::to_string),
        page_url: s(&m["links"]["websiteUrl"]),
        version: file.as_ref().map(|f| s(&f["filename"])).unwrap_or_default(),
        can_install: allowed && file_id.is_some(),
        install_note,
        side: None,
        kind: None,
        likes: m["thumbsUpCount"].as_u64().filter(|n| *n > 0),
        updated: date_of(&m["dateModified"]),
        tags: names_of(&m["categories"], Some("name")),
        preview: None,
    }
}

// CurseForge for Minecraft. Old files (like 1.7.10's) often don't name their loader: those
// were made for Forge, the only loader then.

/// CurseForge's number for a loader, used to filter searches.
fn cf_loader_type(loader: &str) -> Option<u32> {
    match loader { "forge" => Some(1), "fabric" => Some(4), "quilt" => Some(5), "neoforge" => Some(6), _ => None }
}

/// A file made for this Minecraft version and loader, going by the version names it lists.
fn cf_file_fits(game_versions: &[String], target: &crate::minecraft::Target) -> bool {
    let lower: Vec<String> = game_versions.iter().map(|v| v.to_lowercase()).collect();
    if !lower.iter().any(|v| *v == target.version.to_lowercase()) {
        return false;
    }
    let loaders = ["forge", "fabric", "quilt", "neoforge"];
    let named: Vec<&String> = lower.iter().filter(|v| loaders.contains(&v.as_str())).collect();
    if named.is_empty() { target.loader == "forge" } else { named.iter().any(|v| **v == target.loader) }
}

/// A full Minecraft release ("1.20.1", "26.4.1"), not a snapshot or pre-release.
pub fn is_mc_release(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    (2..=3).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Add a (version, loader) pair; Quilt also loads Fabric mods.
fn add_support(set: &mut std::collections::BTreeSet<(String, String)>, version: &str, loader: &str) {
    if !is_mc_release(version) || !["forge", "fabric", "quilt", "neoforge"].contains(&loader) {
        return;
    }
    set.insert((version.to_string(), loader.to_string()));
    if loader == "fabric" {
        set.insert((version.to_string(), "quilt".to_string()));
    }
}

/// Every Minecraft release and loader a mod has files for, from Modrinth or CurseForge.
pub async fn mc_support(source: &str, id: &str, cf_key: &str) -> Result<std::collections::BTreeSet<(String, String)>, String> {
    let mut set = std::collections::BTreeSet::new();
    match source {
        "modrinth" => {
            let v = modrinth_get(&format!("/project/{}/version", url_encode(id))).await?;
            for ver in v.as_array().into_iter().flatten() {
                for gv in ver["game_versions"].as_array().into_iter().flatten().filter_map(|g| g.as_str()) {
                    for l in ver["loaders"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
                        add_support(&mut set, gv, l);
                    }
                }
            }
        }
        "curseforge" => {
            let v = curseforge_get(&format!("/v1/mods/{}", url_encode(id.split(':').next().unwrap_or(id))), cf_key).await?;
            add_cf_support(&mut set, &v["data"]);
        }
        _ => return Err("Only Modrinth and CurseForge mods can be checked.".into()),
    }
    Ok(set)
}

fn add_cf_support(set: &mut std::collections::BTreeSet<(String, String)>, m: &Value) {
    for f in m["latestFilesIndexes"].as_array().into_iter().flatten() {
        let loader = match f["modLoader"].as_u64() { Some(4) => "fabric", Some(5) => "quilt", Some(6) => "neoforge", _ => "forge" };
        add_support(set, &s(&f["gameVersion"]), loader);
    }
}

/// The newest file in a mod's own index for this target: (file id, file name).
fn cf_mc_index(m: &Value, target: &crate::minecraft::Target) -> Option<(u64, String)> {
    let want = cf_loader_type(&target.loader).map(u64::from);
    m["latestFilesIndexes"].as_array()?.iter()
        .filter(|f| f["gameVersion"].as_str() == Some(target.version.as_str()))
        .find(|f| match f["modLoader"].as_u64() {
            Some(l) if l > 0 => Some(l) == want,
            _ => target.loader == "forge",
        })
        .map(|f| (f["fileId"].as_u64().unwrap_or_default(), s(&f["filename"])))
}

fn curseforge_mc_result(m: &Value, target: &crate::minecraft::Target) -> SearchResult {
    let allowed = m["allowModDistribution"].as_bool() != Some(false);
    let kind = crate::minecraft::cf_kind(m["classId"].as_u64().unwrap_or(6));
    // Packs and shaders don't name a loader, so any file for the version will do.
    let file = if kind == "mod" { cf_mc_index(m, target) } else {
        m["latestFilesIndexes"].as_array().and_then(|a| a.iter().find(|f| f["gameVersion"].as_str() == Some(target.version.as_str())))
            .map(|f| (f["fileId"].as_u64().unwrap_or_default(), s(&f["filename"])))
    };
    let install_note = if !allowed {
        Some("The author only allows downloads from CurseForge itself.".into())
    } else if file.is_none() {
        Some(format!("It has no version for Minecraft {} yet.", target.label()))
    } else {
        None
    };
    SearchResult {
        source: "curseforge".into(),
        // Just the mod: the file is picked for the Minecraft version when installing.
        id: m["id"].as_u64().unwrap_or_default().to_string(),
        name: s(&m["name"]),
        author: m["authors"].get(0).map(|a| s(&a["name"])).unwrap_or_default(),
        summary: s(&m["summary"]),
        downloads: m["downloadCount"].as_f64().unwrap_or_default() as u64,
        image: m["logo"]["thumbnailUrl"].as_str().map(str::to_string),
        page_url: s(&m["links"]["websiteUrl"]),
        version: file.as_ref().map(|f| f.1.clone()).unwrap_or_default(),
        can_install: allowed && file.is_some(),
        install_note,
        side: (kind != "mod").then(|| "client".to_string()),
        kind: Some(kind.to_string()),
        likes: m["thumbsUpCount"].as_u64().filter(|n| *n > 0),
        updated: date_of(&m["dateModified"]),
        tags: names_of(&m["categories"], Some("name")),
        preview: None,
    }
}

async fn curseforge_mc_search(query: &str, target: &crate::minecraft::Target, kind: &str, key: &str) -> Result<Vec<SearchResult>, String> {
    // Forge files from before loaders were tagged would be left out by a loader filter. Packs have no loader.
    let loader = match cf_loader_type(&target.loader) { Some(l) if target.loader != "forge" && kind == "mod" => format!("&modLoaderType={l}"), _ => String::new() };
    let class = crate::minecraft::cf_class(kind);
    let v = curseforge_get(
        &format!(
            "/v1/mods/search?gameId={CF_MINECRAFT}&classId={class}&gameVersion={}{loader}&searchFilter={}&sortField=2&sortOrder=desc&pageSize=25",
            url_encode(&target.version), url_encode(query)
        ),
        key,
    ).await?;
    Ok(v["data"].as_array().cloned().unwrap_or_default().iter().map(|m| curseforge_mc_result(m, target)).collect())
}

/// The newest CurseForge file of a Minecraft mod for this version and loader. Its `url` is
/// empty when the author only allows downloads from CurseForge itself.
pub async fn curseforge_mc_file(mod_id: &str, target: &crate::minecraft::Target, key: &str) -> Result<Option<ModrinthFile>, String> {
    if !mod_id.chars().all(|c| c.is_ascii_digit()) || mod_id.is_empty() {
        return Err("Unknown CurseForge mod.".into());
    }
    let v = curseforge_get(&format!("/v1/mods/{mod_id}/files?gameVersion={}&pageSize=50", url_encode(&target.version)), key).await?;
    let all: Vec<Value> = v["data"].as_array().cloned().unwrap_or_default().into_iter().filter(|f| f["isAvailable"].as_bool() != Some(false)).collect();
    let versions = |f: &Value| -> Vec<String> { f["gameVersions"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default() };
    let mut files: Vec<Value> = all.iter().filter(|f| cf_file_fits(&versions(f), target)).cloned().collect();
    let mut kind = "mod";
    if files.is_empty() && !all.is_empty() {
        // None for this loader: a resource pack or shader names no loader, so any file for the version fits.
        let m = curseforge_get(&format!("/v1/mods/{mod_id}"), key).await?;
        kind = crate::minecraft::cf_kind(m["data"]["classId"].as_u64().unwrap_or(6));
        if kind != "mod" { files = all.clone(); }
    }
    // Newest first; a full release (type 1) wins over betas and alphas.
    files.sort_by_key(|f| std::cmp::Reverse((f["releaseType"].as_u64() == Some(1), f["id"].as_u64().unwrap_or_default())));
    let Some(f) = files.first() else { return Ok(None) };
    let requires = f["dependencies"].as_array().cloned().unwrap_or_default().iter()
        .filter(|d| d["relationType"].as_u64() == Some(3))
        .filter_map(|d| d["modId"].as_u64().map(|i| i.to_string()))
        .collect();
    let version = s(&f["displayName"]).trim_end_matches(".jar").trim_end_matches(".zip").to_string();
    Ok(Some(ModrinthFile {
        url: f["downloadUrl"].as_str().unwrap_or_default().to_string(),
        filename: s(&f["fileName"]),
        version: if version.is_empty() { s(&f["fileName"]) } else { version },
        requires,
        kind: kind.to_string(),
    }))
}

/// Name a CurseForge mod by its number, for messages about the mods another one needs.
pub async fn curseforge_mod_name(mod_id: &str, key: &str) -> Option<String> {
    let v = curseforge_get(&format!("/v1/mods/{mod_id}"), key).await.ok()?;
    v["data"]["name"].as_str().map(str::to_string)
}

async fn curseforge_download_url(id: &str, key: &str) -> Result<String, String> {
    let (mod_id, file_id) = id.split_once(':').ok_or("Unknown CurseForge file.")?;
    let v = curseforge_get(&format!("/v1/mods/{mod_id}/files/{file_id}/download-url"), key).await?;
    v["data"].as_str().map(str::to_string).ok_or_else(|| "The author only allows downloads from CurseForge itself.".into())
}

// Thunderstore: one public list per community, kept for ten minutes.

static THUNDERSTORE_CACHE: Mutex<Option<HashMap<String, (Instant, Vec<Value>)>>> = Mutex::new(None);

pub(crate) async fn thunderstore_packages(community: &str) -> Result<Vec<Value>, String> {
    if let Some((at, list)) = THUNDERSTORE_CACHE.lock().unwrap().as_ref().and_then(|c| c.get(community)) {
        if at.elapsed() < Duration::from_secs(600) {
            return Ok(list.clone());
        }
    }
    let list: Vec<Value> = client()
        .get(format!("https://thunderstore.io/c/{community}/api/v1/package/"))
        .send()
        .await
        .map_err(err)?
        .json()
        .await
        .map_err(err)?;
    THUNDERSTORE_CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(community.into(), (Instant::now(), list.clone()));
    Ok(list)
}

async fn thunderstore_search(community: &str, query: &str) -> Result<Vec<SearchResult>, String> {
    let needle = query.to_lowercase();
    let mut hits: Vec<(u64, SearchResult)> = thunderstore_packages(community)
        .await?
        .iter()
        .filter(|p| p["is_deprecated"].as_bool() != Some(true) && !is_modpack(p))
        .filter_map(|p| {
            let latest = p["versions"].get(0)?;
            let name = s(&p["name"]);
            let summary = s(&latest["description"]);
            let matches = needle.is_empty()
                || name.to_lowercase().replace('_', " ").contains(&needle)
                || name.to_lowercase().contains(&needle)
                || summary.to_lowercase().contains(&needle);
            if !matches {
                return None;
            }
            let r = thunderstore_result(p)?;
            Some((r.downloads, r))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(hits.into_iter().take(25).map(|(_, r)| r).collect())
}

fn thunderstore_result(p: &Value) -> Option<SearchResult> {
    let latest = p["versions"].get(0)?;
    let downloads: u64 = p["versions"].as_array()?.iter().filter_map(|v| v["downloads"].as_u64()).sum();
    Some(SearchResult {
        source: "thunderstore".into(),
        id: s(&p["full_name"]),
        name: s(&p["name"]).replace('_', " "),
        author: s(&p["owner"]),
        summary: s(&latest["description"]),
        downloads,
        image: latest["icon"].as_str().map(str::to_string),
        page_url: s(&p["package_url"]),
        version: s(&latest["version_number"]),
        can_install: true,
        install_note: None,
        side: None,
        kind: None,
        likes: p["rating_score"].as_u64(),
        updated: date_of(&p["date_updated"]),
        tags: names_of(&p["categories"], None),
        preview: None,
    })
}

/// `full_name` is "Owner-Name" (latest version) or "Owner-Name-1.2.3" for an exact version.
async fn thunderstore_download_url(community: &str, full_name: &str) -> Result<String, String> {
    if let Some((owner, name, version)) = split_thunderstore(full_name) {
        return Ok(format!("https://thunderstore.io/package/download/{owner}/{name}/{version}/"));
    }
    let list = thunderstore_packages(community).await?;
    let package = list.iter().find(|p| p["full_name"].as_str() == Some(full_name)).ok_or("That package wasn't found.")?;
    package["versions"][0]["download_url"].as_str().map(str::to_string).ok_or_else(|| "No download for that package.".into())
}

// Collections: Nexus collections and Thunderstore modpacks.

fn is_modpack(p: &Value) -> bool {
    p["categories"].as_array().is_some_and(|c| c.iter().any(|x| x.as_str() == Some("Modpacks")))
}

/// Split "Owner-Name-1.2.3" into its parts. Thunderstore owners and names use `_`, never `-`.
pub(crate) fn split_thunderstore(id: &str) -> Option<(&str, &str, &str)> {
    let mut parts = id.splitn(3, '-');
    let (owner, name, version) = (parts.next()?, parts.next()?, parts.next()?);
    version.split('.').all(|n| n.parse::<u32>().is_ok()).then_some((owner, name, version))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionInfo {
    pub source: String,
    pub id: String,
    pub name: String,
    pub author: String,
    pub summary: String,
    pub image: Option<String>,
    pub mod_count: u64,
    pub downloads: u64,
    pub page_url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionMod {
    /// What `download_url` needs for this exact version.
    pub id: String,
    pub name: String,
    pub version: String,
    pub page_url: String,
    pub optional: bool,
}

async fn nexus_collections(domain: &str) -> Result<Vec<CollectionInfo>, String> {
    let gql = "query($domain: String!) { collectionsV2(filter: { gameDomain: [{ value: $domain }] }, sort: [{ endorsements: { direction: DESC } }], count: 24) { nodes { name slug summary totalDownloads tileImage { thumbnailUrl(size: small) } latestPublishedRevision { modCount } user { name } } } }";
    let v = nexus_graphql(gql, json!({ "domain": domain })).await?;
    let nodes = v["data"]["collectionsV2"]["nodes"].as_array().cloned().unwrap_or_default();
    Ok(nodes
        .iter()
        .map(|c| {
            let slug = s(&c["slug"]);
            CollectionInfo {
                source: "nexus".into(),
                page_url: format!("https://www.nexusmods.com/games/{domain}/collections/{slug}"),
                id: slug,
                name: s(&c["name"]),
                author: s(&c["user"]["name"]),
                summary: s(&c["summary"]),
                image: c["tileImage"]["thumbnailUrl"].as_str().map(str::to_string),
                mod_count: c["latestPublishedRevision"]["modCount"].as_u64().unwrap_or_default(),
                downloads: c["totalDownloads"].as_u64().unwrap_or_default(),
            }
        })
        .collect())
}

/// A collection's mods. `id` is its slug, or "slug/revision" for one exact revision.
async fn nexus_collection_mods(domain: &str, id: &str) -> Result<Vec<CollectionMod>, String> {
    let (slug, revision) = match id.split_once('/') {
        Some((s, r)) => (s, r.parse::<u64>().ok()),
        None => (id, None),
    };
    let v = match revision {
        Some(rev) => {
            let gql = "query($slug: String!, $domain: String!, $rev: Int) { collectionRevision(slug: $slug, domainName: $domain, revision: $rev, viewAdultContent: false) { modFiles { optional fileId file { version mod { modId name } } } } }";
            nexus_graphql(gql, json!({ "slug": slug, "domain": domain, "rev": rev })).await?
        }
        None => {
            let gql = "query($slug: String!, $domain: String!) { collectionRevision(slug: $slug, domainName: $domain, viewAdultContent: false) { modFiles { optional fileId file { version mod { modId name } } } } }";
            nexus_graphql(gql, json!({ "slug": slug, "domain": domain })).await?
        }
    };
    let files = v["data"]["collectionRevision"]["modFiles"].as_array().cloned().unwrap_or_default();
    Ok(files
        .iter()
        .filter(|f| f["file"]["mod"]["modId"].as_u64().is_some())
        .map(|f| {
            let mod_id = f["file"]["mod"]["modId"].as_u64().unwrap_or_default();
            CollectionMod {
                id: format!("{mod_id}:{}", f["fileId"].as_u64().unwrap_or_default()),
                name: s(&f["file"]["mod"]["name"]),
                version: s(&f["file"]["version"]),
                page_url: format!("https://www.nexusmods.com/{domain}/mods/{mod_id}"),
                optional: f["optional"].as_bool().unwrap_or(false),
            }
        })
        .collect())
}

async fn thunderstore_collections(community: &str) -> Result<Vec<CollectionInfo>, String> {
    let mut packs: Vec<CollectionInfo> = thunderstore_packages(community)
        .await?
        .iter()
        .filter(|p| is_modpack(p) && p["is_deprecated"].as_bool() != Some(true))
        .filter_map(|p| {
            let latest = p["versions"].get(0)?;
            Some(CollectionInfo {
                source: "thunderstore".into(),
                id: s(&p["full_name"]),
                name: s(&p["name"]).replace('_', " "),
                author: s(&p["owner"]),
                summary: s(&latest["description"]),
                image: latest["icon"].as_str().map(str::to_string),
                mod_count: latest["dependencies"].as_array().map_or(0, |d| d.len() as u64),
                downloads: p["versions"].as_array()?.iter().filter_map(|v| v["downloads"].as_u64()).sum(),
                page_url: s(&p["package_url"]),
            })
        })
        .collect();
    packs.sort_by(|a, b| b.downloads.cmp(&a.downloads));
    packs.truncate(24);
    Ok(packs)
}

async fn thunderstore_collection_mods(community: &str, full_name: &str) -> Result<Vec<CollectionMod>, String> {
    let list = thunderstore_packages(community).await?;
    let pack = list.iter().find(|p| p["full_name"].as_str() == Some(full_name)).ok_or("That modpack wasn't found.")?;
    let deps = pack["versions"][0]["dependencies"].as_array().cloned().unwrap_or_default();
    Ok(deps
        .iter()
        .filter_map(|d| d.as_str())
        .filter_map(|d| split_thunderstore(d).map(|parts| (d, parts)))
        // The loader itself (BepInExPack) isn't a mod; the app shows it at the top right instead.
        .filter(|(_, (_, name, _))| !name.starts_with("BepInExPack"))
        .map(|(d, (owner, name, version))| CollectionMod {
            id: d.to_string(),
            name: name.replace('_', " "),
            version: version.to_string(),
            page_url: format!("https://thunderstore.io/c/{community}/p/{owner}/{name}/"),
            optional: false,
        })
        .collect())
}

pub async fn collections(source: Source) -> Result<Vec<CollectionInfo>, String> {
    match source {
        Source::Nexus(domain) => nexus_collections(domain).await,
        Source::Thunderstore(community) => thunderstore_collections(community).await,
        Source::CurseForge { .. } | Source::Modrinth | Source::BeatSaver => Ok(Vec::new()),
    }
}

pub async fn collection_mods(source: Source, id: &str) -> Result<Vec<CollectionMod>, String> {
    match source {
        Source::Nexus(domain) => nexus_collection_mods(domain, id).await,
        Source::Thunderstore(community) => thunderstore_collection_mods(community, id).await,
        Source::CurseForge { .. } | Source::Modrinth | Source::BeatSaver => Ok(Vec::new()),
    }
}

// Modrinth

const MODRINTH: &str = "https://api.modrinth.com/v2";

pub(crate) async fn modrinth_get(path: &str) -> Result<Value, String> {
    let resp = modrinth_client().get(format!("{MODRINTH}{path}")).send().await.map_err(err)?;
    match resp.status().as_u16() {
        200 => resp.json().await.map_err(err),
        404 => Err("Modrinth doesn't have that mod.".into()),
        429 => Err("Modrinth is limiting requests right now. Try again in a minute.".into()),
        code => Err(format!("Modrinth answered {code}.")),
    }
}

/// A Modrinth modpack's name, the Modrinth projects in its newest version, and its Minecraft
/// version and loader. Files hosted elsewhere and the pack's own settings files are left out.
pub async fn modrinth_modpack(slug: &str) -> Result<(String, Vec<String>, crate::minecraft::Target), String> {
    let project = modrinth_get(&format!("/project/{slug}")).await?;
    if project["project_type"].as_str() != Some("modpack") {
        return Err("That Modrinth page isn't a modpack.".into());
    }
    let versions = modrinth_get(&format!("/project/{slug}/version")).await?;
    let version = versions.get(0).ok_or("That modpack has no versions to download.")?;
    let file = version["files"].as_array().and_then(|f| f.iter().find(|f| f["primary"].as_bool() == Some(true)).or(f.first())).ok_or("That modpack has no file.")?;
    let url = file["url"].as_str().filter(|u| u.starts_with("https://cdn.modrinth.com/")).ok_or("That modpack's file isn't on Modrinth.")?;
    let bytes = modrinth_client().get(url).send().await.map_err(err)?.bytes().await.map_err(err)?;
    let index: Value = {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_ref())).map_err(|_| "That modpack's file couldn't be opened.".to_string())?;
        let mut entry = zip.by_name("modrinth.index.json").map_err(|_| "That modpack's file has no mod list.".to_string())?;
        let mut text = String::new();
        std::io::Read::read_to_string(&mut entry, &mut text).map_err(err)?;
        serde_json::from_str(&text).map_err(err)?
    };
    Ok((s(&project["title"]), modpack_projects(&index), modpack_target(&index).ok_or("That modpack doesn't say which Minecraft version it's for.")?))
}

/// Modrinth project ids from a modpack's file list (cdn.modrinth.com/data/<project>/versions/…).
fn modpack_projects(index: &Value) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for f in index["files"].as_array().into_iter().flatten() {
        if f["env"]["client"].as_str() == Some("unsupported") || !s(&f["path"]).starts_with("mods/") {
            continue;
        }
        let id = f["downloads"].as_array().into_iter().flatten().filter_map(|d| d.as_str()).find_map(|d| {
            let rest = d.strip_prefix("https://cdn.modrinth.com/data/")?;
            let id = rest.split('/').next()?;
            (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| id.to_string())
        });
        if let Some(id) = id.filter(|id| !ids.contains(id)) {
            ids.push(id);
        }
    }
    ids
}

fn modpack_target(index: &Value) -> Option<crate::minecraft::Target> {
    let deps = &index["dependencies"];
    let version = deps["minecraft"].as_str()?;
    let loader = [("fabric-loader", "fabric"), ("quilt-loader", "quilt"), ("neoforge", "neoforge"), ("forge", "forge")]
        .into_iter()
        .find(|(k, _)| deps[*k].is_string())
        .map(|(_, l)| l)?;
    crate::minecraft::Target::new(version, loader)
}

fn need_target(keys: &KeyInfo) -> Result<&crate::minecraft::Target, String> {
    keys.minecraft.as_ref().ok_or_else(|| "Choose a Minecraft version first, at the top of the Minecraft page.".to_string())
}

fn modrinth_hit(h: &Value) -> SearchResult {
    let kind = modrinth_kind(h["project_type"].as_str().unwrap_or("mod"));
    SearchResult {
        source: "modrinth".into(),
        id: s(&h["project_id"]),
        name: s(&h["title"]),
        author: s(&h["author"]),
        summary: s(&h["description"]),
        downloads: h["downloads"].as_u64().unwrap_or(0),
        image: h["icon_url"].as_str().filter(|u| !u.is_empty()).map(str::to_string),
        page_url: format!("https://modrinth.com/{}/{}", h["project_type"].as_str().unwrap_or("mod"), s(&h["slug"])),
        version: String::new(),
        can_install: true,
        install_note: None,
        side: Some(modrinth_side(h)).filter(|x| !x.is_empty()),
        kind: Some(kind.to_string()),
        likes: h["follows"].as_u64(),
        updated: date_of(&h["date_modified"]),
        tags: names_of(&h["display_categories"], None),
        preview: None,
    }
}

/// Modrinth's project type as Modnip's kind ("shader" is the same; "resourcepack" too).
fn modrinth_kind(project_type: &str) -> &str {
    match project_type { "resourcepack" | "shader" | "datapack" | "modpack" => project_type, _ => "mod" }
}

/// Mods for the chosen Minecraft version and loader: a search, or the most downloaded.
async fn modrinth_search(query: &str, target: &crate::minecraft::Target, kind: &str) -> Result<Vec<SearchResult>, String> {
    // Mods are filtered by loader; resource packs and shaders work with any.
    let facets = if kind == "mod" {
        json!([["project_type:mod"], [format!("versions:{}", target.version)], [format!("categories:{}", target.loader)]])
    } else {
        json!([[format!("project_type:{kind}")], [format!("versions:{}", target.version)]])
    }.to_string();
    let index = if query.trim().is_empty() { "downloads" } else { "relevance" };
    let v = modrinth_get(&format!("/search?limit=30&index={index}&query={}&facets={}", url_encode(query.trim()), url_encode(&facets))).await?;
    // Projects can be several things; show them as what was searched for (a data pack that's also a mod).
    Ok(v["hits"].as_array().cloned().unwrap_or_default().iter().map(modrinth_hit)
        .map(|mut r| { if kind != "mod" { r.kind = Some(kind.to_string()); r.side = Some(if kind == "datapack" { "server" } else { "client" }.to_string()); } r })
        .collect())
}

/// Modrinth projects by id or slug, as search results.
pub(crate) async fn modrinth_projects(refs: &[String]) -> Result<Vec<Value>, String> {
    if refs.is_empty() {
        return Ok(Vec::new());
    }
    let ids = json!(refs).to_string();
    let v = modrinth_get(&format!("/projects?ids={}", url_encode(&ids))).await?;
    Ok(v.as_array().cloned().unwrap_or_default())
}

fn modrinth_project_result(p: &Value) -> SearchResult {
    let slug = s(&p["slug"]);
    let kind = p["project_type"].as_str().unwrap_or("mod");
    SearchResult {
        source: "modrinth".into(),
        id: s(&p["id"]),
        name: s(&p["title"]),
        author: String::new(),
        summary: s(&p["description"]),
        downloads: p["downloads"].as_u64().unwrap_or(0),
        image: p["icon_url"].as_str().filter(|u| !u.is_empty()).map(str::to_string),
        page_url: format!("https://modrinth.com/{kind}/{slug}"),
        version: String::new(),
        can_install: matches!(kind, "mod" | "resourcepack" | "shader" | "datapack"),
        install_note: (!matches!(kind, "mod" | "resourcepack" | "shader" | "datapack")).then(|| "Modnip installs mods, resource packs, shaders and data packs. This is another kind of Modrinth project, so get it from its page.".into()),
        side: Some(modrinth_side(p)).filter(|x| !x.is_empty()),
        kind: Some(modrinth_kind(kind).to_string()),
        likes: p["followers"].as_u64(),
        updated: date_of(&p["updated"]),
        tags: { let mut t = names_of(&p["categories"], None); t.extend(names_of(&p["loaders"], None)); t.dedup(); t },
        preview: None,
    }
}

/// The newest file of a Modrinth mod for one Minecraft version and loader.
#[derive(Debug, Clone)]
pub struct ModrinthFile {
    pub url: String,
    pub filename: String,
    pub version: String,
    /// Mods it needs, by Modrinth project id.
    pub requires: Vec<String>,
    /// "mod", "resourcepack" or "shader".
    pub kind: String,
}

/// The file of one kind: a project can be both a mod and a data pack (or resource pack).
pub async fn modrinth_file_as(project: &str, target: &crate::minecraft::Target, kind: &str) -> Result<Option<ModrinthFile>, String> {
    let loaders: &[&str] = match kind {
        "resourcepack" => &["minecraft"],
        "shader" => &["iris", "optifine", "canvas", "vanilla"],
        "datapack" => &["datapack"],
        _ => return modrinth_file(project, target).await,
    };
    if let Some(f) = modrinth_file_with(project, loaders, Some(&target.version), kind).await? {
        return Ok(Some(f));
    }
    // Packs made for another version usually still load; data packs are stricter, so only resource packs and shaders.
    if kind == "datapack" { return Ok(None); }
    modrinth_file_with(project, loaders, None, kind).await
}

pub async fn modrinth_file(project: &str, target: &crate::minecraft::Target) -> Result<Option<ModrinthFile>, String> {
    if let Some(f) = modrinth_file_with(project, &[target.loader.as_str()], Some(&target.version), "mod").await? {
        return Ok(Some(f));
    }
    // No mod file for this loader: it may be a resource pack or shader, which have "loaders" of their own.
    let p = modrinth_get(&format!("/project/{}", url_encode(project))).await?;
    let (kind, loaders): (&str, &[&str]) = match p["project_type"].as_str() {
        Some("resourcepack") => ("resourcepack", &["minecraft"]),
        Some("shader") => ("shader", &["iris", "optifine", "canvas", "vanilla"]),
        Some("datapack") => ("datapack", &["datapack"]),
        _ => return Ok(None),
    };
    if let Some(f) = modrinth_file_with(project, loaders, Some(&target.version), kind).await? {
        return Ok(Some(f));
    }
    // Packs made for another version usually still load (Minecraft just marks them as older).
    modrinth_file_with(project, loaders, None, kind).await
}

async fn modrinth_file_with(project: &str, loaders: &[&str], version: Option<&str>, kind: &str) -> Result<Option<ModrinthFile>, String> {
    let loaders = json!(loaders).to_string();
    let versions = version.map(|v| format!("&game_versions={}", url_encode(&json!([v]).to_string()))).unwrap_or_default();
    let v = modrinth_get(&format!("/project/{}/version?loaders={}{versions}", url_encode(project), url_encode(&loaders))).await?;
    let list = v.as_array().cloned().unwrap_or_default();
    // Newest first; prefer a full release over a beta when there is one.
    let pick = list.iter().find(|x| x["version_type"].as_str() == Some("release")).or(list.first());
    let Some(x) = pick else { return Ok(None) };
    let files = x["files"].as_array().cloned().unwrap_or_default();
    let Some(f) = files.iter().find(|f| f["primary"].as_bool() == Some(true)).or(files.first()) else { return Ok(None) };
    let requires = x["dependencies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|d| d["dependency_type"].as_str() == Some("required"))
        .filter_map(|d| d["project_id"].as_str().map(str::to_string))
        .collect();
    Ok(Some(ModrinthFile { url: s(&f["url"]), filename: s(&f["filename"]), version: s(&x["version_number"]), requires, kind: kind.to_string() }))
}

/// One exact Modrinth file, by its version's id. `name` picks among several files.
pub async fn modrinth_exact(project: &str, version: &str, name: &str) -> Result<ModrinthFile, String> {
    let x = modrinth_get(&format!("/version/{}", url_encode(version))).await?;
    if x["project_id"].as_str() != Some(project) {
        return Err("That version belongs to another mod.".into());
    }
    let files = x["files"].as_array().cloned().unwrap_or_default();
    let f = files.iter().find(|f| f["filename"].as_str() == Some(name))
        .or_else(|| files.iter().find(|f| f["primary"].as_bool() == Some(true)))
        .or(files.first())
        .ok_or("Modrinth has no file for that version.")?;
    let loaders = names_of(&x["loaders"], None);
    let has = |l: &[&str]| loaders.iter().any(|x| l.contains(&x.as_str()));
    let kind = if has(&["fabric", "quilt", "forge", "neoforge"]) { "mod" }
        else if has(&["datapack"]) { "datapack" }
        else if has(&["minecraft"]) { "resourcepack" }
        else if has(&["iris", "optifine", "canvas", "vanilla"]) { "shader" }
        else { "mod" };
    Ok(ModrinthFile { url: s(&f["url"]), filename: s(&f["filename"]), version: s(&x["version_number"]), requires: Vec::new(), kind: kind.into() })
}

/// The Modrinth version each file belongs to, by the file's SHA-512: (project, version id, version number).
pub async fn modrinth_by_hash(hashes: &[String]) -> Result<HashMap<String, (String, String, String)>, String> {
    if hashes.is_empty() { return Ok(HashMap::new()); }
    let resp = modrinth_client().post(format!("{MODRINTH}/version_files")).json(&json!({ "hashes": hashes, "algorithm": "sha512" })).send().await.map_err(err)?;
    let v: Value = resp.error_for_status().map_err(err)?.json().await.map_err(err)?;
    Ok(v.as_object().into_iter().flatten().map(|(h, x)| (h.clone(), (s(&x["project_id"]), s(&x["id"]), s(&x["version_number"])))).collect())
}

/// One exact Minecraft file from CurseForge. Its `url` is empty when the author only allows
/// downloads from CurseForge itself.
pub async fn curseforge_exact(mod_id: &str, file_id: &str, key: &str) -> Result<ModrinthFile, String> {
    let f = curseforge_get(&format!("/v1/mods/{mod_id}/files/{file_id}"), key).await?["data"].clone();
    let m = curseforge_get(&format!("/v1/mods/{mod_id}"), key).await?["data"].clone();
    if m["gameId"].as_u64() != Some(CF_MINECRAFT as u64) { return Err("That file isn't for Minecraft.".into()); }
    let version = s(&f["displayName"]).trim_end_matches(".jar").trim_end_matches(".zip").to_string();
    Ok(ModrinthFile {
        url: s(&f["downloadUrl"]),
        filename: s(&f["fileName"]),
        version: if version.is_empty() { s(&f["fileName"]) } else { version },
        requires: Vec::new(),
        kind: crate::minecraft::cf_kind(m["classId"].as_u64().unwrap_or(6)).into(),
    })
}

/// The id of a Minecraft mod's file on CurseForge, by the file's name.
pub async fn curseforge_file_named(mod_id: &str, target: &crate::minecraft::Target, name: &str, key: &str) -> Result<Option<String>, String> {
    let v = curseforge_get(&format!("/v1/mods/{mod_id}/files?gameVersion={}&pageSize=50", url_encode(&target.version)), key).await?;
    Ok(v["data"].as_array().into_iter().flatten().find(|f| f["fileName"].as_str() == Some(name)).and_then(|f| f["id"].as_u64()).map(|i| i.to_string()))
}

/// A mod's file on Nexus: which one was installed, worked out from its version and folder name.
#[derive(Debug, Clone, PartialEq)]
pub struct NexusFile {
    pub id: String,
    pub version: String,
    pub file_name: String,
}

pub async fn nexus_file(domain: &str, mod_id: &str, version: &str, folder: &str, key: &str) -> Result<Option<NexusFile>, String> {
    let v: Value = nexus_request(client().get(format!("https://api.nexusmods.com/v1/games/{domain}/mods/{mod_id}/files.json")), Some(key))
        .send().await.map_err(err)?
        .error_for_status().map_err(err)?
        .json().await.map_err(err)?;
    Ok(pick_nexus_file(&v["files"], version, folder))
}

/// The file whose name the folder still has, or else the one with that version, when only one
/// main file (or only one file at all) has it.
fn pick_nexus_file(files: &Value, version: &str, folder: &str) -> Option<NexusFile> {
    let list: Vec<&Value> = files.as_array().into_iter().flatten().collect();
    let stem = |f: &Value| s(&f["file_name"]).rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or_default();
    let plain = |v: &str| v.trim().trim_start_matches(['v', 'V']).to_string();
    let named = list.iter().find(|f| !folder.is_empty() && stem(f).eq_ignore_ascii_case(folder)).copied();
    let picked = named.or_else(|| {
        let same: Vec<&Value> = list.iter().copied().filter(|f| !version.is_empty() && plain(&s(&f["version"])) == plain(version)).collect();
        // Category 1 is Main files; 4 is Old versions, which were main files once.
        let main: Vec<&Value> = same.iter().copied().filter(|f| matches!(f["category_id"].as_u64(), Some(1 | 4))).collect();
        match (main.as_slice(), same.as_slice()) { ([one], _) | (_, [one]) => Some(*one), _ => None }
    })?;
    Some(NexusFile { id: picked["file_id"].as_u64()?.to_string(), version: s(&picked["version"]), file_name: s(&picked["file_name"]) })
}

// Shared

pub(crate) fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Default)]
pub struct KeyInfo {
    pub nexus: Option<String>,
    pub nexus_premium: bool,
    /// Your own CurseForge key, or empty to ask through modnip.app.
    pub curseforge: String,
    /// Minecraft's chosen version and loader, which Modrinth searches and downloads follow.
    pub minecraft: Option<crate::minecraft::Target>,
    /// Minecraft: what to search for: "mod" (also when empty), "resourcepack" or "shader".
    pub mc_kind: String,
}

fn mc_kind(keys: &KeyInfo) -> &str {
    match keys.mc_kind.as_str() { "resourcepack" | "shader" | "datapack" => keys.mc_kind.as_str(), _ => "mod" }
}

pub async fn search(source: Source, query: &str, keys: &KeyInfo) -> Result<Vec<SearchResult>, String> {
    match source {
        Source::Nexus(domain) => nexus_search(domain, query, keys.nexus.is_some() && keys.nexus_premium).await,
        Source::CurseForge { game_id, version_type } => {
            let key = &keys.curseforge;
            if game_id == CF_MINECRAFT {
                return curseforge_mc_search(query, need_target(keys)?, mc_kind(keys), key).await;
            }
            let version_type = curseforge_flavor(game_id, version_type, key).await?;
            curseforge_search(game_id, version_type, query, key).await
        }
        Source::Thunderstore(community) => thunderstore_search(community, query).await,
        Source::Modrinth => modrinth_search(query, need_target(keys)?, mc_kind(keys)).await,
        Source::BeatSaver => crate::beatsaver::search(query, &[]).await,
    }
}

/// Look up exact mods on one site: Nexus mod numbers, CurseForge slugs, or Thunderstore
/// "Owner-Name" packages. Returns them keyed by what was asked for; ones not found are left out.
pub async fn lookup(source: Source, refs: &[String], keys: &KeyInfo) -> Result<HashMap<String, SearchResult>, String> {
    let mut found = HashMap::new();
    match source {
        Source::BeatSaver => return crate::beatsaver::lookup(refs).await,
        Source::Nexus(domain) => {
            for r in nexus_by_ids(domain, refs, keys.nexus.is_some() && keys.nexus_premium).await? {
                found.insert(r.id.clone(), r);
            }
        }
        Source::CurseForge { game_id, version_type } => {
            let key = &keys.curseforge;
            if game_id == CF_MINECRAFT {
                let target = need_target(keys)?;
                for r in refs {
                    let v = if r.chars().all(|c| c.is_ascii_digit()) {
                        Some(curseforge_get(&format!("/v1/mods/{r}"), key).await?["data"].clone())
                    } else {
                        let v = curseforge_get(&format!("/v1/mods/search?gameId={CF_MINECRAFT}&classId=6&slug={}&pageSize=10", url_encode(r)), key).await?;
                        v["data"].as_array().and_then(|a| a.iter().find(|m| m["slug"].as_str() == Some(r.as_str())).cloned())
                    };
                    if let Some(m) = v.filter(|m| m["gameId"].as_u64() == Some(CF_MINECRAFT as u64)) {
                        found.insert(r.clone(), curseforge_mc_result(&m, target));
                    }
                }
                return Ok(found);
            }
            let version_type = curseforge_flavor(game_id, version_type, key).await?;
            for slug in refs {
                let r = if slug.chars().all(|c| c.is_ascii_digit()) {
                    // Shared loadouts carry CurseForge's mod number.
                    let v = curseforge_get(&format!("/v1/mods/{slug}"), key).await?;
                    (v["data"]["gameId"].as_u64() == Some(game_id as u64)).then(|| curseforge_result(&v["data"], version_type))
                } else {
                    curseforge_by_slug(game_id, version_type, slug, key).await?
                };
                if let Some(r) = r {
                    found.insert(slug.clone(), r);
                }
            }
        }
        Source::Thunderstore(community) => {
            let list = thunderstore_packages(community).await?;
            for r in refs {
                if let Some(p) = list.iter().find(|p| p["full_name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(r))) {
                    if let Some(res) = thunderstore_result(p) { found.insert(r.clone(), res); }
                }
            }
        }
        Source::Modrinth => {
            // Modrinth takes ids and slugs alike.
            for p in modrinth_projects(refs).await? {
                let (id, slug) = (s(&p["id"]), s(&p["slug"]));
                if let Some(r) = refs.iter().find(|r| r.eq_ignore_ascii_case(&id) || r.eq_ignore_ascii_case(&slug)) {
                    let mut res = modrinth_project_result(&p);
                    if let Some(target) = keys.minecraft.as_ref() {
                        let versions: Vec<&str> = p["game_versions"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                        let loaders: Vec<&str> = p["loaders"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
                        if res.can_install && (!versions.contains(&target.version.as_str()) || !loaders.contains(&target.loader.as_str())) {
                            res.can_install = false;
                            res.install_note = Some(format!("It has no version for Minecraft {} yet.", target.label()));
                        }
                    }
                    found.insert(r.clone(), res);
                }
            }
        }
    }
    Ok(found)
}

pub async fn download_url(source: Source, id: &str, keys: &KeyInfo) -> Result<String, String> {
    match source {
        Source::Nexus(domain) => {
            let key = keys.nexus.as_deref().ok_or("Add a Nexus Mods API key in Settings.")?;
            nexus_download_url(domain, id, key).await
        }
        Source::CurseForge { .. } => {
            let key = &keys.curseforge;
            if !id.contains(':') {
                // A Minecraft mod: its file for the chosen version.
                let target = need_target(keys)?;
                return match curseforge_mc_file(id, target, key).await? {
                    Some(f) if !f.url.is_empty() => Ok(f.url),
                    Some(_) => Err("The author only allows downloads from CurseForge itself.".into()),
                    None => Err(format!("It has no version for Minecraft {} yet.", target.label())),
                };
            }
            curseforge_download_url(id, key).await
        }
        Source::Thunderstore(community) => thunderstore_download_url(community, id).await,
        Source::BeatSaver => crate::beatsaver::song(id).await.map(|s| s.url),
        Source::Modrinth => {
            let target = need_target(keys)?;
            modrinth_file(id, target).await?.map(|f| f.url).ok_or_else(|| format!("It has no version for Minecraft {} yet.", target.label()))
        }
    }
}

/// Download a file to `dest`. Only https links are followed.
pub async fn download(url: &str, dest: &std::path::Path) -> Result<(), String> {
    download_with(url, dest, "", &|_, _| {}).await
}

/// The file's number in a CurseForge download address: files/2302/312/name.jar is 2302312.
fn forgecdn_file(url: &str) -> Option<u64> {
    let u = reqwest::Url::parse(url).ok()?;
    if u.scheme() != "https" || !on_forgecdn(&u) { return None; }
    let mut parts = u.path_segments()?;
    if parts.next()? != "files" { return None; }
    let (a, b): (u64, u64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    if b > 999 { return None; }
    a.checked_mul(1000)?.checked_add(b)
}

fn on_forgecdn(u: &reqwest::Url) -> bool { u.host_str().is_some_and(|h| h.ends_with(".forgecdn.net")) }

/// CurseForge only gives files to requests with a key (since July 2026): yours, or Modnip's
/// through modnip.app.
async fn curseforge_file(url: &str, id: u64, key: &str) -> Result<reqwest::Response, String> {
    if !key.is_empty() {
        // The key goes along when CurseForge redirects, so only to its own servers.
        let own = reqwest::Client::builder().user_agent(USER_AGENT)
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() > 5 { a.error("too many redirects") }
                else if a.url().scheme() == "https" && on_forgecdn(a.url()) { a.follow() }
                else { a.error("CurseForge sent the download somewhere else") }
            }))
            .build().map_err(err)?;
        let resp = own.get(url).header("x-api-key", key).timeout(DOWNLOAD_TIME).send().await.map_err(err)?;
        if !cf_refused(resp.status()) { return resp.error_for_status().map_err(err); }
        crate::applog::info("curseforge", "CurseForge refused the saved key for a download, so Modnip asked through modnip.app.");
    }
    let resp = client().get(format!("{CF_SHARED}/file/{id}")).timeout(DOWNLOAD_TIME).send().await.map_err(err)?;
    let status = resp.status();
    if status.is_success() { return Ok(resp); }
    Err(shared_refusal(status.as_u16(), &resp.text().await.unwrap_or_default()))
}

const DOWNLOAD_TIME: Duration = Duration::from_secs(600);

/// Same, with your CurseForge key (or empty), telling `progress` how many bytes have arrived and
/// how many there are (0 when the site doesn't say).
pub async fn download_with(url: &str, dest: &std::path::Path, cf_key: &str, progress: &(dyn Fn(u64, u64) + Sync)) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Refusing a download link that isn't https.".into());
    }
    let mut resp = match forgecdn_file(url) {
        Some(id) => curseforge_file(url, id, cf_key).await?,
        None => client().get(url).timeout(DOWNLOAD_TIME).send().await.map_err(err)?.error_for_status().map_err(err)?,
    };
    let size = resp.content_length().unwrap_or(0);
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(err)? {
        bytes.extend_from_slice(&chunk);
        progress(bytes.len() as u64, size);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(dest, &bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "reaches Modrinth"]
    async fn modrinth_modpack_live() {
        let (name, ids, target) = modrinth_modpack("fabulously-optimized").await.unwrap();
        println!("{name}: {} mods for {}", ids.len(), target.id());
        assert!(ids.len() > 5);
    }

    #[test]
    fn reads_modrinth_modpack_index() {
        let index = json!({
            "dependencies": { "minecraft": "1.20.1", "fabric-loader": "0.15.0" },
            "files": [
                { "path": "mods/sodium.jar", "downloads": ["https://cdn.modrinth.com/data/AANobbMI/versions/abc/sodium.jar"] },
                { "path": "mods/sodium-again.jar", "downloads": ["https://cdn.modrinth.com/data/AANobbMI/versions/def/x.jar"] },
                { "path": "mods/server-only.jar", "env": { "client": "unsupported" }, "downloads": ["https://cdn.modrinth.com/data/SRV12345/versions/a/s.jar"] },
                { "path": "mods/elsewhere.jar", "downloads": ["https://github.com/x/y/releases/download/1/e.jar"] },
                { "path": "resourcepacks/pack.zip", "downloads": ["https://cdn.modrinth.com/data/RP123456/versions/a/p.zip"] }
            ]
        });
        assert_eq!(modpack_projects(&index), vec!["AANobbMI".to_string()]);
        assert_eq!(modpack_target(&index).map(|t| t.id()), Some("1.20.1-fabric".to_string()));
    }

    #[test]
    fn picks_minecraft_files_by_version_and_loader() {
        let forge = crate::minecraft::Target::parse("1.7.10-forge").unwrap();
        let fabric = crate::minecraft::Target::parse("1.21.4-fabric").unwrap();
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(cf_file_fits(&v(&["1.7.10"]), &forge), "old files without a loader are Forge's");
        assert!(cf_file_fits(&v(&["1.7.10", "Forge"]), &forge));
        assert!(!cf_file_fits(&v(&["1.7.2"]), &forge));
        assert!(!cf_file_fits(&v(&["1.21.4"]), &fabric), "untagged isn't Fabric");
        assert!(cf_file_fits(&v(&["1.21.4", "Fabric", "Quilt"]), &fabric));
        assert!(!cf_file_fits(&v(&["1.21.4", "NeoForge"]), &fabric));
    }

    /// Looks DogCraft's mods up on CurseForge with the saved key. Run by hand.
    #[tokio::test]
    #[ignore]
    async fn curseforge_minecraft_live() {
        let keys = crate::keys::load(&crate::state::app_dir().join("keys.dat"));
        let Some(key) = keys.get("curseforge").cloned() else { panic!("no CurseForge key saved") };
        let target = crate::minecraft::Target::parse("1.7.10-forge").unwrap();
        let names = std::env::var("CF_NAMES").unwrap_or_else(|_| "Doggy Talents".into());
        for q in names.split('|') {
            let found = curseforge_mc_search(q, &target, "mod", &key).await.unwrap();
            let top: Vec<String> = found.iter().take(4).map(|r| format!("{} [{}] {} {}", r.name, r.page_url.rsplit('/').next().unwrap_or(""), if r.can_install { "ok" } else { "NO" }, r.version)).collect();
            println!("{q} => {}", top.join(" ; "));
        }
        let slugs: Vec<String> = std::env::var("CF_SLUGS").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(str::to_string).collect();
        let keys = KeyInfo { curseforge: key.clone(), minecraft: Some(target.clone()), ..Default::default() };
        let found = lookup(Source::CurseForge { game_id: CF_MINECRAFT, version_type: 0 }, &slugs, &keys).await.unwrap();
        for slug in &slugs {
            let Some(r) = found.get(slug) else { println!("{slug}: NOT FOUND"); continue };
            let file = curseforge_mc_file(&r.id, &target, &key).await.unwrap();
            println!("{slug} ({}): {:?}", r.id, file.map(|f| (f.filename, f.requires, !f.url.is_empty())));
        }
    }

    #[test]
    fn spots_ids_pasted_as_curseforge_keys() {
        assert!(!looks_like_curseforge_key("1a2b3c4d-1111-2222-3333-444455556666"));
        assert!(looks_like_curseforge_key(&format!("$2a$10${}", "a".repeat(53))));
    }

    #[test]
    fn explains_curseforge_refusals() {
        assert_eq!(curseforge_refusal(403, ""), "CurseForge refused the API key (HTTP 403).");
        assert_eq!(curseforge_refusal(403, "<html>nope</html>"), "CurseForge refused the API key (HTTP 403).");
        assert_eq!(curseforge_refusal(429, "Too many"), "CurseForge is limiting requests right now; try again in a minute (HTTP 429): Too many");
        assert!(curseforge_refusal(500, &"x".repeat(500)).len() < 260, "long replies are cut");
    }

    #[test]
    fn finds_which_nexus_file_is_installed() {
        let files = json!([
            { "file_id": 1, "version": "1.0", "file_name": "Bags-42-1-0-111.zip", "category_id": 4 },
            { "file_id": 2, "version": "1.1", "file_name": "Bags-42-1-1-222.zip", "category_id": 1 },
            { "file_id": 3, "version": "1.1", "file_name": "Bags Icons-42-1-1-333.zip", "category_id": 3 },
        ]);
        let id = |v: &str, f: &str| pick_nexus_file(&files, v, f).map(|x| x.id);
        assert_eq!(id("v1.0", "Bags").as_deref(), Some("1"));
        assert_eq!(id("1.1", "Bags").as_deref(), Some("2"), "the main file wins over an optional one");
        assert_eq!(id("", "Bags Icons-42-1-1-333").as_deref(), Some("3"), "by the folder's name");
        assert_eq!(id("2.0", "Bags"), None);
        assert_eq!(id("", "Bags"), None);
    }

    #[test]
    fn encodes_search_text() {
        assert_eq!(url_encode("deadly boss mods"), "deadly%20boss%20mods");
        assert_eq!(url_encode("a&b=c"), "a%26b%3Dc");
    }
}

#[cfg(test)]
mod live {
    //! Talks to the real sites. Run with: cargo test -- --ignored
    use super::*;

    fn no_keys() -> KeyInfo {
        KeyInfo { nexus: None, nexus_premium: false, curseforge: String::new(), minecraft: None, mc_kind: String::new() }
    }

    #[tokio::test]
    #[ignore]
    async fn modrinth_finds_mods_and_files_for_one_minecraft_version() {
        let target = crate::minecraft::Target::parse("1.21.4-fabric").unwrap();
        let keys = KeyInfo { minecraft: Some(target.clone()), ..no_keys() };
        let top = search(Source::Modrinth, "", &keys).await.unwrap();
        assert!(top.len() >= 10, "top mods");
        assert!(top.iter().any(|r| r.name == "Fabric API"));
        let found = search(Source::Modrinth, "sodium", &keys).await.unwrap();
        let sodium = found.iter().find(|r| r.name == "Sodium").expect("Sodium");
        let file = modrinth_file(&sodium.id, &target).await.unwrap().expect("a file for 1.21.4 Fabric");
        assert!(file.filename.ends_with(".jar") && file.url.starts_with("https://cdn.modrinth.com/"));
        // Mod Menu needs Fabric API.
        let menu = modrinth_file("modmenu", &target).await.unwrap().unwrap();
        assert!(menu.requires.contains(&"P7dR8mSH".to_string()), "{:?}", menu.requires);
        let looked = lookup(Source::Modrinth, &["sodium".to_string(), "P7dR8mSH".to_string()], &keys).await.unwrap();
        assert!(looked["sodium"].can_install && looked["P7dR8mSH"].name == "Fabric API");
        assert!(search(Source::Modrinth, "", &no_keys()).await.is_err(), "needs a version chosen");
        assert!(!crate::minecraft::releases().await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn nexus_search_finds_lookup_anything() {
        let r = search(Source::Nexus("stardewvalley"), "lookup anything", &no_keys()).await.unwrap();
        assert_eq!(r[0].name, "Lookup Anything");
        assert!(!r[0].can_install, "free/no key can't install from Nexus");
    }

    #[tokio::test]
    #[ignore]
    async fn thunderstore_search_and_download() {
        let r = search(Source::Thunderstore("hollow-knight-silksong"), "", &no_keys()).await.unwrap();
        assert!(!r.is_empty());
        let url = download_url(Source::Thunderstore("hollow-knight-silksong"), &r[1].id, &no_keys()).await.unwrap();
        let tmp = tempfile::tempdir().unwrap();
        download(&url, &tmp.path().join("p.zip")).await.unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(tmp.path().join("p.zip")).unwrap()).unwrap();
        assert!(zip.by_name("manifest.json").is_ok(), "{} has a manifest", r[1].name);
    }

    #[test]
    fn explains_when_modnip_app_cannot_ask_curseforge() {
        assert!(shared_refusal(404, "{\"error\":\"x\"}").contains("doesn't have that"));
        // The website before it could ask CurseForge.
        for (code, body) in [(404, "<!doctype html>"), (503, "{}"), (502, "")] {
            assert!(shared_refusal(code, body).contains("isn't available right now"), "{code}");
        }
        assert!(shared_refusal(429, "").contains("in a minute"));
    }

    #[test]
    fn finds_the_file_id_in_a_curseforge_download() {
        assert_eq!(forgecdn_file("https://edge.forgecdn.net/files/2302/312/NotEnoughItems.jar"), Some(2302312));
        assert_eq!(forgecdn_file("https://mediafilez.forgecdn.net/files/5012/7/a%20b.zip"), Some(5012007));
        for no in ["https://edge.forgecdn.net/avatars/1/2/a.png", "https://forgecdn.net.example.com/files/1/2/a", "https://cdn.modrinth.com/files/1/2/a", "https://edge.forgecdn.net/files/1/2000/a", "http://edge.forgecdn.net/files/1/2/a"] {
            assert_eq!(forgecdn_file(no), None, "{no}");
        }
    }

    #[tokio::test]
    #[ignore]
    async fn nexus_top_mods_and_collections() {
        let top = search(Source::Nexus("stardewvalley"), "", &no_keys()).await.unwrap();
        assert_eq!(top.len(), 25);
        let cols = collections(Source::Nexus("stardewvalley")).await.unwrap();
        assert!(!cols.is_empty());
        let mods = collection_mods(Source::Nexus("stardewvalley"), &cols[0].id).await.unwrap();
        assert!(mods.len() > 5 && mods[0].id.contains(':'), "{} has mods with exact files", cols[0].name);
    }

    #[tokio::test]
    #[ignore]
    async fn thunderstore_modpack_pinned_download() {
        let src = Source::Thunderstore("hollow-knight-silksong");
        let packs = collections(src).await.unwrap();
        assert!(!packs.is_empty());
        let mods = collection_mods(src, &packs[0].id).await.unwrap();
        assert!(!mods.is_empty() && mods.iter().all(|m| !m.name.starts_with("BepInExPack")));
        let url = download_url(src, &mods[0].id, &no_keys()).await.unwrap();
        assert!(url.contains(&mods[0].version));
        let tmp = tempfile::tempdir().unwrap();
        download(&url, &tmp.path().join("p.zip")).await.unwrap();
        assert!(zip::ZipArchive::new(std::fs::File::open(tmp.path().join("p.zip")).unwrap()).is_ok());
    }
}
