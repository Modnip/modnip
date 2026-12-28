// Matches finished downloads to the mod page they came from, and tells Modnip, so it can
// add the file to the right game. The download itself is the browser's, started by the
// person on the site: nothing here downloads or skips a site's wait.

if (typeof modPage === "undefined" && typeof importScripts === "function") importScripts("mods.js");
const api = globalThis.browser ?? globalThis.chrome;
const store = api.storage.session ?? api.storage.local;
const KEEP_FOR = 30 * 60 * 1000;

/** Recently visited mod pages, newest first. */
async function recent() {
  const { recent = [] } = await store.get("recent");
  return recent.filter((r) => Date.now() - r.at < KEEP_FOR);
}

// Modnip's read-only service on this PC: whether mods are installed, for badges and the button.
const MODNIP = "http://127.0.0.1:47683";
// Tells Modnip which version of the extension is asking, for Settings → Browser extension.
const HELLO = { "X-Modnip-Extension": api.runtime.getManifest().version };
let offlineUntil = 0;

async function lookup(urls) {
  if (!Array.isArray(urls) || !urls.length || Date.now() < offlineUntil) return null;
  try {
    const res = await fetch(`${MODNIP}/v1/lookup`, {
      method: "POST", headers: { "Content-Type": "application/json", ...HELLO },
      body: JSON.stringify({ urls: urls.slice(0, 300).map(String) }), signal: AbortSignal.timeout(3000),
    });
    if (!res.ok) throw new Error(String(res.status));
    return await res.json();
  } catch {
    offlineUntil = Date.now() + 15000; // Modnip isn't running: don't keep asking
    return null;
  }
}

/** The games set up in Modnip, for the sites you add. */
async function modnipGames() {
  try {
    const res = await fetch(`${MODNIP}/v1/games`, { method: "POST", headers: HELLO, signal: AbortSignal.timeout(3000) });
    return res.ok ? await res.json() : null;
  } catch { return null; }
}

/** Whether Modnip is open, its version, and the newest extension version it knows of; null if it isn't open.
 *  Sent as a POST: browsers leave the Origin out of an extension's GET, and Modnip up to 0.12.0's
 *  December nightlies refuses requests without one. */
async function modnipStatus() {
  try {
    const res = await fetch(`${MODNIP}/v1/ping`, { method: "POST", headers: HELLO, signal: AbortSignal.timeout(3000) });
    const body = await res.json().catch(() => null);
    if (res.ok) return body;
    if (body?.error === "off") return { off: true }; // open, but turned off in its Settings
    return res.status === 404 ? {} : null; // those older versions only answer a GET here, but they're open
  } catch { return null; }
}

/** Your sites (from the popup) and the ones built in, each with the games its downloads can go to. */
async function allSites() {
  const { sites = [] } = await api.storage.local.get("sites");
  // Sites saved before a site could have several games had one.
  const yours = sites.map((s) => ({ ...s, games: s.games ?? (s.game ? [s.game] : []) })).filter((s) => s.games.length);
  return [...yours, ...BUILT_IN_SITES.filter((b) => !yours.some((s) => s.host === b.host))];
}

/** A site you added in the popup (or a built-in one), matching a download's address or the page it came from. */
async function yourSite(...urls) {
  const sites = await allSites();
  for (const url of urls) {
    let host = "";
    try { host = new URL(url).hostname.toLowerCase(); } catch { continue; }
    const s = sites.find((s) => host === s.host || host.endsWith(`.${s.host}`));
    if (s) return s;
  }
  return null;
}

/** The address of a page without its query or anchor, to remember choices per mod. */
function pageKey(url) {
  try { const u = new URL(url); return `${u.origin}${u.pathname}`.replace(/\/$/, ""); } catch { return ""; }
}

/** The open tab a download came from, on that site. */
async function tabOn(site, referrer) {
  const tabs = await api.tabs.query({ url: [`https://${site.host}/*`, `https://*.${site.host}/*`] }).catch(() => []);
  const key = pageKey(referrer);
  return tabs.find((t) => key && pageKey(t.url ?? "") === key) ?? tabs.find((t) => t.active) ?? tabs[0] ?? null;
}

/** A download from one of your sites: straight to its game, or, for a site with several games,
 *  to the one the page says it's for, the one you picked before for this mod, or ask. */
