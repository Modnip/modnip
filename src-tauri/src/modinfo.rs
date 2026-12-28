//! What the mod sites say about installed mods: details, dependencies and newer versions.
//!
//! Only mods Modnip installed from a site have a record of where they came from
//! (`state::Origin`), so only those can be looked up.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use crate::games::{Game, Source};
use crate::platforms::{self, KeyInfo, s};
use crate::state::Origin;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSiteInfo {
    /// The installed mod's folder name.
    pub mod_name: String,
    pub source: String,
    pub title: String,
    pub author: String,
    pub summary: String,
    pub page_url: String,
    pub image: Option<String>,
    pub installed_version: String,
    pub latest_version: String,
    /// A newer version is on the site.
    pub update: bool,
    /// What to pass to `download_url` to get the newest version; None when the app
    /// can't download it (then the user opens `files_url`).
    pub update_id: Option<String>,
    pub update_note: Option<String>,
    pub files_url: String,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub name: String,
    pub source: String,
    /// What to pass to `install_mod`, when the app can install it.
    pub install_id: Option<String>,
    pub version: String,
    pub page_url: String,
    pub required: bool,
    /// It's the game's mod loader (SMAPI, BepInEx), shown by the loader pill instead.
    pub loader: bool,
    pub installed: bool,
}

/// True when `latest` is newer than `installed`. Numbered versions ("1.10.2") are
/// compared number by number; anything else counts as newer when it differs.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    let clean = |v: &str| v.trim().trim_start_matches(['v', 'V']).to_string();
    let (l, i) = (clean(latest), clean(installed));
    if l.is_empty() || i.is_empty() || l.eq_ignore_ascii_case(&i) {
        return false;
    }
    let nums = |v: &str| -> Option<Vec<u64>> { v.split(['.', '-', '+']).map(|p| p.parse().ok()).collect() };
    match (nums(&l), nums(&i)) {
        (Some(a), Some(b)) => {
            let n = a.len().max(b.len());
            let pad = |v: &Vec<u64>| (0..n).map(|k| v.get(k).copied().unwrap_or(0)).collect::<Vec<_>>();
            pad(&a) > pad(&b)
        }
        _ => true,
    }
}

/// Lowercase letters and digits only, for matching names loosely.
pub fn squash(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// The part of a site id that names the mod, without a file or version.
pub fn base_id(source: &str, id: &str) -> String {
    match source {
        "curseforge" => id.split(':').next().unwrap_or(id).to_string(),
        "thunderstore" => match platforms::split_thunderstore(id) {
            Some((owner, name, _)) => format!("{owner}-{name}"),
            None => id.to_string(),
        },
        _ => id.to_string(),
    }
}

/// Whether a dependency is already installed: by its site id, or by a mod folder of the same name.
fn is_installed(source: &str, id: &str, name: &str, origins: &BTreeMap<String, Origin>, mod_names: &[String]) -> bool {
    let want = base_id(source, id);
    if !id.is_empty() && origins.values().any(|o| o.source == source && base_id(&o.source, &o.id) == want) {
        return true;
    }
    let n = squash(name);
    !n.is_empty() && mod_names.iter().any(|m| squash(m) == n || squash(without_version(m)) == n)
}

/// A mod's name without the version a zip's name often ends with:
/// "Syndicator-296-1-g7a8aa34" and "Baganator-878" are Syndicator and Baganator.
pub fn without_version(name: &str) -> &str {
    let b = name.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if i > 0 && matches!(c, b'-' | b'_' | b' ') {
            let rest = &b[i + 1..];
            let digit = rest.first().is_some_and(u8::is_ascii_digit)
                || (matches!(rest.first(), Some(b'v' | b'V')) && rest.get(1).is_some_and(u8::is_ascii_digit));
            if digit {
                return &name[..i];
            }
        }
    }
    name
}

fn is_loader(game: &Game, name: &str) -> bool {
    let n = squash(name);
    game.loader.as_ref().is_some_and(|l| {
        let ln = squash(l.name);
        n.contains(&ln) || l.pack.is_some_and(|p| n.contains(&squash(p.split('/').nth(1).unwrap_or(p))))
    }) || n.contains("bepinexpack")
}

