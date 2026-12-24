// On a YouTube video whose description links to mods: an "Open as a loadout in Modnip" button.
// Modnip reads the video's mod links itself, the same as pasting the video's address.

(() => {
  const ext = globalThis.browser ?? globalThis.chrome;
  let shownFor = null;

  /** Mod pages linked from the description (YouTube wraps them in its redirect links). */
  function modsInDescription() {
    const pages = [];
    for (const a of document.querySelectorAll("#description a[href], ytd-text-inline-expander a[href]")) {
      let href = a.href;
      try {
        const u = new URL(href);
        if (u.hostname.endsWith("youtube.com") && u.pathname === "/redirect") href = u.searchParams.get("q") ?? "";
      } catch { continue; }
      const mod = modPage(href);
      if (mod && !pages.includes(mod.page)) pages.push(mod.page);
    }
    return pages;
  }

  function videoId() {
    const u = new URL(location.href);
    return u.pathname === "/watch" ? u.searchParams.get("v") : null;
  }

  async function update() {
    const id = videoId();
    const pages = id ? modsInDescription() : [];
    const key = id && pages.length ? `${id}:${pages.length}` : null;
    if (key === shownFor) return;
    shownFor = key;
    modnipLayer().querySelector(".modnip-open")?.remove();
    if (!key) return;
    const { showButton = true } = await ext.storage.local.get("showButton");
    if (!showButton) return;
    const b = document.createElement("a");
    b.className = "modnip-open";
    b.href = modnipLink("video", `https://www.youtube.com/watch?v=${id}`, { mod: pages[0] });
    b.title = "Make a loadout from this video's mod links in Modnip";
    const img = document.createElement("img");
    img.src = ext.runtime.getURL("icons/32.png");
    img.alt = "";
    b.append(img, document.createTextNode(`Open ${pages.length} mod${pages.length === 1 ? "" : "s"} as a loadout`));
    const close = document.createElement("button");
    close.type = "button";
    close.className = "modnip-hide";
    close.title = "Hide on this video";
    close.textContent = "×";
    close.addEventListener("click", (e) => { e.preventDefault(); e.stopPropagation(); b.remove(); });
    b.append(close);
    modnipLayer().append(b);
  }

  setInterval(update, 1500);
})();
