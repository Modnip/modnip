const api = globalThis.browser ?? globalThis.chrome;
for (const id of ["showButton", "showBadges", "sendDownloads"]) {
  const box = document.getElementById(id);
  api.storage.local.get(id).then((v) => { box.checked = v[id] ?? true; });
  box.addEventListener("change", () => api.storage.local.set({ [id]: box.checked }));
}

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

// Is Modnip open?
const status = document.getElementById("status");
api.runtime.sendMessage({ type: "lookup", urls: ["https://modrinth.com/mod/sodium"] }).then((r) => {
  status.textContent = r ? "Modnip is open" : "Modnip isn't open";
  status.className = r ? "on" : "";
}).catch(() => { status.textContent = "Modnip isn't open"; });

// Your own sites (like flightsim.to): their downloads go to the game you pick.
const yours = document.getElementById("yours");
const newHost = document.getElementById("newHost");
const newGame = document.getElementById("newGame");
let gameNames = {};

async function drawYours() {
  const { sites = [] } = await api.storage.local.get("sites");
  yours.replaceChildren(...sites.map((s, i) => {
    const row = document.createElement("div");
    row.className = "yours";
    const text = document.createElement("span");
    text.textContent = s.host;
    const game = document.createElement("small");
    game.textContent = ` → ${gameNames[s.game] ?? s.gameName ?? s.game}`;
    text.append(game);
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "Remove";
    remove.addEventListener("click", async () => {
      sites.splice(i, 1);
      await api.storage.local.set({ sites });
      drawYours();
    });
    row.append(text, remove);
    return row;
  }));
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
  if (!host || !host.includes(".") || !newGame.value) return;
  const { sites = [] } = await api.storage.local.get("sites");
  const rest = sites.filter((s) => s.host !== host);
  rest.push({ host, game: newGame.value, gameName: gameNames[newGame.value] ?? newGame.value });
  await api.storage.local.set({ sites: rest });
  newHost.value = "";
  drawYours();
});

drawYours();
