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

api.runtime.onMessage.addListener((msg, sender) => {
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
  if (!entry || entry.mod.site === "modrinth") return;
  const name = modName(entry.title) || file;
  await sendToModnip(modnipLink("download", entry.mod.page, { file, name }), entry.tabId);
});