async function sendSiteDownload(site, file, referrer) {
  const name = file.replace(/\.(zip|7z)$/i, "");
  let games = site.games;
  if (games.length > 1) {
    const key = `pick:${pageKey(referrer)}`;
    const picked = (await api.storage.local.get(key))[key];
    if (Array.isArray(picked) && picked.length) games = picked;
    else {
      const tab = await tabOn(site, referrer);
      const names = Object.fromEntries(((await modnipGames()) ?? []).map((g) => [g.key, g.name]));
      const msg = { type: "pick-game", games: games.map((k) => ({ key: k, name: names[k] ?? k })), file, name, page: referrer || "", remember: key };
      if (tab?.id != null && await api.tabs.sendMessage(tab.id, msg).catch(() => false)) return; // the page asks or decides
    }
  }
  await sendToModnip(siteDownloadLink(games, file, name, referrer), null); // Modnip asks if there's more than one
}

api.runtime.onMessage.addListener((msg, sender, reply) => {
  if (msg?.type === "lookup") { lookup(msg.urls).then(reply); return true; }
  if (msg?.type === "games") { modnipGames().then(reply); return true; }
  if (msg?.type === "status") { modnipStatus().then(reply); return true; }
  if (msg?.type !== "mod-page" || !msg.mod) return;
  (async () => {
    const list = (await recent()).filter((r) => r.mod.page !== msg.mod.page);
    list.unshift({ mod: msg.mod, title: String(msg.title ?? ""), at: Date.now(), tabId: sender.tab?.id ?? null });
    await store.set({ recent: list.slice(0, 20) });
  })();
});

/** Which site a download's address is from (sites serve files from their own file servers). */
function siteOf(url) {
  let host = "";
  try { host = new URL(url).hostname.toLowerCase(); } catch { return null; }
  if (host.includes("nexus")) return "nexus";
  if (host.includes("forgecdn") || host.includes("curseforge")) return "curseforge";
  if (host.includes("thunderstore")) return "thunderstore";
  return null;
}

/** "Mod Name at Stardew Valley Nexus - Mods and community" → "Mod Name". */
function modName(title) {
  return title.split(/ at .+ Nexus| - | \| /)[0].trim().slice(0, 120);
}

async function sendToModnip(link, tabId) {
  if (tabId != null) {
    try { await api.tabs.sendMessage(tabId, { type: "open-link", link }); return; } catch { /* tab closed or left the site */ }
  }
  const [tab] = await api.tabs.query({ active: true, lastFocusedWindow: true });
  if (tab?.id != null) {
    try { await api.tabs.sendMessage(tab.id, { type: "open-link", link }); return; } catch { /* not a mod site */ }
    await api.tabs.update(tab.id, { url: link });
  }
}

/** Ask on the page whether to send a download to Modnip; false if no page could ask. */
async function askOnPage(tabId, msg) {
  const tabs = [];
  if (tabId != null) tabs.push(tabId);
  const [active] = await api.tabs.query({ active: true, lastFocusedWindow: true });
  if (active?.id != null && active.id !== tabId) tabs.push(active.id);
  for (const id of tabs) {
    try { if (await api.tabs.sendMessage(id, msg)) return true; } catch { /* no mod site open there */ }
  }
  return false;
}

api.downloads.onChanged.addListener(async (delta) => {
  if (delta.state?.current !== "complete") return;
  const { sendDownloads = true } = await api.storage.local.get("sendDownloads");
  if (!sendDownloads) return;
  const [item] = await api.downloads.search({ id: delta.id });
  if (!item) return;
  const file = String(item.filename ?? "").split(/[\\/]/).pop();
  if (!file || !isModFile(file)) return;
  const pages = await recent();
  // The page it was downloaded from, or the latest mod page from the same site.
  let entry = null;
  const from = modPage(item.referrer ?? "");
  if (from) entry = pages.find((r) => r.mod.page === from.page) ?? { mod: from, title: "", tabId: null };
  else {
    const site = siteOf(item.finalUrl || item.url) ?? siteOf(item.referrer ?? "");
    if (site) entry = pages.find((r) => r.mod.site === site) ?? null;
  }
  if (!entry) {
    // A site you added: its downloads go to the game you picked for it.
    const site = await yourSite(item.referrer ?? "", item.finalUrl || item.url);
    if (site) await sendSiteDownload(site, file, item.referrer ?? "");
    return;
  }
  if (entry.mod.site === "modrinth") return;
  const name = modName(entry.title) || file;
  const link = modnipLink("download", entry.mod.page, { file, name });
  // Each site: ask the first time, then always or never, as chosen (changeable in the popup).
  const pref = (await api.storage.local.get(`send:${entry.mod.site}`))[`send:${entry.mod.site}`];
  if (pref === "never") return;
  if (pref !== "always" && await askOnPage(entry.tabId, { type: "ask-send", site: entry.mod.site, name, link })) return;
  await sendToModnip(link, entry.tabId);
});
