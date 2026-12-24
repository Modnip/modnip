// Small "In Modnip" badges next to links to mods you have, in search results and lists on mod
// sites and on shared loadout pages. Modnip answers from your PC; nothing is sent anywhere else.

(() => {
  const ext = globalThis.browser ?? globalThis.chrome;
  const answers = new Map(); // mod page -> [{ game, installed, update, version, ... }]
  let enabled = null;

  function badgeFor(page, matches) {
    const have = matches.filter((m) => m.installed);
    if (!have.length) return null;
    const update = have.some((m) => m.update);
    const b = document.createElement("span");
    b.className = `modnip-badge${update ? " update" : ""}`;
    b.textContent = update ? "↑ Update in Modnip" : "✓ In Modnip";
    b.title = have.map((m) => `${m.game}: ${m.name}${m.version ? ` ${m.version}` : ""}${m.update && m.latest ? ` (${m.latest} available)` : ""}`).join("\n");
    return b;
  }

  /** Text links to mod pages, other than the page you're on. */
  function modLinks() {
    const here = modPage(location.href)?.page;
    const out = [];
    for (const a of document.querySelectorAll("a[href]")) {
      if (a.dataset.modnipBadge || a.closest(".modnip-open, .modnip-badge")) continue;
      const mod = modPage(a.href);
      if (!mod || mod.page === here) continue;
      // Only links with words, not image tiles, so badges sit next to a mod's name.
      const text = a.textContent.trim();
      if (text.length < 2 || a.querySelector("img, svg, picture")) continue;
      out.push([a, mod.page]);
    }
    return out;
  }

  async function scan() {
    if (enabled === null) enabled = (await ext.storage.local.get("showBadges")).showBadges ?? true;
    if (!enabled) return;
    const links = modLinks();
    if (!links.length) return;
    const ask = [...new Set(links.map(([, p]) => p).filter((p) => !answers.has(p)))].slice(0, 300);
    if (ask.length) {
      const res = await ext.runtime.sendMessage({ type: "lookup", urls: ask }).catch(() => null);
      if (!res) return; // Modnip isn't running
      for (const p of ask) answers.set(p, res[p] ?? []);
    }
    for (const [a, page] of links) {
      a.dataset.modnipBadge = "1";
      const b = badgeFor(page, answers.get(page) ?? []);
      if (b) a.after(b);
    }
  }

  scan();
  setInterval(scan, 2500);
})();