/// Looks up every installed mod of `game` that came from a mod site.
pub async fn check_game(
    game: &Game,
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
    keys: &KeyInfo,
) -> (Vec<ModSiteInfo>, Vec<String>) {
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for source in game.sources {
        let mine: Vec<(&String, &Origin)> = origins.iter().filter(|(_, o)| o.source == source.id()).collect();
        if mine.is_empty() {
            continue;
        }
        let r = match *source {
            Source::Nexus(domain) => nexus(game, domain, &mine, origins, mod_names, keys).await,
            Source::Thunderstore(community) => thunderstore(game, community, &mine, origins, mod_names).await,
            Source::Modrinth => modrinth(&mine, origins, mod_names, keys).await,
            Source::BeatSaver => crate::beatsaver::check(&mine).await,
            Source::CurseForge { game_id: platforms::CF_MINECRAFT, .. } => match keys.curseforge.as_deref() {
                Some(key) => curseforge_mc(&mine, origins, mod_names, keys, key).await,
                None => Err("Add a CurseForge API key in Settings to check CurseForge mods for updates.".into()),
            },
            Source::CurseForge { game_id, version_type } => match keys.curseforge.as_deref() {
                Some(key) => match crate::platforms::curseforge_flavor(game_id, version_type, key).await {
                    Ok(version_type) => curseforge(game, version_type, key, &mine, origins, mod_names).await,
                    Err(e) => Err(e),
                },
                None => Err("Add a CurseForge API key in Settings to check CurseForge addons for updates.".into()),
            },
        };
        match r {
            Ok(list) => out.extend(list),
            Err(e) => problems.push(e),
        }
    }
    (out, problems)
}

/// Minecraft mods from Modrinth, for the chosen Minecraft version and loader. A mod with no file
/// kept for that version yet counts as having an update: getting it downloads the right file.
async fn modrinth(
    mine: &[(&String, &Origin)],
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
    keys: &KeyInfo,
) -> Result<Vec<ModSiteInfo>, String> {
    let target = keys.minecraft.as_ref().ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
    let ids: Vec<String> = mine.iter().map(|(_, o)| o.id.clone()).collect();
    let projects = platforms::modrinth_projects(&ids).await?;
    let mut out = Vec::new();
    for (name, origin) in mine {
        let Some(p) = projects.iter().find(|p| s(&p["id"]) == origin.id || s(&p["slug"]) == origin.id) else { continue };
        let id = s(&p["id"]);
        let file = platforms::modrinth_file(&id, target).await?;
        let installed = origin.versions.get(&target.id()).cloned().unwrap_or_default();
        let latest = file.as_ref().map(|f| f.version.clone()).unwrap_or_default();
        // Only a newer file for the version kept for this Minecraft version. Having none
        // for it isn't an update: the Minecraft card offers to download those.
        let update = file.is_some() && !installed.is_empty() && is_newer(&latest, &installed);
        let requires = file.as_ref().map(|f| f.requires.clone()).unwrap_or_default();
        let deps = platforms::modrinth_projects(&requires).await.unwrap_or_default().iter().map(|d| {
            let (dep_id, title) = (s(&d["id"]), s(&d["title"]));
            Dependency {
                installed: is_installed("modrinth", &dep_id, &title, origins, mod_names),
                loader: false,
                install_id: Some(dep_id),
                name: title,
                source: "modrinth".into(),
                version: String::new(),
                page_url: format!("https://modrinth.com/mod/{}", s(&d["slug"])),
                required: true,
            }
        }).collect();
        let page = format!("https://modrinth.com/mod/{}", s(&p["slug"]));
        out.push(ModSiteInfo {
            mod_name: (*name).clone(),
            source: "modrinth".into(),
            title: s(&p["title"]),
            author: String::new(),
            summary: s(&p["description"]),
            files_url: format!("{page}/versions"),
            page_url: page,
            image: p["icon_url"].as_str().filter(|u| !u.is_empty()).map(str::to_string),
            installed_version: installed,
            latest_version: latest,
            update,
            update_id: update.then(|| id.clone()),
            update_note: file.is_none().then(|| format!("It has no version for Minecraft {} yet.", target.label())),
            dependencies: deps,
        });
    }
    Ok(out)
}

