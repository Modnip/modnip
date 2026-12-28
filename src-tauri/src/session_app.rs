//! Mod sessions in the app: starting one, joining a friend's, syncing to the host's mods and
//! leaving again. The comparing and modnip.app's side are in session.rs.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use sha2::{Digest, Sha512};
use tauri::{Emitter, State as TauriState};

use crate::games::Source;
use crate::peer::{self, Files};
use crate::session::{self, Action, Before, Current, Have, Member, Person, Plan, Problem, Remote, SessionMod, Share, Sharing, Step, Trouble};
use crate::state::{Origin, Preset, State};
use crate::{AppState, Changed, CmdResult, applog, downloads, err, finish, game_or_err, key_info, mcinstances, minecraft, platforms, running, save, service, session_token, source_for_link};

/// The session as modnip.app last gave it, so its mods don't need asking for again.
static REMOTE: Mutex<Option<Remote>> = Mutex::new(None);
/// Hosting: the mods as they were at the last look. They're sent once they stop changing.
static LOOKED: Mutex<String> = Mutex::new(String::new());
/// One sync or leave at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Hosting: how the temporary copies are coming along.
static COPIES: Mutex<Copies> = Mutex::new(Copies { running: false, doing: String::new(), failed: Vec::new() });

struct Copies {
    running: bool,
    /// The mod being copied to modnip.app now.
    doing: String,
    /// Hash, name and reason of the ones that didn't work. Tried again when sharing is changed.
    failed: Vec<(String, String, String)>,
}

struct Busy;
impl Busy {
    fn start() -> CmdResult<Busy> {
        if BUSY.swap(true, Ordering::SeqCst) { Err("Modnip is still working on the session's mods.".into()) } else { Ok(Busy) }
    }
}
impl Drop for Busy {
    fn drop(&mut self) { BUSY.store(false, Ordering::SeqCst); }
}

/// What the window shows of a session.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    id: String,
    url: String,
    key: String,
    hosting: bool,
    joined: bool,
    host: Person,
    expires: u64,
    count: u32,
    members: Vec<Member>,
    /// How many mods the session has.
    mods: usize,
    /// What differs here. Not for the host.
    plan: Option<Plan>,
    /// The session's loadout has been turned on here.
    synced: bool,
    loadout: String,
    /// Mods you didn't have before, which you can keep when you leave.
    added: Vec<String>,
    /// It ended on modnip.app; leaving puts your own mods back.
    ended: bool,
    /// The host took you out of it. `ended` is set too: it's over for you.
    removed: bool,
    /// Why modnip.app couldn't be asked just now.
    problem: Option<String>,
    /// Hosting: mods friends have to get from you, since they aren't from a mod site.
    by_hand: Vec<String>,
    /// Hosting: what friends can get from you through Modnip.
    sharing: Option<SharingView>,
    /// The host sends mods to friends.
    shares: bool,
    /// Getting mods from the host's PC was "slow" or "failed", and the host has been told.
    asked: String,
    /// Since then, modnip.app has a temporary copy of everything that still has to come from the host.
    copy_ready: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct SharingView {
    direct: bool,
    online: bool,
    /// Every Nexus mod in the session, and the ones not confirmed yet.
    nexus: Vec<String>,
    nexus_waiting: Vec<String>,
    /// Friends who have trouble getting mods from this PC, and whether modnip.app can keep
    /// temporary copies to help them.
    trouble: Vec<Trouble>,
    space: bool,
    /// How many mods friends can get from this PC, how many of them have no site Modnip can always
    /// get them from, and how many of those have a temporary copy.
    shared: usize,
    to_copy: usize,
    copied: usize,
    doing: String,
    problem: Option<String>,
}

fn is_mc(key: &str) -> bool { minecraft::is_minecraft(key) }

/// The site's name for the game a mod from it belongs to.
fn site_game(key: &str, source: &str) -> Option<String> {
    crate::games::by_key(key)?.sources.iter().find(|s| s.id() == source).map(|s| match s {
        Source::Nexus(d) => d.to_string(),
        Source::Thunderstore(c) => c.to_string(),
        Source::CurseForge { game_id: platforms::CF_MINECRAFT, .. } | Source::Modrinth => "minecraft".into(),
        Source::CurseForge { .. } => "wow".into(),
        Source::BeatSaver => crate::beatsaver::KEY.into(),
    })
}

/// The game's installed mods, and where each one's files are, so they can be hashed without
/// holding on to the settings.
fn installed(data: &State, key: &str, target: &str) -> Vec<(Have, Files)> {
    let central = data.central_dir(key);
    let target = minecraft::Target::parse(target);
    service::list_mods(data, key).into_iter().map(|m| {
        let dir = central.join(&m.name);
        let files = is_mc(key).then(|| minecraft::files_for(&dir, target.as_ref()));
        let ignore = m.origin.as_ref().is_some_and(|o| o.kind == "datapack");
        (Have { name: m.name, enabled: m.enabled, origin: m.origin, hash: None, ignore }, (dir, files))
    }).collect()
}

fn hashed(list: Vec<(Have, Files)>) -> Vec<Have> {
    list.into_iter().map(|(h, (dir, files))| Have { hash: if h.ignore { None } else { session::hash_files(&dir, files) }, ..h }).collect()
}

async fn hashed_apart(list: Vec<(Have, Files)>) -> CmdResult<Vec<Have>> {
    tauri::async_runtime::spawn_blocking(move || hashed(list)).await.map_err(err)
}

/// Why this mod can't be downloaded by Modnip here, if it can't.
fn can_download(key: &str, m: &SessionMod, keys: &platforms::KeyInfo) -> Result<(), String> {
    source_for(key, m)?;
    match m.s.as_str() {
        "nexus" if m.f.is_empty() => Err("Get this version from the mod's Files page.".into()),
        "nexus" if keys.nexus.is_none() || !keys.nexus_premium => Err("Without Nexus Premium, download this from its page.".into()),
        "curseforge" if m.f.is_empty() => Err("Get this version from the mod's Files page.".into()),
        "modrinth" if m.f.is_empty() => Err("Get this version from the mod's page.".into()),
        "thunderstore" if platforms::split_thunderstore(&format!("{}-{}", m.i, m.v)).is_none() => Err("The host's version isn't known. Get it from the mod's page.".into()),
        _ => Ok(()),
    }
}

fn source_for(key: &str, m: &SessionMod) -> CmdResult<Source> {
    source_for_link(game_or_err(key)?, &crate::creator::ModLink {
        url: String::new(), site: m.s.clone(), site_game: m.sg.clone(), id: m.i.clone(), label: String::new(), group: String::new(), note: String::new(),
    })
}

/// Minecraft: the version to switch to for this session, and why Modnip can't, if it can't.
fn switch_needed(data: &State, key: &str, target: &str) -> (Option<String>, Option<String>) {
    let Some(want) = minecraft::Target::parse(target).filter(|_| is_mc(key)) else { return (None, None) };
    if service::mc_target(data, key).as_ref() == Some(&want) { return (None, None); }
    // An instance with a folder of its own has its version set by its launcher.
    let found = mcinstances::find(&mcinstances::Roots::here());
    let default = minecraft::find_minecraft();
    let dir = mcinstances::current_dir(data, default.as_deref());
    let problem = mcinstances::current(&found, dir.as_deref())
        .map(|i| format!("You're playing the instance “{}”, but this needs {}. Switch at the top of the Minecraft page.", i.name, want.label()));
    (Some(want.label()), problem)
}

async fn plan_for(app: &AppState, key: &str, r: &Remote) -> CmdResult<Plan> {
    let list = installed(&app.data.lock().unwrap(), key, &r.t);
    let have = hashed_apart(list).await?;
    let (switch_to, switch_problem) = switch_needed(&app.data.lock().unwrap(), key, &r.t);
    let keys = key_info(app);
    let mut plan = session::plan(&r.m, &have, is_mc(key), switch_to, |m| can_download(key, m, &keys));
    plan.switch_problem = switch_problem;
    session::from_host(&mut plan, r);
    Ok(plan)
}

// Hosting

/// The mods that are on, as the session lists them. Exact files are looked up by `name_files`.
async fn my_mods(app: &AppState, key: &str) -> CmdResult<(String, Vec<SessionMod>, Vec<Files>)> {
    let (target, list) = {
        let data = app.data.lock().unwrap();
        let target = service::mc_target(&data, key).map(|t| t.id()).unwrap_or_default();
        let list: Vec<_> = installed(&data, key, &target).into_iter().filter(|(h, _)| h.enabled && !h.ignore).collect();
        (target, list)
    };
    let files: Vec<Files> = list.iter().map(|(_, f)| f.clone()).collect();
    let have = hashed_apart(list).await?;
    // A mod with no files for the version being played isn't in the game.
    let (mods, files) = have.into_iter().zip(files).filter(|(h, _)| h.hash.is_some()).map(|(h, f)| {
        let hash = h.hash.unwrap_or_default();
        let from_site = h.origin.as_ref().and_then(|o| site_game(key, &o.source).map(|sg| (o, sg)));
        let m = match from_site {
            Some((o, sg)) => {
                let v = session::version_of(o, &target);
                let named = o.source == "curseforge" && !is_mc(key) && [".zip", ".7z"].iter().any(|e| v.to_lowercase().ends_with(e));
                SessionMod { s: o.source.clone(), sg, i: session::mod_id(&o.source, &o.id), f: session::file_id(o), file_name: if named { v.clone() } else { String::new() }, v, n: h.name, h: hash }
            }
            None => SessionMod { v: h.origin.map(|o| o.version).unwrap_or_default(), n: h.name, h: hash, ..Default::default() },
        };
        (m, f)
    }).unzip();
    Ok((target, mods, files))
}

