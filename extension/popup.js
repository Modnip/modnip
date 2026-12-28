const api = globalThis.browser ?? globalThis.chrome;
for (const id of ["showButton", "showBadges", "sendDownloads"]) {
  const box = document.getElementById(id);
  api.storage.local.get(id).then((v) => { box.checked = v[id] ?? true; });
  box.addEventListener("change", () => api.storage.local.set({ [id]: box.checked }));
}

// Firefox can leave the extension's own sites unapproved: ask for them here.
// (Chrome and Edge approve them on install, so this stays hidden there.)
const needed = (api.runtime.getManifest().host_permissions ?? []).filter((o) => o.startsWith("https://"));
const access = document.getElementById("access");
api.permissions?.contains({ origins: needed }).then((ok) => { access.hidden = ok; }).catch(() => {});
document.getElementById("allow").addEventListener("click", async () => {
  // Must be called straight from the click, before anything else is awaited.
  const ok = await api.permissions.request({ origins: needed }).catch(() => false);
  access.hidden = ok;
});

// Per site: ask the first time, or always or never send downloads to Modnip.
const sites = document.getElementById("sites");
for (const site of ["nexus", "curseforge", "thunderstore"]) {
  const key = `send:${site}`;
  const row = document.createElement("label");
  row.className = "site";
  const name = document.createElement("span");
  name.textContent = SITE_NAMES[site];
  const pick = document.createElement("select");
  for (const [value, text] of [["ask", "Ask"], ["always", "Always send"], ["never", "Never send"]]) pick.append(new Option(text, value));
  api.storage.local.get(key).then((v) => { pick.value = v[key] ?? "ask"; });
  pick.addEventListener("change", () => pick.value === "ask" ? api.storage.local.remove(key) : api.storage.local.set({ [key]: pick.value }));
  row.append(name, pick);
  sites.append(row);
}

// Is Modnip open, and is there a newer version of this extension?
const status = document.getElementById("status");
const mine = api.runtime.getManifest().version;
document.getElementById("version").textContent = `Extension ${mine}`;
const RELEASES = "https://github.com/Modnip/modnip/releases";
function newer(a, b) {
  const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) > (pb[i] || 0);
  return false;
}
// Installed from a browser's store, it updates by itself; from a zip ("development"), Modnip says when there's a newer one.
const fromStore = api.management?.getSelf?.().then((me) => me.installType !== "development").catch(() => false) ?? false;
Promise.all([api.runtime.sendMessage({ type: "status" }), fromStore]).then(([s, store]) => {
  status.textContent = !s ? "Modnip isn't open" : s.off ? "Turned off in Modnip" : "Modnip is open";
  status.className = s && !s.off ? "on" : "";
  const update = document.getElementById("update");
  if (store) update.textContent = "Updates by itself";
  else if (s?.extensionLatest && newer(s.extensionLatest, mine)) {
    const a = document.createElement("a");
    a.href = RELEASES; a.target = "_blank"; a.rel = "noreferrer";
    a.textContent = `Update: ${s.extensionLatest}`;
    update.replaceChildren(a);
  } else if (s?.extensionLatest) update.textContent = "Up to date";
  else if (s) update.textContent = s.off ? "Turned off in Modnip" : "Update Modnip to check";
  else update.textContent = "Open Modnip to check";
}).catch(() => { status.textContent = "Modnip isn't open"; });

// Your own sites (like flightsim.to): their downloads go to the game you pick.
const yours = document.getElementById("yours");
const newHost = document.getElementById("newHost");
const newGame = document.getElementById("newGame");
let gameNames = {};

/** Your sites, with games as a list (sites saved before could have only one). */
async function savedSites() {
  const { sites = [] } = await api.storage.local.get("sites");
  return sites.map((s) => ({ host: s.host, games: s.games ?? (s.game ? [s.game] : []), names: s.names ?? (s.game ? { [s.game]: s.gameName ?? s.game } : {}) }));
}