/// Minecraft mods from CurseForge, checked against their file for the chosen version.
async fn curseforge_mc(
    mine: &[(&String, &Origin)],
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
    keys: &KeyInfo,
    key: &str,
) -> Result<Vec<ModSiteInfo>, String> {
    let target = keys.minecraft.as_ref().ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
    let ids: Vec<u64> = mine.iter().filter_map(|(_, o)| base_id("curseforge", &o.id).parse().ok()).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mods = curseforge_post("/v1/mods", key, json!({ "modIds": ids })).await?;
    let mods = mods["data"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for (name, origin) in mine {
        let id = base_id("curseforge", &origin.id);
        let Some(m) = mods.iter().find(|m| m["id"].as_u64().map(|i| i.to_string()) == Some(id.clone())) else { continue };
        let file = platforms::curseforge_mc_file(&id, target, key).await?;
        let installed = origin.versions.get(&target.id()).cloned().unwrap_or_default();
        let latest = file.as_ref().map(|f| f.version.clone()).unwrap_or_default();
        let update = file.as_ref().is_some_and(|f| !f.url.is_empty()) && !installed.is_empty() && latest != installed;
        let requires = file.as_ref().map(|f| f.requires.clone()).unwrap_or_default();
        let dep_ids: Vec<u64> = requires.iter().filter_map(|d| d.parse().ok()).collect();
        let dep_mods = if dep_ids.is_empty() { Value::Null } else { curseforge_post("/v1/mods", key, json!({ "modIds": dep_ids })).await.unwrap_or(Value::Null) };
        let deps = dep_mods["data"].as_array().cloned().unwrap_or_default().iter().map(|d| {
            let (dep_id, title) = (d["id"].as_u64().unwrap_or_default().to_string(), s(&d["name"]));
            Dependency {
                installed: is_installed("curseforge", &dep_id, &title, origins, mod_names),
                loader: false,
                install_id: Some(dep_id),
                name: title,
                source: "curseforge".into(),
                version: String::new(),
                page_url: s(&d["links"]["websiteUrl"]),
                required: true,
            }
        }).collect();
        let page = s(&m["links"]["websiteUrl"]);
        out.push(ModSiteInfo {
            mod_name: (*name).clone(),
            source: "curseforge".into(),
            title: s(&m["name"]),
            author: m["authors"].get(0).map(|a| s(&a["name"])).unwrap_or_default(),
            summary: s(&m["summary"]),
            files_url: format!("{page}/files"),
            page_url: page,
            image: m["logo"]["thumbnailUrl"].as_str().map(str::to_string),
            installed_version: installed,
            latest_version: latest,
            update,
            update_id: update.then(|| id.clone()),
            update_note: match &file {
                None => Some(format!("It has no version for Minecraft {} yet.", target.label())),
                Some(f) if f.url.is_empty() => Some("The author only allows downloads from CurseForge itself.".into()),
                _ => None,
            },
            dependencies: deps,
        });
    }
    Ok(out)
}

async fn nexus(
    game: &Game,
    domain: &str,
    mine: &[(&String, &Origin)],
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
    keys: &KeyInfo,
) -> Result<Vec<ModSiteInfo>, String> {
    let ids: Vec<Value> = mine
        .iter()
        .filter_map(|(_, o)| base_id("nexus", &o.id).parse::<u64>().ok())
        .map(|id| json!({ "gameDomain": domain, "modId": id }))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let q = "query($ids: [CompositeDomainWithIdInput!]!) { legacyModsByDomain(ids: $ids) { nodes { modId name version summary author pictureUrl modRequirements { nexusRequirements { nodes { modId modName url externalRequirement } } } } } }";
    let v = platforms::nexus_graphql(q, json!({ "ids": ids })).await?;
    let nodes = v["data"]["legacyModsByDomain"]["nodes"].as_array().cloned().unwrap_or_default();
    let can_download = keys.nexus.is_some() && keys.nexus_premium;
    let mut out = Vec::new();
    for (name, origin) in mine {
        let Some(m) = nodes.iter().find(|m| m["modId"].as_u64().map(|i| i.to_string()) == Some(base_id("nexus", &origin.id))) else { continue };
        let id = base_id("nexus", &origin.id);
        let page = format!("https://www.nexusmods.com/{domain}/mods/{id}");
        let latest = s(&m["version"]);
        let deps = m["modRequirements"]["nexusRequirements"]["nodes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|d| {
                let dep_id = d["modId"].as_str().map(str::to_string).or_else(|| d["modId"].as_u64().map(|i| i.to_string())).unwrap_or_default();
                let dep_name = s(&d["modName"]);
                let external = d["externalRequirement"].as_bool() == Some(true);
                let url = if external || dep_id.is_empty() { s(&d["url"]) } else { format!("https://www.nexusmods.com/{domain}/mods/{dep_id}") };
                Dependency {
                    installed: !external && is_installed("nexus", &dep_id, &dep_name, origins, mod_names),
                    loader: is_loader(game, &dep_name),
                    install_id: (!external && can_download && !dep_id.is_empty()).then(|| dep_id.clone()),
                    name: dep_name,
                    source: "nexus".into(),
                    version: String::new(),
                    page_url: url,
                    required: true,
                }
            })
            .collect();
        let update = is_newer(&latest, &origin.version);
        out.push(ModSiteInfo {
            mod_name: (*name).clone(),
            source: "nexus".into(),
            title: s(&m["name"]),
            author: s(&m["author"]),
            summary: s(&m["summary"]),
            files_url: format!("{page}?tab=files"),
            page_url: page,
            image: m["pictureUrl"].as_str().map(str::to_string),
            installed_version: origin.version.clone(),
            latest_version: latest,
            update,
            update_id: (update && can_download).then(|| id.clone()),
            update_note: (update && !can_download).then(|| {
                "Nexus only lets other apps download for Premium accounts. Open the Files tab and use Mod Manager Download.".into()
            }),
            dependencies: deps,
        });
    }
    Ok(out)
}