/// Changes when the mods do.
fn digest(target: &str, mods: &[SessionMod]) -> String {
    let parts: Vec<_> = mods.iter().map(|m| [&m.s, &m.i, &m.v, &m.n, &m.h]).collect();
    session::hex(&Sha512::digest(serde_json::json!([target, parts]).to_string()))
}

fn file_name(p: &Path) -> String { p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() }

/// Find the exact file of each mod on its site, where it isn't known yet, so friends get the same one.
/// One that can't be found is still listed: friends then get its page.
async fn name_files(app: &AppState, key: &str, target: &str, mods: &mut [SessionMod], files: &[Files]) {
    let keys = key_info(app);
    if is_mc(key) {
        // Modrinth knows its files by hash, which also recognises ones added by hand.
        let paths: Vec<Option<PathBuf>> = files.iter().map(|(_, f)| f.as_ref().filter(|f| f.len() == 1).map(|f| f[0].clone())).collect();
        let hashes: Vec<Option<String>> = tauri::async_runtime::spawn_blocking({
            let paths = paths.clone();
            move || paths.iter().map(|p| std::fs::read(p.as_ref()?).ok().map(|b| session::hex(&Sha512::digest(b)))).collect()
        }).await.unwrap_or_default();
        let known = platforms::modrinth_by_hash(&hashes.iter().flatten().cloned().collect::<Vec<_>>()).await.unwrap_or_else(|e| {
            applog::info("session", &format!("Couldn't look up files on Modrinth: {e}"));
            HashMap::new()
        });
        for ((m, h), p) in mods.iter_mut().zip(&hashes).zip(&paths) {
            let name = p.as_deref().map(file_name).unwrap_or_default();
            if let Some((project, version, number)) = h.as_ref().and_then(|h| known.get(h)) {
                *m = SessionMod { s: "modrinth".into(), sg: "minecraft".into(), i: project.clone(), f: version.clone(), v: number.clone(), file_name: name, ..m.clone() };
            } else if m.s == "curseforge" {
                m.file_name = name;
                if let (Some(t), true) = (minecraft::Target::parse(target), m.f.is_empty()) {
                    if let Ok(Some(f)) = platforms::curseforge_file_named(&m.i, &t, &m.file_name, &keys.curseforge).await { m.f = f; }
                }
            }
        }
        return;
    }
    let Some(nexus) = keys.nexus else { return };
    let wanted: Vec<usize> = (0..mods.len()).filter(|i| mods[*i].s == "nexus" && mods[*i].f.is_empty()).collect();
    // A few at a time: Nexus limits how fast an account may ask.
    for some in wanted.chunks(6) {
        let asks: Vec<_> = some.iter().map(|i| {
            let (m, k) = (mods[*i].clone(), nexus.clone());
            (*i, tauri::async_runtime::spawn(async move { platforms::nexus_file(&m.sg, &m.i, &m.v, &m.n, &k).await }))
        }).collect();
        for (i, ask) in asks {
            let Ok(Ok(Some(f))) = ask.await else { continue };
            let m = &mut mods[i];
            (m.f, m.file_name) = (f.id, f.file_name);
            if m.v.is_empty() { m.v = f.version; }
            // Remembered, so it isn't asked again.
            if let Some(o) = app.data.lock().unwrap().game(key).origins.get_mut(&m.n) { o.file = m.f.clone(); }
        }
    }
    let _ = save(app, &app.data.lock().unwrap());
}

fn body(key: &str, target: &str, mods: &[SessionMod]) -> serde_json::Value {
    serde_json::json!({ "v": 1, "g": key, "t": target, "m": mods })
}

fn token(app: &AppState) -> CmdResult<String> {
    session_token(app).ok_or_else(|| Problem::SignIn.into())
}

fn remember(r: &Remote) { *REMOTE.lock().unwrap() = Some(r.clone()); }

fn remembered(id: &str) -> Option<Remote> { REMOTE.lock().unwrap().clone().filter(|r| r.id == id) }

fn current(app: &AppState) -> Option<Current> { app.data.lock().unwrap().session.clone() }

fn view(cur: Option<&Current>, r: &Remote, key: &str, plan: Option<Plan>) -> View {
    let hosting = cur.is_some_and(|c| c.hosting);
    let mut from_host = plan.iter().flat_map(|p| &p.steps).filter(|s| s.via_host).peekable();
    let copy_ready = from_host.peek().is_some() && from_host.all(|s| s.from_site || r.share.as_ref().is_some_and(|x| x.files.contains(&r.m[s.index].h)));
    View {
        id: r.id.clone(), url: r.url.clone(), key: key.into(), hosting, joined: cur.is_some(), host: r.host.clone(), expires: r.expires,
        count: r.count, members: r.members.clone(), mods: r.m.len(), plan,
        synced: cur.is_some_and(|c| !c.before.is_empty()),
        loadout: cur.map(|c| c.loadout.clone()).unwrap_or_default(),
        added: cur.map(|c| c.added.clone()).unwrap_or_default(),
        sharing: cur.filter(|_| hosting).map(|c| sharing_view(c, r)),
        shares: r.share.as_ref().is_some_and(|s| !s.o.is_empty()),
        asked: r.asked.clone(), copy_ready,
        by_hand: if hosting { r.m.iter().filter(|m| m.s.is_empty()).map(|m| m.n.clone()).collect() } else { Vec::new() },
        ..Default::default()
    }
}

/// Mods from other sites download for everyone when the host's PC can't send them, so the host isn't
/// asked for a temporary copy of those.
fn needs_host(m: &SessionMod) -> bool { matches!(m.s.as_str(), "" | "nexus" | "curseforge") }

/// Settings files stay on this PC, so a mod that came with some is only whole from its site.
fn better_from_site(m: &SessionMod, (dir, files): &Files) -> bool {
    !matches!(m.s.as_str(), "" | "nexus") && files.is_none() && session::has_settings(dir)
}

fn sharing_view(cur: &Current, r: &Remote) -> SharingView {
    let s = &cur.sharing;
    let nexus = |waiting: bool| r.m.iter().filter(|m| m.s == "nexus" && !(waiting && s.nexus.contains(&m.i))).map(|m| m.n.clone()).collect();
    let copies = COPIES.lock().unwrap();
    SharingView {
        direct: s.direct, online: s.online, nexus: nexus(false), nexus_waiting: nexus(true),
        trouble: r.trouble.clone(), space: r.space,
        shared: r.share.as_ref().map_or(0, |x| r.m.iter().filter(|m| x.o.contains(&m.h)).count()),
        to_copy: r.m.iter().filter(|m| needs_host(m) && s.allows(m)).count(),
        copied: r.share.as_ref().map_or(0, |x| r.m.iter().filter(|m| needs_host(m) && x.files.contains(&m.h)).count()),
        doing: copies.doing.clone(),
        problem: copies.failed.first().map(|(_, name, why)| match copies.failed.len() {
            1 => format!("{name} has no copy on modnip.app: {why}"),
            n => format!("{name} and {} more have no copy on modnip.app: {why}", n - 1),
        }),
    }
}

/// Let friends get your files from this PC, or stop (`on`: false). `nexus_confirmed` is the host's own
/// word that they have permission to share the Nexus mods in the session; without it none are sent.
#[tauri::command]
pub async fn share_session_files(on: bool, nexus_confirmed: bool, app: TauriState<'_, AppState>) -> CmdResult<Option<View>> {
    share_files(&app, on, nexus_confirmed).await
}

/// Keep temporary copies on modnip.app too, for friends who have trouble getting them from this PC.
#[tauri::command]
pub async fn keep_session_copies(on: bool, app: TauriState<'_, AppState>) -> CmdResult<Option<View>> {
    keep_copies(&app, on).await
}

fn nexus_ids(r: &Remote) -> Vec<String> { r.m.iter().filter(|m| m.s == "nexus").map(|m| m.i.clone()).collect() }

async fn keep_copies(app: &AppState, on: bool) -> CmdResult<Option<View>> {
    {
        let mut data = app.data.lock().unwrap();
        let Some(s) = data.session.as_mut().filter(|s| s.hosting && s.sharing.direct) else { return Err("You're not sharing files in a session.".into()) };
        s.sharing.online = on;
        save(app, &data)?;
    }
    COPIES.lock().unwrap().failed.clear();
    check(app).await
}

async fn share_files(app: &AppState, on: bool, nexus_confirmed: bool) -> CmdResult<Option<View>> {
    let cur = current(app).filter(|c| c.hosting).ok_or("You're not hosting a session.")?;
    // Not looked at yet, right after Modnip starts.
    if remembered(&cur.id).is_none() { check(app).await?; }
    let r = remembered(&cur.id).ok_or("modnip.app can't be reached right now. Try again in a minute.")?;
    let nexus = if nexus_confirmed { nexus_ids(&r) } else { Vec::new() };
    {
        let mut data = app.data.lock().unwrap();
        if let Some(s) = data.session.as_mut() { s.sharing = Sharing { direct: on, online: on && s.sharing.online, nexus }; }
        save(app, &data)?;
    }
    COPIES.lock().unwrap().failed.clear();
    check(app).await
}