const origins = (host) => [`https://${host}/*`, `https://*.${host}/*`];
const scriptId = (host) => `site-${host}`;

/** Let the extension ask on the site's pages which game a download is for (a site with several games). */
async function addPageScript(host) {
  if (BUILT_IN_SITES.some((b) => b.host === host)) return; // already has it
  if (!api.permissions?.request || !api.scripting?.registerContentScripts) return;
  const granted = await api.permissions.request({ origins: origins(host) }).catch(() => false);
  if (!granted) return; // Modnip asks instead
  await api.scripting.unregisterContentScripts({ ids: [scriptId(host)] }).catch(() => {});
  await api.scripting.registerContentScripts([{ id: scriptId(host), matches: origins(host), js: ["mods.js", "ui.js", "sites.js"], runAt: "document_idle", persistAcrossSessions: true }]).catch(() => {});
}

async function removePageScript(host) {
  if (BUILT_IN_SITES.some((b) => b.host === host)) return;
  await api.scripting?.unregisterContentScripts({ ids: [scriptId(host)] }).catch(() => {});
  await api.permissions?.remove({ origins: origins(host) }).catch(() => {});
}

async function drawYours() {
  const sites = await savedSites();
  const name = (s, k) => gameNames[k] ?? s.names?.[k] ?? k;
  const rows = sites.map((s, i) => {
    const row = document.createElement("div");
    row.className = "yours";
    const text = document.createElement("span");
    text.textContent = s.host;
    const game = document.createElement("small");
    game.textContent = ` → ${s.games.map((k) => name(s, k)).join(", ")}`;
    text.append(game);
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "Remove";
    remove.addEventListener("click", async () => {
      sites.splice(i, 1);
      await api.storage.local.set({ sites });
      await removePageScript(s.host);
      drawYours();
    });
    row.append(text, remove);
    return row;
  });
  for (const b of BUILT_IN_SITES.filter((b) => !sites.some((s) => s.host === b.host))) {
    const row = document.createElement("div");
    row.className = "yours";
    const text = document.createElement("span");
    text.textContent = b.host;
    const game = document.createElement("small");
    game.textContent = ` → ${b.games.map((k) => name(b, k)).join(", ")} · built in`;
    text.append(game);
    row.append(text);
    rows.push(row);
  }
  yours.replaceChildren(...rows);
}

api.runtime.sendMessage({ type: "games" }).then((list) => {
  if (!Array.isArray(list) || !list.length) return;
  newGame.replaceChildren(...list.map((g) => new Option(g.name, g.key)));
  gameNames = Object.fromEntries(list.map((g) => [g.key, g.name]));
  drawYours();
}).catch(() => {});

/** "https://www.flightsim.to/file/123" or "flightsim.to" → "flightsim.to". */
function hostOf(text) {
  let t = text.trim().toLowerCase();
  if (!t) return "";
  if (!/^[a-z]+:\/\//.test(t)) t = `https://${t}`;
  try { return new URL(t).hostname.replace(/^www\./, ""); } catch { return ""; }
}

document.getElementById("addSite").addEventListener("click", async () => {
  const host = hostOf(newHost.value);
  const key = newGame.value;
  if (!host || !host.includes(".") || !key) return;
  const sites = await savedSites();
  // Adding a site again with another game gives it both (a site with mods for several games).
  const built = BUILT_IN_SITES.find((b) => b.host === host);
  let site = sites.find((s) => s.host === host);
  if (!site) { site = { host, games: built ? [...built.games] : [], names: {} }; sites.push(site); }
  if (!site.games.includes(key)) site.games.push(key);
  site.names[key] = gameNames[key] ?? key;
  await api.storage.local.set({ sites });
  // Asking happens on the site's pages: needs permission there (asked now, as this is a click).
  if (site.games.length > 1) await addPageScript(host);
  newHost.value = "";
  drawYours();
});

drawYours();