async fn thunderstore(
    game: &Game,
    community: &str,
    mine: &[(&String, &Origin)],
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
) -> Result<Vec<ModSiteInfo>, String> {
    let list = platforms::thunderstore_packages(community).await?;
    let mut out = Vec::new();
    for (name, origin) in mine {
        let full = base_id("thunderstore", &origin.id);
        let Some(p) = list.iter().find(|p| p["full_name"].as_str() == Some(full.as_str())) else { continue };
        let Some(latest) = p["versions"].get(0) else { continue };
        let latest_version = s(&latest["version_number"]);
        let deps = latest["dependencies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|d| d.as_str().map(str::to_string))
            .map(|d| {
                let (owner, dep_name, version) = platforms::split_thunderstore(&d).map(|(o, n, v)| (o.to_string(), n.to_string(), v.to_string())).unwrap_or((String::new(), d.clone(), String::new()));
                let id = format!("{owner}-{dep_name}");
                Dependency {
                    installed: is_installed("thunderstore", &id, &dep_name.replace('_', " "), origins, mod_names),
                    loader: is_loader(game, &dep_name),
                    install_id: Some(id.clone()),
                    name: dep_name.replace('_', " "),
                    source: "thunderstore".into(),
                    version,
                    page_url: format!("https://thunderstore.io/c/{community}/p/{owner}/{dep_name}/"),
                    required: true,
                }
            })
            .collect();
        let update = is_newer(&latest_version, &origin.version);
        let page = s(&p["package_url"]);
        out.push(ModSiteInfo {
            mod_name: (*name).clone(),
            source: "thunderstore".into(),
            title: s(&p["name"]).replace('_', " "),
            author: s(&p["owner"]),
            summary: s(&latest["description"]),
            files_url: format!("{}versions/", page),
            page_url: page,
            image: latest["icon"].as_str().map(str::to_string),
            installed_version: origin.version.clone(),
            latest_version,
            update,
            update_id: update.then(|| full.clone()),
            update_note: None,
            dependencies: deps,
        });
    }
    Ok(out)
}

/// CurseForge relation types: 2 optional, 3 required. Others (embedded, tools,
/// incompatible, included) aren't things to install.
fn cf_relation(kind: u64) -> Option<bool> {
    match kind {
        3 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

async fn curseforge_post(path: &str, key: &str, body: Value) -> Result<Value, String> {
    let resp = platforms::client()
        .post(format!("https://api.curseforge.com{path}"))
        .header("x-api-key", key)
        .header("Accept", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(platforms::err)?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(platforms::curseforge_refusal(status.as_u16(), &text));
    }
    resp.json().await.map_err(platforms::err)
}

/// Whether CurseForge's `latest` file is newer than the installed one. File numbers only go up,
/// so an alpha you have isn't "updated" to the release before it.
fn cf_update(m: &Value, origin: &Origin, latest_id: u64, latest_name: &str) -> bool {
    let version = squash(origin.version.trim_start_matches(['v', 'V']));
    // Added from Downloads, only the file's name is known: find its number in the mod's list.
    let listed = || m["latestFilesIndexes"].as_array()?.iter()
        .find(|f| !version.is_empty() && squash(&s(&f["filename"])) == version)?["fileId"].as_u64();
    let installed = origin.id.split(':').nth(1).and_then(|f| f.parse::<u64>().ok()).filter(|f| *f > 0).or_else(listed);
    latest_id > 0 && match installed {
        Some(file) => latest_id > file,
        // Imported addons know their version but not their file: compare with the file's name.
        None => !version.is_empty() && !squash(latest_name).contains(&version),
    }
}

async fn curseforge(
    game: &Game,
    version_type: u32,
    key: &str,
    mine: &[(&String, &Origin)],
    origins: &BTreeMap<String, Origin>,
    mod_names: &[String],
) -> Result<Vec<ModSiteInfo>, String> {
    let ids: Vec<u64> = mine.iter().filter_map(|(_, o)| base_id("curseforge", &o.id).parse().ok()).collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mods = curseforge_post("/v1/mods", key, json!({ "modIds": ids })).await?;
    let mods = mods["data"].as_array().cloned().unwrap_or_default();

    // The newest file for this game version, per mod, and its dependencies.
    let latest_file = |m: &Value| -> Option<(u64, String)> {
        platforms::curseforge_latest(m, version_type).map(|f| (f["fileId"].as_u64().unwrap_or_default(), s(&f["filename"])))
    };
    let file_ids: Vec<u64> = mods.iter().filter_map(|m| latest_file(m).map(|f| f.0)).filter(|id| *id > 0).collect();
    let files = if file_ids.is_empty() { Value::Null } else { curseforge_post("/v1/mods/files", key, json!({ "fileIds": file_ids })).await? };
    let files = files["data"].as_array().cloned().unwrap_or_default();
    let dep_ids: Vec<u64> = files
        .iter()
        .flat_map(|f| f["dependencies"].as_array().cloned().unwrap_or_default())
        .filter(|d| d["relationType"].as_u64().and_then(cf_relation).is_some())
        .filter_map(|d| d["modId"].as_u64())
        .collect();
    let dep_mods = if dep_ids.is_empty() { Value::Null } else { curseforge_post("/v1/mods", key, json!({ "modIds": dep_ids })).await? };
    let dep_mods = dep_mods["data"].as_array().cloned().unwrap_or_default();

    let mut out = Vec::new();
    for (name, origin) in mine {
        let mod_id = base_id("curseforge", &origin.id);
        let Some(m) = mods.iter().find(|m| m["id"].as_u64().map(|i| i.to_string()) == Some(mod_id.clone())) else { continue };
        let (latest_id, latest_name) = latest_file(m).unwrap_or_default();
        let allowed = m["allowModDistribution"].as_bool() != Some(false);
        let update = cf_update(m, origin, latest_id, &latest_name);
        let file = files.iter().find(|f| f["id"].as_u64() == Some(latest_id));
        let deps = file
            .and_then(|f| f["dependencies"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|d| Some((d["modId"].as_u64()?, cf_relation(d["relationType"].as_u64()?)?)))
            .map(|(dep_id, required)| {
                let dm = dep_mods.iter().find(|x| x["id"].as_u64() == Some(dep_id));
                let dep_name = dm.map(|x| s(&x["name"])).unwrap_or_else(|| format!("CurseForge mod {dep_id}"));
                let dep_file = dm.and_then(|x| latest_file(x));
                let dep_allowed = dm.is_some_and(|x| x["allowModDistribution"].as_bool() != Some(false));
                Dependency {
                    installed: is_installed("curseforge", &dep_id.to_string(), &dep_name, origins, mod_names),
                    loader: false,
                    install_id: dep_file.as_ref().filter(|_| dep_allowed).map(|(fid, _)| format!("{dep_id}:{fid}")),
                    version: dep_file.map(|f| f.1).unwrap_or_default(),
                    page_url: dm.map(|x| s(&x["links"]["websiteUrl"])).unwrap_or_default(),
                    name: dep_name,
                    source: "curseforge".into(),
                    required,
                }
            })
            .collect();
        let page = s(&m["links"]["websiteUrl"]);
        let _ = game;
        out.push(ModSiteInfo {
            mod_name: (*name).clone(),
            source: "curseforge".into(),
            title: s(&m["name"]),
            author: m["authors"].get(0).map(|a| s(&a["name"])).unwrap_or_default(),
            summary: s(&m["summary"]),
            files_url: format!("{page}/files"),
            page_url: page,
            image: m["logo"]["thumbnailUrl"].as_str().map(str::to_string),
            installed_version: origin.version.clone(),
            latest_version: latest_name,
            update,
            update_id: (update && allowed).then(|| format!("{mod_id}:{latest_id}")),
            update_note: (update && !allowed).then(|| "The author only allows downloads from CurseForge itself.".into()),
            dependencies: deps,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_added_from_zips_count_as_installed() {
        assert_eq!(without_version("Syndicator-296-1-g7a8aa34"), "Syndicator");
        assert_eq!(without_version("Baganator-878"), "Baganator");
        assert_eq!(without_version("Details-v1.2"), "Details");
        assert_eq!(without_version("Leatrix_Plus"), "Leatrix_Plus");
        assert_eq!(without_version("Mod Menu"), "Mod Menu");
        let none = BTreeMap::new();
        assert!(is_installed("curseforge", "1", "Syndicator", &none, &["Syndicator-296-1-g7a8aa34".into()]));
        assert!(!is_installed("curseforge", "1", "Syndicator", &none, &["Baganator-878".into()]));
    }

    #[test]
    fn curseforge_offers_releases_and_never_goes_back() {
        let file = |id: u64, name: &str, kind: u64| json!({ "gameVersionTypeId": 517, "fileId": id, "filename": name, "releaseType": kind });
        let m = json!({ "latestFilesIndexes": [file(20, "Baganator-878-1-g3b55d76.zip", 3), file(10, "Baganator-878.zip", 1), file(5, "Baganator-870.zip", 1)] });
        let latest = platforms::curseforge_latest(&m, 517).unwrap();
        assert_eq!(latest["fileId"], 10, "the newest release, not the alpha after it");
        assert!(platforms::curseforge_latest(&m, 1).is_none());
        let alpha = json!({ "latestFilesIndexes": [file(7, "a.zip", 2), file(8, "b.zip", 3)] });
        assert_eq!(platforms::curseforge_latest(&alpha, 517).unwrap()["fileId"], 8, "no release: the newest there is");
        let update = |id: &str, version: &str| cf_update(&m, &Origin { source: "curseforge".into(), id: id.into(), version: version.into(), ..Default::default() }, 10, "Baganator-878.zip");
        assert!(update("1:5", ""));
        assert!(!update("1:10", "") && !update("1:20", ""));
        assert!(update("1", "Baganator-870.zip") && update("1", "Baganator-860.zip"));
        assert!(!update("1", "Baganator-878.zip"));
        assert!(!update("1", "Baganator-878-1-g3b55d76.zip"), "the alpha is newer");
        assert!(!update("1", ""));
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("2.9.1", "2.5.3"));
        assert!(is_newer("1.10.0", "1.9.9"), "numbers, not text");
        assert!(is_newer("v1.2.1", "1.2"));
        assert!(!is_newer("1.2.0", "1.2"), "same version, padded");
        assert!(!is_newer("1.0.0", "1.2.0"), "never suggests going back");
        assert!(!is_newer("", "1.0"));
        assert!(is_newer("1.0-beta2", "1.0-beta1"), "odd versions count when they differ");
        assert!(!is_newer("Release A", "release a"));
    }

    #[test]
    fn matches_dependencies_to_installed_mods() {
        let origins = BTreeMap::from([
            ("ContentPatcher".to_string(), Origin { source: "nexus".into(), id: "1915".into(), version: "2.5.3".into(), ..Default::default() }),
            ("Pack".to_string(), Origin { source: "thunderstore".into(), id: "Owner-Some_Mod-1.2.0".into(), version: "1.2.0".into(), ..Default::default() }),
            ("Addon".to_string(), Origin { source: "curseforge".into(), id: "100:555".into(), version: "a.zip".into(), ..Default::default() }),
        ]);
        let names = vec!["ContentPatcher".to_string(), "Pack".to_string(), "SpaceCore".to_string()];
        assert!(is_installed("nexus", "1915", "Content Patcher", &origins, &names));
        assert!(is_installed("thunderstore", "Owner-Some_Mod", "Some Mod", &origins, &names));
        assert!(is_installed("curseforge", "100", "Whatever", &origins, &names));
        assert!(is_installed("nexus", "999", "Space Core", &origins, &names), "by folder name");
        assert!(!is_installed("nexus", "2400", "SMAPI", &origins, &names));
    }
}

#[cfg(test)]
mod live {
    //! Talks to the real sites. Run with: cargo test modinfo -- --ignored
    use super::*;

    fn no_keys() -> KeyInfo { KeyInfo { nexus: None, nexus_premium: false, curseforge: None, minecraft: None, mc_kind: String::new() } }

    #[tokio::test]
    #[ignore]
    async fn finds_nexus_updates_and_requirements() {
        let game = crate::games::by_key("stardew").unwrap();
        let origins = BTreeMap::from([("ContentPatcher".to_string(), Origin { source: "nexus".into(), id: "1915".into(), version: "1.0.0".into(), ..Default::default() })]);
        let (mods, problems) = check_game(game, &origins, &["ContentPatcher".into()], &no_keys()).await;
        assert!(problems.is_empty(), "{problems:?}");
        let m = &mods[0];
        assert_eq!(m.title, "Content Patcher");
        assert!(m.update && m.update_id.is_none() && m.update_note.is_some(), "free account: no direct download");
        assert!(m.dependencies.iter().any(|d| d.loader && d.name.contains("SMAPI")), "{:?}", m.dependencies);
    }

    #[tokio::test]
    #[ignore]
    async fn reads_newest_loader_versions() {
        for key in ["stardew", "valheim", "silksong", "railroader", "halo-ce"] {
            let loader = crate::games::by_key(key).unwrap().loader.as_ref().unwrap();
            let v = crate::loaders::latest_version(loader).await.unwrap_or_else(|e| panic!("{key}: {e}"));
            assert!(v.split('.').count() >= 2 && v.chars().next().unwrap().is_ascii_digit(), "{key}: {v}");
            println!("{key}: {v}");
        }
    }

    #[tokio::test]
    #[ignore]
    async fn finds_thunderstore_updates_and_dependencies() {
        let game = crate::games::by_key("valheim").unwrap();
        let origins = BTreeMap::from([("Jotunn".to_string(), Origin { source: "thunderstore".into(), id: "ValheimModding-Jotunn".into(), version: "1.0.0".into(), ..Default::default() })]);
        let (mods, problems) = check_game(game, &origins, &["Jotunn".into()], &no_keys()).await;
        assert!(problems.is_empty(), "{problems:?}");
        let m = &mods[0];
        assert!(m.update && m.update_id.as_deref() == Some("ValheimModding-Jotunn"));
        assert!(m.dependencies.iter().any(|d| d.loader), "{:?}", m.dependencies);
    }
}
