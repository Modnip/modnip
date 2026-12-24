// On a mod's page: a small "Open in Modnip" button in the corner. Also opens the
// modnip:// links the background script asks for, since a page can do that and it can't.

const api = globalThis.browser ?? globalThis.chrome;
let shown = null;

function button(mod) {
  const b = document.createElement("a");
  b.className = "modnip-open";
  b.href = modnipLink("mod", mod.page);
  b.title = "Open this mod in Modnip";
  const img = document.createElement("img");
  img.src = api.runtime.getURL("icons/32.png");
  img.alt = "";
  b.append(img, document.createTextNode("Open in Modnip"));
  const close = document.createElement("button");
  close.type = "button";
  close.className = "modnip-hide";
  close.title = "Hide on this page";
  close.textContent = "×";
  close.addEventListener("click", (e) => { e.preventDefault(); e.stopPropagation(); b.remove(); });
  b.append(close);
  return b;
}

async function update() {
  const mod = modPage(location.href);
  const key = mod ? mod.page : null;
  if (key === shown) return;
  shown = key;
  document.querySelector(".modnip-open")?.remove();
  if (!mod) return;
  // Remember the mod page, so a download that starts from it can be matched to the mod.
  api.runtime.sendMessage({ type: "mod-page", mod, title: document.title }).catch(() => {});
  const { showButton = true } = await api.storage.local.get("showButton");
  if (showButton) document.body.append(button(mod));
}

api.runtime.onMessage.addListener((msg) => {
  if (msg?.type === "open-link" && typeof msg.link === "string" && msg.link.startsWith("modnip://")) location.href = msg.link;
});

update();
// Modrinth and CurseForge change pages without reloading.
setInterval(update, 1000);
