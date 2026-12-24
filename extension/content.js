// On a mod's page: a small button in the corner that shows whether you have the mod in Modnip
// ("Installed · v1.2", "Update available"), opens it in Modnip, and adds it to a loadout. On a
// Nexus collection or Modrinth modpack page it opens the whole list in Modnip. Also opens the
// modnip:// links the background script asks for, and asks before sending a download to Modnip.

const api = globalThis.browser ?? globalThis.chrome;
let shown = null;

function closeButton(onClose) {
  const close = document.createElement("button");
  close.type = "button";
  close.className = "modnip-hide";
  close.title = "Hide on this page";
  close.textContent = "×";
  close.addEventListener("click", (e) => { e.preventDefault(); e.stopPropagation(); onClose(); });
  return close;
}

function pill(href, text, title) {
  const wrap = document.createElement("div");
  wrap.className = "modnip-open";
  const b = document.createElement("a");
  b.className = "modnip-main";
  b.href = href;
  b.title = title;
  const img = document.createElement("img");
  img.src = api.runtime.getURL("icons/32.png");
  img.alt = "";
  const label = document.createElement("span");
  label.textContent = text;
  b.append(img, label);
  wrap.append(b, closeButton(() => wrap.remove()));
  return wrap;
}

/** The "Add to a loadout" menu, from what Modnip says about this mod. */
function loadoutMenu(wrap, mod, matches) {
  const items = matches.flatMap((m) => m.loadouts.map((l) => ({ m, l })));
  if (!items.length) return;
  const caret = document.createElement("button");
  caret.type = "button";
  caret.className = "modnip-caret";
  caret.title = "Add to a loadout";
  caret.textContent = "▾";
  const menu = document.createElement("div");
  menu.className = "modnip-menu";
  menu.hidden = true;
  const head = document.createElement("div");
  head.className = "modnip-menu-head";
  head.textContent = "Add to a loadout";
  menu.append(head);
  const many = new Set(matches.map((m) => m.key)).size > 1;
  for (const { m, l } of items) {
    const already = m.inLoadouts.includes(l);
    const a = document.createElement(already ? "span" : "a");
    a.className = `modnip-menu-item${already ? " done" : ""}`;
    a.textContent = `${already ? "✓ " : ""}${l}${many ? ` · ${m.game}` : ""}`;
    if (!already) a.href = modnipLink("mod", mod.page, { loadout: l, game: m.key });
    menu.append(a);
  }
  caret.addEventListener("click", (e) => { e.preventDefault(); e.stopPropagation(); menu.hidden = !menu.hidden; });
  document.addEventListener("click", (e) => { if (!e.composedPath().includes(wrap)) menu.hidden = true; });
  wrap.querySelector(".modnip-hide").before(caret);
  wrap.append(menu);
}

/** A version short enough for the button ("2.1.0"), or "" for long ones like file names (they stay in the tooltip). */
function short(version) {
  const v = String(version ?? "").replace(/\.(zip|7z|jar)$/i, "").trim();
  return v.length <= 14 ? v : "";
}

async function showMod(mod) {
  const wrap = pill(modnipLink("mod", mod.page), "Open in Modnip", "Open this mod in Modnip");
  modnipLayer().append(wrap);
  const res = await api.runtime.sendMessage({ type: "lookup", urls: [mod.page] }).catch(() => null);
  const matches = res?.[mod.page];
  if (!matches || shown !== mod.page) return; // Modnip isn't running, or the page changed
  const have = matches.filter((m) => m.installed);
  const label = wrap.querySelector(".modnip-main span");
  if (have.some((m) => m.update)) {
    const m = have.find((x) => x.update);
    label.textContent = short(m.latest) ? `Update available · ${short(m.latest)}` : "Update available";
    wrap.classList.add("update");
  } else if (have.length) {
    label.textContent = short(have[0].version) ? `Installed · ${short(have[0].version)}` : "Installed in Modnip";
    wrap.classList.add("installed");
  }
  if (have.length) wrap.querySelector(".modnip-main").title = have.map((m) => `${m.game}: ${m.name}${m.version ? ` ${m.version}` : ""}${m.update && m.latest ? ` (${m.latest} available)` : ""}`).join("\n");
  loadoutMenu(wrap, mod, matches);
}

function pageName() {
  return document.title.split(/ [-|–] | at /)[0].trim().slice(0, 120);
}

async function update() {
  const mod = modPage(location.href);
  const pack = mod ? null : collectionPage(location.href);
  const key = mod?.page ?? pack?.page ?? null;
  if (key === shown) return;
  shown = key;
  modnipLayer().querySelector(".modnip-open")?.remove();
  if (!key) return;
  // Remember the mod page, so a download that starts from it can be matched to the mod.
  if (mod) api.runtime.sendMessage({ type: "mod-page", mod, title: document.title }).catch(() => {});
  const { showButton = true } = await api.storage.local.get("showButton");
  if (!showButton) return;
  if (mod) showMod(mod);
  else modnipLayer().append(pill(modnipLink("collection", pack.page, { name: pageName() }),
    pack.site === "modrinth" ? "Open modpack in Modnip" : "Open collection in Modnip",
    "See this list's mods in Modnip and install the ones you're missing"));
}

/** Ask before sending a finished download to Modnip, the first time for each site. */
function askToSend(msg) {
  modnipLayer().querySelector(".modnip-ask")?.remove();
  const box = document.createElement("div");
  box.className = "modnip-ask";
  const p = document.createElement("p");
  p.textContent = `Add “${msg.name}” to Modnip? It adds the download to the right game.`;
  const row = document.createElement("div");
  const choose = async (choice) => {
    box.remove();
    if (choice === "always" || choice === "never") await api.storage.local.set({ [`send:${msg.site}`]: choice });
    if (choice === "once" || choice === "always") location.href = msg.link;
  };
  const btn = (text, choice, main) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = text;
    if (main) b.className = "main";
    b.addEventListener("click", () => choose(choice));
    return b;
  };
  const site = SITE_NAMES[msg.site] ?? msg.site;
  row.append(btn("Add", "once", true), btn(`Always for ${site}`, "always"), btn(`Never for ${site}`, "never"), btn("Not now", "no"));
  box.append(p, row);
  modnipLayer().append(box);
}

api.runtime.onMessage.addListener((msg, _sender, reply) => {
  if (msg?.type === "open-link" && typeof msg.link === "string" && msg.link.startsWith("modnip://")) location.href = msg.link;
  if (msg?.type === "ask-send" && typeof msg.link === "string" && msg.link.startsWith("modnip://")) { askToSend(msg); reply?.(true); }
});

update();
// Modrinth and CurseForge change pages without reloading.
setInterval(update, 1000);