/// Hosting: tell modnip.app what friends can get, let them in, and make the temporary copies.
/// `files` are the session's mods as they are on this PC. Returns the session with that in it.
async fn offer(app: &AppState, token: &str, r: Remote, mods: &[SessionMod], files: &[Files]) -> CmdResult<Remote> {
    let Some(cur) = current(app).filter(|c| c.hosting && c.id == r.id) else { return Ok(r) };
    let path = format!("/{}", r.id);
    let shared: HashMap<String, Files> = mods.iter().zip(files)
        .filter(|(m, f)| r.m.iter().any(|x| x.h == m.h && cur.sharing.allows(x)) && !better_from_site(m, f)).map(|(m, f)| (m.h.clone(), f.clone())).collect();
    if shared.is_empty() {
        peer::close().await;
        if r.share.is_none() { return Ok(r); }
        return Ok(session::ask(token, &format!("{path}/net"), Some(serde_json::json!({ "o": [] }))).await?);
    }
    let mut want = Share { o: r.m.iter().filter(|m| shared.contains_key(&m.h)).map(|m| m.h.clone()).collect(), ..Default::default() };
    want.o.sort();
    want.o.dedup();
    peer::share(&r.id, token, shared.clone(), &r.keys);
    if cur.sharing.direct { (want.k, want.r) = peer::open().await?; }
    let same = r.share.as_ref().is_some_and(|s| {
        let mut o = s.o.clone();
        o.sort();
        (&s.k, &s.r, &o) == (&want.k, &want.r, &want.o)
    });
    let r = if same { r } else { session::ask(token, &format!("{path}/net"), Some(serde_json::json!({ "k": want.k, "r": want.r, "o": want.o }))).await? };
    let has = r.share.as_ref().map(|s| s.files.clone()).unwrap_or_default();
    let mut copies = COPIES.lock().unwrap();
    if cur.sharing.online && r.space && !copies.running {
        let todo: Vec<(String, String)> = r.m.iter()
            .filter(|m| needs_host(m) && shared.contains_key(&m.h) && !has.contains(&m.h) && !copies.failed.iter().any(|(h, ..)| *h == m.h))
            .map(|m| (m.h.clone(), m.n.clone())).collect();
        if !todo.is_empty() {
            copies.running = true;
            tauri::async_runtime::spawn(copy_online(token.to_string(), r.id.clone(), todo));
        }
    }
    Ok(r)
}

/// Copy mods to modnip.app, one after another, for as long as they're shared.
async fn copy_online(token: String, id: String, todo: Vec<(String, String)>) {
    for (hash, name) in todo {
        let Some(files) = peer::shared_files(&hash) else { continue };
        COPIES.lock().unwrap().doing = name.clone();
        if let Err(why) = peer::keep_online(&token, &id, &hash, files).await {
            // Not worth telling when it was stopped on purpose.
            if peer::shared_files(&hash).is_none() { continue; }
            applog::info("session", &format!("No temporary copy of {name}: {why}"));
            COPIES.lock().unwrap().failed.push((hash, name, why));
        }
    }
    let mut copies = COPIES.lock().unwrap();
    copies.doing.clear();
    copies.running = false;
}

/// Start a session with the mods that are on for this game.
#[tauri::command]
pub async fn start_session(key: String, nexus_confirmed: bool, app: TauriState<'_, AppState>) -> CmdResult<View> {
    start(&app, key, nexus_confirmed).await
}

async fn start(app: &AppState, key: String, nexus_confirmed: bool) -> CmdResult<View> {
    let game = game_or_err(&key)?;
    if key.starts_with("custom-") { return Err("Sessions only work for games Modnip knows, not ones you added by hand.".into()); }
    if current(app).is_some() { return Err("Leave the session you're in first.".into()); }
    let token = token(app)?;
    let _busy = Busy::start()?;
    let (target, mut mods, files) = my_mods(app, &key).await?;
    if mods.is_empty() { return Err(format!("Turn on the {} mods you want to play with first.", game.name)); }
    if mods.len() > 400 { return Err("A session can have up to 400 mods.".into()); }
    let sent = digest(&target, &mods);
    name_files(app, &key, &target, &mut mods, &files).await;
    let r = session::ask(&token, "", Some(body(&key, &target, &mods))).await?;
    remember(&r);
    // Friends get the mods from this PC from the start. Nexus mods wait for the host's word.
    let sharing = Sharing { direct: true, online: false, nexus: if nexus_confirmed { nexus_ids(&r) } else { Vec::new() } };
    let cur = Current { id: r.id.clone(), key: key.clone(), hosting: true, host_name: r.host.name.clone(), sent, sharing, ..Default::default() };
    let mut data = app.data.lock().unwrap();
    data.session = Some(cur.clone());
    save(app, &data)?;
    applog::info("session", &format!("{key}: started a session with {} mods", r.m.len()));
    Ok(view(Some(&cur), &r, &key, None))
}

// Joining

/// Look at a session from its link: whose it is and what would change here. Nothing changes yet.
#[tauri::command]
pub async fn look_at_session(input: String, app: TauriState<'_, AppState>) -> CmdResult<View> {
    let id = session::id_in(&input).ok_or("That isn't a session link. It should start with modnip.app/s/.")?;
    let cur = current(&app);
    if let Some(c) = &cur {
        if c.id != id { return Err("Leave the session you're in first.".into()); }
    }
    let r = session::ask(&token(&app)?, &format!("/{id}"), None).await?;
    if crate::games::by_key(&r.g).is_none() { return Err("That session is for a game this version of Modnip doesn't know.".into()); }
    if r.yours && cur.is_none() { return Err("This is your own session, started on another PC.".into()); }
    let plan = if r.yours { None } else { Some(plan_for(&app, &r.g, &r).await?) };
    remember(&r);
    Ok(view(cur.as_ref(), &r, &r.g, plan))
}

/// Join it: your name and whether you're ready show to the others. Your mods stay as they are until you sync.
#[tauri::command]
pub async fn join_session(id: String, app: TauriState<'_, AppState>) -> CmdResult<View> {
    join(&app, id).await
}

async fn join(app: &AppState, id: String) -> CmdResult<View> {
    let id = session::id_in(&format!("modnip://session/{id}")).ok_or("That isn't a session.")?;
    if current(app).is_some_and(|c| c.id != id) { return Err("Leave the session you're in first.".into()); }
    let r = session::ask(&token(app)?, &format!("/{id}/join"), Some(serde_json::json!({}))).await?;
    game_or_err(&r.g)?;
    if r.yours { return Err("This is your own session, started on another PC.".into()); }
    remember(&r);
    let cur = {
        let mut data = app.data.lock().unwrap();
        if data.session.is_none() {
            // A name none of your own loadouts has.
            let base = format!("Session with {}", crate::clean_text(&r.host.name, 40));
            let taken: Vec<String> = data.game(&r.g).presets.iter().map(|p| p.name.clone()).collect();
            let loadout = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})"))).find(|n| !taken.contains(n)).unwrap();
            data.session = Some(Current { id, key: r.g.clone(), host_name: r.host.name.clone(), loadout, ..Default::default() });
            save(app, &data)?;
        }
        data.session.clone().unwrap()
    };
    applog::info("session", &format!("{}: joined a session with {} mods", r.g, r.m.len()));
    let plan = plan_for(app, &r.g, &r).await?;
    Ok(view(Some(&cur), &r, &r.g, Some(plan)))
}

/// Whether nothing more will come of the session for you.
fn over(p: &Problem) -> bool { matches!(p, Problem::Gone | Problem::Removed) }

/// Take someone out of the session you host. `person` is what modnip.app gave to remove them by.
/// They can't come back to this session.
#[tauri::command]
pub async fn remove_from_session(person: String, app: TauriState<'_, AppState>) -> CmdResult<Option<View>> {
    remove(&app, &person).await
}

async fn remove(app: &AppState, person: &str) -> CmdResult<Option<View>> {
    let cur = current(app).filter(|c| c.hosting).ok_or("You're not hosting a session.")?;
    let r = session::ask(&token(app)?, &format!("/{}/remove", cur.id), Some(serde_json::json!({ "p": person }))).await?;
    peer::shut_out(&r.keys);
    remember(&r);
    applog::info("session", "removed someone from the session");
    check(app).await
}

/// The session you're in as it is now, or None. Asked again and again while you're in one:
/// it tells the others whether you're ready, and sends the host's changes.
#[tauri::command]
pub async fn check_session(app: TauriState<'_, AppState>) -> CmdResult<Option<View>> {
    check(&app).await
}

