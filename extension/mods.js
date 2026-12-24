// Which mod a page is: the same rules Modnip uses for mod links (src-tauri/src/creator.rs).
// Shared by the page script and the background script.

/** The mod a page address points at, as { site, game, id, page }, or null. */
function modPage(href) {
  let u;
  try { u = new URL(href); } catch { return null; }
  if (u.protocol !== "https:") return null;
  const host = u.hostname.toLowerCase();
  let path = u.pathname.split("/").filter(Boolean);
  const found = (site, game, id, page) => ({ site, game: game.toLowerCase(), id, page });
  if (host === "nexusmods.com" || host.endsWith(".nexusmods.com")) {
    // nexusmods.com/<game>/mods/<id>, or nexusmods.com/games/<game>/mods/<id>
    if (path[0] === "games") path = path.slice(1);
    if (path.length >= 3 && path[1] === "mods" && /^\d+$/.test(path[2]))
      return found("nexus", path[0], path[2], `https://www.nexusmods.com/${path[0]}/mods/${path[2]}`);
  } else if (host === "curseforge.com" || host.endsWith(".curseforge.com")) {
    // curseforge.com/<game>/<kind>/<slug>, like curseforge.com/wow/addons/baganator
    if (path.length >= 3 && !["api", "members", "download", "linkout"].includes(path[0]))
      return found("curseforge", path[0], path[2].toLowerCase(), `https://www.curseforge.com/${path[0]}/${path[1]}/${path[2]}`);
  } else if (host === "thunderstore.io") {
    // thunderstore.io/c/<community>/p/<owner>/<name>/
    if (path.length >= 5 && path[0] === "c" && path[2] === "p")
      return found("thunderstore", path[1], `${path[3]}-${path[4]}`, `https://thunderstore.io/c/${path[1]}/p/${path[3]}/${path[4]}/`);
  } else if (host === "modrinth.com") {
    // modrinth.com/mod/<slug>
    if (path.length >= 2 && path[0] === "mod")
      return found("modrinth", "minecraft", path[1].toLowerCase(), `https://modrinth.com/mod/${path[1]}`);
  }
  return null;
}

/** Files Modnip adds from Downloads: archives. (Minecraft mods install straight from Modrinth.) */
function isModFile(name) {
  return /\.(zip|7z)$/i.test(name);
}

/** A modnip:// link for a mod page, or for a download from one that just finished. */
function modnipLink(kind, page, extra = {}) {
  const q = new URLSearchParams({ url: page, ...extra });
  return `modnip://${kind}?${q}`;
}


/** A Nexus collection or Modrinth modpack page, as { site, page }, or null. */
function collectionPage(href) {
  let u;
  try { u = new URL(href); } catch { return null; }
  if (u.protocol !== "https:") return null;
  const host = u.hostname.toLowerCase();
  let path = u.pathname.split("/").filter(Boolean);
  if (host === "nexusmods.com" || host.endsWith(".nexusmods.com")) {
    if (path[0] === "games") path = path.slice(1);
    if (path.length >= 3 && path[1] === "collections" && /^[a-z0-9]+$/i.test(path[2]))
      return { site: "nexus", page: `https://www.nexusmods.com/games/${path[0]}/collections/${path[2]}` };
  } else if (host === "modrinth.com" && path.length >= 2 && path[0] === "modpack") {
    return { site: "modrinth", page: `https://modrinth.com/modpack/${path[1]}` };
  }
  return null;
}

/** Site names for people. */
const SITE_NAMES = { nexus: "Nexus Mods", curseforge: "CurseForge", thunderstore: "Thunderstore", modrinth: "Modrinth" };

/** Sites Modnip knows that have mods for more than one game, with no API: downloads go by the extension. */
const BUILT_IN_SITES = [
  { host: "flightsim.to", games: ["msfs2020", "msfs2024"], names: { msfs2020: "Flight Simulator 2020", msfs2024: "Flight Simulator 2024" }, builtIn: true },
];

/** A modnip:// link for a download from a site you added: one game, or several to choose from. */
function siteDownloadLink(games, file, name, page) {
  return `modnip://download?${new URLSearchParams({ game: games.join(","), file, name, url: page || "" })}`;
}
