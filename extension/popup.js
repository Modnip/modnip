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