async fn check(app: &AppState) -> CmdResult<Option<View>> {
    let Some(cur) = current(app) else { return Ok(None) };
    let failed = |p: Problem| {
        let last = remembered(&cur.id).unwrap_or(Remote { id: cur.id.clone(), host: Person { name: cur.host_name.clone(), ..Default::default() }, ..Default::default() });
        let (removed, ended) = (p == Problem::Removed, over(&p));
        View { ended, removed, problem: (!ended).then(|| p.into()), ..view(Some(&cur), &last, &cur.key, None) }
    };
    let Some(token) = session_token(app) else { return Ok(Some(failed(Problem::SignIn))) };
    let path = format!("/{}", cur.id);
    if cur.hosting {
        let (target, mut mods, files) = my_mods(app, &cur.key).await?;
        let now = digest(&target, &mods);
        // Wait until nothing changed since the last look, so friends aren't asked for every switch.
        let settled = std::mem::replace(&mut *LOOKED.lock().unwrap(), now.clone()) == now;
        // With everything off there's nothing to play with, so friends keep the last list.
        let asked = if now != cur.sent && settled && !mods.is_empty() && !BUSY.load(Ordering::SeqCst) {
            name_files(app, &cur.key, &target, &mut mods, &files).await;
            let r = session::ask(&token, &format!("{path}/mods"), Some(body(&cur.key, &target, &mods))).await;
            if r.is_ok() {
                let mut data = app.data.lock().unwrap();
                if let Some(s) = data.session.as_mut().filter(|s| s.id == cur.id) { s.sent = now; }
                save(app, &data)?;
                applog::info("session", "sent the changed mods");
            }
            r
        } else {
            session::ask(&token, &path, None).await
        };
        // Files are only offered for the mods friends were told about.
        let asked = match asked {
            Ok(r) => offer(app, &token, r, &mods, &files).await.map_err(Problem::Other),
            Err(p) => {
                if p == Problem::Gone { peer::close().await; }
                Err(p)
            }
        };
        // Sharing may have been changed meanwhile.
        let cur_now = current(app).unwrap_or_else(|| cur.clone());
        return Ok(Some(match asked {
            Ok(r) => { remember(&r); view(Some(&cur_now), &r, &cur.key, None) }
            Err(p) => failed(p),
        }));
    }
    let mut r = match remembered(&cur.id) {
        Some(r) => r,
        None => match session::ask(&token, &path, None).await { Ok(r) => r, Err(p) => return Ok(Some(failed(p))) },
    };
    // Compared again when the host changed something in the meantime.
    for _ in 0..3 {
        let plan = plan_for(app, &cur.key, &r).await?;
        let status = serde_json::json!({ "rev": r.rev, "have": plan.have, "extras": plan.extras.len() });
        let next = match session::ask(&token, &format!("{path}/status"), Some(status)).await {
            Ok(n) => n,
            Err(p) => return Ok(Some(View { plan: if over(&p) { None } else { Some(plan) }, ..failed(p) })),
        };
        let same = next.rev == r.rev;
        r = next;
        remember(&r);
        if same { return Ok(Some(view(Some(&cur), &r, &cur.key, Some(plan)))); }
    }
    let plan = plan_for(app, &cur.key, &r).await?;
    Ok(Some(view(Some(&cur), &r, &cur.key, Some(plan))))
}

// Syncing

/// Mods can't be swapped under a running game.
fn not_running(app: &AppState, key: &str) -> CmdResult<()> {
    let dir = crate::current_status(key, &app.data.lock().unwrap())?.install_dir.map(PathBuf::from);
    let on = dir.as_deref().is_some_and(running::game_running) || (is_mc(key) && running::named(&["javaw.exe", "java.exe", "java"]));
    if on { Err(format!("Close {} first.", if is_mc(key) { "Minecraft (or any other Java program)" } else { game_or_err(key)?.name })) } else { Ok(()) }
}

/// Note that a mod came with the session: a copy beside your own version, or one you didn't have.
fn note_mod(data: &mut State, folder: &str, copy: bool) {
    if let Some(s) = data.session.as_mut() {
        if s.copies.iter().chain(&s.added).any(|n| n == folder) { return; }
        if copy { s.copies.push(folder.into()) } else { s.added.push(folder.into()) }
    }
}

/// Where this session mod goes. None = in the folder of a mod you have that has no file for the
/// session's Minecraft version yet, which doesn't touch your other versions.
fn place_for(data: &State, key: &str, m: &SessionMod, step: &Step) -> (String, Option<bool>) {
    let ours = session::borrowed(data, key);
    if is_mc(key) && step.action == Action::Install {
        if let Some(have) = &step.installed { return (have.clone(), None); }
    }
    let (folder, copy) = session::folder_for(m, step, &service::mod_names(data, key), &ours);
    (folder, Some(copy))
}

fn origin_of(m: &SessionMod, target: &str, kind: &str) -> Origin {
    let id = match m.s.as_str() {
        "thunderstore" => format!("{}-{}", m.i, m.v),
        "curseforge" if target.is_empty() => format!("{}:{}", m.i, m.f),
        _ => m.i.clone(),
    };
    let mut o = Origin { source: m.s.clone(), id, version: m.v.clone(), file: if m.s == "nexus" { m.f.clone() } else { String::new() }, ..Default::default() };
    if !target.is_empty() { o.versions.insert(target.into(), m.v.clone()); }
    if kind != "mod" { o.kind = kind.into(); }
    o
}

/// Download one of the host's mods in exactly their version.
async fn get_mod(app: &AppState, key: &str, target: &str, m: &SessionMod, step: &Step, progress: &(dyn Fn(u64, u64) + Sync)) -> CmdResult<()> {
    let (folder, copy) = place_for(&app.data.lock().unwrap(), key, m, step);
    if is_mc(key) {
        let keys = key_info(app);
        let file = if m.s == "modrinth" { platforms::modrinth_exact(&m.i, &m.f, &m.file_name).await? }
            else { platforms::curseforge_exact(&m.i, &m.f, &keys.curseforge).await? };
        if file.url.is_empty() { return Err("Its author only allows downloads from CurseForge. Get it from its page.".into()); }
        if file.kind == "datapack" || !minecraft::file_fits_kind(&file.kind, &file.filename) || file.filename.contains(['/', '\\']) || file.filename.starts_with('.') {
            return Err("Its file isn't a type Minecraft expects, so it was skipped.".into());
        }
        let target = minecraft::Target::parse(target).ok_or("The session doesn't say which Minecraft version it's for.")?.id();
        let central = app.data.lock().unwrap().central_dir(key);
        let temp = central.join(format!(".incoming-{}", file.filename));
        platforms::download_with(&file.url, &temp, &keys.curseforge, progress).await?;
        let keep = central.join(&folder).join(&target);
        let _ = std::fs::remove_dir_all(&keep);
        let moved = std::fs::create_dir_all(&keep).and_then(|_| std::fs::rename(&temp, keep.join(&file.filename)));
        let _ = std::fs::remove_file(&temp);
        moved.map_err(err)?;
        let mut data = app.data.lock().unwrap();
        match copy {
            Some(c) => {
                data.game(key).origins.insert(folder.clone(), origin_of(m, &target, &file.kind));
                note_mod(&mut data, &folder, c);
            }
            None => { if let Some(o) = data.game(key).origins.get_mut(&folder) { o.versions.insert(target, m.v.clone()); } }
        }
        return save(app, &data);
    }
    let url = if m.s == "beatsaver" {
        // BeatSaver only offers a song's newest version.
        let song = crate::beatsaver::song(&m.i).await?;
        if !m.v.is_empty() && m.v != song.version {
            return Err("The host has an older version of this song. Ask them to update it.".into());
        }
        song.url
    } else {
        let id = match m.s.as_str() { "thunderstore" => format!("{}-{}", m.i, m.v), _ => format!("{}:{}", m.i, m.f) };
        platforms::download_url(source_for(key, m)?, &id, &key_info(app)).await?
    };
    let added = crate::download_and_add_with(app, key, &url, matches!(m.s.as_str(), "thunderstore" | "beatsaver"), Some(&folder), progress).await?;
    let mut data = app.data.lock().unwrap();
    data.game(key).origins.insert(added.clone(), origin_of(m, "", "mod"));
    note_mod(&mut data, &added, copy.unwrap_or(false));
    save(app, &data)
}

/// Tell the host that getting mods from their PC is "slow" or "failed", so they can keep a temporary
/// copy on modnip.app.
async fn tell_host(token: &str, id: &str, key: &str, why: &str) {
    match session::ask(token, &format!("/{id}/net"), Some(serde_json::json!({ "k": key, "t": why }))).await {
        Ok(r) => remember(&r),
        Err(p) => applog::info("session", &format!("Couldn't tell the host: {}", String::from(p))),
    }
}

