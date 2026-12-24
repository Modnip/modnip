// On sites with mods for more than one game (like flightsim.to, for both Flight Simulators):
// when a download from this page finishes, work out which game it's for, or ask.

(() => {
  const ext = globalThis.browser ?? globalThis.chrome;

  /** The years the page says the mod works with, like ["2024"], or null if it doesn't say.
   *  flightsim.to shows "MSFS 2020" and "MSFS 2024" badges: green if it works, red if not. */
  function worksWith() {
    const badges = [...document.querySelectorAll("span, a, div")].filter((e) =>
      e.children.length <= 2 && /^\s*(MSFS|Microsoft Flight Simulator)\s*(20\d\d)\s*$/i.test(e.textContent ?? ""));
    if (!badges.length) return null;
    const years = new Set();
    for (const b of badges) {
      const cls = String(b.className);
      const year = (b.textContent ?? "").match(/20\d\d/)[0];
      if (/success|green|compatible/i.test(cls) && !/destructive|danger|red/i.test(cls)) years.add(year);
    }
    return [...years];
  }

  /** The site's games that the page says the mod works with. */
  function fitting(games) {
    const years = worksWith();
    if (!years) return null;
    return games.filter((g) => years.some((y) => g.key.includes(y) || g.name.includes(y)));
  }

  function send(msg, keys, remember) {
    if (remember) ext.storage.local.set({ [msg.remember]: keys });
    location.href = siteDownloadLink(keys, msg.file, msg.name, msg.page);
  }

  function ask(msg, fit) {
    modnipLayer().querySelector(".modnip-ask")?.remove();
    const box = document.createElement("div");
    box.className = "modnip-ask";
    const p = document.createElement("p");
    const which = fit && fit.length > 1 ? " This page says it works with all of them." : "";
    p.textContent = `Which game is “${msg.name}” for?${which}`;
    const row = document.createElement("div");
    const label = document.createElement("label");
    label.className = "modnip-remember";
    const check = document.createElement("input");
    check.type = "checkbox";
    label.append(check, " Remember for this mod");
    const btn = (text, keys, main) => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = text;
      if (main) b.className = "main";
      b.addEventListener("click", () => { box.remove(); if (keys) send(msg, keys, check.checked); });
      return b;
    };
    for (const g of msg.games) row.append(btn(g.name, [g.key], false));
    row.append(btn(msg.games.length === 2 ? "Both" : "All of them", msg.games.map((g) => g.key), !!(fit && fit.length > 1)));
    row.append(btn("Not now", null, false));
    box.append(p, row, label);
    modnipLayer().append(box);
  }

  ext.runtime.onMessage.addListener((msg, _sender, reply) => {
    if (msg?.type !== "pick-game" || !Array.isArray(msg.games)) return;
    const fit = fitting(msg.games);
    if (fit && fit.length === 1) send(msg, [fit[0].key], false); // the page says which game
    else ask(msg, fit);
    reply(true);
  });
})();