/// Get one of the host's mods from the host: from their PC, or its temporary copy on modnip.app when
/// their PC is slow or can't be reached.
async fn from_host(app: &AppState, key: &str, r: &Remote, m: &SessionMod, step: &Step, friend: &mut Option<peer::Friend>, progress: &(dyn Fn(u64, u64) + Sync)) -> CmdResult<()> {
    let share = r.share.as_ref().ok_or("The host doesn't share this mod.")?;
    let token = token(app)?;
    // On the same drive as the mods, so it only has to be moved.
    let temp = app.data.lock().unwrap().central_dir(key).join(format!(".incoming-{}", &m.h[..16]));
    let mut got = Err("The host's PC can't be reached right now.".to_string());
    let copy = share.files.contains(&m.h);
    if copy && !r.asked.is_empty() { got = peer::get_online(&token, &r.id, &m.h, &temp, progress).await; }
    if got.is_err() && share.online && !share.k.is_empty() {
        if friend.is_none() {
            let f = peer::Friend::new().await?;
            // So the host's PC knows this one when it asks.
            session::ask(&token, &format!("/{}/net", r.id), Some(serde_json::json!({ "k": f.key() }))).await?;
            *friend = Some(f);
        }
        let friend = friend.as_mut().unwrap();
        let (mine, began, told) = (friend.key(), std::time::Instant::now(), AtomicBool::new(!needs_host(m) || !r.asked.is_empty()));
        got = friend.get(&share.k, &share.r, &m.h, &temp, &|done, size| {
            progress(done, size);
            if peer::too_slow(done, size, began.elapsed()) && !told.swap(true, Ordering::SeqCst) {
                applog::info("session", &format!("{}: the host's PC sends it slowly", m.n));
                let (token, id, mine) = (token.clone(), r.id.clone(), mine.clone());
                tauri::async_runtime::spawn(async move { tell_host(&token, &id, &mine, "slow").await });
            }
        }).await;
        if let Err(e) = &got {
            applog::info("session", &format!("{}: {e}", m.n));
            if needs_host(m) && !copy { tell_host(&token, &r.id, &mine, "failed").await; }
        }
    }
    if got.is_err() && copy && r.asked.is_empty() {
        got = peer::get_online(&token, &r.id, &m.h, &temp, progress).await;
    }
    let placed = match got {
        Ok(()) => put_in_place(app, key, &r.t, m, step, &temp).await,
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_dir_all(&temp);
    placed
}

/// Add a mod that came from the host, once it's sure to be the one the session names.
async fn put_in_place(app: &AppState, key: &str, target: &str, m: &SessionMod, step: &Step, temp: &Path) -> CmdResult<()> {
    let hash = tauri::async_runtime::spawn_blocking({
        let (temp, mc) = (temp.to_path_buf(), is_mc(key));
        move || session::hash_files(&temp, mc.then(|| minecraft::files_for(&temp, None)))
    }).await.map_err(err)?;
    if hash.as_deref() != Some(m.h.as_str()) { return Err("What arrived isn't the host's version of this mod, so it wasn't added.".into()); }
    let mut data = app.data.lock().unwrap();
    let (folder, copy) = place_for(&data, key, m, step);
    if !is_mc(key) {
        let added = service::install_folder(&data, key, temp, &folder).map_err(err)?;
        if !m.s.is_empty() { data.game(key).origins.insert(added.clone(), origin_of(m, "", "mod")); }
        note_mod(&mut data, &added, copy.unwrap_or(false));
        return save(app, &data);
    }
    let kind = match minecraft::files_for(temp, None).as_slice() {
        [file] => minecraft::detect_kind(file).filter(|k| *k != "datapack"),
        _ => None,
    }.ok_or("Its file isn't a type Minecraft expects, so it was skipped.")?;
    let target = minecraft::Target::parse(target).ok_or("The session doesn't say which Minecraft version it's for.")?.id();
    let keep = data.central_dir(key).join(&folder).join(&target);
    let _ = std::fs::remove_dir_all(&keep);
    std::fs::create_dir_all(keep.parent().unwrap()).and_then(|_| std::fs::rename(temp, &keep)).map_err(err)?;
    match copy {
        Some(c) => {
            if !m.s.is_empty() || kind != "mod" { data.game(key).origins.insert(folder.clone(), origin_of(m, &target, kind)); }
            note_mod(&mut data, &folder, c);
        }
        None => { if let Some(o) = data.game(key).origins.get_mut(&folder) { o.versions.insert(target, m.v.clone()); } }
    }
    save(app, &data)
}

/// Remember how the game was, once for each folder Minecraft is played from.
fn remember_before(data: &mut State, key: &str) {
    let place = if is_mc(key) { mcinstances::current_place(data) } else { String::new() };
    let g = data.game(key);
    let before = Before { place, enabled: g.enabled.clone(), active_preset: g.active_preset.clone(), mc_target: g.mc_target.clone() };
    if let Some(s) = data.session.as_mut() {
        if !s.before.iter().any(|b| b.place == before.place) { s.before.push(before); }
    }
}

/// Turn on the session's loadout: exactly the mods that match the host's, and data packs as they were.
fn use_loadout(data: &mut State, key: &str, plan: &Plan, target: &str) {
    remember_before(data, key);
    let Some(cur) = data.session.clone() else { return };
    let packs: Vec<String> = service::list_mods(data, key).into_iter()
        .filter(|m| m.enabled && m.origin.as_ref().is_some_and(|o| o.kind == "datapack")).map(|m| m.name).collect();
    let mods: Vec<String> = plan.steps.iter().filter(|s| matches!(s.action, Action::Ready | Action::On)).filter_map(|s| s.installed.clone()).chain(packs).collect();
    let g = data.game(key);
    g.enabled = mods.clone();
    g.presets.retain(|p| p.name != cur.loadout || !p.session);
    g.presets.push(Preset {
        name: cur.loadout.clone(), mods, updated: service::now(), session: true, shared: true, by: cur.host_name.clone(),
        target: if is_mc(key) { target.into() } else { String::new() }, ..Default::default()
    });
    g.active_preset = cur.loadout;
    // Session copies the host no longer uses.
    let used: BTreeSet<String> = plan.steps.iter().filter_map(|s| s.installed.clone()).collect();
    for old in cur.copies.iter().filter(|c| !used.contains(*c)) {
        if service::remove_mod(data, key, old).is_ok() {
            if let Some(s) = data.session.as_mut() { s.copies.retain(|c| c != old); }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Synced {
    changed: Changed,
    view: Option<View>,
}

/// How far a sync is, for its progress bar.
#[derive(Debug, Clone, Serialize)]
struct Progress<'a> {
    /// Mods finished, and mods to get.
    done: usize,
    total: usize,
    name: &'a str,
    /// Whose PC it comes from, when it isn't its site.
    from: &'a str,
    /// Of this mod, in bytes. A size of 0 isn't known.
    got: u64,
    size: u64,
}

/// Get the same mods as the host: download what's missing or in another version, turn the
/// session's loadout on, and turn everything else off.
#[tauri::command]
pub async fn sync_session(app_handle: tauri::AppHandle, app: TauriState<'_, AppState>) -> CmdResult<Synced> {
    let last = Mutex::new((usize::MAX, std::time::Instant::now()));
    let changed = sync(&app, |p| {
        // Several times a second is enough to look smooth.
        let mut last = last.lock().unwrap();
        if last.0 == p.done && p.got > 0 && p.got != p.size && last.1.elapsed().as_millis() < 200 { return; }
        *last = (p.done, std::time::Instant::now());
        let _ = app_handle.emit("session-progress", p);
    }).await?;
    Ok(Synced { changed, view: check(&app).await? })
}

async fn sync(app: &AppState, progress: impl Fn(Progress) + Sync) -> CmdResult<Changed> {
    let _busy = Busy::start()?;
    let cur = current(app).filter(|c| !c.hosting).ok_or("You're not in a session.")?;
    let key = cur.key.clone();
    if !crate::current_status(&key, &app.data.lock().unwrap())?.found { return Err(format!("{} isn't installed on this PC.", game_or_err(&key)?.name)); }
    not_running(app, &key)?;
    // The newest list, in case the host changed something since.
    let mut r = session::ask(&token(app)?, &format!("/{}", cur.id), None).await?;
    remember(&r);
    let plan = plan_for(app, &key, &r).await?;
    if let Some(p) = plan.switch_problem { return Err(p); }
    if plan.switch_to.is_some() {
        let mut data = app.data.lock().unwrap();
        remember_before(&mut data, &key);
        data.game(&key).mc_target = r.t.clone();
        save(app, &data)?;
    }
    let get: Vec<&Step> = plan.steps.iter().filter(|s| s.auto).collect();
    let mut warnings = Vec::new();
    let mut friend = None;
    for (n, step) in get.iter().enumerate() {
        let tell = |from: &str, got: u64, size: u64| progress(Progress { done: n, total: get.len(), name: &step.name, from, got, size });
        tell("", 0, 0);
        // Told the host about trouble during this sync: there may be a temporary copy by now.
        if r.asked.is_empty() && remembered(&r.id).is_some_and(|x| !x.asked.is_empty()) {
            if let Ok(now) = session::ask(&token(app)?, &format!("/{}", r.id), None).await {
                if now.rev == r.rev { r = now; }
            }
        }
        let m = &r.m[step.index];
        let mut got = if step.via_host { from_host(app, &key, &r, m, step, &mut friend, &|got, size| tell(&r.host.name, got, size)).await } else { Err(String::new()) };
        if got.is_err() && step.from_site {
            tell("", 0, 0);
            got = get_mod(app, &key, &r.t, m, step, &|got, size| tell("", got, size)).await;
        }
        if let Err(e) = got {
            applog::error("session", &format!("{}: {e}", step.name));
            warnings.push(format!("{}: {e}", step.name));
        }
    }
    if let Some(f) = friend { f.close().await; }
    let plan = plan_for(app, &key, &r).await?;
    let mut data = app.data.lock().unwrap();
    use_loadout(&mut data, &key, &plan, &r.t);
    applog::info("session", &format!("{key}: synced, {} of {} mods match", plan.steps.iter().filter(|s| matches!(s.action, Action::Ready | Action::On)).count(), r.m.len()));
    finish(app, &mut data, &key, warnings)
}

// Leaving

/// Leave the session (for the host, end it) and put your own mods back as they were. `keep`
/// keeps mods you didn't have before, turned off.
#[tauri::command]
pub async fn leave_session(keep: bool, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    leave(&app, keep).await
}

async fn leave(app: &AppState, keep: bool) -> CmdResult<Changed> {
    let _busy = Busy::start()?;
    let cur = current(app).ok_or("You're not in a session.")?;
    if !cur.hosting && !cur.before.is_empty() { not_running(app, &cur.key)?; }
    if let Some(token) = session_token(app) {
        match session::ask(&token, &format!("/{}/leave", cur.id), Some(serde_json::json!({}))).await {
            Ok(_) | Err(Problem::Gone | Problem::Removed) => {}
            // Friends would go on seeing a session its host thinks has ended.
            Err(p) if cur.hosting && p != Problem::SignIn => return Err(p.into()),
            Err(p) => applog::info("session", &format!("Couldn't tell modnip.app: {}", String::from(p))),
        }
    }
    if cur.hosting { peer::close().await; }
    *REMOTE.lock().unwrap() = None;
    let mut data = app.data.lock().unwrap();
    let warnings = put_back(&mut data, keep);
    applog::info("session", &format!("{}: left the session", cur.key));
    finish(app, &mut data, &cur.key, warnings)
}

/// Take down the session's loadout and copies, and turn your own mods back on.
fn put_back(data: &mut State, keep: bool) -> Vec<String> {
    let Some(cur) = data.session.take() else { return Vec::new() };
    let key = cur.key.as_str();
    let mut warnings = Vec::new();
    let gone: Vec<&String> = cur.copies.iter().chain(cur.added.iter().filter(|_| !keep)).collect();
    let here = if is_mc(key) { mcinstances::current_place(data) } else { String::new() };
    let g = data.game(key);
    let loadouts: Vec<String> = g.presets.iter().filter(|p| !p.session).map(|p| p.name.clone()).collect();
    for b in &cur.before {
        let active = if loadouts.contains(&b.active_preset) { b.active_preset.clone() } else { String::new() };
        // Only where the session's loadout is still in use: if you've switched since, that stays.
        if b.place == here {
            if g.active_preset == cur.loadout {
                (g.enabled, g.active_preset, g.mc_target) = (b.enabled.clone(), active, b.mc_target.clone());
            }
        } else if let Some(p) = g.mc_places.get_mut(&b.place).filter(|p| p.active_preset == cur.loadout) {
            (p.enabled, p.active_preset, p.mc_target) = (b.enabled.clone(), active, b.mc_target.clone());
        }
    }
    g.presets.retain(|p| !p.session);
    if g.active_preset == cur.loadout && !loadouts.contains(&cur.loadout) { g.active_preset.clear(); }
    for name in gone {
        if let Err(e) = service::remove_mod(data, key, name) { warnings.push(format!("Couldn't delete the session's copy of {name}: {e}")); }
    }
    warnings
}

// Mods downloaded by hand while in a session

/// A mod being added by hand that the session is waiting for.
pub struct Slot {
    pub folder: String,
    copy: bool,
    m: SessionMod,
}

/// Is this download one of the host's exact files, still missing here? Then it goes beside your
/// own version instead of replacing it. `is_file` picks the session's mod by its file.
pub fn slot(data: &State, key: &str, source: &str, id: &str, is_file: impl Fn(&SessionMod) -> bool) -> Option<Slot> {
    let cur = data.session.as_ref().filter(|s| s.key == key && !s.hosting)?;
    let r = remembered(&cur.id)?;
    let id = session::mod_id(source, id);
    let index = r.m.iter().position(|m| m.s == source && m.i.eq_ignore_ascii_case(&id) && is_file(m))?;
    let have = hashed(installed(data, key, &r.t));
    let plan = session::plan(&r.m, &have, is_mc(key), None, |_| Ok(()));
    let step = &plan.steps[index];
    if !matches!(step.action, Action::Install | Action::Change) { return None; }
    let (folder, copy) = place_for(data, key, &r.m[index], step);
    Some(Slot { folder, copy: copy?, m: r.m[index].clone() })
}

/// Same, by the file's name (with or without the " (1)" a browser added).
pub fn slot_for_file(data: &State, key: &str, source: &str, id: &str, file: &str) -> Option<Slot> {
    let file = downloads::original_name(file);
    slot(data, key, source, id, |m| !m.file_name.is_empty() && m.file_name.eq_ignore_ascii_case(&file))
}

impl Slot {
    /// Record it once it's in place. It's turned on by the next sync.
    pub fn fill(&self, data: &mut State, key: &str) {
        let target = if is_mc(key) { service::mc_target(data, key).map(|t| t.id()).unwrap_or_default() } else { String::new() };
        data.game(key).origins.insert(self.folder.clone(), origin_of(&self.m, &target, "mod"));
        note_mod(data, &self.folder, self.copy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(root: &Path) -> State {
        let mut s = State { central_root: root.to_string_lossy().into(), ..Default::default() };
        for (name, version) in [("Jotunn", "2.19.0"), ("Shiny", "1.0.0")] {
            add(&mut s, name, version);
        }
        let g = s.game("valheim");
        g.enabled = vec!["Jotunn".into(), "Shiny".into()];
        g.presets.push(Preset { name: "Mine".into(), mods: g.enabled.clone(), ..Default::default() });
        g.active_preset = "Mine".into();
        s.session = Some(Current { id: "Ab3dEf6hIj".into(), key: "valheim".into(), host_name: "Ann".into(), loadout: "Session with Ann".into(), ..Default::default() });
        s
    }

    fn add(s: &mut State, folder: &str, version: &str) {
        let dir = s.central_dir("valheim").join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mod.dll"), format!("{folder} {version}")).unwrap();
        let name = folder.split(' ').next().unwrap();
        s.game("valheim").origins.insert(folder.into(), Origin { source: "thunderstore".into(), id: format!("A-{name}"), version: version.into(), ..Default::default() });
    }

    fn host(list: &[(&str, &str)]) -> Vec<SessionMod> {
        list.iter().map(|(n, v)| SessionMod { s: "thunderstore".into(), sg: "valheim".into(), i: format!("A-{n}"), v: (*v).into(), n: (*n).into(), ..Default::default() }).collect()
    }

    fn compare(s: &State, mods: &[SessionMod]) -> Plan {
        session::plan(mods, &hashed(installed(s, "valheim", "")), false, None, |_| Ok(()))
    }

    /// Do what a sync does, with made-up downloads.
    fn sync_to(s: &mut State, mods: &[SessionMod]) {
        for step in compare(s, mods).steps.iter().filter(|x| x.auto) {
            let m = &mods[step.index];
            let (folder, copy) = place_for(s, "valheim", m, step);
            add(s, &folder, &m.v);
            s.game("valheim").origins.insert(folder.clone(), origin_of(m, "", "mod"));
            note_mod(s, &folder, copy.unwrap());
        }
        let plan = compare(s, mods);
        use_loadout(s, "valheim", &plan, "");
        assert!(compare(s, mods).ready, "{:?}", compare(s, mods));
    }

    #[test]
    fn syncing_and_leaving_puts_everything_back() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = state(tmp.path());
        let before = (s.game("valheim").enabled.clone(), s.game("valheim").origins.clone());
        sync_to(&mut s, &host(&[("Jotunn", "2.20.0"), ("NewMod", "1.0.0")]));
        let g = s.game("valheim").clone();
        assert_eq!(g.enabled, ["Jotunn (session)", "NewMod"]);
        assert_eq!(g.active_preset, "Session with Ann");
        assert_eq!(g.origins["Jotunn"].version, "2.19.0", "your own version isn't touched");
        assert_eq!(s.session.as_ref().unwrap().copies, ["Jotunn (session)"]);
        assert_eq!(s.session.as_ref().unwrap().added, ["NewMod"]);
        assert_eq!(session::borrowed(&s, "valheim").len(), 2);

        // The host updates one mod and drops the other: the copy is replaced where it is.
        sync_to(&mut s, &host(&[("Jotunn", "2.21.0")]));
        assert_eq!(s.game("valheim").enabled, ["Jotunn (session)"]);
        assert_eq!(s.session.as_ref().unwrap().copies, ["Jotunn (session)"]);

        assert!(put_back(&mut s, false).is_empty());
        let g = s.game("valheim").clone();
        assert_eq!((g.enabled, g.origins), before);
        assert_eq!(g.active_preset, "Mine");
        assert_eq!(g.presets.len(), 1);
        assert_eq!(service::mod_names(&s, "valheim"), ["Jotunn", "Shiny"]);
        assert!(s.session.is_none());
    }

    #[test]
    fn the_host_going_back_to_your_version_uses_yours() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = state(tmp.path());
        sync_to(&mut s, &host(&[("Jotunn", "2.20.0")]));
        sync_to(&mut s, &host(&[("Jotunn", "2.19.0")]));
        assert_eq!(s.game("valheim").enabled, ["Jotunn"]);
        assert!(s.session.as_ref().unwrap().copies.is_empty(), "the copy isn't needed any more");
        assert_eq!(service::mod_names(&s, "valheim"), ["Jotunn", "Shiny"]);
    }

    #[test]
    fn leaving_can_keep_new_mods_and_respects_a_loadout_you_switched_to() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = state(tmp.path());
        sync_to(&mut s, &host(&[("Jotunn", "2.20.0"), ("NewMod", "1.0.0")]));
        s.game("valheim").presets.push(Preset { name: "Other".into(), mods: vec!["Shiny".into()], ..Default::default() });
        service::use_preset(&mut s, "valheim", "Other").unwrap();
        put_back(&mut s, true);
        assert_eq!(s.game("valheim").active_preset, "Other");
        assert_eq!(s.game("valheim").enabled, ["Shiny"]);
        assert_eq!(service::mod_names(&s, "valheim"), ["Jotunn", "NewMod", "Shiny"]);
    }

    #[test]
    fn a_download_for_the_session_goes_beside_your_own_version() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = state(tmp.path());
        s.session.as_mut().unwrap().id = "SlotTest01".into();
        s.game("valheim").origins.insert("Shiny".into(), Origin { source: "nexus".into(), id: "7".into(), version: "1.0".into(), ..Default::default() });
        let m = SessionMod { s: "nexus".into(), sg: "valheim".into(), i: "7".into(), f: "99".into(), v: "2.0".into(), file_name: "Shiny-7-2-0-1.zip".into(), n: "Shiny".into(), ..Default::default() };
        remember(&Remote { id: "SlotTest01".into(), g: "valheim".into(), m: vec![m], ..Default::default() });
        assert!(slot(&s, "valheim", "nexus", "7", |m| m.f == "98").is_none(), "another file of the same mod");
        let slot = slot_for_file(&s, "valheim", "nexus", "7", "Shiny-7-2-0-1 (1).zip").unwrap();
        assert_eq!(slot.folder, "Shiny (session)");
        add(&mut s, "Shiny (session)", "2.0");
        slot.fill(&mut s, "valheim");
        assert_eq!(s.game("valheim").origins["Shiny (session)"].file, "99");
        assert_eq!(s.session.as_ref().unwrap().copies, ["Shiny (session)"]);
        assert!(slot_for_file(&s, "valheim", "nexus", "7", "Shiny-7-2-0-1.zip").is_none(), "already have it");
    }

    /// Two people on a copy of modnip.app running on this PC (MODNIP_SITE, with the sign-ins
    /// MODNIP_HOST and MODNIP_FRIEND), with real Modrinth mods. Run by hand.
    #[tokio::test]
    #[ignore]
    async fn a_minecraft_session_live() {
        let tmp = tempfile::tempdir().unwrap();
        let person = |who: &str, token: &str| {
            let mc = tmp.path().join(who).join(".minecraft");
            std::fs::create_dir_all(mc.join("mods")).unwrap();
            std::fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
            let mut data = State { central_root: tmp.path().join(who).join("store").to_string_lossy().into(), ..Default::default() };
            let g = data.game(minecraft::KEY);
            g.install_dir = mc.to_string_lossy().into();
            g.mc_target = "1.21.1-fabric".into();
            let keys = [(crate::account::SESSION_KEY.to_string(), std::env::var(token).unwrap())].into_iter().collect();
            let app = AppState {
                path: tmp.path().join(who).join("state.json"), keys_path: tmp.path().join(who).join("keys.dat"),
                data: Mutex::new(data), keys: Mutex::new(keys), nexus_premium: Mutex::new(false),
                syncing: AtomicBool::new(false), pending_link: Mutex::new(None), pending_update: Mutex::new(None),
            };
            (app, mc.join("mods"))
        };
        let jars = |dir: &Path| {
            let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            v.sort();
            v
        };
        let mc = minecraft::KEY;
        let (host, host_mods) = person("host", "MODNIP_HOST");
        let (friend, friend_mods) = person("friend", "MODNIP_FRIEND");
        // The host has Sodium, and an older Lithium than the friend.
        crate::install_mc(&host, mc, "modrinth", "AANobbMI", "Sodium").await.unwrap();
        crate::install_mc(&friend, mc, "modrinth", "gvQqBUqZ", "Lithium").await.unwrap();
        crate::install_mc(&friend, mc, "modrinth", "mOgUt4GM", "Mod Menu").await.unwrap();
        let newest = jars(&friend_mods);
        let all = platforms::modrinth_get("/project/gvQqBUqZ/version?loaders=%5B%22fabric%22%5D&game_versions=%5B%221.21.1%22%5D").await.unwrap();
        let old = all.as_array().unwrap().last().unwrap().clone();
        let old_m = SessionMod { s: "modrinth".into(), sg: "minecraft".into(), i: "gvQqBUqZ".into(), f: platforms::s(&old["id"]), v: platforms::s(&old["version_number"]), n: "Lithium".into(), ..Default::default() };
        let step = session::plan(std::slice::from_ref(&old_m), &[], true, None, |_| Ok(())).steps.remove(0);
        get_mod(&host, mc, "1.21.1-fabric", &old_m, &step, &|_, _| {}).await.unwrap();
        {
            let mut data = host.data.lock().unwrap();
            service::set_enabled(&mut data, mc, "Lithium", true);
            finish(&host, &mut data, mc, Vec::new()).unwrap();
        }

        let v = start(&host, mc.into(), false).await.unwrap();
        assert!(v.hosting && v.by_hand.is_empty() && v.mods == 2, "{v:?}");
        assert!(remembered(&v.id).unwrap().m.iter().all(|m| !m.f.is_empty()), "every file was found on Modrinth");
        // Sending is on from the start, and comes before Modrinth.
        let s = check(&host).await.unwrap().unwrap().sharing.unwrap();
        assert_eq!((s.direct, s.shared, s.to_copy), (true, 2, 0));
        let plan = join(&friend, v.id.clone()).await.unwrap().plan.unwrap();
        println!("{plan:#?}");
        assert!(plan.steps.iter().all(|s| s.via_host && s.from_site));
        assert_eq!(plan.extras, ["Fabric API", "Mod Menu", "Text Placeholder API"], "with what Mod Menu needs");
        let from = Mutex::new(BTreeSet::new());
        let note = |p: Progress| { if p.got > 0 { from.lock().unwrap().insert(p.from.to_string()); } };
        assert!(sync(&friend, note).await.unwrap().warnings.is_empty());
        assert_eq!(jars(&friend_mods), jars(&host_mods));
        assert_eq!(std::mem::take(&mut *from.lock().unwrap()), BTreeSet::from(["Ann".to_string()]));
        assert_ne!(jars(&friend_mods), newest);
        let v = check(&friend).await.unwrap().unwrap();
        assert!(v.plan.as_ref().unwrap().ready && v.members.iter().all(|m| m.ready), "{v:?}");

        // The host turns Sodium off: sent once it has settled, and the friend has one too many.
        {
            let mut data = host.data.lock().unwrap();
            service::set_enabled(&mut data, mc, "Sodium", false);
            finish(&host, &mut data, mc, Vec::new()).unwrap();
        }
        check(&host).await.unwrap();
        let v = check(&host).await.unwrap().unwrap();
        assert_eq!(v.mods, 1);
        assert!(!v.members.iter().any(|m| !m.host && m.ready));
        let plan = check(&friend).await.unwrap().unwrap().plan.unwrap();
        assert!(!plan.ready && plan.extras == ["Sodium"], "{plan:?}");
        sync(&friend, |_| {}).await.unwrap();
        assert_eq!(jars(&friend_mods), jars(&host_mods));

        // Leaving brings the friend's own versions back, and the host ending it is noticed.
        leave(&friend, false).await.unwrap();
        assert_eq!(jars(&friend_mods), newest);
        let id = current(&host).unwrap().id;
        join(&friend, id.clone()).await.unwrap();
        // The host's PC can't be reached now, so it comes from Modrinth without bothering the host.
        *peer::ADDRESSES.lock().unwrap() = vec![([127, 0, 0, 1], 9).into()];
        assert!(sync(&friend, note).await.unwrap().warnings.is_empty());
        assert_eq!(jars(&friend_mods), jars(&host_mods));
        assert!(from.lock().unwrap().contains("") && !from.lock().unwrap().contains("Ann"));
        assert!(check(&host).await.unwrap().unwrap().sharing.unwrap().trouble.is_empty());
        leave(&host, true).await.unwrap();
        assert!(check(&friend).await.unwrap().unwrap().ended);
        leave(&friend, true).await.unwrap();
        assert!(join(&friend, id).await.is_err_and(|e| e.contains("ended")));
    }

    #[tokio::test]
    async fn a_mod_from_the_host_goes_beside_yours_and_must_be_the_right_one() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = state(&tmp.path().join("store"));
        s.game("valheim").origins.remove("Shiny"); // your own, added from a zip
        let app = AppState {
            path: tmp.path().join("state.json"), keys_path: tmp.path().join("keys.dat"), data: Mutex::new(s), keys: Mutex::new(Default::default()),
            nexus_premium: Mutex::new(false), syncing: AtomicBool::new(false), pending_link: Mutex::new(None), pending_update: Mutex::new(None),
        };
        let theirs = tmp.path().join("theirs");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("mod.dll"), "the host's Shiny").unwrap();
        let hash = session::hash_files(&theirs, None).unwrap();
        let m = |h: &str| SessionMod { n: "Shiny".into(), h: h.into(), ..Default::default() };
        let share = |online, files: Vec<String>| Some(Share { o: vec![hash.clone()], online, files, ..Default::default() });
        let mut r = Remote { id: "Ab3dEf6hIj".into(), g: "valheim".into(), m: vec![m(&hash)], ..Default::default() };
        assert!(!plan_for(&app, "valheim", &r).await.unwrap().steps[0].auto);
        r.share = share(false, Vec::new());
        assert!(!plan_for(&app, "valheim", &r).await.unwrap().steps[0].auto, "the host is offline and there's no copy");
        r.share = share(false, vec![hash.clone()]);
        assert!(plan_for(&app, "valheim", &r).await.unwrap().steps[0].via_host);
        r.share = share(true, Vec::new());
        let step = plan_for(&app, "valheim", &r).await.unwrap().steps.remove(0);
        assert!(step.auto && step.via_host && step.action == Action::Host);

        assert!(put_in_place(&app, "valheim", "", &m(&"0".repeat(64)), &step, &theirs).await.is_err());
        put_in_place(&app, "valheim", "", &r.m[0], &step, &theirs).await.unwrap();
        let mut s = app.data.lock().unwrap();
        assert_eq!(service::mod_names(&s, "valheim"), ["Jotunn", "Shiny", "Shiny (session)"]);
        assert_eq!(std::fs::read_to_string(s.central_dir("valheim").join("Shiny/mod.dll")).unwrap(), "Shiny 1.0.0");
        put_back(&mut s, true);
        assert_eq!(service::mod_names(&s, "valheim"), ["Jotunn", "Shiny"]);
    }

    #[test]
    fn nexus_mods_are_only_shared_once_confirmed() {
        let m = |s: &str, i: &str| SessionMod { s: s.into(), i: i.into(), h: "a".repeat(64), ..Default::default() };
        let on = Sharing { direct: true, ..Default::default() };
        assert!(on.allows(&m("thunderstore", "A-B")) && on.allows(&m("", "")));
        assert!(!on.allows(&m("nexus", "7")));
        let confirmed = Sharing { nexus: vec!["7".into()], ..on.clone() };
        assert!(confirmed.allows(&m("nexus", "7")));
        assert!(!confirmed.allows(&m("nexus", "8")), "one added later has to be confirmed too");
        assert!(!Sharing { nexus: vec!["7".into()], ..Default::default() }.allows(&m("nexus", "7")), "sharing is off");
    }

    /// Hand-added mods, from the host's PC and from the copy on modnip.app. Run by hand, like the one above.
    #[tokio::test]
    #[ignore]
    async fn files_from_the_host_live() {
        let tmp = tempfile::tempdir().unwrap();
        let person = |who: &str, token: &str| {
            let mc = tmp.path().join(who).join(".minecraft");
            std::fs::create_dir_all(mc.join("mods")).unwrap();
            std::fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
            let mut data = State { central_root: tmp.path().join(who).join("store").to_string_lossy().into(), ..Default::default() };
            let g = data.game(minecraft::KEY);
            g.install_dir = mc.to_string_lossy().into();
            g.mc_target = "1.21.1-fabric".into();
            let keys = [(crate::account::SESSION_KEY.to_string(), std::env::var(token).unwrap())].into_iter().collect();
            let app = AppState {
                path: tmp.path().join(who).join("state.json"), keys_path: tmp.path().join(who).join("keys.dat"),
                data: Mutex::new(data), keys: Mutex::new(keys), nexus_premium: Mutex::new(false),
                syncing: AtomicBool::new(false), pending_link: Mutex::new(None), pending_update: Mutex::new(None),
            };
            (app, mc.join("mods"))
        };
        let mc = minecraft::KEY;
        let (host, _) = person("host", "MODNIP_HOST");
        let (friend, friend_mods) = person("friend", "MODNIP_FRIEND");
        // Bigger than one part of a temporary copy, and different every time.
        let seed = service::now();
        let bytes = |n: u64, len: usize| -> Vec<u8> { (0..len as u64).map(|i| ((i * 31 + (i >> 9) * n) ^ seed) as u8).collect() };
        let add = |name: &str, bytes: &[u8]| {
            let mut data = host.data.lock().unwrap();
            let keep = data.central_dir(mc).join(name).join("1.21.1-fabric");
            std::fs::create_dir_all(&keep).unwrap();
            std::fs::write(keep.join(format!("{name}.jar")), bytes).unwrap();
            service::set_enabled(&mut data, mc, name, true);
        };
        add("Big one", &bytes(3, 70 << 20));
        add("Small one", &bytes(5, 1000));
        let v = start(&host, mc.into(), false).await.unwrap();
        let id = v.id.clone();
        let plan = join(&friend, id.clone()).await.unwrap().plan.unwrap();
        assert!(plan.steps.iter().all(|s| s.action == Action::Host && !s.auto), "{plan:?}");

        // Straight from the host's PC, which hasn't heard of the friend's yet.
        let s = share_files(&host, true, false).await.unwrap().unwrap().sharing.unwrap();
        assert_eq!((s.shared, s.copied), (2, 0));
        let v = check(&friend).await.unwrap().unwrap();
        assert!(v.plan.as_ref().unwrap().steps.iter().all(|s| s.via_host), "{v:?}");
        let began = std::time::Instant::now();
        let last = Mutex::new((0, 0));
        let changed = sync(&friend, |p| {
            assert!(p.done < p.total && p.got <= p.size.max(p.got));
            if p.name == "Big one" && p.got > 0 { assert_eq!(p.from, "Ann"); *last.lock().unwrap() = (p.got, p.size); }
        }).await.unwrap();
        println!("direct: {:?}", began.elapsed());
        let (got, size) = *last.lock().unwrap();
        assert!(got == size && size > 70 << 20, "{got} of {size}");
        assert!(changed.warnings.is_empty(), "{:?}", changed.warnings);
        assert!(check(&friend).await.unwrap().unwrap().plan.unwrap().ready);
        assert_eq!(std::fs::read(friend_mods.join("Big one.jar")).unwrap(), bytes(3, 70 << 20));
        leave(&friend, false).await.unwrap();
        assert!(!friend_mods.join("Big one.jar").exists());

        // The host's PC can't be reached any more. The host hears it, and only then can keep copies.
        let s = check(&host).await.unwrap().unwrap().sharing.unwrap();
        assert!(!s.space && s.trouble.is_empty() && !s.online);
        join(&friend, id.clone()).await.unwrap();
        // First it's only slow: the host hears that while the mod is still on its way.
        peer::SLOWLY.store(true, Ordering::SeqCst);
        let heard = async {
            for _ in 0..35 {
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                let s = check(&host).await.unwrap().unwrap().sharing.unwrap();
                if s.space && s.trouble.first().is_some_and(|t| t.why == "slow") { return true; }
            }
            false
        };
        tokio::select! {
            heard = heard => assert!(heard),
            r = sync(&friend, |_| {}) => panic!("not slow: {:?}", r.map(|c| c.warnings)),
        }
        peer::SLOWLY.store(false, Ordering::SeqCst);
        *peer::ADDRESSES.lock().unwrap() = vec![([127, 0, 0, 1], 9).into()];
        let changed = sync(&friend, |_| {}).await.unwrap();
        assert_eq!(changed.warnings.len(), 2, "{:?}", changed.warnings);
        let v = check(&friend).await.unwrap().unwrap();
        assert!(v.asked == "failed" && !v.copy_ready);
        let s = check(&host).await.unwrap().unwrap().sharing.unwrap();
        assert!(s.space && s.trouble.len() == 1 && s.trouble[0].why == "failed", "{s:?}");
        keep_copies(&host, true).await.unwrap();
        let mut copied = 0;
        for _ in 0..60 {
            let s = check(&host).await.unwrap().unwrap().sharing.unwrap();
            assert!(s.problem.is_none(), "{:?}", s.problem);
            copied = s.copied;
            if copied == 2 { break; }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        assert_eq!(copied, 2);
        assert!(check(&friend).await.unwrap().unwrap().copy_ready);
        let changed = sync(&friend, |_| {}).await.unwrap();
        assert!(changed.warnings.is_empty(), "{:?}", changed.warnings);
        assert!(check(&friend).await.unwrap().unwrap().plan.unwrap().ready);
        leave(&friend, false).await.unwrap();

        // Not shared any more: the copies are gone and nothing can be had.
        share_files(&host, false, false).await.unwrap();
        let plan = join(&friend, id).await.unwrap().plan.unwrap();
        assert!(plan.steps.iter().all(|s| !s.auto));

        // Removed while a mod is on its way: it stops, and the link doesn't let them back in.
        share_files(&host, true, false).await.unwrap();
        check(&friend).await.unwrap();
        peer::SLOWLY.store(true, Ordering::SeqCst);
        let began = std::time::Instant::now();
        let removing = async {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            let v = check(&host).await.unwrap().unwrap();
            let p = v.members.iter().find(|m| !m.host).unwrap().p.clone();
            assert!(v.members.iter().all(|m| m.host == m.p.is_empty()));
            assert_eq!(remove(&host, &p).await.unwrap().unwrap().count, 1);
        };
        let got = Mutex::new(0);
        let (changed, ()) = tokio::join!(sync(&friend, |p| { if p.name == "Big one" { *got.lock().unwrap() = p.got; } }), removing);
        peer::SLOWLY.store(false, Ordering::SeqCst);
        assert!(*got.lock().unwrap() > 0, "it had started");
        assert_eq!(changed.unwrap().warnings.len(), 2);
        assert!(began.elapsed().as_secs() < 40 && !friend_mods.join("Big one.jar").exists());
        let v = check(&friend).await.unwrap().unwrap();
        assert!(v.removed && v.ended && v.problem.is_none(), "{v:?}");
        leave(&friend, false).await.unwrap();
        assert!(join(&friend, v.id).await.is_err_and(|e| e.contains("removed you")));
        assert_eq!(check(&host).await.unwrap().unwrap().count, 1);
        leave(&host, true).await.unwrap();
    }
}
