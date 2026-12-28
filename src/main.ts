import { invoke } from "@tauri-apps/api/core";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { downloadDir } from "@tauri-apps/api/path";
import { relaunch } from "@tauri-apps/plugin-process";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";

type ArtSlot = "icon" | "hero" | "logo";
type GridGame = { id: number; name: string; year: number | null };
type GridImage = { url: string; thumb: string; width: number; height: number; author: string };
type Loader = { name: string; url: string; version: string | null; installable: boolean; off: boolean };
type Game = {
  key: string;
  name: string;
  steamAppid: number | null;
  found: boolean;
  installDir: string | null;
  targetDir: string | null;
  targetChosen: boolean;
  targetWritable: boolean;
  modSite: string;
  needsManualInstall: boolean;
  loader: Loader | null;
  sources: string[];
  beta: boolean;
  store: string;
  modSites: [string, string][];
  canPlay: boolean;
  custom: boolean;
  /** Freelancer: its mods go through Freelancer Mod Manager instead of straight into the game. */
  flmm: boolean;
  flmmFound: boolean;
  launchHint: { option: string; set: boolean; proton: boolean } | null;
  /** Your own artwork: slot to the picture's file. */
  art: Partial<Record<ArtSlot, string>>;
};
type ImportItem = { name: string; folders: string[]; origin: Origin | null; exists: boolean };
type ImportScan = { vortexDir: string | null; vortex: ImportItem[]; vortexDeployed: boolean; gameFolder: ImportItem[]; gameDir: string | null; curseforge: CurseForgeProfile[] };
/** One of the CurseForge app's Minecraft profiles, with the mods in it. */
type CurseForgeProfile = { name: string; dir: string; label: string; mods: ImportItem[] };
type Origin = { source: string; id: string; version: string; side?: string; versions?: Record<string, string>; kind?: string; world?: string };
type Mod = { name: string; enabled: boolean; origin: Origin | null; unavailable: boolean };
type Collection = { source: string; id: string; name: string; author: string; summary: string; image: string | null; modCount: number; downloads: number; pageUrl: string };
type CollectionMod = { id: string; name: string; version: string; pageUrl: string; optional: boolean };
type CollectionList = { items: Collection[]; canInstall: boolean; installNote: string | null };
type Detail = {
  mods: Mod[];
  presets: { name: string; count: number; mods: string[]; target: string | null; creator?: string | null; shared?: boolean; description?: string; by?: string | null; byUrl?: string; session?: boolean; icon?: string | null }[];
  activePreset: string | null;
  presetChanged: boolean;
  modsDir: string;
  modsDirIsDefault: boolean;
  autoUpdate: boolean;
  mcTarget: McTarget | null;
};
type Changed = { detail: Detail; warnings: string[]; notes?: string[] };
type McTarget = { version: string; loader: string };
type McProfile = { id: string; version: string; loader: string; loaderVersion: string };
type MinecraftInfo = {
  target: McTarget; label: string; versions: string[]; installed: McProfile[]; profile: string | null;
  canInstallLoader: boolean; loaderPage: string; missing: string[]; notOut: string[];
  instances: McInstance[]; instance: McInstance | null;
};
/** An installation in the Minecraft Launcher, or a Prism or CurseForge instance. */
type McInstance = {
  id: string; launcher: "minecraft" | "prism" | "curseforge"; name: string; dir: string; version: string; loader: string;
  shared: boolean; current: boolean; modsOn: number; usable: boolean;
};
type Dependency = { name: string; source: string; installId: string | null; version: string; pageUrl: string; required: boolean; loader: boolean; installed: boolean };
type ModSiteInfo = {
  modName: string; source: string; title: string; author: string; summary: string; pageUrl: string; image: string | null;
  installedVersion: string; latestVersion: string; update: boolean; updateId: string | null; updateNote: string | null;
  filesUrl: string; dependencies: Dependency[];
};
type ModCheck = { mods: ModSiteInfo[]; problems: string[]; takenDown: [string, string][] };
type LocalMod = { path: string; added: number | null; files: number; bytes: number };
type KeyStatus = { id: string; hint: string | null; note: string | null };
type Settings = { setupDone: boolean; modsRoot: string; defaultModsRoot: string; modsInRoot: number; hiddenGames: string[]; syncDir: string; syncShareUser: string | null; lastSync: number; openAtLogin: boolean; closeToTray: boolean };
type SyncCheck = { available: boolean; error: string | null; games: { key: string; toPull: string[]; toPush: string[] }[]; presetsToPull: number; artToPull: number; artToPush: number };
type SyncProgress = { copying: boolean; done: number; total: number; name: string; game: string; up: boolean; got: number; size: number };
type SyncReport = { pulled: number; pushed: number; updated: number; presetsIn: number; art: number; errors: string[] };
type Result = {
  source: string; id: string; name: string; author: string; summary: string; downloads: number;
  image: string | null; pageUrl: string; version: string; canInstall: boolean; installNote: string | null;
  side?: string; kind?: string; likes?: number; updated?: string; tags?: string[];
  /** Beat Saber: a short clip of the song. */
  preview?: string;
};
type ServerPlan = {
  title: string; label: string; server: [string, string][]; clientOnly: string[]; playersToo: string[];
  notDownloaded: string[]; handAdded: string[]; compose: string;
};

const STEAM_ART = "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps";
/** Artwork for games that aren't on Steam. */
const LOCAL_ART: Record<string, { icon: string; hero: string }> = {
  "wow-retail": { icon: "/art/wow-retail-icon.png", hero: "/art/wow-retail-hero.jpg" },
  "wow-forever": { icon: "/art/wow-retail-icon.png", hero: "/art/wow-forever-hero.jpg" },
};
const SOURCE_NAMES: Record<string, string> = { nexus: "Nexus Mods", curseforge: "CurseForge", thunderstore: "Thunderstore", modrinth: "Modrinth", beatsaver: "BeatSaver", modnip: "Modnip" };
const BG3 = "bg3";
const MINECRAFT = "minecraft-java";
const MC_LOADERS: [string, string][] = [["fabric", "Fabric"], ["neoforge", "NeoForge"], ["forge", "Forge"], ["quilt", "Quilt"]];
const MC_LAUNCHERS: [McInstance["launcher"], string][] = [["minecraft", "Minecraft Launcher"], ["prism", "Prism Launcher"], ["curseforge", "CurseForge app"]];
const mcLauncherName = (id: string) => MC_LAUNCHERS.find(([l]) => l === id)?.[1] ?? id;
const mcLoaderName = (id: string) => MC_LOADERS.find(([l]) => l === id)?.[1] ?? id;
/** Where a Minecraft mod is needed, as Modrinth says. */
const MC_SIDES: Record<string, [string, string]> = {
  client: ["Client", "Only needed in your game. Servers don't need it."],
  server: ["Server", "Only needed on a server. Players don't need it."],
  both: ["Client + server", "Needed in your game and on the server. Friends need it too."],
  either: ["Either", "Works in your game, on a server, or both."],
};
// Minecraft: mods, resource packs and shaders.
const MC_KINDS: [string, string][] = [["mod", "Mods"], ["resourcepack", "Resource packs"], ["datapack", "Data packs"], ["shader", "Shaders"]];
const MC_KIND_ONE: Record<string, string> = { resourcepack: "Resource pack", shader: "Shader", datapack: "Data pack" };
/** What Browse and Top mods look for on Minecraft. */
let mcKind = "mod";
/** Settings → Profile: your display name and picture. */
type Profile = { name: string; avatar: string | null; cover: string | null; bio: string; card: boolean; cardHidden: boolean };
let profile: Profile = { name: "", avatar: null, cover: null, bio: "", card: false, cardHidden: false };
invoke<Profile>("get_profile").then((p) => { profile = p; renderProfileChip(); }).catch(() => {});
type Account = { id: string; name: string; username: string; avatar: string };
/** Signed in with Discord: who as. */
let discord: Account | null = null;
/** Your public profile page on modnip.app, once it's known: off unless you turned it on. */
type PublicProfile = { on: boolean; name: string; url: string; bio: string; links: Record<string, string> | null; card: PublicCard | null };
/** The parts of your profile card that are on your public page: only the ones you turned on are there. */
type PublicCard = { badges?: string[]; games?: [string, number][]; totals?: { mods: number; games: number; loadouts: number; shares: number; top?: string } };
let publicProfile: PublicProfile | null = null;
async function loadPublicProfile() {
  publicProfile = discord ? await invoke<PublicProfile>("get_public_profile").catch(() => null) : null;
  document.dispatchEvent(new Event("public-profile-changed"));
  window.clearTimeout(publicCardTimer);
  publicCardTimer = window.setTimeout(refreshPublicCard, 20_000);
}
let publicCardTimer = 0;
/** After starting, once games are found: bring what your public page shows from your card up to date. */
async function refreshPublicCard() {
  const p = publicProfile;
  const parts = Object.keys(p?.card ?? {}) as (keyof PublicCard)[];
  if (!p?.on || !parts.length || !games.length) return;
  const card = await publicCard(parts).catch(() => null);
  if (!card || publicProfile !== p || JSON.stringify(parts.map((k) => card[k])) === JSON.stringify(parts.map((k) => p.card![k]))) return;
  const now = await invoke<PublicProfile>("set_public_profile", { on: true, card }).catch(() => null);
  if (now && publicProfile === p) publicProfile = now; // no redraw: socials may be being typed
}
// Curated by on the open loadout links to it.
document.addEventListener("public-profile-changed", () => { if (tab === "installed" && detail?.activePreset) renderMain(); });
document.addEventListener("account-changed", () => { publicProfile = null; loadPublicProfile(); });
invoke<Account | null>("get_discord_account").then((a) => {
  discord = a; renderProfileChip();
  // Their Discord name or picture may have changed, or the session ended.
  if (a) invoke<Account | null>("refresh_discord_account").then((b) => { discord = b; renderProfileChip(); loadPublicProfile(); }).catch(() => {});
}).catch(() => {});
/** The name and picture shown for you: Discord's while signed in, otherwise your own. */
const myName = () => discord?.name || profile.name;
const myPicture = () => discord?.avatar || profile.avatar;
/** Which type the Minecraft Installed list shows ("all", "mod", "resourcepack", "shader"). */
let mcShown = "all";
const kindOf = (m: { origin?: Origin | null }) => m.origin?.kind || "mod";

function kindTag(kind?: string | null, world?: string | null) {
  if (!kind || !MC_KIND_ONE[kind]) return null;
  return el("span", { class: "side-tag kind-tag", title: world ? `In the world “${world}”` : "" }, world ? `${MC_KIND_ONE[kind]} · ${world}` : MC_KIND_ONE[kind]);
}

/** Which world a data pack goes in: one of the worlds in Minecraft's saves folder. */
async function pickWorld(game: Game, what: string): Promise<string | null> {
  const worlds = (await invoke<string[]>("mc_worlds", { key: game.key }).catch(() => [])) ?? [];
  if (!worlds.length) { toast("Data packs go in a world. Make one in Minecraft first.", "warn"); return null; }
  return choiceDialog("Which world is it for?", `Choose where ${what} goes.`, worlds.slice(0, 8).map((w) => [w, w]));
}

/** Mods, Resource packs, Shaders: for Browse and Top mods on Minecraft. */
function kindSwitch(game: Game, pick: () => void): HTMLElement | null {
  if (game.key !== MINECRAFT) return null;
  return el("div", { class: "segmented", role: "radiogroup", "aria-label": "Type" },
    ...MC_KINDS.map(([k, label]) => el("button", {
      class: k === mcKind ? "active" : "", type: "button", role: "radio", "aria-checked": String(k === mcKind),
      onClick: () => { if (mcKind !== k) { mcKind = k; pick(); } },
    }, label)));
}

/** Beat Saber: only show songs with any of these difficulties (none picked shows them all). */
const songLevels = new Set<string>();
const SONG_LEVELS: [string, string][] = [["Easy", "Easy"], ["Normal", "Normal"], ["Hard", "Hard"], ["Expert", "Expert"], ["ExpertPlus", "Expert+"]];

function levelFilter(game: Game, pick: () => void | Promise<void>): HTMLElement | null {
  if (game.key !== BEAT_SABER) return null;
  return el("div", { class: "level-filter", role: "group", "aria-label": "Difficulty" },
    el("span", { class: "muted small" }, "Difficulty"),
    ...SONG_LEVELS.map(([id, label]) => el("button", {
      id: `level-${id}`, class: `level-chip${songLevels.has(id) ? " active" : ""}`, type: "button", "aria-pressed": String(songLevels.has(id)),
      onClick: async () => {
        if (!songLevels.delete(id)) songLevels.add(id);
        await pick();
        // The page was drawn again: keep the keyboard where it was.
        if (document.activeElement === document.body) document.getElementById(`level-${id}`)?.focus();
      },
    }, label)));
}

/** The song clip being played, if any. */
let clip: { url: string; audio: HTMLAudioElement } | null = null;

function drawClips() {
  document.querySelectorAll<HTMLElement>(".clip-button").forEach((b) => {
    const on = b.dataset.clip === clip?.url;
    const label = `${on ? "Stop" : "Preview"} ${b.dataset.song}`;
    b.classList.toggle("playing", on);
    b.setAttribute("aria-label", label);
    b.title = on ? "Stop" : "Preview";
    b.replaceChildren(icon(on ? ICONS.stop : ICONS.play));
  });
}

function stopClip() {
  if (!clip) return;
  const { audio } = clip;
  clip = null;
  audio.pause();
  drawClips();
}

function playClip(url: string) {
  stopClip();
  const audio = new Audio(url);
  audio.volume = 0.5;
  const mine = { url, audio };
  clip = mine;
  audio.addEventListener("ended", () => { if (clip === mine) stopClip(); });
  audio.play().catch((e) => {
    if (clip !== mine) return; // stopped before it began
    stopClip();
    logError("song preview", e);
    toast("Couldn't play this song's preview", "warn");
  });
  drawClips();
}

/** A song's cover with a button on it that plays a short clip. Anything else's picture as it is. */
function withClip(r: Result, img: HTMLElement): HTMLElement {
  const url = r.preview;
  if (!url) return img;
  const on = clip?.url === url;
  const b = el("button", { class: `clip-button${on ? " playing" : ""}`, type: "button", title: on ? "Stop" : "Preview", "aria-label": `${on ? "Stop" : "Preview"} ${r.name}`,
    // The icon pressed is swapped, so the card couldn't tell the press was on this button: it must not hear it.
    onClick: (e: Event) => { e.stopPropagation(); if (clip?.url === url) stopClip(); else playClip(url); } }, icon(on ? ICONS.stop : ICONS.play));
  b.dataset.clip = url;
  b.dataset.song = r.name;
  return el("div", { class: "cover" }, img, b);
}

function sideTag(side?: string | null) {
  const s = side ? MC_SIDES[side] : undefined;
  return s ? el("span", { class: `side-tag side-${side}`, title: s[1] }, s[0]) : null;
}

let games: Game[] = [];
let appVersion = "";
getVersion().then((v) => { appVersion = v; }).catch(() => {});
/** A published stable or nightly build, or one built by hand. */
type BuildKind = "stable" | "nightly" | "test";
let buildKind: BuildKind = "stable";
invoke<BuildKind>("build_kind").then((k) => { if (k) buildKind = k; }).catch(() => {});
const BUILD_NAMES: Record<BuildKind, string> = { stable: "Stable build", nightly: "Nightly build", test: "Test build" };
let detail: Detail | null = null;
let currentKey: string | null = localStorage.getItem("lastGame");
let tab: "installed" | "top" | "collections" | "browse" | "creators" | "uploaded" = "installed";
let top = { key: "", source: "", results: [] as Result[], loading: false, error: "" };
let cols = { key: "", source: "", list: null as CollectionList | null, loading: false, error: "" };
let selected = new Set<string>();
let search = { key: "", source: "", query: "", results: [] as Result[], loading: false, searched: false, error: "" };
let busy = new Set<string>();
let hidden = new Set<string>();
/** Sidebar icons from the app: each installed game's .exe icon, else Steam's. */
let gameIcons: Record<string, string> = {};
let syncInfo: SyncCheck | null = null;
let syncing = false;
let syncProgress: SyncProgress | null = null;

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

/** Small DOM helper: el("div", { class: "x", onClick }, child, "text"). Text is always set safely. */
function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string | boolean | ((e: Event) => void) | undefined> = {},
  ...children: (Node | string | null | false | undefined)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs)) {
    if (value === undefined || value === false) continue;
    if (typeof value === "function") node.addEventListener(name.slice(2).toLowerCase(), value);
    else if (value === true) node.setAttribute(name, "");
    else node.setAttribute(name, value);
  }
  for (const child of children) if (child) node.append(child);
  return node;
}

function icon(path: string): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("aria-hidden", "true");
  // Closed shapes (like Play's triangle) are drawn filled on primary buttons; line icons stay lines.
  if (/z\s*$/i.test(path)) svg.classList.add("solid");
  for (const d of path.split("|")) {
    const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
    p.setAttribute("d", d);
    svg.append(p);
  }
  return svg;
}

const ICONS = {
  heart: "M10 16.5S3 12.4 3 7.6A3.6 3.6 0 0 1 10 6a3.6 3.6 0 0 1 7 1.6c0 4.8-7 8.9-7 8.9z",
  star: "M10 2.8l2.2 4.6 5 .7-3.6 3.5.9 5-4.5-2.4-4.5 2.4.9-5L2.8 8.1l5-.7z",
  starOn: "M10 2.8l2.2 4.6 5 .7-3.6 3.5.9 5-4.5-2.4-4.5 2.4.9-5L2.8 8.1l5-.7z",
  store: "M3 8l1.6-4.5h10.8L17 8|M3 8a2.33 2.33 0 0 0 4.67 0a2.33 2.33 0 0 0 4.66 0A2.33 2.33 0 0 0 17 8|M4.5 9.8v6.7h11V9.8|M8.5 16.5v-3.5h3v3.5",
  pencil: "M12.5 4.5l3 3L7.5 15.5h-3v-3l8-8|M11 6l3 3",
  play: "M7 4.5v11l9-5.5z",
  stop: "M6 6h8v8H6z",
  plus: "M10 4v12M4 10h12",
  globe: "M10 2.5a7.5 7.5 0 1 0 0 15 7.5 7.5 0 0 0 0-15zM2.5 10h15M10 2.5c2 2.2 3 4.7 3 7.5s-1 5.3-3 7.5c-2-2.2-3-4.7-3-7.5s1-5.3 3-7.5z",
  chevron: "M6 8l4 4 4-4",
  back: "M12 5l-5 5 5 5",
  flag: "M5 17V3.5M5 4h9l-2 3.2L14 10.5H5",
  folder: "M2.5 5.5a1.5 1.5 0 0 1 1.5-1.5h3.5l2 2H16a1.5 1.5 0 0 1 1.5 1.5v7A1.5 1.5 0 0 1 16 16H4a1.5 1.5 0 0 1-1.5-1.5z",
  zip: "M6 2.5h5.5L15 6v11.5H6zM11 2.5V6h4M9 7h1M9 9h1M9 11h1",
  arrow: "M7 13l6-6M8 7h5v5",
  gear: "M8.58 4.27L8.93 2.48L11.07 2.48L11.42 4.27L13.04 4.95L14.56 3.92L16.08 5.44L15.05 6.96L15.73 8.58L17.52 8.93L17.52 11.07L15.73 11.42L15.05 13.04L16.08 14.56L14.56 16.08L13.04 15.05L11.42 15.73L11.07 17.52L8.93 17.52L8.58 15.73L6.96 15.05L5.44 16.08L3.92 14.56L4.95 13.04L4.27 11.42L2.48 11.07L2.48 8.93L4.27 8.58L4.95 6.96L3.92 5.44L5.44 3.92L6.96 4.95L8.58 4.27|M10 7.5a2.5 2.5 0 1 1 0 5a2.5 2.5 0 1 1 0-5",
  search: "M9 15a6 6 0 1 0 0-12 6 6 0 0 0 0 12zM13.5 13.5L17 17",
  trash: "M4 6h12M8 6V4h4v2M6 6l.8 10.5h6.4L14 6",
  eye: "M2.5 10S5.5 4.5 10 4.5 17.5 10 17.5 10 14.5 15.5 10 15.5 2.5 10 2.5 10ZM10 12.4a2.4 2.4 0 1 0 0-4.8 2.4 2.4 0 0 0 0 4.8Z",
  friends: "M7 9.5a2.75 2.75 0 1 0 0-5.5a2.75 2.75 0 0 0 0 5.5|M2 16c0-2.8 2.2-4.5 5-4.5s5 1.7 5 4.5|M13 9.5a2.4 2.4 0 1 0 0-4.8|M14.5 11.8c2.1.4 3.5 1.9 3.5 4.2",
  share: "M10 3v9M6.5 6.5L10 3l3.5 3.5M5 10v6h10v-6",
  download: "M10 3v10M6 9l4 4 4-4M4 16h12",
  refresh: "M16 10a6 6 0 1 1-1.76-4.24M16 4v3.5h-3.5",
  key: "M7.5 12.5a4 4 0 1 1 2.8-1.2L17 18M14 15l1.5-1.5M12 13l1.5-1.5",
  close: "M5 5l10 10M15 5L5 15",
  check: "M4 10.5l4 4 8-9",
  sync: "M4 8a6 6 0 0 1 10.5-3M16 4v3.5h-3.5M16 12a6 6 0 0 1-10.5 3M4 16v-3.5h3.5",
};

function toast(message: string, kind: "info" | "warn" | "error" = "info") {
  const node = el("div", { class: `toast toast-${kind}` }, message);
  $("toasts").append(node);
  const life = kind === "info" ? 2600 : 6000;
  setTimeout(() => node.classList.add("leaving"), life);
  setTimeout(() => node.remove(), life + 400);
}

/** Writes the error to Modnip's log and returns the message with its code, like "... (E-7F3A)". */
async function logError(area: string, e: unknown): Promise<string> {
  const message = String(e);
  const id = await invoke<string>("log_event", { level: "ERROR", area, message }).catch(() => "");
  return id ? `${message} (${id})` : message;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    toast(await logError(cmd, e), "error");
    return undefined;
  }
}

// Mistakes in the window's own code go to the log too.
window.addEventListener("error", (e) => { invoke("log_event", { level: "ERROR", area: "window", message: `${e.message} at ${e.filename?.split("/").pop()}:${e.lineno}` }).catch(() => {}); });
window.addEventListener("unhandledrejection", (e) => { invoke("log_event", { level: "ERROR", area: "window", message: String(e.reason) }).catch(() => {}); });

function button(label: string, iconPath: string | null, onClick: () => void, cls = "button", disabled = false) {
  return el("button", { class: cls, type: "button", onClick, disabled }, iconPath ? icon(iconPath) : null, label);
}

function iconButton(label: string, iconPath: string, onClick: () => void, cls = "icon-button") {
  return el("button", { class: cls, type: "button", title: label, "aria-label": label, onClick }, icon(iconPath));
}

const fmt = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });

// Modals

function modal(title: string, body: (Node | string | null)[], actions: HTMLElement[], opts: { wide?: boolean; dismissable?: boolean; onClose?: () => void; icon?: HTMLElement } = {}) {
  const dismissable = opts.dismissable ?? true;
  const close = () => { overlay.remove(); document.removeEventListener("keydown", onKey); opts.onClose?.(); };
  // With windows on top of each other, Escape closes only the top one.
  const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && dismissable && [...document.querySelectorAll(".overlay")].pop() === overlay) close(); };
  const dialog = el("div", { class: `modal${opts.wide ? " wide" : ""}`, role: "dialog", "aria-modal": "true", "aria-label": title },
    el("div", { class: "modal-head" }, opts.icon ? el("div", { class: "modal-title" }, opts.icon, el("h2", {}, title)) : el("h2", {}, title), dismissable ? iconButton("Close", ICONS.close, () => close()) : null),
    el("div", { class: "modal-body" }, ...body),
    actions.length ? el("div", { class: "modal-actions" }, ...actions) : null,
  );
  const overlay = el("div", { class: "overlay", onMousedown: (e) => { if (e.target === overlay && dismissable) close(); } }, dialog);
  document.body.append(overlay);
  document.addEventListener("keydown", onKey);
  const scroller = dialog.querySelector(".modal-body") as HTMLElement;
  const fades = () => {
    scroller.classList.toggle("fade-top", scroller.scrollTop > 2);
    scroller.classList.toggle("fade-bottom", scroller.scrollTop + scroller.clientHeight < scroller.scrollHeight - 2);
  };
  scroller.addEventListener("scroll", fades, { passive: true });
  new ResizeObserver(fades).observe(scroller);
  requestAnimationFrame(fades);
  (dialog.querySelector("input, .button.primary") as HTMLElement | null)?.focus({ preventScroll: true });
  return close;
}

function confirmDialog(title: string, message: string, confirm: string, danger = false): Promise<boolean> {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v: boolean) => { if (!done) { done = true; close(); resolve(v); } };
    const close = modal(title, [el("p", {}, message)], [
      button("Cancel", null, () => finish(false)),
      button(confirm, null, () => finish(true), danger ? "button danger" : "button primary"),
    ]);
    const observer = new MutationObserver(() => { if (!document.querySelector(".overlay")) { observer.disconnect(); if (!done) { done = true; resolve(false); } } });
    observer.observe(document.body, { childList: true });
  });
}

/** A message with several buttons; resolves with the chosen id, or null if closed. */
function choiceDialog(title: string, message: string, choices: [string, string][], danger = false): Promise<string | null> {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v: string | null) => { if (!done) { done = true; close(); resolve(v); } };
    const close = modal(title, [el("p", {}, message)], choices.map(([id, label], i) =>
      button(label, null, () => finish(id), i === choices.length - 1 ? (danger ? "button danger" : "button primary") : i === 0 ? "button subtle" : "button")));
    const observer = new MutationObserver(() => { if (!document.querySelector(".overlay .modal[aria-label=\"" + title + "\"]")) { observer.disconnect(); if (!done) { done = true; resolve(null); } } });
    observer.observe(document.body, { childList: true });
  });
}

function promptDialog(title: string, label: string, initial: string, confirm: string): Promise<string | null> {
  return new Promise((resolve) => {
    const input = el("input", { class: "text-input", type: "text", value: initial, "aria-label": label, maxlength: "60" });
    let done = false;
    const finish = (v: string | null) => { if (!done) { done = true; close(); resolve(v); } };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter" && input.value.trim()) finish(input.value.trim()); });
    const close = modal(title, [el("label", { class: "field-label" }, label), input], [
      button("Cancel", null, () => finish(null)),
      button(confirm, null, () => input.value.trim() && finish(input.value.trim()), "button primary"),
    ]);
    input.select();
  });
}

/** A few lines of text, like a loadout's description. */
function textDialog(title: string, hint: string, initial: string, confirm: string, max = 300): Promise<string | null> {
  return new Promise((resolve) => {
    const input = el("textarea", { class: "input report-text", rows: "4", maxlength: String(max), "aria-label": title }) as HTMLTextAreaElement;
    input.value = initial;
    const count = el("p", { class: "muted small" }, "");
    const update = () => { count.textContent = `${input.value.length} / ${max}`; };
    input.addEventListener("input", update); update();
    let done = false;
    const finish = (v: string | null) => { if (!done) { done = true; close(); resolve(v); } };
    const close = modal(title, [el("p", { class: "muted small" }, hint), input, count], [
      button("Cancel", null, () => finish(null)),
      button(confirm, null, () => finish(input.value.trim()), "button primary"),
    ]);
    input.focus();
  });
}

/** Your public profile's address, when it's on. */
const myPage = () => (publicProfile?.on ? publicProfile.url : "");

/** Who put a loadout together, linked to their public profile when they have one. */
function curatorName(name: string, page: string): HTMLElement {
  return page ? el("button", { class: "link-button curator-link", type: "button", title: `Open ${name}'s profile on modnip.app`, onClick: () => call("open_page", { url: page }) }, name) : el("strong", {}, name);
}

/** The loadout in use, above its mods: description, who put it together, Share. */
function loadoutPanel(game: Game, p: Detail["presets"][number]): HTMLElement {
  const curator = p.creator || p.by || (p.shared ? "Modnip" : myName() || "You");
  const own = !p.creator && !p.shared;
  const pic = own && myPicture() ? el("img", { class: discord ? "lv-avatar small" : "lv-avatar small pixel", src: myPicture()!, alt: "" }) : null;
  const editDescription = async () => {
    const text = await textDialog(`Description of “${p.name}”`, "Shown here and when you share it.", p.description ?? "", "Save");
    if (text === null) return;
    const r = await call<Changed>("set_preset_description", { key: game.key, name: p.name, description: text });
    if (r) { applyChange(r); toast(text ? "Description saved" : "Description removed"); }
  };
  const menu = (e: Event) => contextMenu(e as MouseEvent, p.name, [
    { label: "Share", icon: ICONS.share, run: () => shareLoadoutDialog(game, p.name) },
    { label: "Edit loadout", icon: ICONS.pencil, run: () => editPresetDialog(game, detail!, p.name) },
    { label: "Change icon", icon: ICONS.eye, run: () => loadoutIconDialog(game, p) },
    "line",
    { label: "Delete loadout", icon: ICONS.trash, danger: true, run: () => deleteLoadout(game, p.name) },
  ]);
  return el("div", { class: "loadout-panel", onContextmenu: menu },
    el("button", { class: "loadout-icon-button", type: "button", title: "Change icon", "aria-label": `Change the icon of ${p.name}`, onClick: () => loadoutIconDialog(game, p) },
      loadoutIcon(game, p, "loadout-panel-img"), el("span", { class: "avatar-edit" }, icon(ICONS.pencil))),
    el("div", { class: "loadout-panel-text" },
      el("div", { class: "loadout-panel-title" }, p.name),
      el("div", { class: "muted small loadout-panel-meta" }, plural(p.count, game.key === MINECRAFT ? "project" : modWord(game)), p.target ? ` · ${p.target}` : "",
        " · Curated by ", pic, curatorName(curator, own ? myPage() : p.byUrl ?? "")),
      p.description
        ? el("p", { class: "loadout-panel-about" }, p.description)
        : el("button", { class: "link-button small", type: "button", onClick: editDescription }, "Add a description"),
    ),
    el("div", { class: "loadout-panel-actions" },
      p.description ? iconButton("Edit the description", ICONS.pencil, editDescription, "icon-button subtle") : null,
      button("Share", ICONS.share, () => shareLoadoutDialog(game, p.name), "button small")),
  );
}

// Right-click menus

type MenuItem = { label: string; icon?: string; danger?: boolean; disabled?: boolean; run?: () => void; more?: MenuItem[] } | "line" | null | false | undefined;
let closeContextMenu = () => {};

/** A menu where the mouse is (or under the row, from the keyboard's menu key). */
function contextMenu(e: MouseEvent, label: string, items: MenuItem[]) {
  // Text boxes and selects keep their own menu.
  if ((e.target as HTMLElement).closest("input:not([type=checkbox]), textarea, select")) return;
  e.preventDefault();
  e.stopPropagation();
  closeContextMenu();
  const from = document.activeElement as HTMLElement | null;
  const menu = el("div", { class: "menu context-menu", role: "menu", "aria-label": label });
  const buttons = () => [...menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  const fill = (list: MenuItem[], back?: MenuItem[]) => {
    const shown = list.filter(Boolean) as (Exclude<MenuItem, null | false | undefined>)[];
    // No line at the top, at the bottom, or twice in a row.
    const tidy = shown.filter((x, i) => x !== "line" || (i > 0 && shown[i - 1] !== "line" && shown.slice(i).some((y) => y !== "line")));
    menu.replaceChildren(
      ...(back ? [el("button", { class: "menu-item", type: "button", role: "menuitem", onClick: () => { fill(back); buttons()[0]?.focus(); } }, icon(ICONS.back), el("span", {}, "Back")), el("div", { class: "menu-line", role: "separator" })] : []),
      ...tidy.map((x) => x === "line" ? el("div", { class: "menu-line", role: "separator" })
        : el("button", {
          class: `menu-item${x.danger ? " danger" : ""}`, type: "button", role: "menuitem", disabled: x.disabled, "aria-haspopup": x.more ? "menu" : undefined,
          onClick: () => { if (x.more) { fill(x.more, list); buttons()[1]?.focus(); } else { close(); x.run?.(); } },
        }, x.icon ? icon(x.icon) : el("span", { class: "menu-gap" }), el("span", {}, x.label), x.more ? el("span", { class: "menu-more", "aria-hidden": "true" }, icon(ICONS.chevron)) : null)));
    place();
  };
  const row = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const keyboard = !e.clientX && !e.clientY || e.button !== 2;
  const place = () => {
    const x = keyboard ? row.left + 24 : e.clientX, y = keyboard ? row.bottom - 6 : e.clientY;
    const { offsetWidth: w, offsetHeight: h } = menu;
    menu.style.left = `${Math.max(6, Math.min(x, window.innerWidth - w - 6))}px`;
    menu.style.top = `${Math.max(6, y + h + 6 > window.innerHeight ? Math.min(y - h, window.innerHeight - h - 6) : y)}px`;
  };
  const outside = (ev: Event) => { if (!menu.contains(ev.target as Node)) close(); };
  const onKey = (ev: KeyboardEvent) => {
    if (ev.key === "Escape" || ev.key === "Tab") { ev.preventDefault(); ev.stopPropagation(); close(); from?.focus?.(); return; }
    if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(ev.key)) return;
    ev.preventDefault();
    const all = buttons(), at = all.indexOf(document.activeElement as HTMLButtonElement);
    const to = ev.key === "Home" ? 0 : ev.key === "End" ? all.length - 1 : ev.key === "ArrowDown" ? (at + 1) % all.length : (at <= 0 ? all.length : at) - 1;
    all[to]?.focus();
  };
  const close = () => {
    menu.remove();
    document.removeEventListener("pointerdown", outside, true); document.removeEventListener("keydown", onKey, true);
    document.removeEventListener("wheel", outside, true); window.removeEventListener("blur", close); window.removeEventListener("resize", close);
    closeContextMenu = () => {};
  };
  closeContextMenu = close;
  document.body.append(menu);
  fill(items);
  document.addEventListener("pointerdown", outside, true); document.addEventListener("keydown", onKey, true);
  document.addEventListener("wheel", outside, true); window.addEventListener("blur", close); window.addEventListener("resize", close);
  menu.tabIndex = -1;
  (keyboard ? buttons()[0] : menu)?.focus({ preventScroll: true });
}

/** Do something that needs a game's page open first. */
async function withGame(key: string, then: (game: Game) => void) {
  if (key !== currentKey || !detail) await selectGame(key);
  const game = games.find((g) => g.key === key);
  if (game && detail && currentKey === key) then(game);
}

function gameMenu(e: MouseEvent, game: Game) {
  const updates = updateCounts[game.key] ?? 0;
  const vr = game.key === "halo-ce" && !!game.loader?.version || game.key === currentKey && (game.key === MINECRAFT && minecraftVrOn() || game.key === HOGWARTS && hogwartsVrOn());
  const play = (kind: string) => call("open_link", { key: game.key, kind });
  const canPlay = game.found && (!!game.steamAppid || game.canPlay);
  contextMenu(e, game.name, [
    ...(vr ? [{ label: "Play in VR", icon: ICONS.play, disabled: !canPlay, run: () => playInVr(game) }, { label: "Play on monitor", icon: ICONS.play, disabled: !canPlay, run: () => play("play-flat") }]
      : game.key === BEAT_SABER ? [canPlay && { label: "Play in VR", icon: ICONS.play, run: async () => { stopClip(); if (await headsetReady(game)) play("play"); } }]
      : [canPlay && { label: "Play", icon: ICONS.play, run: () => play("play") }]),
    !!updates && { label: `Update ${plural(updates, modWord(game))}`, icon: ICONS.download, run: () => withGame(game.key, updateAllMods) },
    "line",
    favorites.has(game.key) ? { label: "Remove from favorites", icon: ICONS.star, run: () => toggleFavorite(game.key) } : { label: "Add to favorites", icon: ICONS.star, run: () => toggleFavorite(game.key) },
    { label: "Game settings", icon: ICONS.gear, run: () => withGame(game.key, gameSettings) },
    "line",
    { label: "Open mods folder", icon: ICONS.folder, run: () => call("open_mods_folder", { key: game.key }) },
    game.found && { label: "Open game folder", icon: ICONS.folder, run: () => call("open_game_folder", { key: game.key }) },
    !["Other", "Disc"].includes(game.store) && { label: `Open on ${game.store}`, icon: ICONS.store, run: () => call("open_link", { key: game.key, kind: "store" }) },
    !game.found && "line",
    !game.found && { label: "Remove from sidebar", icon: ICONS.close, run: () => removeFromSidebar(game) },
  ]);
}

function modMenu(e: MouseEvent, game: Game, mod: Mod) {
  const d = detail!;
  // On one of several selected mods, the menu is for all of them.
  if (selected.size > 1 && selected.has(mod.name)) {
    const chosen = d.mods.filter((m) => selected.has(m.name));
    const turn = async (on: boolean) => {
      let last: Changed | undefined;
      const warnings: string[] = [];
      for (const m of chosen.filter((m) => m.enabled !== on)) {
        const r = await call<Changed>("set_mod_enabled", { key: game.key, name: m.name, enabled: on });
        if (r) { last = r; warnings.push(...r.warnings); }
      }
      if (last && currentKey === game.key) applyChange({ ...last, warnings: [...new Set(warnings)] });
    };
    contextMenu(e, `${chosen.length} mods`, [
      { label: `Turn ${chosen.length} ${modWord(game)}s on`, disabled: !game.found || chosen.every((m) => m.enabled), run: () => turn(true) },
      { label: `Turn ${chosen.length} ${modWord(game)}s off`, disabled: !game.found || chosen.every((m) => !m.enabled), run: () => turn(false) },
      "line",
      { label: `Remove ${chosen.length} ${modWord(game)}s`, icon: ICONS.trash, danger: true, run: () => removeSelected(game) },
    ]);
    return;
  }
  const info = siteInfo(game.key, mod.name);
  const loadouts = d.presets.filter((p) => !p.session && !p.mods.includes(mod.name));
  contextMenu(e, mod.name, [
    { label: mod.enabled ? "Turn off" : "Turn on", icon: mod.enabled ? ICONS.close : ICONS.check, disabled: !game.found || busy.has(mod.name), run: async () => {
      busy.add(mod.name); renderMain();
      const r = await call<Changed>("set_mod_enabled", { key: game.key, name: mod.name, enabled: !mod.enabled });
      busy.delete(mod.name);
      if (r && currentKey === game.key) applyChange(r); else renderMain();
    } },
    info?.update && { label: info.updateId ? `Update to ${info.latestVersion}` : `Get ${info.latestVersion} from its page`, icon: ICONS.download, run: () => info.updateId ? updateMod(game, mod.name) : call("open_page", { url: info.filesUrl }) },
    !!loadouts.length && { label: "Add to loadout", icon: ICONS.plus, more: loadouts.map((p) => ({ label: p.name, run: async () => {
      const r = await call<Changed>("add_mod_to_loadout", { key: game.key, loadout: p.name, name: mod.name });
      if (r) { if (currentKey === game.key) applyChange(r); toast(`${mod.name} added to “${p.name}”`); }
    } })) },
    "line",
    { label: "Details", icon: ICONS.eye, run: () => modDetails(game, mod) },
    { label: "Open folder", icon: ICONS.folder, run: () => call("open_mod_folder", { key: game.key, name: mod.name }) },
    !!info?.pageUrl && { label: `Open on ${SOURCE_NAMES[info.source] ?? "its site"}`, icon: ICONS.arrow, run: () => call("open_page", { url: info.pageUrl }) },
    "line",
    { label: "Remove", icon: ICONS.trash, danger: true, run: () => removeMod(game, mod) },
  ]);
}

/** A loadout's own icon, or its game's. */
function loadoutIcon(game: Game, p: Detail["presets"][number], cls: string): HTMLElement {
  return p.icon ? el("img", { class: `${cls} pixel`, src: p.icon, alt: "" }) : thumb(game, cls);
}

/** Pick a loadout's icon: one of Modnip's avatars, your own picture, or the game's icon. */
function loadoutIconDialog(game: Game, p: Detail["presets"][number]) {
  let saving = false;
  const set = async (args: { path?: string; data?: number[] }, done: string) => {
    if (saving) return;
    saving = true;
    const r = await call<Changed>("set_preset_icon", { key: game.key, name: p.name, path: args.path ?? null, data: args.data ?? null });
    saving = false;
    if (!r) return;
    close();
    if (currentKey === game.key) applyChange(r);
    toast(done);
  };
  const pickFile = async () => {
    const path = await open({ multiple: false, title: "Choose an icon", filters: [{ name: "Pictures (.png, .jpg, .ico)", extensions: ["png", "jpg", "jpeg", "ico"] }] });
    if (typeof path === "string") await set({ path }, "Icon changed");
  };
  const close = modal(`Icon for “${p.name}”`, [
    el("div", { class: "loadout-icon-now" }, loadoutIcon(game, p, "loadout-panel-img"),
      el("p", { class: "muted small" }, "Your picture becomes pixel art. Only you see it: shared loadouts use the game's icon.")),
    el("div", { class: "row-buttons" },
      button("Choose your own…", ICONS.folder, pickFile, "button small"),
      p.icon ? button("Use the game's icon", null, () => set({}, "Back to the game's icon"), "button small subtle") : null as unknown as HTMLElement),
    el("h3", { class: "section-title" }, "Or pick one of Modnip's"),
    avatarSets((data) => set({ data }, "Icon changed")),
  ], []);
}

/** Modnip's own avatars, one row per character, in every theme's colours. */
function avatarSets(pick: (png: number[], label: string) => void): HTMLElement {
  const sets = el("div", { class: "avatar-sets" });
  fetch("/avatars/index.json").then((r) => r.json() as Promise<AvatarList>).then((list) => {
    sets.replaceChildren(...list.characters.map((c) => el("div", { class: "avatar-set" },
      el("span", { class: "muted small avatar-set-name" }, c.name),
      el("div", { class: "avatar-grid" }, ...list.avatars.filter((a) => a.character === c.id).map((a) => el("button", {
        class: "avatar-choice", type: "button", title: a.label, "aria-label": `Use ${a.label}`,
        onClick: async () => pick(Array.from(new Uint8Array(await (await fetch(`/avatars/${a.id}.png`)).arrayBuffer())), a.label),
      }, el("img", { src: `/avatars/${a.id}.png`, alt: "" })))))));
  }).catch(() => {});
  return sets;
}

async function deleteLoadout(game: Game, name: string) {
  if (!(await confirmDialog("Delete loadout?", `This deletes “${name}”. Your mods stay.`, "Delete", true))) return;
  const r = await call<Changed>("delete_preset", { key: game.key, name });
  if (r) applyChange(r);
}

// Artwork

function thumb(game: Game, cls: string): HTMLElement {
  const sprite = gameIcons[game.key];
  const src = sprite ?? LOCAL_ART[game.key]?.icon ?? null;
  if (src) {
    const img = el("img", { class: sprite ? `${cls} sprite` : cls, src, alt: "", loading: "lazy" });
    img.addEventListener("error", () => img.replaceWith(initials(game, cls)));
    return img;
  }
  return initials(game, cls);
}

function initials(game: Game, cls: string): HTMLElement {
  const letters = game.name.split(/\s+/).filter((w) => /^[A-Z]/.test(w)).map((w) => w[0]).join("").slice(0, 2);
  return el("div", { class: `${cls} initials` }, letters || game.name[0]);
}

/** Your own pictures that have been loaded, by file name (a new picture gets a new name). */
const artUrls = new Map<string, string>();

/** Load a game's own hero image and logo, so the page can be drawn with them straight away. */
async function loadArt(game: Game | undefined) {
  await Promise.all([game?.art.hero, game?.art.logo].map(async (file) => {
    if (!file || artUrls.has(file)) return;
    const url = await invoke<string>("get_artwork", { file }).catch(() => null);
    if (url) artUrls.set(file, url);
  }));
}

/** The picture to show: yours, else the usual one. */
function heroUrl(game: Game): string | null {
  return artUrls.get(game.art.hero ?? "") ?? LOCAL_ART[game.key]?.hero ?? (game.steamAppid ? `${STEAM_ART}/${game.steamAppid}/library_hero.jpg` : null);
}

function logoUrl(game: Game): string | null {
  return artUrls.get(game.art.logo ?? "") ?? (game.steamAppid ? `${STEAM_ART}/${game.steamAppid}/logo.png` : null);
}

/** The game's logo (yours or Steam's), falling back to its name in text. */
function title(game: Game): HTMLElement {
  const text = el("h1", {}, game.name);
  const src = logoUrl(game);
  if (!src) return text;
  const img = el("img", { class: "hero-logo", src, alt: game.name });
  img.addEventListener("error", () => img.replaceWith(text));
  return el("div", { class: "hero-title" }, img);
}

function betaTag() {
  return el("span", { class: "beta-tag", title: "Not tested with real mods yet" }, "Beta");
}

// Sidebar

// Favorites, sort order and when each game was last opened, kept on this PC.
const favorites = new Set<string>(JSON.parse(localStorage.getItem("favorites") ?? "[]"));
const lastOpened: Record<string, number> = JSON.parse(localStorage.getItem("lastOpened") ?? "{}");
let sortBy: "name" | "recent" = localStorage.getItem("sortBy") === "recent" ? "recent" : "name";

function sorted(list: Game[]): Game[] {
  const byName = (a: Game, b: Game) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
  return [...list].sort(sortBy === "recent" ? (a, b) => (lastOpened[b.key] ?? 0) - (lastOpened[a.key] ?? 0) || byName(a, b) : byName);
}

function toggleFavorite(key: string) {
  if (!favorites.delete(key)) favorites.add(key);
  localStorage.setItem("favorites", JSON.stringify([...favorites]));
  renderSidebar();
}

// Games that aren't installed are listed under Not installed once they've been opened, favorited or
// played here, until they're removed. Both lists are kept on this PC.
const listedGames = new Set<string>(JSON.parse(localStorage.getItem("listedGames") ?? "[]"));
const removedGames = new Set<string>(JSON.parse(localStorage.getItem("removedGames") ?? "[]"));
function saveListed() {
  localStorage.setItem("listedGames", JSON.stringify([...listedGames]));
  localStorage.setItem("removedGames", JSON.stringify([...removedGames]));
}

/** An installed game stays listed if it's uninstalled later, and one that's back is no longer removed. */
function noteInstalled() {
  let changed = false;
  for (const g of games.filter((x) => x.found)) {
    if (!listedGames.has(g.key)) { listedGames.add(g.key); changed = true; }
    if (removedGames.delete(g.key)) changed = true;
  }
  if (changed) saveListed();
}

const inNotInstalled = (g: Game) => !g.found && !removedGames.has(g.key) && (g.custom || favorites.has(g.key) || listedGames.has(g.key));

/** Take a game that isn't installed out of the sidebar. Its mods and loadouts stay. */
async function removeFromSidebar(game: Game) {
  removedGames.add(game.key);
  listedGames.delete(game.key);
  if (favorites.delete(game.key)) localStorage.setItem("favorites", JSON.stringify([...favorites]));
  saveListed();
  const next = game.key === currentKey ? sorted(games.filter((g) => g.found))[0] : undefined;
  if (next) await selectGame(next.key); else renderSidebar();
  toast(`${game.name} removed. Its mods are kept.`);
}

function renderSidebar() {
  noteInstalled();
  for (const [id, list] of [
    ["favorites", games.filter((g) => favorites.has(g.key) && g.found)],
    ["installed", games.filter((g) => g.found && !favorites.has(g.key))],
    ["missing", games.filter(inNotInstalled)],
  ] as const) {
    const ul = $(id);
    ul.replaceChildren(
      ...sorted(list).map((game) => {
        const fav = favorites.has(game.key);
        return el("li", { class: "game-row", onContextmenu: (e) => gameMenu(e as MouseEvent, game) },
          el("button", {
            class: `game-item${game.key === currentKey ? " selected" : ""}${game.found ? "" : " not-found"}`,
            type: "button",
            "aria-current": game.key === currentKey ? "page" : undefined,
            title: game.beta ? `${game.name} (Beta)` : game.name,
            onClick: () => selectGame(game.key),
          }, thumb(game, "game-thumb"), el("span", { class: "game-name" }, game.name), game.beta ? betaTag() : null,
            session?.key === game.key ? el("span", { class: "session-tag", title: session.hosting ? "Your mod session" : `In ${session.host.name}'s mod session` }, icon(ICONS.friends)) : null,
            updateCounts[game.key] ? el("span", { class: "update-count", title: `${plural(updateCounts[game.key], "mod update")} available` }, String(updateCounts[game.key])) : null),
          game.found ? el("button", {
            class: `star-button${fav ? " on" : ""}`,
            type: "button",
            "aria-label": fav ? `Remove ${game.name} from favorites` : `Add ${game.name} to favorites`,
            "aria-pressed": fav ? "true" : "false",
            title: fav ? "Remove from favorites" : "Add to favorites",
            onClick: () => toggleFavorite(game.key),
          }, icon(fav ? ICONS.starOn : ICONS.star))
            : el("button", {
              class: "star-button", type: "button", "aria-label": `Remove ${game.name} from the sidebar`, title: "Remove from sidebar",
              onClick: () => removeFromSidebar(game),
            }, icon(ICONS.close)),
        );
      }),
    );
    ul.previousElementSibling?.toggleAttribute("hidden", list.length === 0);
    ul.toggleAttribute("hidden", list.length === 0 || folded.has(id));
  }
}

// Sidebar groups (Favorites, Installed, Not installed) can be folded; remembered on this PC.
const folded = new Set<string>(JSON.parse(localStorage.getItem("foldedGroups") ?? "[]"));
for (const head of document.querySelectorAll<HTMLButtonElement>("button.nav-label[data-group]")) {
  const id = head.dataset.group!;
  head.setAttribute("aria-expanded", folded.has(id) ? "false" : "true");
  head.addEventListener("click", () => {
    if (folded.has(id)) folded.delete(id); else folded.add(id);
    localStorage.setItem("foldedGroups", JSON.stringify([...folded]));
    head.setAttribute("aria-expanded", folded.has(id) ? "false" : "true");
    renderSidebar();
  });
}

// Appearance: System follows Windows; Light or Dark overrides it, title bar included.
type Appearance = "system" | "light" | "dark";
let appearance: Appearance = (["light", "dark"].includes(localStorage.getItem("appearance") ?? "") ? localStorage.getItem("appearance") : "system") as Appearance;
function applyAppearance() {
  if (appearance === "system") document.documentElement.removeAttribute("data-theme");
  else document.documentElement.dataset.theme = appearance;
  getCurrentWindow().setTheme(appearance === "system" ? null : appearance).catch(() => {});
}
applyAppearance();

// Theme: the look used in light and dark. Modnip (warm clay), Lilac, Kettle (slate and blue, square and compact).
const PALETTES = [["modnip", "Modnip"], ["lilac", "Lilac"], ["kettle", "Kettle"], ["buddy", "Buddy"], ["nudge", "Nudge"], ["lounge", "Lounge"]] as const;
type Palette = (typeof PALETTES)[number][0];
let palette: Palette = PALETTES.find(([id]) => id === localStorage.getItem("palette"))?.[0] ?? "modnip";
function applyPalette() {
  if (palette === "modnip") document.documentElement.removeAttribute("data-palette");
  else document.documentElement.dataset.palette = palette;
}
applyPalette();

function palettePicker(): HTMLElement {
  const box = el("div", { class: "palette-picks", role: "radiogroup", "aria-label": "Theme" });
  const draw = () => box.replaceChildren(...PALETTES.map(([id, label]) =>
    el("button", {
      type: "button", role: "radio", "aria-checked": palette === id ? "true" : "false",
      class: palette === id ? "palette-pick active" : "palette-pick",
      onClick: () => { palette = id; localStorage.setItem("palette", id); applyPalette(); draw(); },
    }, el("span", { class: `palette-swatch swatch-${id}`, "aria-hidden": "true" }, el("span", {}), el("span", {}), el("span", {})), label)));
  draw();
  return box;
}
function appearancePicker(): HTMLElement {
  const box = el("div", { class: "segmented", role: "radiogroup", "aria-label": "Appearance" });
  const draw = () => box.replaceChildren(...([["system", "System"], ["light", "Light"], ["dark", "Dark"]] as const).map(([id, label]) =>
    el("button", {
      type: "button", role: "radio", "aria-checked": appearance === id ? "true" : "false",
      class: appearance === id ? "active" : "",
      onClick: () => { appearance = id; localStorage.setItem("appearance", id); applyAppearance(); draw(); },
    }, label)));
  draw();
  return box;
}

// Main pane

/** Where the game comes from, linking to its store page. */
function storeTag(game: Game): HTMLElement {
  if (game.store === "Other") return el("span", { class: "store-tag" }, "Added by hand");
  if (game.store === "Disc") return el("span", { class: "store-tag" }, "PC disc");
  return el("button", {
    class: "store-tag", type: "button", title: `Open ${game.name} on ${game.store}`,
    onClick: () => call("open_link", { key: game.key, kind: "store" }),
  }, icon(ICONS.store), game.store);
}

function loaderPill(game: Game): HTMLElement | null {
  const loader = game.loader;
  if (!loader) return null;
  if (loader.version) {
    const newer = loaderUpdates[game.key]?.latest;
    if (newer) {
      return el("div", { class: "pill pill-ok pill-update", title: `${loader.name} ${newer} is available` },
        el("span", { class: "dot" }), `${loader.name} ${loader.version}`,
        el("button", { class: "pill-link", type: "button", onClick: () => updateLoader(game, loader, newer) },
          icon(ICONS.download), `Update ${newer}`));
    }
    if (loader.off) {
      return el("div", { class: "pill pill-off", title: `${loader.name} is off. Play in VR turns it back on.` },
        el("span", { class: "dot" }), `${loader.name} ${loader.version} · VR off`);
    }
    return el("div", { class: "pill pill-ok", title: `${loader.name} is installed` },
      el("span", { class: "dot" }), `${loader.name} ${loader.version}`);
  }
  return el("div", { class: "pill pill-warn" },
    el("span", { class: "dot" }),
    `${loader.name} undetected`,
    el("button", { class: "pill-link", type: "button", onClick: () => game.key === RAILROADER && game.found ? ummDialog(game) : loader.installable && (game.found || loaderHost(loader) === "Thunderstore") ? loaderDialog(game, loader) : call("open_link", { key: game.key, kind: "loader" }) },
      `Get ${loader.name}`, icon(ICONS.arrow)),
  );
}

// On Linux, BepInEx only loads when Steam starts the game with the right launch option.
function launchHintNote(game: Game): HTMLElement | null {
  const h = game.launchHint;
  if (!h || h.set) return null;
  const copy = el("button", { class: "button", type: "button", onClick: async () => {
    await navigator.clipboard.writeText(h.option); toast("Launch option copied");
  } }, "Copy");
  return el("div", { class: "launch-hint" },
    el("p", {}, `${game.loader?.name ?? "BepInEx"} needs a Steam launch option. In Steam, right-click ${game.name} → Properties → Launch options, and paste:`),
    el("div", { class: "launch-hint-row" }, el("code", {}, h.option), copy),
    el("p", { class: "muted" }, h.proton ? "For the Windows version, through Proton." : "For the native Linux version."));
}

// Newer versions of each game's loader, checked when the game is opened (at most every 6 hours).
const loaderUpdates: Record<string, { at: number; latest: string | null }> = {};
async function refreshLoaderUpdate(key: string, force = false) {
  const have = loaderUpdates[key];
  if (!force && have && Date.now() - have.at < 6 * 3600_000) return;
  const r = await invoke<{ latest: string } | null>("check_loader_update", { key }).catch(() => undefined);
  if (r === undefined) return;
  const latest = r?.latest ?? null;
  const changed = have?.latest !== latest;
  loaderUpdates[key] = { at: Date.now(), latest };
  if (changed && key === currentKey) renderMain();
}

async function updateLoader(game: Game, loader: Loader, newer: string) {
  if (game.key === RAILROADER && game.found) return ummDialog(game, newer);
  if (!loader.installable || !game.found) { call("open_link", { key: game.key, kind: "loader" }); return; }
  const ok = await confirmDialog(`Update ${loader.name}?`,
    `Close the game first. Modnip gets ${loader.name} ${newer} from ${loaderHost(loader)}. Your settings are kept.`, "Update");
  if (!ok) return;
  toast(`Updating ${loader.name}…`);
  const r = await call<string>("install_loader", { key: game.key });
  if (r) { toast(`${loader.name} updated. Start the game once to finish.`); await refresh(true); refreshLoaderUpdate(game.key, true); }
}

function loaderHost(loader: Loader) {
  return loader.url.includes("github.com") ? "GitHub" : "Thunderstore";
}

/** Install a loader (BepInEx) for the user, or show how to do it by hand. */
function loaderDialog(game: Game, loader: Loader) {
  if (game.key === BG3) return scriptExtenderDialog(game);
  if (loaderHost(loader) === "GitHub") return githubLoaderDialog(game, loader);
  const steps = el("ol", { class: "steps" },
    el("li", {}, "Download ", el("strong", {}, loader.name), " from its Thunderstore page with ", el("strong", {}, "Manual Download"), "."),
    el("li", {}, "Open the zip, then the ", el("code", {}, "BepInExPack"), " folder inside it."),
    el("li", {}, "Copy everything in it next to the game's .exe, including the ", el("code", {}, "BepInEx"), " folder and ", el("code", {}, "winhttp.dll"), "."),
    el("li", {}, "Start the game once, then close it, so ", loader.name, " can finish."),
  );
  let close = () => {};
  const auto = button(`Install for me`, null, async () => {
    auto.setAttribute("disabled", "");
    auto.lastChild!.textContent = "Installing…";
    const r = await call<string>("install_loader", { key: game.key });
    close();
    if (r) { toast(`${loader.name} installed. Start the game once to finish.`); await refresh(true); refreshLoaderUpdate(game.key, true); }
  }, "button primary");
  if (!game.found) auto.setAttribute("disabled", "");
  close = modal(`Install ${loader.name}`, [
    game.found ? null : el("p", { class: "note" }, `Install ${game.name} first.`),
    el("p", {}, `${game.name} needs ${loader.name} to load mods. It goes in the game's own folder.`),
    el("p", { class: "note warn-note" }, `Uninstalling Modnip doesn't remove it. To remove it yourself, delete the BepInEx folder, winhttp.dll and doorstop_config.ini from the game's folder.`),
    el("h3", { class: "section-title" }, "Or install it yourself"),
    steps,
    el("div", { class: "row-buttons" },
      button(`${loader.name} on Thunderstore`, ICONS.globe, () => call("open_link", { key: game.key, kind: "loader" }), "button small"),
      ...(game.found ? [button("Open game folder", ICONS.folder, () => call("open_game_folder", { key: game.key }), "button small")] : []),
    ),
  ], [button("Cancel", null, () => close(), "button subtle"), auto], { wide: true });
}

/** Baldur's Gate 3's Script Extender: one file in the game's bin folder, which fetches the rest and keeps it up to date. */
function scriptExtenderDialog(game: Game) {
  let close = () => {};
  const auto = button("Install for me", null, async () => {
    auto.setAttribute("disabled", "");
    auto.lastChild!.textContent = "Installing…";
    const r = await call<string>("install_loader", { key: game.key });
    close();
    if (r) { toast("Script Extender installed. Start the game once to finish."); await refresh(true); }
  }, "button primary");
  close = modal("Install the Script Extender", [
    el("p", {}, "Some mods need Norbyte's Script Extender. Modnip tells you when one does."),
    el("p", {}, "It's one file in the game's folder, and it keeps itself up to date."),
    el("p", { class: "note warn-note" }, "Uninstalling Modnip doesn't remove it. To remove it yourself, delete ", el("code", {}, "DWrite.dll"), " from the game's ", el("code", {}, "bin"), " folder."),
    el("h3", { class: "section-title" }, "Or install it yourself"),
    el("ol", { class: "steps" },
      el("li", {}, "Download the newest .zip from GitHub."),
      el("li", {}, "Put ", el("code", {}, "DWrite.dll"), " from it in the game's ", el("code", {}, "bin"), " folder, next to ", el("code", {}, "bg3.exe"), "."),
      el("li", {}, "Start the game once.")),
    el("div", { class: "row-buttons" },
      button("Script Extender on GitHub", ICONS.globe, () => call("open_link", { key: game.key, kind: "loader" }), "button small"),
      button("Open game folder", ICONS.folder, () => call("open_game_folder", { key: game.key }), "button small")),
  ], [button("Cancel", null, () => close(), "button subtle"), auto], { wide: true });
}

const RAILROADER = "railroader";

/** Set Unity Mod Manager up in Railroader, or update it from the zip on Nexus Mods (`newer` is its version). */
function ummDialog(game: Game, newer?: string) {
  let close = () => {};
  const install = async (b: HTMLElement, zip: string | null) => {
    b.setAttribute("disabled", "");
    b.lastChild!.textContent = "Setting up…";
    const version = await call<string>("install_umm", { zip });
    close();
    if (version === null) return;
    toast(`Unity Mod Manager ${version} set up. Start the game once to check.`);
    await refresh(true);
    refreshLoaderUpdate(game.key, true);
    if (currentKey === game.key) renderMain();
  };
  const auto = button("Set it up for me", ICONS.download, () => install(auto, null), "button primary");
  const choose = button("Choose the zip…", ICONS.zip, async () => {
    const zip = await open({ title: "Choose Unity Mod Manager's zip", defaultPath: await downloadDir().catch(() => undefined), filters: [{ name: "UnityModManager (.zip)", extensions: ["zip"] }] });
    if (typeof zip === "string") await install(choose, zip);
  }, newer ? "button primary" : "button small");
  const nexus = button("Unity Mod Manager on Nexus Mods", ICONS.globe, () => call("open_link", { key: game.key, kind: "loader" }), "button small");
  if (newer) {
    close = modal("Update Unity Mod Manager", [
      el("p", {}, `Unity Mod Manager ${newer} is out. Close the game, download the zip from Nexus Mods, then choose it here. Your mods and settings are kept.`),
      el("div", { class: "row-buttons" }, nexus),
    ], [button("Cancel", null, () => close(), "button subtle"), choose]);
    return;
  }
  close = modal("Set up Unity Mod Manager", [
    el("p", {}, `${game.name} needs Unity Mod Manager to load mods. Close the game first. Modnip downloads it from its author's Dropbox.`),
    el("p", { class: "note warn-note" }, "Uninstalling Modnip doesn't remove it. To turn it off yourself, delete ", el("code", {}, "winhttp.dll"), " and ", el("code", {}, "doorstop_config.ini"), " from the game's folder. Its other files are in ", el("code", {}, "Railroader_Data\\Managed\\UnityModManager"), "."),
    el("h3", { class: "section-title" }, "Or do it yourself"),
    el("p", {}, "Download the zip from Nexus Mods and choose it here. Or unzip it outside the game's folder, run ", el("code", {}, "UnityModManager.exe"), ", pick Railroader and ", el("strong", {}, "DoorstopProxy"), ", and press Install."),
    el("div", { class: "row-buttons" }, nexus, choose),
  ], [button("Cancel", null, () => close(), "button subtle"), auto], { wide: true });
}

/** The last checklist, so the card doesn't blink while it's read again. */
let railroaderSteps: VrStep[] | null = null;

/** "Get Railroader ready for mods": the game, its folder and Unity Mod Manager, with a button for what isn't done. */
function railroaderSetupCard(game: Game): HTMLElement {
  const card = el("details", { class: "card setup-card" }) as HTMLDetailsElement;
  const action = (s: VrStep): HTMLElement | string => {
    if (s.ok) return "";
    switch (s.id) {
      case "game": return button("Choose game folder", ICONS.folder, () => chooseInstallFolder(game), "button small");
      case "folder": return allowWritingButton(game);
      case "umm": return button("Set up Unity Mod Manager", ICONS.download, () => ummDialog(game), "button small primary");
      default: return "";
    }
  };
  const draw = (steps: VrStep[]) => {
    const ready = steps.every((s) => s.ok || s.optional);
    if (!ready) card.open = true;
    card.replaceChildren(...vrChecklist(steps, ready ? "Ready for mods" : "Get Railroader ready for mods", action));
  };
  if (railroaderSteps) draw(railroaderSteps);
  else card.append(el("summary", { class: "setup-summary" }, el("strong", {}, "Get Railroader ready for mods"), el("span", { class: "muted" }, "Checking…")));
  invoke<VrStep[]>("railroader_setup").then((steps) => {
    if (!steps.length) return;
    railroaderSteps = steps;
    draw(steps);
  }).catch((e) => logError("railroader setup", e));
  return card;
}

/** One admin prompt so this account can change a game's mods folder under Program Files. */
function allowWritingButton(game: Game): HTMLElement {
  const b = button("Allow Modnip to write here", ICONS.folder, async () => {
    b.setAttribute("disabled", "");
    toast("Choose Yes when Windows asks.");
    const r = await call<Changed>("allow_writing", { key: game.key });
    b.removeAttribute("disabled");
    if (r) { applyChange(r); await refresh(true); toast("Modnip can now add mods to this folder"); }
  }, "button small primary");
  b.title = "Lets Modnip change this folder. Windows asks once.";
  return b;
}

type VrStep = { id: string; title: string; ok: boolean; optional: boolean; detail: string };

/** Newer Chimera releases found, by game key (checked when Halo's page opens). */
const chimeraUpdates: Record<string, string> = {};
let chimeraCheckedAt = 0;

/** Copy Halo out of Program Files, then (one admin prompt) repoint it and remove the old folder. */
function moveGameDialog(game: Game) {
  const input = el("input", { type: "text", class: "text-input", value: "C:\\Games\\Halo", spellcheck: "false" }) as HTMLInputElement;
  const browse = button("Browse…", ICONS.folder, async () => {
    const picked = await open({ directory: true, title: "Choose where to put Halo" });
    if (typeof picked === "string") input.value = /\\halo$/i.test(picked) ? picked : `${picked.replace(/\\$/, "")}\\Halo`;
  }, "button small");
  let close = () => {};
  const go = button("Move", null, async () => {
    go.setAttribute("disabled", "");
    go.lastChild!.textContent = "Moving…";
    toast("Copying Halo. Choose Yes when Windows asks.");
    const r = await call<Changed>("move_game", { key: game.key, dest: input.value });
    close();
    if (r) { toast(`Halo moved to ${input.value}`); await refresh(true); }
  }, "button primary");
  close = modal("Move Halo out of Program Files", [
    el("p", {}, "HaloCEVR can't save its settings in Program Files. Close Halo first. Modnip copies it to the new folder, then asks Windows once for permission to:"),
    el("ul", { class: "steps" },
      el("li", {}, "point Halo's registry entry at the new folder"),
      el("li", {}, "update your Halo shortcuts"),
      el("li", {}, "delete the old copy in Program Files")),
    el("p", { class: "muted small" }, "Your saved games and settings don't move. If you choose No, nothing changes."),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "New folder"), el("div", { class: "move-row" }, input, browse)),
  ], [button("Cancel", null, () => close(), "button subtle"), go], { wide: true });
}

/** "Get Halo ready for VR": each thing HaloCEVR needs, with a way to fix it. */
// Minecraft: Java Edition. Mods are made for one Minecraft version and one loader, so the page
// works on one of each at a time (the "target"); each mod keeps a file for every target used.
let mcInfo: MinecraftInfo | null = null;
let mcLoading: Promise<void> | null = null;

function loadMinecraft(force = false): Promise<void> {
  if (mcLoading && !force) return mcLoading;
  mcLoading = (async () => {
    const info = await invoke<MinecraftInfo>("minecraft_info").catch(async (e) => { await logError("minecraft", e); return null; });
    if (info) {
      mcInfo = info;
      // The first time, Modnip chooses a version; take the detail that has it.
      if (currentKey === MINECRAFT && !detail?.mcTarget) detail = (await invoke<Detail>("get_detail", { key: MINECRAFT }).catch(() => null)) ?? detail;
    }
    mcLoading = null;
    if (currentKey === MINECRAFT && !document.querySelector(".overlay")) renderMain();
  })();
  return mcLoading;
}

const mcVersionLabel = (i: McInstance) => (i.usable && i.version ? `${i.version} with ${mcLoaderName(i.loader)}` : [i.version, "no mod loader"].filter(Boolean).join(" · "));

/** Getting a version ready (the loader, then the mods' files) is under way. */
let mcBusy = false;

/** What's still needed before the chosen version can be played with these mods. */
function minecraftNeeds(info: MinecraftInfo) {
  return { loader: !info.profile, files: info.missing.length };
}

/** The bar above the tabs: what's being played, whether it's ready, and one button for the next step. */
function minecraftBar(game: Game): HTMLElement {
  const info = mcInfo;
  const t = detail?.mcTarget ?? info?.target;
  // After a switch, what was read is about the old version until it's read again.
  if (!info || !t || t.version !== info.target.version || t.loader !== info.target.loader) return el("div", { class: "card mc-bar" },
    el("span", { class: "dep-dot optional" }),
    el("div", { class: "setup-text" },
      el("div", { class: "mc-bar-title" }, t ? `Minecraft ${t.version} with ${mcLoaderName(t.loader)}` : "Minecraft"),
      el("div", { class: "muted small" }, "Checking…")));
  const loader = mcLoaderName(t.loader);
  const own = info.instance;
  const needs = minecraftNeeds(info);
  const ready = !needs.loader && !needs.files;
  const files = `${plural(needs.files, "mod")} ${needs.files === 1 ? "needs its" : "need their"} ${t.version} download`;
  const state: (Node | string)[] = mcBusy ? ["Getting it ready…"]
    : own && needs.loader ? [`This instance is now ${mcVersionLabel(own)}. These mods won't load in it.`]
    : needs.loader ? [`The Minecraft Launcher needs ${loader} to load mods${needs.files ? `, and ${files}` : ""}.`]
    : needs.files ? [`Almost ready: ${files}.`]
    : own?.launcher === "prism" ? ["Ready. Play starts it with Prism Launcher."]
    : own?.launcher === "curseforge" ? ["Ready. Play opens the CurseForge app: start ", el("strong", {}, own.name), " there."]
    : ["Ready. Play opens the Minecraft Launcher: pick ", el("strong", {}, own?.name ?? info.instances.find((i) => i.current)?.name ?? `${loader} ${t.version}`), " there."];
  const next = mcBusy ? button("Getting ready…", null, () => {}, "button small primary", true)
    : own && needs.loader ? (own.version && own.usable !== false && own.loader !== "vanilla" ? button(`Use ${mcVersionLabel(own)}`, null, async () => {
      const r = await call<Changed>("set_minecraft_target", { version: own.version, loader: own.loader });
      if (r) { applyChange(r); await minecraftSwitched(game); }
    }, "button small primary") : null)
    : ready ? null
    : needs.loader && !info.canInstallLoader ? button(`Get ${loader}`, ICONS.globe, () => call("open_page", { url: info.loaderPage }), "button small primary")
    : button("Get it ready", ICONS.download, () => minecraftGetReady(), "button small primary");
  return el("div", { class: "card mc-bar" },
    el("span", { class: `dep-dot${ready ? " ok" : ""}` }),
    el("div", { class: "setup-text", title: own?.dir ?? "" },
      el("div", { class: "mc-bar-title" }, own ? own.name : `Minecraft ${t.version} with ${loader}`,
        own ? el("span", { class: "muted" }, ` · ${t.version} with ${loader}`) : null),
      el("div", { class: "muted small" }, ...state)),
    el("div", { class: "mc-bar-actions" },
      next,
      button("Change", null, () => minecraftChooseDialog(game), "button small", mcBusy),
      minecraftMoreMenu()));
}

/** Things only some people need, out of the way until they're looked for. */
function minecraftMoreMenu(): HTMLElement {
  const item = (label: string, note: string, run: () => void) => el("button", { class: "menu-item check-item", type: "button", role: "menuitem", onClick: () => { close(); run(); } },
    el("span", { class: "check-text" }, el("span", {}, label), el("span", { class: "muted small" }, note)));
  const menu = el("div", { class: "menu mc-more", role: "menu" },
    item("Play in VR", "Set Minecraft up for a VR headset.", () => {
      mcVrOpen = true; tab = "installed"; renderMain();
      document.querySelector(".mc-vr")?.scrollIntoView({ block: "nearest" });
    }),
    item("Set up a server", "Copy mods to a server, or make a Compose file.", () => serverDialog(detail?.activePreset ?? null)));
  const wrap = el("div", { class: "menu-wrap" });
  const onDoc = (e: Event) => { if (!wrap.contains(e.target as Node)) close(); };
  const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
  const close = () => { wrap.classList.remove("open"); trigger.setAttribute("aria-expanded", "false"); document.removeEventListener("mousedown", onDoc); document.removeEventListener("keydown", onKey); };
  const trigger = el("button", { class: "button small subtle", type: "button", "aria-haspopup": "menu", "aria-expanded": "false", onClick: () => {
    if (wrap.classList.toggle("open")) { trigger.setAttribute("aria-expanded", "true"); document.addEventListener("mousedown", onDoc); document.addEventListener("keydown", onKey); (menu.firstElementChild as HTMLElement | null)?.focus(); }
    else close();
  } }, "More", icon(ICONS.chevron));
  wrap.append(trigger, menu);
  return wrap;
}

/** One place to choose what to play: something already on this PC, or any other version. */
async function minecraftChooseDialog(game: Game) {
  // Read again, in case one was made or changed in its launcher meanwhile.
  await loadMinecraft(true);
  const info = mcInfo;
  if (!info) { toast("Couldn't find your Minecraft versions. Try again.", "warn"); return; }
  const usable = info.instances.filter((i) => i.usable);
  const hidden = info.instances.length - usable.length;
  let close = () => {};
  const row = (i: McInstance) => {
    // .minecraft is always listed; without a name of its own it goes by the version chosen for it.
    const name = i.name === ".minecraft" && i.version ? `${mcLoaderName(i.loader)} ${i.version}` : i.name;
    const about = [mcLauncherName(i.launcher), mcVersionLabel(i), i.modsOn ? `${plural(i.modsOn, "mod")} on` : ""].filter(Boolean).join(" · ");
    return el("div", { class: "mod-row mc-instance" },
      el("span", { class: `dep-dot${i.current ? " ok" : " optional"}` }),
      el("div", { class: "setup-text", title: i.dir }, el("div", { class: "setup-title" }, name), el("div", { class: "muted small" }, about)),
      i.current ? el("span", { class: "muted small" }, "In use")
        : button("Switch", null, async () => {
          close();
          const r = await call<Changed>("set_minecraft_instance", { id: i.id });
          if (!r) return;
          applyChange(r);
          await refresh(true);
          toast(`Now playing ${name}`);
          await minecraftSwitched(game);
        }, "button small"));
  };
  // Another version is played from .minecraft; someone with only Prism or CurseForge makes it there.
  const home = !info.instance || info.instances.some((i) => i.shared);
  const now = info.target;
  const version = el("select", { class: "select", "aria-label": "Minecraft version" },
    ...(info.versions.length ? info.versions : [now.version]).map((v) => el("option", { value: v, selected: v === now.version }, v)));
  const loader = el("select", { class: "select", "aria-label": "Mod loader" },
    ...MC_LOADERS.map(([id, label]) => el("option", { value: id, selected: id === now.loader }, label)));
  const canFind = home && !info.instance && !!detail?.mods.some((m) => m.origin && ["modrinth", "curseforge"].includes(m.origin.source));
  close = modal("Which Minecraft do you want to play?", [
    usable.length ? el("h3", { class: "section-title" }, "On this PC") : null,
    usable.length ? el("div", { class: "card mc-instances" }, ...usable.map(row)) : null,
    hidden ? el("p", { class: "muted small" }, `${plural(hidden, "other")} hidden: no mod loader. Add one in ${hidden === 1 ? "its" : "their"} launcher.`) : null,
    home ? el("h3", { class: "section-title" }, "Another version") : null,
    home ? el("div", { class: "mc-another" },
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Minecraft"), version),
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Mod loader"), loader),
      button("Switch", null, () => { close(); minecraftPlayVersion(game, version.value, loader.value); }, "button small")) : null,
    home ? el("p", { class: "muted small" }, "A mod loader adds mods to Minecraft. Not sure? Choose Fabric, unless your mods need another.") : null,
    canFind ? el("button", { class: "link-button small", type: "button", onClick: () => { close(); minecraftFindVersion(game); } }, "Find the newest version all my mods work on") : null,
  ], [button("Done", null, () => close(), "button subtle")], { wide: true });
}

/** Play a Minecraft version from .minecraft, leaving an instance with a folder of its own if one is in use. */
async function minecraftPlayVersion(game: Game, version: string, loader: string) {
  const info = mcInfo;
  if (info?.instance) {
    const home = info.instances.find((i) => i.shared);
    if (!home) return;
    const left = await call<Changed>("set_minecraft_instance", { id: home.id });
    if (!left) return;
    applyChange(left);
    await refresh(true);
  } else if (info && version === info.target.version && loader === info.target.loader) return;
  const r = await call<Changed>("set_minecraft_target", { version, loader });
  if (!r) return;
  applyChange(r);
  toast(`Now playing ${version} with ${mcLoaderName(loader)}`);
  await minecraftSwitched(game);
}

/** Look for the newest version that the loadout's mods (or all of them) have files for. */
async function minecraftFindVersion(game: Game) {
  const d = detail;
  if (!d) return;
  const inUse = d.presets.find((p) => p.name === d.activePreset);
  const refs = d.mods.filter((m) => m.origin && ["modrinth", "curseforge"].includes(m.origin.source) && (!inUse || inUse.mods.includes(m.name)))
    .map((m) => ({ source: m.origin!.source, id: m.origin!.id, name: m.name }));
  if (!refs.length) { toast("Modnip can only check mods from Modrinth or CurseForge.", "warn"); return; }
  const now = d.mcTarget ? `${d.mcTarget.version}-${d.mcTarget.loader}` : undefined;
  const fit = await pickMinecraftVersion(refs, now);
  if (fit && fit.target !== now) await minecraftPlayVersion(game, fit.version, fit.loader);
}

/** Export a loadout (or the mods that are on) for a Minecraft server. */
async function serverDialog(preset: string | null) {
  const d = detail;
  if (!d) return;
  const source = el("select", { class: "select", "aria-label": "Which mods" },
    el("option", { value: "", selected: !preset }, "Mods that are on"),
    ...d.presets.map((p) => el("option", { value: p.name, selected: p.name === preset }, `${p.name}${p.target ? ` · ${p.target}` : ""}`))) as HTMLSelectElement;
  const body = el("div", { class: "server-plan" }, el("p", { class: "muted" }, "Checking which mods the server needs…"));
  const compose = el("textarea", { class: "text-input compose-text", readonly: true, rows: "12", spellcheck: "false", "aria-label": "Docker Compose file" }) as HTMLTextAreaElement;
  let plan: ServerPlan | null = null;
  const chosen = () => source.value || null;
  const list = (title: string, names: string[], note = "") => names.length
    ? el("div", { class: "plan-group" }, el("div", { class: "field-label" }, `${title} (${names.length})`), note ? el("p", { class: "muted small" }, note) : null, el("p", { class: "small" }, names.join(", ")))
    : null;
  const load = async () => {
    body.replaceChildren(el("p", { class: "muted" }, "Checking which mods the server needs…"));
    try { plan = await invoke<ServerPlan>("minecraft_server_plan", { preset: chosen() }); }
    catch (e) { body.replaceChildren(el("p", { class: "note" }, await logError("server", e))); return; }
    compose.value = plan.compose;
    body.replaceChildren(...[
      el("p", {}, plan.server.length
        ? `${plural(plan.server.length, "mod")} go on a ${plan.label} server.`
        : "None of these mods go on a server."),
      list("Friends need these too", plan.playersToo, "Share the loadout so everyone has the same versions."),
      list("Left off the server", plan.clientOnly, "Only needed in players' games."),
      list("Not downloaded for this version yet", plan.notDownloaded, "The Compose file includes them. To copy them, use Get it ready on Minecraft's page first."),
      list("Added by hand", plan.handAdded, "The Compose file can't get these. Copy to a folder or zip instead."),
      el("div", { class: "form-field" }, el("span", { class: "field-label" }, "Docker Compose file"),
        el("p", { class: "muted small" }, "For the itzg/minecraft-server image. EULA set to TRUE means you accept the Minecraft EULA."),
        compose,
        el("div", { class: "row-buttons" },
          button("Copy", null, async () => { await navigator.clipboard.writeText(compose.value); toast("Compose file copied"); }, "button small"),
          button("Save…", null, async () => {
            const path = await save({ defaultPath: "docker-compose.yml", filters: [{ name: "Docker Compose", extensions: ["yml", "yaml"] }] });
            if (path && await call("save_text_file", { path, text: compose.value }) !== undefined) toast("Compose file saved");
          }, "button small"))),
    ].filter((x): x is HTMLDivElement | HTMLParagraphElement => !!x) as Node[]);
  };
  source.addEventListener("change", load);
  const exportTo = async (zip: boolean) => {
    const dest = zip
      ? await save({ defaultPath: `${(plan?.title ?? "server").replace(/[\\/:*?"<>|]/g, "")} server mods.zip`, filters: [{ name: "Zip", extensions: ["zip"] }] })
      : await open({ directory: true, title: "Choose the server's mods folder" });
    if (!dest || Array.isArray(dest)) return;
    const msg = await call<string>("minecraft_server_export", { preset: chosen(), dest, zip });
    if (msg) toast(msg);
  };
  let close = () => {};
  close = modal("Set up a Minecraft server", [
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Which mods"), source),
    body,
  ], [
    button("Done", null, () => close(), "button subtle"),
    button("Save as zip…", null, () => exportTo(true), "button"),
    button("Copy to a folder…", ICONS.folder, () => exportTo(false), "button primary"),
  ], { wide: true });
  load();
}

/** After the version changes: results are for the old one, and the new one may need setting up. */
async function minecraftSwitched(game: Game) {
  top.key = ""; search.key = "";
  delete modChecks[game.key];
  await loadMinecraft(true);
  if (!mcInfo || mcBusy) return;
  const needs = minecraftNeeds(mcInfo);
  // An instance's loader is its launcher's to change, so only its mods' files can be fetched here.
  if (needs.files && (mcInfo.instance ? !needs.loader : true) || needs.loader && !mcInfo.instance && mcInfo.canInstallLoader) await minecraftGetReady();
}

/** Everything the chosen version still needs, after asking once: its loader, then its mods' files. */
async function minecraftGetReady() {
  const info = mcInfo;
  if (!info || mcBusy) return;
  const { version, loader: id } = info.target;
  const loader = mcLoaderName(id);
  const needs = minecraftNeeds(info);
  const addLoader = needs.loader && !info.instance && info.canInstallLoader;
  if (!addLoader && !needs.files) return;
  const slow = addLoader && (id === "forge" || id === "neoforge");
  const ok = await new Promise<boolean>((resolve) => {
    let picked = false;
    const close = modal(`Get Minecraft ${version} ready?`, [
      el("p", {}, "Modnip will:"),
      el("ul", { class: "steps" },
        addLoader ? el("li", {}, "add ", el("strong", {}, `${loader} ${version}`), " to the Minecraft Launcher") : null,
        needs.files ? el("li", {}, `download the ${version} version of ${needs.files > 4 ? plural(needs.files, "mod") : info.missing.join(", ")}`) : null),
      addLoader ? el("p", { class: "muted small" }, `Close the Minecraft Launcher first.${slow ? " This can take a minute or two." : ""}`) : null,
    ], [button("Not now", null, () => close(), "button subtle"), button("Get it ready", null, () => { picked = true; close(); }, "button primary")], { onClose: () => resolve(picked) });
  });
  if (!ok) return;
  mcBusy = true;
  renderMain();
  try {
    if (addLoader && !(await call<string>("install_minecraft_loader"))) return;
    if (needs.files) {
      const r = await call<Changed>("minecraft_get_missing");
      if (!r) return;
      applyChange(r);
    }
  } finally {
    mcBusy = false;
    await loadMinecraft(true);
  }
  if (mcInfo && !minecraftNeeds(mcInfo).loader && !mcInfo.missing.length) toast(`Minecraft ${version} is ready`);
}

/** A "ready for VR" (or for mods) checklist's heading and steps, each with its button. `wanted` is false while VR is only on offer. */
function vrChecklist(steps: VrStep[], title: string, action: (s: VrStep) => HTMLElement | string, wanted = true): HTMLElement[] {
  return [
    el("summary", { class: "setup-summary" },
      el("span", { class: `dep-dot${!wanted ? " optional" : steps.every((s) => s.ok || s.optional) ? " ok" : ""}` }),
      el("strong", {}, title),
      el("span", { class: "muted" }, !wanted ? "Optional" : `${steps.filter((s) => s.ok).length} of ${steps.length} done`)),
    el("ol", { class: "setup-steps" }, ...steps.map((s) => el("li", { class: `setup-step${s.ok ? " done" : ""}` },
      el("span", { class: `dep-dot${s.ok ? " ok" : s.optional ? " optional" : ""}` }),
      el("div", { class: "setup-text" }, el("div", { class: "setup-title" }, s.title), el("div", { class: "muted" }, s.detail)),
      action(s)))),
  ];
}

// Minecraft in VR, with Vivecraft.
type VrSetup = { steps: VrStep[]; switchTo: McTarget | null };
const VIVECRAFT = { source: "modrinth", id: "wGoQDPN5", name: "Vivecraft" };
const SODIUM = { source: "modrinth", id: "AANobbMI", name: "Sodium" };
/** The last checklist, so the card doesn't blink while it's read again. */
let mcVr: VrSetup | null = null;
/** The card was opened (from More) or closed by hand; otherwise it shows when Vivecraft is on but not ready. */
let mcVrOpen: boolean | null = null;
let mcVrBusy = false;

const mcVrStep = (id: string) => mcVr?.steps.find((s) => s.id === id);
const isMod = (m: Mod, want: typeof VIVECRAFT) => (m.origin?.source === want.source && m.origin.id === want.id) || m.name.toLowerCase() === want.name.toLowerCase();
/** Vivecraft is in the game: turned on here with a file for this version, or put there another way. */
const minecraftVrOn = () => !!detail?.mods.some((m) => isMod(m, VIVECRAFT) && m.enabled && !m.unavailable) || !!mcVrStep("vivecraft")?.ok;

/** Install a mod for the version being played, or turn it on when its file is already here. */
async function minecraftAddMod(want: typeof VIVECRAFT): Promise<boolean> {
  const have = detail?.mods.find((m) => isMod(m, want) && !m.unavailable);
  const r = have
    ? await call<Changed>("set_mod_enabled", { key: MINECRAFT, name: have.name, enabled: true })
    : await call<Changed>("install_mod", { key: MINECRAFT, ...want, version: "", world: null, kind: "mod" });
  if (r) applyChange(r);
  return !!r;
}

/** Everything Modnip can do itself, in one go: the version, the loader, then Vivecraft. */
async function minecraftVrInstall(game: Game) {
  const setup = mcVr;
  const now = detail?.mcTarget ?? mcInfo?.target;
  if (!setup || !now || mcVrBusy) return;
  const t = setup.switchTo ?? now;
  const loader = mcLoaderName(t.loader);
  const needsLoader = setup.switchTo ? !mcInfo?.installed.some((p) => p.version === t.version && p.loader === t.loader) : !mcVrStep("loader")?.ok;
  const ok = await new Promise<boolean>((resolve) => {
    let done = false;
    const finish = (v: boolean) => { if (!done) { done = true; close(); resolve(v); } };
    const close = modal("Set up Minecraft for VR", [
      el("p", {}, "Modnip will:"),
      el("ul", { class: "steps" },
        setup.switchTo ? el("li", {}, `switch to Minecraft ${t.version} with ${loader}, the newest for Vivecraft. Your ${now.version} mod files are kept`) : null,
        needsLoader ? el("li", {}, `add ${loader} ${t.version} to the Minecraft Launcher`) : null,
        el("li", {}, "install Vivecraft from Modrinth and turn it on")),
      setup.switchTo ? el("p", { class: "note warn-note" }, `Opening a world in an older version can break it. For ${t.version}, make a new world or use a copy.`) : null,
      needsLoader ? el("p", { class: "muted small" }, "Close the Minecraft Launcher first.") : null,
    ], [button("Cancel", null, () => finish(false), "button subtle"), button("Set up", null, () => finish(true), "button primary")]);
    const observer = new MutationObserver(() => { if (!document.querySelector(".overlay")) { observer.disconnect(); if (!done) { done = true; resolve(false); } } });
    observer.observe(document.body, { childList: true });
  });
  if (!ok) return;
  mcVrBusy = true;
  mcVrOpen = true;
  renderMain();
  try {
    if (setup.switchTo) {
      const r = await call<Changed>("set_minecraft_target", { version: t.version, loader: t.loader });
      if (!r) return;
      applyChange(r);
    }
    if (needsLoader) {
      toast(`Installing ${loader} ${t.version}…`);
      if (!(await call<string>("install_minecraft_loader"))) return;
    }
    if (await minecraftAddMod(VIVECRAFT)) {
      localStorage.removeItem(`playMode:${MINECRAFT}`); // Play starts in VR again after setting it up
      toast("Vivecraft installed");
    }
  } finally {
    mcVrBusy = false;
    // Other mods may need files for the new version; this also reads the page again.
    if (setup.switchTo) await minecraftSwitched(game);
    else await loadMinecraft(true);
  }
}

function minecraftVrCard(game: Game): HTMLElement {
  const card = el("details", { class: "card setup-card mc-vr" }) as HTMLDetailsElement;
  const draw = () => {
    if (!mcVr) return;
    const { steps, switchTo } = mcVr;
    const ready = steps.every((s) => s.ok || s.optional);
    const own = mcInfo?.instance;
    // An instance's version and loader are its launcher's to change.
    const blocked = !!own && (!mcVrStep("version")?.ok || !mcVrStep("loader")?.ok);
    const canSetUp = !blocked && (!!switchTo || !!mcVrStep("version")?.ok) && (!mcVrStep("vivecraft")?.ok || !mcVrStep("loader")?.ok || !!switchTo);
    card.open = mcVrOpen ?? (minecraftVrOn() && !ready);
    card.hidden = !(mcVrOpen || (minecraftVrOn() && !ready));
    const action = (s: VrStep): HTMLElement | string => {
      if (s.ok || mcVrBusy) return "";
      if (s.id === "steamvr") return button("SteamVR on Steam", ICONS.globe, () => call("open_page", { url: "https://store.steampowered.com/app/250820/" }), "button small");
      if (s.id === "sodium" && mcVrStep("version")?.ok) {
        const b = button("Install Sodium", ICONS.download, async () => {
          b.setAttribute("disabled", "");
          if (await minecraftAddMod(SODIUM)) toast("Sodium installed");
          b.removeAttribute("disabled");
        }, "button small");
        return b;
      }
      return "";
    };
    card.replaceChildren(
      ...vrChecklist(steps, ready ? "Ready for VR" : "Play Minecraft in VR", action, minecraftVrOn() || mcVrBusy),
      canSetUp || mcVrBusy ? el("div", { class: "row-buttons setup-go" },
        button(mcVrBusy ? "Setting up…" : "Set up for VR", ICONS.download, () => minecraftVrInstall(game), "button small primary", mcVrBusy)) : "",
      el("p", { class: "muted setup-foot" }, ready
        ? "Connect your headset, start SteamVR, then press Play in VR."
        : "Vivecraft adds full VR to Minecraft. It needs a SteamVR headset, and doesn't run on Intel graphics on Windows."),
    );
  };
  // Most people don't play in VR, so it stays out of sight until it's wanted.
  card.hidden = !mcVrOpen;
  card.open = !!mcVrOpen;
  card.append(el("summary", { class: "setup-summary" }, el("span", { class: "dep-dot" }), el("strong", {}, "Play Minecraft in VR"), el("span", { class: "muted" }, "Checking…")));
  // Only a click on the heading counts as choosing; drawing the card opens and closes it too.
  card.addEventListener("click", (e) => { if ((e.target as Element).closest("summary")) mcVrOpen = !card.open; });
  draw();
  invoke<VrSetup>("minecraft_vr_setup").then((s) => {
    const before = minecraftVrOn();
    mcVr = s;
    // Play gets its VR choice when Vivecraft turns up in the mods folder.
    if (before !== minecraftVrOn() && currentKey === MINECRAFT && !document.querySelector(".overlay")) renderMain();
    else draw();
  }).catch((e) => logError("minecraft vr", e));
  return card;
}

// Hogwarts Legacy in VR, with UEVR.
const HOGWARTS = "hogwarts-legacy";
/** The checklist, kept so the page doesn't jump when it's redrawn. Empty where the VR mod can't run. */
let hogwartsVr: VrStep[] | null = null;
let hogwartsVrOpen: boolean | null = null;
let hogwartsVrBusy = false;
let hogwartsVrUpdate: string | null = null;
let hogwartsVrCheckedAt = 0;

const hogwartsVrOn = () => !!hogwartsVr?.find((s) => s.id === "vrmod")?.ok;

async function hogwartsVrInstall(update: boolean) {
  const ok = await confirmDialog(update ? "Update the VR mod?" : "Install the VR mod?",
    `Modnip downloads jbusfield's VR mod, with UEVR, from GitHub (about 130 MB).${update ? " Close the game first." : " It replaces any UEVR profile you have for this game. Your antivirus may warn about UEVR, because it adds itself to the running game."}`,
    update ? "Update" : "Install");
  if (!ok) return;
  hogwartsVrBusy = true;
  hogwartsVrOpen = true;
  if (currentKey === HOGWARTS) renderMain();
  toast("Downloading the VR mod…");
  const r = await call<string>("install_hogwarts_vr");
  hogwartsVrBusy = false;
  if (r) {
    hogwartsVrUpdate = null;
    if (!update) localStorage.removeItem(`playMode:${HOGWARTS}`); // Play starts in VR after setting it up
    toast(r);
  }
  if (currentKey === HOGWARTS) renderMain();
}

function hogwartsVrCard(): HTMLElement {
  const card = el("details", { class: "card setup-card" });
  const draw = () => {
    if (!hogwartsVr) return;
    card.hidden = !hogwartsVr.length;
    const ready = hogwartsVr.every((s) => s.ok || s.optional);
    const on = hogwartsVrOn();
    card.open = hogwartsVrOpen ?? (on && !ready);
    const action = (s: VrStep): HTMLElement | string => {
      if (s.id === "runtime") return s.ok ? "" : button("SteamVR on Steam", ICONS.globe, () => call("open_page", { url: "https://store.steampowered.com/app/250820/" }), "button small");
      if (s.ok && !hogwartsVrUpdate) return "";
      return button(hogwartsVrBusy ? "Installing…" : s.ok ? `Update to ${hogwartsVrUpdate}` : "Install the VR mod", ICONS.download, () => hogwartsVrInstall(s.ok), "button small primary", hogwartsVrBusy);
    };
    card.replaceChildren(
      ...vrChecklist(hogwartsVr, ready ? "Ready for VR" : "Play Hogwarts Legacy in VR", action, on || hogwartsVrBusy),
      el("p", { class: "muted setup-foot" }, "First time, or after a game update: open the game on your monitor until the main menu. In its settings, turn Frame Generation off and Camera-relative targeting on. Then connect your headset and press Play in VR. VR starts shortly after the game opens."),
      el("div", { class: "row-buttons setup-go" }, button("How to play in VR", ICONS.globe, () => call("open_page", { url: "https://github.com/jbusfield/HL_UEVR#readme" }), "button small")),
    );
  };
  card.hidden = !hogwartsVr;
  card.append(el("summary", { class: "setup-summary" }, el("strong", {}, "Play Hogwarts Legacy in VR"), el("span", { class: "muted" }, "Checking…")));
  // Remember it being opened or closed by hand, not by draw().
  card.addEventListener("click", (e) => { if ((e.target as Element).closest("summary")) hogwartsVrOpen = !card.open; });
  draw();
  invoke<VrStep[]>("hogwarts_vr_setup").then((steps) => {
    const before = hogwartsVrOn();
    hogwartsVr = steps;
    // Play gets its VR choice once the mod is installed.
    if (before !== hogwartsVrOn() && currentKey === HOGWARTS && !document.querySelector(".overlay")) renderMain();
    else draw();
    if (hogwartsVrOn() && Date.now() - hogwartsVrCheckedAt > 6 * 3600_000) {
      hogwartsVrCheckedAt = Date.now();
      invoke<string | null>("check_hogwarts_vr_update").then((newer) => { hogwartsVrUpdate = newer; if (newer && currentKey === HOGWARTS && !document.querySelector(".overlay")) renderMain(); }).catch(() => {});
    }
  }).catch((e) => logError("hogwarts vr", e));
  return card;
}

function haloSetupCard(game: Game): HTMLElement {
  const card = el("details", { class: "card setup-card" });
  const load = async () => {
    const steps = await call<VrStep[]>("halo_setup", { key: game.key });
    if (!steps) return;
    const chimera = steps.find((s) => s.id === "chimera");
    if (chimera?.detail.startsWith("Version") && Date.now() - chimeraCheckedAt > 6 * 3600_000) {
      chimeraCheckedAt = Date.now();
      invoke<string | null>("check_chimera_update", { key: game.key }).then((newer) => {
        if (newer) { chimeraUpdates[game.key] = newer; load(); }
      }).catch(() => {});
    }
    const ready = steps.every((s) => s.ok || s.optional);
    if (!ready) card.setAttribute("open", "");
    const action = (s: VrStep): HTMLElement | string => {
      if (s.ok && s.id !== "chimera" && s.id !== "folder") return "";
      const page = (label: string, url: string) => button(label, ICONS.globe, () => call("open_page", { url }), "button small");
      switch (s.id) {
        case "game": return button("Choose game folder", ICONS.folder, () => chooseInstallFolder(game), "button small");
        case "patch": {
          const b = button("Install the 1.0.10 patch", ICONS.download, async () => {
            const ok = await confirmDialog("Install the 1.0.10 patch?",
              "Close Halo first. Modnip downloads Bungie's official patch and starts it. Choose Yes when Windows asks, then follow the patch's window.",
              "Download and run");
            if (!ok) return;
            b.setAttribute("disabled", "");
            toast("Downloading the patch…");
            const r = await call<string>("install_halo_patch", { key: game.key });
            b.removeAttribute("disabled");
            if (r) { toast(r); await load(); }
          }, "button small primary");
          return b;
        }
        case "folder": {
          const move = button("Move Halo…", ICONS.folder, () => moveGameDialog(game), s.ok ? "button small" : "button small primary");
          return s.ok ? (s.detail.includes("Program Files") ? move : "") : el("div", { class: "row-buttons" }, allowWritingButton(game), move);
        }
        case "steamvr": return page("SteamVR on Steam", "https://store.steampowered.com/app/250820/");
        case "cevr": {
          if (!game.loader) return "";
          const b = button("Install HaloCEVR", ICONS.download, async () => {
            const ok = await confirmDialog("Install HaloCEVR?",
              "Modnip gets the newest HaloCEVR from GitHub and puts it next to halo.exe. Uninstalling Modnip doesn't remove it. To remove it yourself, delete d3d9.dll, openvr_api.dll and the VR folder.",
              "Install");
            if (!ok) return;
            b.setAttribute("disabled", "");
            toast("Installing HaloCEVR…");
            const r = await call<string>("install_loader", { key: game.key });
            b.removeAttribute("disabled");
            if (r) { toast("HaloCEVR installed. Start Halo with SteamVR running."); await refresh(true); refreshLoaderUpdate(game.key, true); await load(); }
          }, "button small primary");
          return b;
        }
        case "chimera": {
          const newer = chimeraUpdates[game.key];
          if (s.ok && newer) {
            const u = button(`Update to ${newer}`, ICONS.download, async () => {
              const ok = await confirmDialog("Update Chimera?", `Close Halo first. Modnip gets Chimera ${newer} from GitHub. Your settings are kept.`, "Update");
              if (!ok) return;
              u.setAttribute("disabled", "");
              const r = await call<string>("install_chimera", { key: game.key, update: true });
              u.removeAttribute("disabled");
              if (r) { delete chimeraUpdates[game.key]; toast(r); await load(); }
            }, "button small primary");
            return u;
          }
          if (s.ok) return "";
          const fixOnly = s.detail.startsWith("Installed");
          const b = button(fixOnly ? "Fix its settings" : "Install Chimera", ICONS.download, async () => {
            b.setAttribute("disabled", "");
            const r = await call<string>("install_chimera", { key: game.key });
            b.removeAttribute("disabled");
            if (r) { toast(r); await load(); }
          }, "button small");
          return b;
        }
        default: return "";
      }
    };
    card.replaceChildren(
      ...vrChecklist(steps, ready ? "Ready for VR" : "Get Halo ready for VR", action),
      el("p", { class: "muted setup-foot" }, "Needs the original 2003 PC edition, from its disc. Second-hand copies work."),
    );
  };
  card.append(el("summary", { class: "setup-summary" }, el("strong", {}, "Get Halo ready for VR"), el("span", { class: "muted" }, "Checking…")));
  load();
  return card;
}

/** HaloCEVR: a zip from GitHub unpacked next to halo.exe. */
function githubLoaderDialog(game: Game, loader: Loader) {
  const inProgramFiles = /\\program files/i.test(game.installDir ?? "");
  const steps = el("ol", { class: "steps" },
    el("li", {}, "Make sure ", game.name, " is the 2003 PC edition (not Custom Edition or The Master Chief Collection), updated with the 1.0.10 patch."),
    el("li", {}, "Download ", el("code", {}, "HaloCEVR.zip"), " from GitHub."),
    el("li", {}, "Unzip it next to ", el("code", {}, "halo.exe"), ". You should see a ", el("code", {}, "VR"), " folder, ", el("code", {}, "openvr_api.dll"), " and ", el("code", {}, "d3d9.dll"), " beside it."),
    el("li", {}, "Start the game once with SteamVR running. It creates ", el("code", {}, "VR\\config.txt"), ", which holds your settings."),
  );
  let close = () => {};
  const auto = button("Install for me", null, async () => {
    auto.setAttribute("disabled", "");
    auto.lastChild!.textContent = "Installing…";
    const r = await call<string>("install_loader", { key: game.key });
    close();
    if (r) { toast(`${loader.name} installed. Start the game with SteamVR running.`); await refresh(true); refreshLoaderUpdate(game.key, true); }
  }, "button primary");
  close = modal(`Install ${loader.name}`, [
    el("p", {}, `${loader.name} turns ${game.name} into a VR game. It goes in the game's folder.`),
    inProgramFiles ? el("div", { class: "note warn-note" },
      el("p", {}, "Halo is in Program Files, where HaloCEVR can't save its settings. Move Halo somewhere else, like C:\\Games\\Halo."),
      button("Move Halo…", ICONS.folder, () => { close(); moveGameDialog(game); }, "button small")) : null,
    el("p", { class: "note warn-note" }, `Uninstalling Modnip doesn't remove it. To remove it yourself, delete d3d9.dll, openvr_api.dll and the VR folder from the game's folder.`),
    el("h3", { class: "section-title" }, "Or install it yourself"),
    steps,
    el("div", { class: "row-buttons" },
      button(`${loader.name} on GitHub`, ICONS.globe, () => call("open_link", { key: game.key, kind: "loader" }), "button small"),
      game.found ? button("Open game folder", ICONS.folder, () => call("open_game_folder", { key: game.key }), "button small") : null,
    ),
  ], [button("Cancel", null, () => close(), "button subtle"), auto], { wide: true });
}

/** Every game Modnip supports, searchable. Installed ones are in the sidebar; the rest open their page here. */
function addGameDialog() {
  const search = el("input", { class: "text-input", type: "search", placeholder: "Search games", "aria-label": "Search games" }) as HTMLInputElement;
  const list = el("div", { class: "add-game-list" });
  let close = () => {};
  const draw = () => {
    const q = search.value.trim().toLowerCase();
    const shown = [...games].filter((g) => (!g.custom || removedGames.has(g.key)) && g.name.toLowerCase().includes(q)).sort((a, b) => a.name.localeCompare(b.name));
    const rows: HTMLElement[] = shown.map((g) => el("button", {
      class: "add-game-row", type: "button", title: g.found ? `Open ${g.name}` : `See what ${g.name} needs`,
      onClick: async () => { close(); await selectGame(g.key); },
    }, thumb(g, "game-thumb"), el("span", { class: "add-game-name" }, g.name), g.beta ? betaTag() : null,
      el("span", { class: "muted small" }, g.found ? "In your sidebar" : g.custom ? "Not installed · Added by hand" : g.store === "Disc" ? "Not installed · PC disc" : `Not installed · ${g.store}`)));
    if (!rows.length) rows.push(el("p", { class: "muted small" }, "No games match. Add it by hand below."));
    list.replaceChildren(...rows);
  };
  search.addEventListener("input", draw);
  draw();
  close = modal("Add a game", [
    el("p", { class: "muted small" }, "Installed games show up by themselves. Pick another to see what it needs or choose its folder."),
    search,
    list,
  ], [
    button("Add a game by hand…", ICONS.plus, () => { close(); addCustomGameDialog(); }, "button subtle"),
    button("Done", null, () => close(), "button primary"),
  ], { wide: true });
  search.focus();
}

/** Add a game Modnip doesn't know: its folder, where its mods go, and its .exe. */
function addCustomGameDialog() {
  const name = el("input", { class: "text-input", type: "text", placeholder: "Game name", maxlength: "60" }) as HTMLInputElement;
  const picked = { install: "", mods: "", exe: "" };
  const shown = { install: el("code", { class: "path" }, "Not chosen"), mods: el("code", { class: "path" }, "Not chosen"), exe: el("code", { class: "path" }, "None (no Play button)") };
  const pick = (which: "install" | "mods" | "exe") => async () => {
    const r = which === "exe"
      ? await open({ title: "Choose the game's .exe", filters: [{ name: "Programs", extensions: ["exe"] }], defaultPath: picked.install || undefined })
      : await open({ directory: true, title: which === "install" ? "Choose the game's folder" : "Choose the folder the game loads mods from", defaultPath: picked.install || undefined });
    if (typeof r !== "string") return;
    picked[which] = r;
    shown[which].textContent = r;
    if (which === "install" && !name.value.trim()) name.value = r.split(/[\\/]/).pop() ?? "";
  };
  const children = el("input", { type: "checkbox" }) as HTMLInputElement;
  let close = () => {};
  close = modal("Add a game", [
    el("p", {}, "For games Modnip doesn't know."),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Name"), name),
    el("h3", { class: "section-title" }, "Game folder"), shown.install,
    el("div", { class: "row-buttons" }, button("Choose…", ICONS.folder, pick("install"), "button small")),
    el("h3", { class: "section-title" }, "Mods folder"),
    el("p", { class: "muted small" }, "Where the game looks for mods, like Mods or plugins. Modnip creates it if needed."), shown.mods,
    el("div", { class: "row-buttons" }, button("Choose…", ICONS.folder, pick("mods"), "button small")),
    el("h3", { class: "section-title" }, "Game's .exe (optional)"), shown.exe,
    el("div", { class: "row-buttons" }, button("Choose…", ICONS.folder, pick("exe"), "button small")),
    el("label", { class: "check-row" }, children, el("span", {}, "One download can hold several mods (like WoW addons)")),
  ], [
    button("Cancel", null, () => close(), "button subtle"),
    button("Add game", ICONS.plus, async () => {
      if (!name.value.trim() || !picked.install || !picked.mods) { toast("Add a name, the game's folder and its mods folder."); return; }
      const key = await call<string>("add_custom_game", { name: name.value, installDir: picked.install, modsDir: picked.mods, exe: picked.exe, linkChildren: children.checked });
      if (!key) return;
      close();
      await refresh(true);
      await loadIcons();
      await selectGame(key);
      toast(`${name.value.trim()} added`);
    }, "button primary"),
  ], { wide: true });
}

/** Games with a mod site or their own mods folder have something to import from. */
function canImport(game: Game) {
  return game.sources.length > 0 || game.custom;
}

function importButton(game: Game): HTMLElement {
  return button(isFreelancer(game) ? "Import from Freelancer Mod Manager" : game.key === BEAT_SABER ? "Import songs from the game" : game.sources.includes("curseforge") ? "Import from CurseForge or Vortex" : "Import from Vortex or the game's folder", ICONS.download, () => importDialog(game), "button small");
}

/** Bring in mods from Vortex or from the game's own folder (CurseForge app, by hand). */
type ImportBackup = { path: string; bytes: number; files: number };

function sizeText(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(0)} MB`;
  return `${Math.max(1, Math.round(bytes / 1e3))} KB`;
}

type OtherManager = { id: string; name: string };

/** Asks, then opens another mod manager's own uninstaller. */
async function uninstallOther(m: OtherManager): Promise<boolean> {
  const warning = m.id === "vortex"
    ? "First, in Vortex, choose Purge mods for each game. Otherwise games may load its mods as well as Modnip's. Vortex's uninstaller opens next."
    : "Import the mods for every game you use first. Mods you haven't imported won't be in Modnip. The CurseForge app's uninstaller opens next.";
  if (!await confirmDialog(`Uninstall ${m.name}?`, warning, "Open uninstaller")) return false;
  return await call("uninstall_other_manager", { id: m.id }) !== undefined;
}

/** After an import: the originals kept (games' folders), and the app the mods came from. */
/** After importing from Vortex: save its collections as loadouts, from the mods now in Modnip. */
async function offerVortexCollections(game: Game) {
  const list = await invoke<CollectionRecipe[]>("vortex_collections", { key: game.key }).catch(() => []);
  const usable = list.filter((c) => c.mods.some((m) => installedAs("nexus", m.id, m.name)));
  if (!usable.length) return;
  const names = usable.map((c) => `“${c.name}”`).join(", ");
  const pick = await choiceDialog(usable.length === 1 ? "Save the collection as a loadout?" : `Save ${usable.length} collections as loadouts?`,
    `Vortex had ${names} for ${game.name}. ${usable.length === 1 ? "The loadout uses" : "The loadouts use"} the mods you just imported. You can install the rest later from Collections.`,
    [["no", "Not now"], ["yes", usable.length === 1 ? "Save loadout" : "Save loadouts"]]);
  if (pick !== "yes") return;
  for (const c of usable) {
    const n = await saveCollectionLoadout(game, c.name, "nexus", c.mods);
    if (n) toast(`Loadout “${c.name}”: ${n} of ${plural(c.mods.length, "mod")}${n < c.mods.length ? " (the rest aren't installed)" : ""}`);
  }
}

async function afterImportDialog(count: number, from: "vortex" | "curseforge") {
  const [b, others] = await Promise.all([call<ImportBackup | null>("import_backup"), call<OtherManager[]>("other_managers")]);
  const other = others?.find((m) => m.id === from);
  if (!b && !other) return;
  let close = () => {};
  const body: (Node | string)[] = [];
  if (b) body.push(
    el("p", {}, `Modnip moved ${count === 1 ? "the mod" : `the ${count} mods`} and kept a backup of the originals (${sizeText(b.bytes)}).`),
    el("p", { class: "muted" }, "Check the game works before you delete the backup. You can also do it later in Settings → Folders."));
  else body.push(el("p", {}, `Imported ${count === 1 ? "1 mod" : `${count} mods`}. Vortex keeps its copies.`));
  if (other) body.push(el("p", { class: "muted" }, `Moved everything? You can uninstall ${other.name} now, or later in Settings → Folders.`));
  close = modal("Import finished", body, [
    b ? button("Open backup", ICONS.folder, () => call("open_import_backup"), "button subtle") : null,
    other ? button(`Uninstall ${other.name}…`, null, async () => { if (await uninstallOther(other)) close(); }, "button") : null,
    button(b ? "Keep for now" : "Done", null, () => close(), b ? "button" : "button primary"),
    b ? button("Delete backup", ICONS.trash, async () => {
      if (await call("delete_import_backup") !== undefined) { close(); toast("Backup deleted"); }
    }, "button danger") : null,
  ].filter((x): x is HTMLButtonElement => x !== null));
}

/** Settings → Folders: the import backup, if there is one. */
function importBackupSection(): HTMLElement {
  const box = el("div", {});
  const draw = (b: ImportBackup | null | undefined) => {
    if (!b) { box.replaceChildren(); return; }
    box.replaceChildren(
      el("h3", { class: "section-title" }, "Import backup"),
      el("p", { class: "muted small" }, `The original copies of mods you imported: ${sizeText(b.bytes)} in ${b.files} file${b.files === 1 ? "" : "s"}. Delete them once your games work.`),
      el("div", { class: "row-buttons" },
        button("Open", ICONS.folder, () => call("open_import_backup"), "button small"),
        button("Delete backup", ICONS.trash, async () => {
          if (!await confirmDialog("Delete the import backup?", `This frees ${sizeText(b.bytes)}. Modnip's copies stay.`, "Delete", true)) return;
          if (await call("delete_import_backup") !== undefined) { draw(null); toast("Backup deleted"); }
        }, "button small danger"),
      ),
    );
  };
  call<ImportBackup | null>("import_backup").then(draw);
  const others = el("div", {});
  call<OtherManager[]>("other_managers").then((list) => {
    if (!list?.length) return;
    others.replaceChildren(
      el("h3", { class: "section-title" }, "Other mod managers"),
      el("p", { class: "muted small" }, "Import their mods first. Then you can uninstall these."),
      el("div", { class: "row-buttons" }, ...list.map((m) => button(`Uninstall ${m.name}…`, null, () => uninstallOther(m), "button small"))),
    );
  });
  return el("div", {}, box, others);
}

async function importDialog(game: Game) {
  const scan = await call<ImportScan>("scan_imports", { key: game.key });
  if (!scan) return;
  let close = () => {};
  const describe = (o: Origin | null) => o ? `${({ nexus: "Nexus", curseforge: "CurseForge", thunderstore: "Thunderstore", beatsaver: "BeatSaver" } as Record<string, string>)[o.source] ?? o.source}${o.version ? " · " + o.version : ""}` : "Not from a known site";
  const list = (items: ImportItem[], about = (i: ImportItem) => describe(i.origin), ticked = true) => {
    const boxes: [HTMLInputElement, ImportItem][] = [];
    const rows = el("div", { class: "import-list" }, ...items.map((item) => {
      const box = el("input", { type: "checkbox" }) as HTMLInputElement;
      box.checked = ticked && !item.exists;
      box.disabled = item.exists;
      boxes.push([box, item]);
      return el("label", { class: "import-row" }, box,
        el("span", { class: "import-name" }, item.name, item.folders.length > 1 ? el("span", { class: "muted small" }, ` · ${item.folders.length} folders`) : null),
        el("span", { class: "muted small" }, item.exists ? "Already in Modnip" : about(item)));
    }));
    return { rows, chosen: () => boxes.filter(([b]) => b.checked && !b.disabled).map(([, i]) => i) };
  };
  // Freelancer without FLMM: its mods are copied, so FLMM keeps working with its own.
  const fromFlmm = isFreelancer(game) && !game.flmm;
  const run = async (from: "vortex" | "game" | "flmm", dir: string, items: ImportItem[]) => {
    if (!items.length) { toast("Tick the mods to import."); return; }
    const r = await call<Changed & { count: number; backup: string | null }>("import_mods", { key: game.key, from, dir, items });
    if (!r) return;
    close();
    applyChange(r);
    toast(`Imported ${r.count} mod${r.count === 1 ? "" : "s"}`);
    refreshModCheck(game.key, true);
    if (from === "vortex") await offerVortexCollections(game);
    if (from !== "flmm") afterImportDialog(r.count, from === "vortex" ? "vortex" : "curseforge");
  };

  const vortexBox = el("div", { class: "import-section" });
  const drawVortex = (dir: string | null, items: ImportItem[]) => {
    vortexBox.replaceChildren(el("h3", { class: "section-title" }, "From Vortex"));
    if (!dir) {
      vortexBox.append(
        el("p", { class: "muted" }, game.sources.includes("nexus")
          ? `Vortex's staging folder for ${game.name} wasn't found. Choose it here.`
          : `Used Vortex for ${game.name}? Choose its staging folder.`),
        el("div", { class: "row-buttons" }, button("Choose Vortex's staging folder…", ICONS.folder, async () => {
          const picked = await open({ directory: true, title: "Choose Vortex's staging folder for this game" });
          if (typeof picked !== "string") return;
          const found = await call<ImportItem[]>("scan_vortex_folder", { key: game.key, path: picked });
          if (found) drawVortex(picked, found);
        }, "button small")),
      );
      return;
    }
    if (!items.length) { vortexBox.append(el("p", { class: "muted" }, `No mods in ${dir}.`)); return; }
    const l = list(items);
    vortexBox.append(
      el("p", { class: "muted small" }, "Modnip copies these. Vortex isn't changed."),
      scan.vortexDeployed ? el("p", { class: "note warn-note" }, `Vortex still has mods in ${game.name}. In Vortex, open Mods and click Purge before turning these on.`) : "",
      l.rows,
      el("div", { class: "row-buttons" }, button("Import from Vortex", ICONS.download, () => run("vortex", dir, l.chosen()), "button small primary")),
    );
  };
  drawVortex(scan.vortexDir, scan.vortex);
  // Collections Vortex downloaded or installed: open one to save it as a loadout or install what's missing.
  invoke<CollectionRecipe[]>("vortex_collections", { key: game.key }).then((list) => {
    if (!list.length) return;
    vortexBox.append(el("h3", { class: "section-title" }, "Vortex collections"),
      el("p", { class: "muted small" }, "Open one to install its missing mods or save it as a loadout."),
      el("div", { class: "import-list" }, ...list.map((c) => el("div", { class: "import-row" },
        el("span", { class: "import-name" }, c.name, el("span", { class: "muted small" }, ` · ${plural(c.mods.length, "mod")}${c.revision ? ` · revision ${c.revision}` : ""}`)),
        button("Open", null, () => openRecipe(game, c), "button small subtle")))));
  }).catch(() => {});

  // The CurseForge app keeps Minecraft mods in its own profiles; other games' go straight in the game's folder.
  const minecraft = game.key === MINECRAFT;
  const profileBox = el("div", { class: "import-section" }, el("h3", { class: "section-title" }, "From the CurseForge app"));
  if (!scan.curseforge.length) profileBox.append(el("p", { class: "muted" }, "No CurseForge profiles with mods found on this PC."));
  else profileBox.append(el("p", { class: "muted small" }, "Modnip copies these, turned off. CurseForge isn't changed."));
  for (const p of scan.curseforge) {
    const l = list(p.mods);
    const go = button(`Import from ${p.name}`, ICONS.download, async () => {
      const names = l.chosen().map((i) => i.name);
      if (!names.length) { toast("Tick the mods to import."); return; }
      const r = await call<Changed & { count: number }>("import_curseforge_profile", { key: game.key, dir: p.dir, names });
      if (!r) return;
      close();
      applyChange(r);
      toast(`Imported ${plural(r.count, "mod")} for ${p.label}`);
      refreshModCheck(game.key, true);
    }, "button small primary");
    profileBox.append(el("h4", {}, p.name, el("span", { class: "muted small" }, ` · ${p.label}`)), l.rows, el("div", { class: "row-buttons" }, go));
  }

  const curse = game.sources.includes("curseforge");
  const gameBox = el("div", { class: "import-section" }, el("h3", { class: "section-title" }, fromFlmm ? "From Freelancer Mod Manager" : curse ? "From CurseForge or the game's folder" : "Already in the game's folder"));
  if (!game.found || !scan.gameDir) {
    gameBox.append(el("p", { class: "muted" }, game.found && fromFlmm ? "Freelancer Mod Manager wasn't found on this PC." : game.found ? `${game.name} has no separate mods folder to look in.` : "The game's folder isn't known yet."));
  } else if (!scan.gameFolder.length) {
    gameBox.append(el("p", { class: "muted" }, game.key === BG3
      ? `Other mods in ${scan.gameDir} keep working. To manage one here, move its .pak file out of that folder, then use Add file.`
      : curse ? `No new ${modWord(game)}s in ${scan.gameDir}.`
      : `No other ${modWord(game)}s in ${scan.gameDir}.`));
  } else {
    const l = list(scan.gameFolder);
    gameBox.append(
      el("p", { class: "muted small" }, fromFlmm
        ? "Modnip copies these. Deactivate them in Freelancer Mod Manager before turning mods on here."
        : isFreelancer(game)
        ? "Modnip moves these to its own folder and keeps a backup. Freelancer Mod Manager still sees them."
        : game.key === BEAT_SABER
        ? "Songs already in CustomLevels. Modnip moves them to its own folder and keeps a backup. The game still sees them."
        : "Modnip moves these to its own folder and keeps a backup. They stay on in the game."),
      l.rows,
      fromFlmm
        ? el("div", { class: "row-buttons" }, button("Import from Freelancer Mod Manager", ICONS.download, () => run("flmm", scan.gameDir!, l.chosen()), "button small primary"))
        : game.targetWritable
        ? el("div", { class: "row-buttons" }, button("Import from the game's folder", ICONS.download, () => run("game", scan.gameDir!, l.chosen()), "button small primary"))
        : el("div", {}, el("p", { class: "note warn-note" }, "This folder is in Program Files, so Windows has to allow changes first."), el("div", { class: "row-buttons" }, allowWritingButton(game))),
    );
  }
  // Mods removed here whose copy was kept in the backup folder.
  const backupBox = el("div", {});
  invoke<string[]>("left_in_backup", { key: game.key }).then((names) => {
    if (!names.length) return;
    const l = list(names.map((name) => ({ name, folders: [name], origin: null, exists: false })), () => "Removed from this PC", false);
    const chosen = () => {
      const picked = l.chosen().map((i) => i.name);
      if (!picked.length) toast("Tick the mods first.");
      return picked;
    };
    backupBox.className = "import-section";
    backupBox.append(el("h3", { class: "section-title" }, "Removed, but still in your backup folder"),
      el("p", { class: "muted small" }, "Syncing skips these. Bring one back to use it again."), l.rows,
      el("div", { class: "row-buttons" },
        button("Bring back", ICONS.download, async () => {
          const picked = chosen();
          const r = picked.length ? await call<Changed>("bring_back_mods", { key: game.key, names: picked }) : null;
          if (!r) return;
          close();
          applyChange(r);
          if (!r.warnings.length) toast(`Brought back ${plural(picked.length, "mod")}. Turn ${picked.length === 1 ? "it" : "them"} on below.`);
          checkSync();
        }, "button small primary"),
        button("Delete backup copies", ICONS.trash, async () => {
          const picked = chosen();
          if (!picked.length || !await confirmDialog(`Delete ${plural(picked.length, "backup copy", "backup copies")}?`, `${picked.join(", ")}. This can't be undone.`, "Delete", true)) return;
          if (await deleteCopies(game, picked)) toast("Deleted from your backup folder");
          close();
        }, "button small danger")));
  }).catch(() => {});
  close = modal(`Import ${modWord(game)}s into ${game.name}`, [...(game.key === BEAT_SABER ? [gameBox] : minecraft ? [profileBox, vortexBox] : curse ? [gameBox, vortexBox] : [vortexBox, gameBox]), backupBox], [button("Close", null, () => close(), "button subtle")], { wide: true });
}

/** Report a problem: opens a new issue on GitHub with the app's details filled in. */
/** Details only the window knows, added to the diagnostics. */
function windowDetails(): string[] {
  const game = games.find((g) => g.key === currentKey);
  return [
    `Build: ${buildKind}, update channel: ${buildKind === "test" ? "none" : channel}`,
    `Theme: ${palette}, ${appearance}`,
    game ? `Open game: ${game.name}` : "",
  ].filter(Boolean);
}

async function copyDiagnostics() {
  const text = await call<string>("diagnostics", { extra: windowDetails() });
  if (text === undefined) return;
  await navigator.clipboard.writeText(text);
  toast("Diagnostics copied. Paste them into your report or message.");
}

async function saveDiagnostics() {
  const path = await call<string>("save_diagnostics", { extra: windowDetails() });
  if (path) toast(`Saved ${path.split(/[\\/]/).pop()} in your Downloads folder.`);
}

// GitHub turns down very long links, so the report link keeps the text under this many characters.
const REPORT_LIMIT = 6000;

function reportDialog() {
  const what = el("textarea", { class: "input report-text", rows: "4", placeholder: "What happened? What did you do just before?" }) as HTMLTextAreaElement;
  const shared = el("textarea", { class: "input report-text report-diagnostics", rows: "9", spellcheck: "false", "aria-label": "Details added to the report" }) as HTMLTextAreaElement;
  shared.value = "Gathering details…";
  invoke<string>("diagnostics", { extra: windowDetails() }).then((d) => { shared.value = d; }).catch((e) => { shared.value = `Modnip ${appVersion}\n(Couldn't gather details: ${e})`; });
  let close = () => {};
  close = modal("Report a problem", [
    el("p", {}, "Tell us what went wrong. You can check the report on GitHub before sending it."),
    what,
    el("h3", { class: "section-title" }, "Added to the report"),
    el("p", { class: "muted small" }, "Versions, your games and recent errors. Never API keys or passwords. Remove anything you don't want to share."),
    shared,
    el("div", { class: "row-buttons" },
      button("Copy diagnostics", null, () => { navigator.clipboard.writeText(shared.value).then(() => toast("Diagnostics copied.")); }, "button small subtle"),
      button("Save as file", ICONS.download, () => saveDiagnostics(), "button small subtle"),
    ),
  ], [
    button("Cancel", null, () => close(), "button subtle"),
    button("Open report", ICONS.arrow, () => {
      const said = what.value.trim() || "(describe the problem)";
      let details = shared.value.trim();
      const room = REPORT_LIMIT - said.length - 200;
      if (details.length > room) {
        // Keep the top (versions, games) and drop the oldest errors.
        details = details.slice(0, Math.max(0, room)) + "\n… (cut short: please attach the file from Save as file)";
      }
      const body = `${said}\n\n<details><summary>Diagnostics</summary>\n\n\`\`\`\n${details}\n\`\`\`\n</details>`;
      const title = said.split("\n")[0].slice(0, 80) || "Problem report";
      call("open_page", { url: `https://github.com/Modnip/modnip/issues/new?labels=bug&title=${encodeURIComponent(title)}&body=${encodeURIComponent(body)}` });
      close();
    }, "button primary"),
  ], { wide: true });
}

function renderMain() {
  const main = $("main");
  const game = games.find((g) => g.key === currentKey);
  renderSyncPill(detail ? game : undefined);
  if (game?.key !== BEAT_SABER || (tab !== "browse" && tab !== "top")) stopClip();
  if (!game || !detail) {
    main.replaceChildren(el("div", { class: "empty-main" }, el("p", {}, "Choose a game on the left.")));
    return;
  }

  const hero = el("header", { class: "hero" });
  const heroArt = heroUrl(game);
  // Set on main, not the hero, so a theme can also use the artwork behind the page.
  main.style.setProperty("--hero", heroArt ? `url("${heroArt}")` : "none");
  if (heroArt) hero.classList.add("has-art");
  const subtitle = game.found
    ? isFreelancer(game) && !game.flmm ? `Mods go into ${game.installDir}` : game.targetDir ? `${game.key === BEAT_SABER ? "Songs" : "Mods"} link into ${game.targetDir}` : game.key === "freelancer"
      ? "Freelancer Mod Manager wasn't found. Install it, or choose its mods folder in game settings."
      : "The game's mods folder wasn't found. Choose it in game settings."
    : game.needsManualInstall
      ? "This game isn't on Steam. Choose its folder in game settings."
      : "Not installed on this PC.";
  hero.append(
    el("div", { class: "hero-text" }, title(game), game.beta ? el("div", { class: "hero-tags" }, betaTag()) : null, el("p", { class: "hero-sub", title: subtitle }, subtitle)),
    (game.key === MINECRAFT ? null : loaderPill(game)) ?? "",
  );
  const hint = launchHintNote(game);
  // placed below the hero further down

  const toolbar = el("div", { class: "toolbar" });
  if (game.steamAppid || (game.canPlay && game.found)) {
    if ((game.key === "halo-ce" && game.loader?.version) || (game.key === MINECRAFT && minecraftVrOn()) || (game.key === HOGWARTS && hogwartsVrOn())) {
      toolbar.append(vrPlayButton(game));
    } else if (game.key === BEAT_SABER) {
      // The game is VR only, so there's nothing to choose.
      toolbar.append(button("Play in VR", ICONS.play, async () => {
        stopClip();
        if (await headsetReady(game)) await call("open_link", { key: game.key, kind: "play" });
      }, "button primary play", !game.found));
    } else {
      toolbar.append(button("Play", ICONS.play, () => call("open_link", { key: game.key, kind: "play" }), "button primary play", !game.found));
    }
  } else if (!game.found) {
    toolbar.append(button("Choose game folder", ICONS.folder, () => chooseInstallFolder(game), "button primary"));
  }
  toolbar.append(
    // Minecraft keeps files as they are (.jar mods, .zip packs), so there's no folder to add.
    ...(game.key === MINECRAFT
      ? [button("Add file", ICONS.zip, () => addMod(game, false))]
      : [button(game.key === BG3 ? "Add file" : "Add zip", ICONS.zip, () => addMod(game, false)), button("Add folder", ICONS.plus, () => addMod(game, true))]),
    el("div", { class: "toolbar-spacer" }),
  );
  if (game.modSites.length) toolbar.append(modSiteButton(game));
  toolbar.append(
    button("Open mods folder", ICONS.folder, () => call("open_mods_folder", { key: game.key }), "button subtle"),
    iconButton(`${game.name} settings`, ICONS.gear, () => gameSettings(game), "icon-button subtle gear-button"),
  );

  const tabs = el("div", { class: "tabs", role: "tablist" },
    tabButton("installed", `Installed${detail.mods.length ? ` · ${detail.mods.length}` : ""}`),
    game.sources.length ? tabButton("browse", `Browse ${modWord(game)}s`) : null,
    game.sources.length ? tabButton("top", `Top ${modWord(game)}s`) : null,
    collectionSources(game).length ? tabButton("collections", "Collections") : null,
    hasCreators(game) ? tabButton("creators", "Creators") : null,
    hasUploaded(game) ? tabButton("uploaded", UPLOADED_TAB) : null,
    el("div", { class: "tabs-spacer" }),
    storeTag(game),
  );

  let body: HTMLElement[];
  if (tab === "top" && game.sources.length) body = renderTop(game);
  else if (tab === "collections" && collectionSources(game).length) body = renderCollections(game);
  else if (tab === "browse" && game.sources.length) body = renderBrowse(game);
  else if (tab === "creators" && hasCreators(game)) body = renderCreators(game);
  else if (tab === "uploaded" && hasUploaded(game)) body = renderUploaded(game);
  else body = renderInstalled(game, detail);
  main.replaceChildren(hero, ...(hint ? [hint] : []), toolbar, ...(game.key === MINECRAFT && game.found ? [minecraftBar(game)] : []), tabs, ...body);
}

/** Check for a VR headset before starting; when there's a problem, ask whether to start anyway. */
async function headsetReady(game: Game): Promise<boolean> {
  const [name, without] = game.key === MINECRAFT ? ["Minecraft", "Vivecraft can't start VR"]
    : game.key === HOGWARTS ? ["Hogwarts Legacy", "the game can't start in VR"]
    : game.key === BEAT_SABER ? ["Beat Saber", "Beat Saber can't start in VR"]
    : ["Halo", "Halo will stop with \"Hmd Not Found\""];
  const h = await invoke<{ found: boolean; meta: boolean; metaRunning: boolean }>("vr_headset").catch(() => null);
  const problem = !h ? null
    : !h.found ? `No VR headset found. Connect and wake it (or start Air Link or Virtual Desktop), or ${without}.`
    : h.meta && !h.metaRunning ? `Open the Meta Quest Link app first, or ${name} can't find your headset.`
    : null;
  return !problem || confirmDialog("Headset not ready?", problem, "Start anyway");
}

/** Start a game in VR, asking first when the headset doesn't look ready. */
async function playInVr(game: Game) {
  if (!(await headsetReady(game))) return;
  const r = await call("open_link", { key: game.key, kind: "play-vr" });
  if (r !== undefined) await refresh(true);
}

/** Play with a menu beside it (like Steam's) for games that can start in VR or on the monitor.
 *  The choice is remembered per game; picking one only changes the button, like Steam. */
function vrPlayButton(game: Game): HTMLElement {
  const saved = `playMode:${game.key}`;
  const minecraft = game.key === MINECRAFT;
  const modes = minecraft ? {
    vr: { label: "Play in VR", item: "In VR", note: "Uses SteamVR. Connect and wake your headset first.", kind: "play-vr" },
    monitor: { label: "Play on monitor", item: "On the monitor", note: "The normal game, without VR.", kind: "play-flat" },
  } : game.key === HOGWARTS ? {
    vr: { label: "Play in VR", item: "In VR", note: "Uses UEVR. Connect and wake your headset first.", kind: "play-vr" },
    monitor: { label: "Play on monitor", item: "On the monitor", note: "The normal game, without VR.", kind: "play-flat" },
  } : {
    vr: { label: "Play in VR", item: "In VR", note: "Uses SteamVR. Connect and wake your headset first.", kind: "play-vr" },
    monitor: { label: "Play on monitor", item: "On the monitor", note: "The normal game, without VR.", kind: "play-flat" },
  };
  type Mode = keyof typeof modes;
  let mode: Mode = localStorage.getItem(saved) === "monitor" ? "monitor" : "vr";
  const wrap = el("div", { class: "menu-wrap split-play" });
  const main = button(modes[mode].label, ICONS.play, async () => {
    if (mode === "vr") return playInVr(game);
    const r = await call("open_link", { key: game.key, kind: modes[mode].kind });
    if (r !== undefined) await refresh(true);
  }, "button primary play split-main", !game.found);
  const menu = el("div", { class: "menu menu-left", role: "menu" });
  const draw = () => {
    main.lastChild!.textContent = modes[mode].label;
    menu.replaceChildren(...(Object.keys(modes) as Mode[]).map((m) =>
      el("button", { class: `menu-item check-item${m === mode ? " checked" : ""}`, type: "button", role: "menuitemradio", "aria-checked": String(m === mode), onClick: () => {
        mode = m; localStorage.setItem(saved, m); draw(); close();
      } },
        el("span", { class: "check-mark", "aria-hidden": "true" }, m === mode ? "✓" : ""),
        el("span", { class: "check-text" }, el("span", {}, modes[m].item), el("span", { class: "muted small" }, modes[m].note)))));
  };
  const onDoc = (e: Event) => { if (!wrap.contains(e.target as Node)) close(); };
  const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
  const close = () => { wrap.classList.remove("open"); document.removeEventListener("mousedown", onDoc); document.removeEventListener("keydown", onKey); };
  const caret = el("button", { class: "button primary split-caret", type: "button", "aria-haspopup": "menu", "aria-label": "Choose how to play", title: "Choose how to play", onClick: () => {
    if (wrap.classList.toggle("open")) { document.addEventListener("mousedown", onDoc); document.addEventListener("keydown", onKey); (menu.querySelector(".checked") as HTMLElement | null)?.focus(); }
    else close();
  } }, icon(ICONS.chevron));
  if (!game.found) caret.setAttribute("disabled", "");
  draw();
  wrap.append(main, caret, menu);
  return wrap;
}

/** "Mod site": opens the site straight away, or offers a menu when the game has several. */
function modSiteButton(game: Game): HTMLElement {
  const open = (i: number) => call("open_link", { key: game.key, kind: `site:${i}` });
  if (game.modSites.length === 1) {
    const b = button("Mod site", ICONS.globe, () => open(0), "button subtle");
    b.title = `Open ${game.modSites[0][0]}`;
    return b;
  }
  const wrap = el("div", { class: "menu-wrap" });
  const menu = el("div", { class: "menu", role: "menu" },
    ...game.modSites.map(([name], i) => el("button", { class: "menu-item", type: "button", role: "menuitem", onClick: () => { close(); open(i); } }, name)));
  const onDoc = (e: Event) => { if (!wrap.contains(e.target as Node)) close(); };
  const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
  const close = () => { wrap.classList.remove("open"); document.removeEventListener("mousedown", onDoc); document.removeEventListener("keydown", onKey); };
  const trigger = el("button", { class: "button subtle", type: "button", "aria-haspopup": "menu", onClick: () => {
    if (wrap.classList.toggle("open")) { document.addEventListener("mousedown", onDoc); document.addEventListener("keydown", onKey); (menu.firstElementChild as HTMLElement | null)?.focus(); }
    else close();
  } }, icon(ICONS.globe), "Mod site", icon(ICONS.chevron));
  wrap.append(trigger, menu);
  return wrap;
}

function tabButton(id: typeof tab, label: string) {
  return el("button", {
    id: `${id}-tab`, class: `tab${tab === id ? " active" : ""}`, type: "button", role: "tab", "aria-selected": String(tab === id),
    onClick: () => { tab = id; renderMain(); if (id === "browse") $("search-input")?.focus(); },
  }, label);
}

// Freelancer

type FlChoice = { id: number; name: string; label: boolean; checkbox: boolean; items: { id: number; name: string }[]; picked: number };
type FlMod = { name: string; author: string; description: string; choices: FlChoice[]; problem: string | null };
type FlInfo = { flmmActive: boolean; mods: FlMod[] };

/** Freelancer itself, or a separate copy of it. */
function isFreelancer(game: Game) {
  return game.key === "freelancer" || game.key.startsWith("custom-freelancer--");
}

async function switchFlmm(on: boolean): Promise<boolean> {
  if (on && !await confirmDialog("Use Freelancer Mod Manager?", "Modnip takes its mods out of the game and puts them in Freelancer Mod Manager. You turn them on there.", "Switch")) return false;
  const r = await call<Changed>("set_freelancer_flmm", { on });
  if (!r) return false;
  await refresh(true);
  applyChange(r);
  toast(on ? "Freelancer's mods now go through Freelancer Mod Manager" : "Modnip now puts Freelancer's mods in the game");
  return true;
}

/** What the card showed last for each game, so it doesn't flicker while it's read again. */
const flInfo: Record<string, FlInfo> = {};

/** The mods that are on in Freelancer: their order and options, and separate copies of the game. */
function freelancerCard(game: Game): HTMLElement {
  const card = el("div", { class: "card fl-card" });
  const change = async (cmd: string, args: Record<string, unknown>) => {
    card.querySelectorAll<HTMLButtonElement | HTMLSelectElement | HTMLInputElement>("button, select, input").forEach((b) => { b.disabled = true; });
    const r = await call<Changed>(cmd, { key: game.key, ...args });
    if (r) applyChange(r); else renderMain();
  };
  const choice = (m: FlMod, c: FlChoice): HTMLElement => {
    if (c.label) return el("p", { class: "muted small" }, c.name);
    const set = (item: number) => change("set_freelancer_option", { name: m.name, option: c.id, item });
    if (c.checkbox && c.items.length === 2) {
      const box = el("input", { type: "checkbox" });
      box.checked = c.picked === c.items[1].id;
      box.addEventListener("change", () => set(c.items[box.checked ? 1 : 0].id));
      return el("label", { class: "check-row" }, box, el("span", {}, c.name));
    }
    const pick = el("select", { class: "select" }, ...c.items.map((i) => el("option", { value: String(i.id), selected: i.id === c.picked }, i.name)));
    pick.addEventListener("change", () => set(Number(pick.value)));
    return el("label", { class: "fl-option" }, el("span", {}, c.name), pick);
  };
  const draw = (info: FlInfo) => {
    const names = info.mods.map((m) => m.name);
    const move = (i: number, by: number) => {
      const order = [...names];
      [order[i], order[i + by]] = [order[i + by], order[i]];
      change("set_freelancer_order", { names: order });
    };
    card.replaceChildren(
      info.flmmActive ? el("div", { class: "note warn-note" },
        el("p", {}, "Freelancer Mod Manager has mods on. Deactivate them there first."),
        el("div", { class: "row-buttons" },
          game.flmmFound ? button("Open Freelancer Mod Manager", ICONS.arrow, () => call("open_link", { key: "freelancer", kind: "flmm" }), "button small") : null,
          button("Check again", null, () => renderMain(), "button small subtle"))) : "",
      info.mods.length ? el("h3", { class: "section-title" }, info.mods.length > 1 ? "Mod order and options" : "Mod options") : "",
      info.mods.length > 1 ? el("p", { class: "muted small" }, "When two mods change the same thing, the lower one wins.") : "",
      info.mods.length ? el("ol", { class: "fl-mods" }, ...info.mods.map((m, i) => el("li", {},
        el("div", { class: "fl-mod" },
          el("span", { class: "fl-name" }, m.name, m.author ? el("span", { class: "muted small" }, ` by ${m.author.trim()}`) : null),
          info.mods.length > 1 ? el("span", { class: "fl-move" },
            el("button", { class: "icon-button subtle fl-up", type: "button", title: `Move ${m.name} up`, "aria-label": `Move ${m.name} up`, disabled: i === 0, onClick: () => move(i, -1) }, icon(ICONS.chevron)),
            el("button", { class: "icon-button subtle", type: "button", title: `Move ${m.name} down`, "aria-label": `Move ${m.name} down`, disabled: i === info.mods.length - 1, onClick: () => move(i, 1) }, icon(ICONS.chevron))) : null),
        m.problem ? el("p", { class: "muted small" }, m.problem) : null,
        ...m.choices.map((c) => choice(m, c)),
        !m.choices.length && info.mods.length === 1 ? el("p", { class: "muted small" }, "This mod has no options.") : null))) : "",
      el("div", { class: "fl-foot" },
        el("p", { class: "muted small" }, game.custom
          ? "A separate copy with its own mods. Copies share saved games, and a save may not load with different mods."
          : "Turning a mod off puts the original files back. Big mods like Discovery, Crossfire and HD Edition work best in their own copy."),
        game.custom ? "" : button("Add a separate copy…", ICONS.plus, () => freelancerCopyDialog(), "button small")),
    );
  };
  if (flInfo[game.key]) draw(flInfo[game.key]);
  invoke<FlInfo>("freelancer_info", { key: game.key }).then((info) => { flInfo[game.key] = info; draw(info); }).catch((e) => logError("freelancer", e));
  return card;
}

/** Another Freelancer with its own mods: a fresh copy, or one an installer already made. */
function freelancerCopyDialog() {
  const name = el("input", { class: "text-input", type: "text", placeholder: "Freelancer HD", maxlength: "60" }) as HTMLInputElement;
  const shown = el("code", { class: "path" }, "Not chosen");
  const what = el("p", { class: "muted small" }, "");
  const note = el("p", { class: "muted small" }, "");
  let folder = "", make = true, working = false;
  let close = () => {};
  const go = button("Make copy", ICONS.plus, async () => {
    if (working) return;
    if (!name.value.trim() || !folder) { toast("Give the copy a name and choose its folder."); return; }
    working = true;
    go.disabled = true;
    if (make) note.textContent = "Copying. This can take a few minutes.";
    const key = await call<string>("add_freelancer_copy", { name: name.value, folder, make });
    working = false;
    go.disabled = false;
    note.textContent = "";
    if (!key) return;
    close();
    await refresh(true);
    await loadIcons();
    await selectGame(key);
    toast(`${name.value.trim()} added`);
  }, "button primary");
  const kinds = el("div", { class: "segmented", role: "radiogroup", "aria-label": "Which copy" });
  const draw = () => {
    kinds.replaceChildren(...([[true, "Make a new copy"], [false, "Use one I have"]] as const).map(([v, label]) => el("button", {
      class: v === make ? "active" : "", type: "button", role: "radio", "aria-checked": String(v === make), disabled: working,
      onClick: () => { if (working) return; make = v; folder = ""; shown.textContent = "Not chosen"; draw(); },
    }, label)));
    what.textContent = make
      ? "Modnip copies the original game, without mods. Choose where to put it, outside Program Files."
      : "Choose the Freelancer folder. It has EXE and DATA folders in it.";
    go.lastChild!.textContent = make ? "Make copy" : "Add";
  };
  draw();
  close = modal("Add a separate copy of Freelancer", [
    el("p", {}, "It gets its own mods and its own place in the sidebar. Copies share saved games."),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Name"), name),
    kinds, what, shown,
    el("div", { class: "row-buttons" }, button("Choose…", ICONS.folder, async () => {
      const r = await open({ directory: true, title: make ? "Choose where to put the copy" : "Choose the Freelancer folder" });
      if (typeof r !== "string") return;
      folder = r;
      shown.textContent = r;
      if (!make && !name.value.trim()) name.value = r.split(/[\\/]/).filter(Boolean).pop() ?? "";
    }, "button small")),
    note,
  ], [button("Cancel", null, () => close(), "button subtle"), go], { wide: true });
}

/** Games showing every mod rather than just the loadout in use's. */
const showAllMods = new Set<string>();
/** Minecraft: whether the mods that don't work on the version being played are unfolded. */
let showUnfit = false;

function renderInstalled(game: Game, d: Detail): HTMLElement[] {
  const parts: HTMLElement[] = [];
  if (game.beta) parts.push(el("p", { class: "note beta-note" }, `${game.name} support is in beta and not yet tested with the real game.`));
  if (d.mods.length && game.found && game.targetDir && !game.targetWritable && game.key !== "halo-ce" && game.key !== RAILROADER) parts.push(el("div", { class: "note warn-note access-note" },
    el("p", {}, `Windows blocks Modnip from adding ${modWord(game)}s to ${game.targetDir}, because it's in Program Files.`),
    el("div", { class: "row-buttons" }, allowWritingButton(game))));
  const loader = game.loader;
  if (game.found && loader && !loader.version && loader.installable && loaderHost(loader) === "Thunderstore") parts.push(el("div", { class: "note warn-note loader-note" },
    el("p", {}, `${game.name} needs `, el("strong", {}, loader.name), " to load mods."),
    el("div", { class: "row-buttons" }, button(`Install ${loader.name}`, ICONS.download, () => loaderDialog(game, loader), "button small primary"))));
  if (game.key === "halo-ce" && game.found) parts.push(haloSetupCard(game));
  if (game.key === RAILROADER && game.found) parts.push(railroaderSetupCard(game));
  if (game.key === HOGWARTS && game.found) parts.push(hogwartsVrCard());
  if (game.key === MINECRAFT && game.found) parts.push(minecraftVrCard(game));
  if (game.key === BG3 && game.found) parts.push(el("p", { class: "note beta-note" }, "Close the game before changing mods. Mods from the in-game mod manager aren't changed."));
  if (isFreelancer(game) && !game.flmm && game.found) parts.push(freelancerCard(game));
  if (game.flmm) parts.push(el("div", { class: "note flmm-note" },
    el("p", {}, "You're using ", el("strong", {}, "Freelancer Mod Manager"), ". Mods you turn on here still need activating there. To let Modnip do it all, deactivate them there first, then switch."),
    el("div", { class: "row-buttons" }, game.flmmFound
      ? button("Open Freelancer Mod Manager", ICONS.arrow, () => call("open_link", { key: game.key, kind: "flmm" }), "button small")
      : button("Get Freelancer Mod Manager", ICONS.globe, () => call("open_page", { url: "https://www.moddb.com/games/freelancer/downloads/freelancer-mod-manager-131" }), "button small"),
      button("Let Modnip do it", null, () => switchFlmm(false), "button small primary"))));
  for (const [name, why] of modChecks[game.key]?.check.takenDown ?? []) {
    const mod = d.mods.find((m) => m.name === name);
    if (mod) parts.push(el("div", { class: "note warn-note" }, el("p", {}, el("strong", {}, name), ` was taken down from Modnip: ${why}`),
      el("div", { class: "row-buttons" }, button("Remove it…", ICONS.trash, () => removeMod(game, mod), "button small"))));
  }
  if (session?.key === game.key) parts.push(sessionPanel(game, session));
  parts.push(presetBar(game, d));
  const inUse = d.activePreset ? d.presets.find((p) => p.name === d.activePreset) : undefined;
  if (inUse && !inUse.session) parts.push(loadoutPanel(game, inUse));
  if (d.mods.length === 0) {
    parts.push(el("div", { class: "card empty-list" },
      el("p", { class: "empty-title" }, `No ${modWord(game)}s yet`),
      el("p", { class: "empty-body" }, game.sources.length
        ? (game.key === MINECRAFT ? "Find some in Browse mods, or drag .jar mods and .zip packs here, or use Add file." : game.key === BG3 ? "Find some in Browse mods, drag a .zip, .7z or .pak here, or use Add file." : `Find some in Browse ${modWord(game)}s, drag a zip here, or use Add zip.`)
        : "Drag a mod's zip, 7z or folder here, or use Add zip."),
      canImport(game) ? el("div", { class: "row-buttons center" }, importButton(game)) : "",
    ));
  } else {
    // With a loadout in use, the list shows its mods (and any turned on since); the rest fold away.
    const preset = d.activePreset ? d.presets.find((p) => p.name === d.activePreset) : undefined;
    const inLoadout = (m: Mod) => !preset || preset.mods.includes(m.name) || m.enabled;
    const hidden = preset && !showAllMods.has(game.key) ? d.mods.filter((m) => !inLoadout(m)) : [];
    if (game.key === MINECRAFT && !d.mods.some((m) => !hidden.includes(m) && kindOf(m) === mcShown)) mcShown = "all";
    const ofType = (m: Mod) => game.key !== MINECRAFT || mcShown === "all" || kindOf(m) === mcShown;
    const listed = d.mods.filter((m) => !hidden.includes(m) && ofType(m));
    // Minecraft: mods with no file for the version being played fold away at the end. While folded
    // they can't be selected, so Select all and Delete only reach mods that can be seen.
    // Ones whose file only has to be downloaded stay in the list, since the bar on top offers that.
    const toFetch = (m: Mod) => m.unavailable && !!mcInfo?.missing.includes(m.name);
    const unfit = d.mcTarget ? listed.filter((m) => m.unavailable && !toFetch(m)) : [];
    const shownMods = [...listed.filter((m) => !unfit.includes(m)), ...(showUnfit ? unfit : [])];
    if (game.key === MINECRAFT) {
      // Only the types there are, and none of this while everything is one type.
      const count = (k: string) => d.mods.filter((m) => !hidden.includes(m) && (k === "all" || kindOf(m) === k)).length;
      const kinds = MC_KINDS.filter(([k]) => count(k));
      if (kinds.length > 1) parts.push(el("div", { class: "segmented kind-tabs", role: "radiogroup", "aria-label": "Show" },
        ...[["all", "All"], ...kinds].map(([k, label]) => el("button", {
          class: k === mcShown ? "active" : "", type: "button", role: "radio", "aria-checked": String(k === mcShown),
          onClick: () => { mcShown = k; renderMain(); },
        }, `${label} · ${count(k)}`))));
    }
    const others = preset ? d.mods.filter((m) => !inLoadout(m)).length : 0;
    for (const name of [...selected]) if (!shownMods.some((m) => m.name === name)) selected.delete(name);
    const all = el("input", { type: "checkbox", "aria-label": "Select all mods" });
    all.checked = selected.size > 0 && selected.size === shownMods.length;
    all.indeterminate = selected.size > 0 && selected.size < shownMods.length;
    all.addEventListener("change", () => { selected = all.checked ? new Set(shownMods.map((m) => m.name)) : new Set(); renderMain(); });
    const updatable = modChecks[game.key]?.check.mods.filter((m) => m.update && m.updateId && d.mods.some((x) => x.name === m.modName)).length ?? 0;
    const head = el("li", { class: "mod-row mod-head" },
      el("label", { class: "select-all" }, all, el("span", {}, selected.size ? `${selected.size} selected` : "Select all")),
      el("div", { class: "toolbar-spacer" }),
      updatingAll?.key === game.key
        ? el("span", { class: "muted small update-all-now", role: "status" }, `Updating ${updatingAll.name} (${updatingAll.done + 1} of ${updatingAll.total})…`)
        : !selected.size && updatable > 1 ? button(`Update all · ${updatable}`, ICONS.download, () => updateAllMods(game), "button small primary", !!updatingAll) : null,
      canImport(game) ? importButton(game) : null,
      !selected.size && game.found ? (() => {
        const anyOn = d.mods.some((m) => m.enabled);
        return button(anyOn ? "Turn all off" : "Turn all on", null, async () => {
          const r = await call<Changed>("set_all_mods_enabled", { key: game.key, enabled: !anyOn });
          if (r) { applyChange(r); toast(anyOn ? `All ${game.name} mods off` : `All ${game.name} mods on`); }
        }, "button small");
      })() : null,
      selected.size ? button(`Delete ${selected.size === 1 ? "mod" : `${selected.size} mods`}`, ICONS.trash, () => removeSelected(game), "button small danger") : null,
    );
    const foot = others
      ? el("li", { class: "mod-row mod-foot" },
        el("span", { class: "muted small" }, showAllMods.has(game.key)
          ? `Showing every mod, including ${plural(others, "mod")} not in “${preset!.name}”.`
          : `${plural(others, "other mod")} installed but not in “${preset!.name}”.`),
        el("div", { class: "toolbar-spacer" }),
        button(showAllMods.has(game.key) ? `Only “${preset!.name}”` : "Show all mods", null, () => {
          if (showAllMods.has(game.key)) showAllMods.delete(game.key); else showAllMods.add(game.key);
          renderMain();
        }, "button small subtle"))
      : null;
    const unfitHead = unfit.length ? el("li", { class: "mod-row unfit-head" },
      el("button", { class: "unfit-toggle", type: "button", "aria-expanded": String(showUnfit), onClick: () => { showUnfit = !showUnfit; renderMain(); } },
        icon(ICONS.chevron), el("span", {}, `Not for ${d.mcTarget!.version} with ${mcLoaderName(d.mcTarget!.loader)} · ${unfit.length}`)),
      el("span", { class: "muted small" }, "Off until you switch to a version they work on.")) : null;
    const rows = shownMods.map((mod) => {
        const box = el("input", { type: "checkbox", "aria-label": `Select ${mod.name}` });
        box.checked = selected.has(mod.name);
        box.addEventListener("change", () => { if (box.checked) selected.add(mod.name); else selected.delete(mod.name); renderMain(); });
        // Minecraft: the version kept for the Minecraft version being played.
        const shown = d.mcTarget ? mod.origin?.versions?.[`${d.mcTarget.version}-${d.mcTarget.loader}`] : mod.origin?.version;
        const ver = shown ? el("span", { class: "mod-version" }, shown) : null;
        const info = siteInfo(game.key, mod.name);
        const upd = info?.update
          ? el("button", {
            class: "update-tag", type: "button",
            title: info.updateId ? `Update ${mod.name} to ${info.latestVersion}` : (info.updateNote ?? "Open the mod's files page"),
            disabled: updatingAll?.key === game.key && !!info.updateId,
            onClick: () => info.updateId ? updateMod(game, mod.name) : call("open_page", { url: info.filesUrl }),
          }, icon(ICONS.download), `Update ${info.latestVersion}`)
          : null;
        const missing = info?.dependencies.filter((x) => x.required && !x.installed && !x.loader).length ?? 0;
        const pic = info?.image ? el("img", { class: "mod-img", src: info.image, alt: "", loading: "lazy" }) : null;
        pic?.addEventListener("error", () => pic.remove());
        return el("li", { class: `mod-row${selected.has(mod.name) ? " selected" : ""}${info?.summary ? " rich" : ""}${unfit.includes(mod) ? " unfit" : ""}`, onContextmenu: (e) => modMenu(e as MouseEvent, game, mod) },
          box,
          pic,
          el("div", { class: "mod-main" },
          el("button", { class: "mod-name mod-open", type: "button", title: `Details for ${mod.name}`, onClick: () => modDetails(game, mod) },
            mod.name,
            missing ? el("span", { class: "needs-tag", title: `Needs ${plural(missing, "mod")} that ${missing === 1 ? "isn't" : "aren't"} installed` }, `needs ${missing}`) : null,
            game.key === MINECRAFT ? kindTag(mod.origin?.kind, mod.origin?.world) : null,
            game.key === MINECRAFT ? sideTag(mod.origin?.side) : null,
            toFetch(mod) && d.mcTarget ? el("span", { class: "needs-tag mc-missing", title: `Needs its Minecraft ${d.mcTarget.version} file. Use Get it ready at the top.` }, "not downloaded yet") :
            mod.unavailable && d.mcTarget ? el("span", { class: "needs-tag mc-missing", title: `No file for Minecraft ${d.mcTarget.version} with ${mcLoaderName(d.mcTarget.loader)} yet.` }, `not for ${d.mcTarget.version}`) : null),
          info?.summary ? el("p", { class: "mod-summary", title: info.summary }, info.summary) : null),
          upd,
          ver,
          iconButton(`Remove ${mod.name}`, ICONS.trash, () => removeMod(game, mod), "icon-button row-action"),
          toggle(game, mod),
        );
      });
    const fitting = listed.length - unfit.length;
    parts.push(el("ul", { class: "card mod-list" }, head, ...rows.slice(0, fitting), unfitHead, ...rows.slice(fitting), foot));
  }
  if (!game.found && d.mods.length) parts.push(el("p", { class: "note" }, "Install the game to turn mods on."));
  return parts;
}

const BEAT_SABER = "beat-saber";
/** What a game's mods are called: Beat Saber has songs. */
function modWord(game: Game) { return game.key === BEAT_SABER ? "song" : "mod"; }

function plural(n: number, word: string, more = `${word}s`) { return `${n} ${n === 1 ? word : more}`; }

/** What the sync pill says, dismissed until something changes. */
let syncDismissed = "";

/** The pill at the bottom of the window when the backup folder and this PC differ. */
function renderSyncPill(game: Game | undefined) {
  const pill = $("sync-pill");
  const hide = () => { pill.hidden = true; pill.replaceChildren(); };
  if (syncing) {
    pill.className = "sync-pill";
    pill.title = "";
    pill.replaceChildren(icon(ICONS.sync), syncBar());
    pill.hidden = false;
    return;
  }
  if (!syncInfo || !game) return hide();
  const g = syncInfo.games.find((x) => x.key === game.key);
  const pieces: string[] = [];
  if (!syncInfo.available) pieces.push(syncInfo.error ?? "Can't reach the backup folder.");
  else {
    if (g?.toPull.length) pieces.push(`${plural(g.toPull.length, "mod")} in your backup folder ${g.toPull.length === 1 ? "isn't" : "aren't"} on this PC`);
    if (g?.toPush.length) pieces.push(`${plural(g.toPush.length, "mod")} here ${g.toPush.length === 1 ? "isn't" : "aren't"} backed up yet`);
    if (syncInfo.presetsToPull) pieces.push(`${plural(syncInfo.presetsToPull, "loadout")} changed on another PC`);
    if (syncInfo.artToPull) pieces.push(`${plural(syncInfo.artToPull, "artwork choice")} changed on another PC`);
    if (syncInfo.artToPush) pieces.push(`${plural(syncInfo.artToPush, "artwork choice")} here ${syncInfo.artToPush === 1 ? "isn't" : "aren't"} backed up yet`);
  }
  const names = [...(g?.toPull ?? []).map((n) => `↓ ${n}`), ...(g?.toPush ?? []).map((n) => `↑ ${n}`)].join("\n");
  const state = JSON.stringify([game.key, pieces, names]);
  if (!pieces.length || state === syncDismissed) return hide();
  pill.className = `sync-pill${syncInfo.available ? "" : " warn"}`;
  pill.title = names;
  pill.replaceChildren(icon(ICONS.sync),
    el("span", {}, pieces.join(" · ")),
    ...(syncInfo.available ? [button("Sync now", null, () => runSync(), "button small primary")] : []),
    iconButton("Hide until something changes", ICONS.close, () => { syncDismissed = state; hide(); }, "icon-button"));
  pill.hidden = false;
}

/** The bar of a running sync, in the pill and in Settings → Folders. */
function syncBar(): HTMLElement {
  const bar = el("div", { class: "session-progress sync-progress" },
    el("div", { class: "session-progress-text" }, el("span", {}), el("span", { class: "muted small" })),
    el("div", { class: "session-bar", role: "progressbar", "aria-label": "Backup progress", "aria-valuemin": "0", "aria-valuemax": "100" }, el("div", {})));
  fillSyncBar(bar);
  return bar;
}

function fillSyncBar(bar: HTMLElement) {
  const p = syncProgress;
  const [what, amount] = bar.querySelectorAll("span");
  // Comparing first, then copying: the bar is about the copying, which is what takes the time.
  what.textContent = !p ? "Syncing with your backup folder…"
    : p.copying ? `${p.up ? "Backing up" : "Bringing in"} ${p.name} (${p.done + 1} of ${p.total})`
    : `Comparing your mods (${p.done + 1} of ${p.total})`;
  amount.textContent = p?.copying && p.size ? `${formatBytes(p.got)} of ${formatBytes(p.size)}` : "";
  const percent = !p ? 0 : Math.min(100, Math.floor((p.copying ? (p.size ? p.got / p.size : p.done / p.total) : p.done / Math.max(1, p.total)) * 100));
  const track = bar.querySelector<HTMLElement>(".session-bar")!;
  track.classList.toggle("comparing", !p?.copying);
  track.setAttribute("aria-valuenow", String(percent));
  (track.firstElementChild as HTMLElement).style.width = `${percent}%`;
}
listen<SyncProgress>("sync-progress", (e) => {
  if (!syncing) return;
  syncProgress = e.payload;
  document.querySelectorAll<HTMLElement>(".sync-progress").forEach(fillSyncBar);
}).catch(() => {});

/** Network share: sign in to an SMB share with a username and password, without mapping a drive.
 *  The sign-in is kept in Windows Credential Manager. Resolves with the new settings, or nothing if cancelled. */
function shareDialog(current?: Settings): Promise<Settings | undefined> {
  return new Promise((resolve) => {
    const onShare = current?.syncDir.startsWith("\\\\") ? current.syncDir : "";
    const address = el("input", { class: "text-input", type: "text", placeholder: "\\\\server\\share\\Modnip", spellcheck: "false", value: onShare }) as HTMLInputElement;
    const user = el("input", { class: "text-input", type: "text", placeholder: "Username", autocomplete: "off", spellcheck: "false", value: current?.syncShareUser ?? "" }) as HTMLInputElement;
    const pass = el("input", { class: "text-input", type: "password", placeholder: "Password", autocomplete: "off" }) as HTMLInputElement;
    const error = el("p", { class: "key-error", role: "alert" }, "");
    let done = false;
    let close = () => {};
    const finish = (s?: Settings) => { if (done) return; done = true; close(); resolve(s); };
    const connect = button("Connect", ICONS.sync, async () => {
      error.textContent = "";
      if (!/^(\\\\|\/\/)[^\\/]+[\\/][^\\/]+/.test(address.value.trim())) { error.textContent = "Enter the share's address, like \\\\server\\share or \\\\server\\share\\Modnip."; return; }
      connect.disabled = true; connect.lastChild!.textContent = "Connecting…";
      try {
        const s = await invoke<Settings>("connect_share", { path: address.value, user: user.value, password: pass.value });
        pass.value = "";
        finish(s);
      } catch (e) {
        error.textContent = await logError("network share", e);
        connect.disabled = false; connect.lastChild!.textContent = "Connect";
      }
    }, "button primary");
    close = modal("Network share", [
      el("p", {}, "No need to map a drive. Missing folders are created."),
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Address"), address),
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Username"), user),
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Password"), pass),
      error,
      el("p", { class: "muted small" }, "Your sign-in is kept in Windows Credential Manager, never in Modnip's settings or backups."),
    ], [button("Cancel", null, () => finish(), "button subtle"), connect], { onClose: () => finish() });
    pass.addEventListener("keydown", (e) => { if (e.key === "Enter") connect.click(); });
    (onShare ? pass : address).focus();
  });
}

async function checkSync() {
  const next = (await invoke<SyncCheck | null>("sync_check").catch(() => null)) ?? null;
  if (JSON.stringify(next) === JSON.stringify(syncInfo)) return;
  syncInfo = next;
  const typing = document.activeElement instanceof HTMLInputElement && document.activeElement.type !== "checkbox";
  if (!document.querySelector(".overlay") && !typing) renderMain();
}

async function runSync(): Promise<boolean> {
  if (syncing) return false;
  syncing = true;
  syncProgress = null;
  renderMain();
  document.dispatchEvent(new Event("sync-running"));
  const r = await call<SyncReport>("sync_now");
  syncing = false;
  syncProgress = null;
  document.dispatchEvent(new Event("sync-running"));
  if (r) {
    const done = [
      r.pulled && `${plural(r.pulled, "mod")} brought in`,
      r.pushed && `${plural(r.pushed, "mod")} backed up`,
      r.updated && `${plural(r.updated, "mod")} updated`,
      r.presetsIn && `${plural(r.presetsIn, "loadout")} brought in`,
      r.art && `${plural(r.art, "picture")} copied`,
    ].filter(Boolean);
    toast(done.length ? `Synced: ${done.join(", ")}` : "Everything's already in sync");
    for (const e of r.errors) toast(e, "warn");
  }
  await refresh(true);
  await checkSync();
  renderMain();
  return !!r;
}

/** Rename a preset and choose which mods it turns on. */
function editPresetDialog(game: Game, d: Detail, name: string) {
  const preset = d.presets.find((p) => p.name === name);
  if (!preset) return;
  const input = el("input", { class: "text-input", type: "text", value: name, "aria-label": "Loadout name", maxlength: "60" }) as HTMLInputElement;
  // Creator loadouts keep their creator's name.
  if (preset.creator) input.readOnly = true;
  const inPreset = new Set(preset.mods);
  const boxes: [HTMLInputElement, string][] = [];
  const rows = el("div", { class: "import-list preset-mods" }, ...[...d.mods].sort((a, b) => a.name.localeCompare(b.name)).map((m) => {
    const box = el("input", { type: "checkbox" }) as HTMLInputElement;
    box.checked = inPreset.has(m.name);
    boxes.push([box, m.name]);
    return el("label", { class: "import-row" }, box, el("span", { class: "import-name" }, m.name), el("span", {}));
  }));
  const gone = preset.mods.filter((m) => !d.mods.some((x) => x.name === m));
  let close = () => {};
  close = modal("Edit loadout", [
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Name"), input),
    preset.creator ? el("p", { class: "muted small" }, `From ${preset.creator}. You can change its mods, but not its name.`) : null,
    el("h3", { class: "section-title" }, "Mods in this loadout"),
    d.mods.length ? rows : el("p", { class: "muted small" }, "This game has no mods yet."),
    gone.length ? el("p", { class: "muted small" }, `Saving removes ${gone.length === 1 ? "a mod that's" : "mods that are"} no longer installed: ${gone.join(", ")}.`) : null,
    d.activePreset === name ? el("p", { class: "muted small" }, "This loadout is in use, so saving also turns mods on or off.") : null,
  ], [
    button("Cancel", null, () => close(), "button subtle"),
    button("Save", null, async () => {
      const mods = boxes.filter(([b]) => b.checked).map(([, n]) => n);
      const r = await call<Changed>("edit_preset", { key: game.key, old: name, name: input.value, mods });
      if (!r) return;
      close();
      applyChange(r);
      toast(`Saved ${input.value.trim()}`);
    }, "button primary"),
  ], { wide: true });
  input.focus();
}

function presetBar(game: Game, d: Detail): HTMLElement {
  const select = el("select", { class: "select", "aria-label": "Loadout" },
    el("option", { value: "" }, d.presets.length ? "All mods" : "No loadouts yet"),
    ...d.presets.map((p) => el("option", { value: p.name, selected: p.name === d.activePreset }, `${p.name}${p.target ? ` · ${p.target}` : ""} (${p.count})${p.creator ? " · creator" : p.session ? " · session" : p.shared ? " · shared" : ""}`)),
  );
  select.disabled = d.presets.length === 0;
  select.addEventListener("change", async () => {
    // All mods: stop using the loadout, so every installed mod shows. What's on doesn't change.
    if (!select.value) {
      const r = await call<Changed>("leave_preset", { key: game.key });
      if (r) { showAllMods.delete(game.key); applyChange(r); }
      return;
    }
    const r = await call<Changed>("use_preset", { key: game.key, name: select.value });
    if (r) {
      showAllMods.delete(game.key);
      const before = detail?.mcTarget;
      applyChange(r);
      toast(`Switched to ${select.value}`);
      // A Minecraft loadout brings its version with it.
      if (game.key === MINECRAFT && JSON.stringify(before) !== JSON.stringify(r.detail.mcTarget)) minecraftSwitched(game);
    }
  });
  // A session's loadout follows the session, so it isn't changed or deleted by hand.
  const forSession = d.presets.some((p) => p.name === d.activePreset && p.session);
  const active = forSession ? null : d.activePreset;
  const actions: HTMLElement[] = [];
  if (game.sources.length && !game.custom && session?.key !== game.key) actions.push(button("Play with friends", ICONS.friends, () => friendsDialog(game), "button small subtle"));
  if (active && d.presetChanged) {
    actions.push(button(`Update “${active}”`, null, async () => {
      const r = await call<Changed>("save_preset", { key: game.key, name: active });
      if (r) { applyChange(r); toast(`Updated ${active}`); }
    }, "button small"));
  }
  actions.push(iconButton("Add a loadout someone shared", ICONS.plus, () => sharedLoadoutDialog(game), "icon-button subtle"));
  actions.push(button("Save as loadout", null, async () => {
    const name = await promptDialog("Save loadout", "Name", "", "Save");
    if (!name) return;
    if (d.presets.some((p) => p.name === name) && !(await confirmDialog("Replace loadout?", `“${name}” already exists. Replace it with the mods that are on now?`, "Replace"))) return;
    const r = await call<Changed>("save_preset", { key: game.key, name });
    if (r) { applyChange(r); toast(`Saved ${name}`); }
  }, "button small"));
  if (active) {
    actions.push(iconButton(`Edit loadout ${active}`, ICONS.pencil, () => editPresetDialog(game, d, active), "icon-button subtle"));
    actions.push(iconButton(`Delete loadout ${active}`, ICONS.trash, () => deleteLoadout(game, active), "icon-button subtle"));
  }
  return el("div", { class: "preset-bar" },
    select,
    d.presetChanged && !forSession ? el("span", { class: "changed-badge" }, "changed") : null,
    el("div", { class: "toolbar-spacer" }),
    ...actions,
  );
}

function toggle(game: Game, mod: Mod): HTMLElement {
  const input = el("input", {
    type: "checkbox", role: "switch", "aria-label": `${mod.name}`,
    checked: mod.enabled, disabled: !game.found || busy.has(mod.name),
  });
  input.addEventListener("change", async () => {
    busy.add(mod.name);
    input.disabled = true;
    const r = await call<Changed>("set_mod_enabled", { key: game.key, name: mod.name, enabled: input.checked });
    busy.delete(mod.name);
    if (r) applyChange(r); else renderMain();
  });
  return el("label", { class: "switch" }, input, el("span", { class: "track" }, el("span", { class: "thumb" })));
}

function applyChange(r: Changed) {
  detail = r.detail;
  r.warnings.forEach((w) => toast(w, "warn"));
  r.notes?.forEach((n) => toast(n));
  renderMain();
  // A loadout can bring another Minecraft version with it.
  const t = currentKey === MINECRAFT ? r.detail.mcTarget : null;
  // So can turning on a mod that has no file for this version: the bar says what's missing.
  const waiting = r.detail.mods.filter((m) => m.enabled && m.unavailable && m.origin && ["modrinth", "curseforge"].includes(m.origin.source)).map((m) => m.name);
  if (t && mcInfo && (t.version !== mcInfo.target.version || t.loader !== mcInfo.target.loader
    || [...waiting].sort().join("|") !== [...mcInfo.missing, ...mcInfo.notOut].sort().join("|"))) loadMinecraft(true);
  if (currentKey) refreshModCheck(currentKey, true);
  checkSessionSoon();
}

// What the mod sites say about installed mods: details, dependencies and updates.
const modChecks: Record<string, { at: number; check: ModCheck }> = {};
let updateCounts: Record<string, number> = {};
const checking = new Set<string>();
function siteInfo(key: string, name: string): ModSiteInfo | undefined {
  return modChecks[key]?.check.mods.find((m) => m.modName === name);
}
async function refreshModCheck(key: string, force = false) {
  const have = modChecks[key];
  if (checking.has(key) || (!force && have && Date.now() - have.at < 30 * 60_000)) return;
  if (!detail?.mods.some((m) => m.origin) && key === currentKey) { delete modChecks[key]; return; }
  checking.add(key);
  const r = await invoke<ModCheck>("check_mods", { key }).catch(() => null);
  checking.delete(key);
  if (!r) return;
  const changed = JSON.stringify(r) !== JSON.stringify(have?.check);
  modChecks[key] = { at: Date.now(), check: r };
  const n = r.mods.filter((m) => m.update).length;
  if ((updateCounts[key] ?? 0) !== n) { updateCounts = { ...updateCounts, [key]: n }; renderSidebar(); }
  if (changed && key === currentKey) renderMain();
}
async function refreshAllUpdateCounts() {
  const r = await invoke<Record<string, number>>("count_mod_updates").catch(() => null);
  if (!r) return;
  updateCounts = r;
  renderSidebar();
}

async function updateMod(game: Game, name: string) {
  toast(`Updating ${name}…`);
  const r = await call<Changed>("update_mod", { key: game.key, name });
  if (r) { applyChange(r); toast(`${name} updated`); }
}

/** Updates being installed with Update all: the game, how many are done, and the one at work. */
let updatingAll: { key: string; done: number; total: number; name: string } | null = null;

/** Update every mod of a game that Modnip can download a newer version of. */
async function updateAllMods(game: Game) {
  if (updatingAll) return;
  await refreshModCheck(game.key);
  for (let i = 0; i < 120 && checking.has(game.key); i++) await new Promise((r) => setTimeout(r, 250));
  const due = modChecks[game.key]?.check.mods.filter((m) => m.update) ?? [];
  const names = due.filter((m) => m.updateId).map((m) => m.modName);
  const byHand = due.filter((m) => !m.updateId).length;
  if (!names.length) {
    toast(byHand ? `${plural(byHand, "update")} can only be downloaded from the mod's page. Click Update next to it.` : "Every mod is up to date", byHand ? "warn" : "info");
    return;
  }
  const failed: string[] = [];
  const warnings: string[] = [];
  let last: Changed | undefined;
  for (const [i, name] of names.entries()) {
    updatingAll = { key: game.key, done: i, total: names.length, name };
    if (currentKey === game.key) renderMain();
    try {
      last = await invoke<Changed>("update_mod", { key: game.key, name });
      warnings.push(...last.warnings);
      if (currentKey === game.key) detail = last.detail;
    } catch (e) { failed.push(`${name}: ${await logError("update_mod", e)}`); }
  }
  updatingAll = null;
  if (last && currentKey === game.key) applyChange({ ...last, warnings: [...new Set(warnings)] });
  else { renderMain(); refreshModCheck(game.key, true); }
  if (names.length > failed.length) toast(`${plural(names.length - failed.length, modWord(game))} updated`);
  for (const f of failed) toast(f, "error");
  if (byHand) toast(`${plural(byHand, "update")} left, to download on the mod's page`, "warn");
}

function formatBytes(n: number) {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB"]; let v = n / 1024; let i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${units[i]}`;
}

/** A mod's details: what the site says about it, its files, and what it needs. */
async function modDetails(game: Game, mod: Mod) {
  if (mod.origin && !siteInfo(game.key, mod.name)) {
    // Not looked up yet (or still being looked up): wait for it, briefly.
    if (!checking.has(game.key)) await refreshModCheck(game.key, true);
    for (let i = 0; i < 60 && checking.has(game.key); i++) await new Promise((r) => setTimeout(r, 250));
  }
  const info = siteInfo(game.key, mod.name);
  const local = await call<LocalMod>("mod_local_info", { key: game.key, name: mod.name });
  const fact = (label: string, value: Node | string | null) => value ? el("div", { class: "fact" }, el("span", { class: "muted small" }, label), el("span", {}, value)) : null;
  const site = mod.origin ? SOURCE_NAMES[mod.origin.source] ?? mod.origin.source : null;
  const deps = info?.dependencies ?? [];
  let close = () => {};
  const depRow = (d: Dependency) => {
    const status = d.installed ? el("span", { class: "dep-status ok" }, "Installed")
      : d.loader ? el("span", { class: "dep-status" }, `Mod loader${game.loader ? `: ${game.loader.version ? `${game.loader.name} ${game.loader.version} found` : `get ${game.loader.name} from the top right`}` : ""}`)
      : d.installId ? button("Install", ICONS.download, async () => {
        close();
        toast(`Installing ${d.name}…`);
        const r = await call<Changed>("install_mod", { key: game.key, source: d.source, id: d.installId, name: d.name, version: d.version });
        if (r) { applyChange(r); toast(`${d.name} installed`); }
      }, "button small primary")
      : d.pageUrl ? button("Open page", ICONS.arrow, () => call("open_page", { url: d.pageUrl }), "button small") : el("span", { class: "dep-status warn" }, "Missing");
    return el("li", { class: "dep-row" },
      el("span", { class: `dep-dot${d.installed || (d.loader && game.loader?.version) ? " ok" : ""}` }),
      el("span", { class: "dep-name" }, d.name, d.required ? null : el("span", { class: "muted small" }, " · optional")),
      status);
  };
  const body: (Node | string | null)[] = [
    el("div", { class: "details-head" },
      info?.image ? el("img", { class: "details-image", src: info.image, alt: "" }) : null,
      el("div", {},
        el("strong", { class: "details-title" }, info?.title || mod.name),
        info?.author ? el("p", { class: "muted small" }, `by ${info.author}`) : null,
        el("p", { class: "muted small" }, mod.enabled ? "On" : "Off"),
      )),
    info?.summary ? el("p", { class: "details-summary" }, info.summary) : null,
    !mod.origin ? el("p", { class: "note" }, "Added by hand, so Modnip can't check for updates.") : null,
    mod.origin && !info ? el("p", { class: "note" }, modChecks[game.key]?.check.problems[0] ?? (checking.has(game.key) ? "Asking the mod site…" : "The mod site has no details for this mod.")) : null,
    el("div", { class: "facts" },
      fact("Installed version", mod.origin?.version || null),
      fact("Newest version", info ? (info.update ? info.latestVersion : `${info.latestVersion || "Same"} (up to date)`) : null),
      fact("From", site),
      fact("Added", local?.added ? new Date(local.added * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" }) : null),
      fact("Files", local ? `${local.files} · ${formatBytes(local.bytes)}` : null),
      fact("Folder", local ? el("span", { class: "mono small" }, local.path) : null),
    ),
    info?.update && info.updateNote ? el("p", { class: "note" }, info.updateNote) : null,
    deps.length ? el("h3", { class: "section-title" }, "Needs") : null,
    deps.length ? el("ul", { class: "dep-list" }, ...deps.map(depRow)) : null,
    info && !deps.length && game.key !== BEAT_SABER ? el("p", { class: "muted small" }, "No other mods listed as needed.") : null,
  ];
  const actions = [
    button("Open folder", ICONS.folder, () => call("open_mod_folder", { key: game.key, name: mod.name }), "button"),
    info?.pageUrl ? button(`Open on ${SOURCE_NAMES[info.source] ?? "site"}`, ICONS.arrow, () => call("open_page", { url: info.pageUrl }), "button") : null,
    info?.update ? button(info.updateId ? `Update to ${info.latestVersion}` : "Open Files page", ICONS.download, () => {
      close();
      if (info.updateId) updateMod(game, mod.name); else call("open_page", { url: info.filesUrl });
    }, "button primary") : null,
  ].filter(Boolean) as HTMLElement[];
  close = modal(mod.name, body, actions, { wide: true });
}

// Browse

function renderBrowse(game: Game): HTMLElement[] {
  if (search.key !== game.key) search = { key: game.key, source: game.sources[0], query: "", results: [], loading: false, searched: false, error: "" };
  const input = el("input", {
    id: "search-input", class: "search-input", type: "search", placeholder: `Search ${SOURCE_NAMES[search.source]}`,
    value: search.query, "aria-label": `Search ${modWord(game)}s`,
  });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") runSearch(game, input.value); });
  const sourceSwitch = game.sources.length > 1
    ? el("div", { class: "segmented", role: "radiogroup", "aria-label": "Site" },
      ...game.sources.map((s) => el("button", {
        class: s === search.source ? "active" : "", type: "button", role: "radio", "aria-checked": String(s === search.source),
        onClick: () => { search.source = s; search.results = []; search.searched = false; renderMain(); },
      }, SOURCE_NAMES[s])))
    : null;
  const bar = el("div", { class: "search-bar" },
    el("div", { class: "search-field" }, icon(ICONS.search), input),
    kindSwitch(game, () => { search.results = []; if (search.searched) runSearch(game, input.value); else renderMain(); }),
    sourceSwitch,
    button("Search", null, () => runSearch(game, input.value), "button primary"),
  );

  let content: HTMLElement;
  if (search.loading) content = el("div", { class: "card empty-list" }, el("p", { class: "empty-body" }, "Searching…"));
  else if (search.error) content = el("div", { class: "card empty-list" }, el("p", { class: "empty-body" }, search.error),
    search.error.includes("Settings") ? button("Open Settings", ICONS.gear, () => openSettings(), "button small") : null);
  else if (!search.searched) content = el("div", { class: "card empty-list" },
    el("p", { class: "empty-title" }, `Search ${SOURCE_NAMES[search.source]}`),
    el("p", { class: "empty-body" }, search.source === "thunderstore" ? "Press Search to see the most popular." : search.source === "beatsaver" ? "Type a song, artist, mapper, BeatSaver link or !bsr code." : "Type a mod's name and press Enter."));
  else if (!search.results.length) content = el("div", { class: "card empty-list" }, el("p", { class: "empty-body" }, game.key === BEAT_SABER && songLevels.size ? "Nothing found. Try fewer words or more difficulties." : "Nothing found. Try fewer words."));
  else content = el("ul", { class: "results" }, ...search.results.map((r) => resultCard(game, r)));
  const levels = levelFilter(game, () => { if (search.searched || search.loading) return runSearch(game, input.value); });
  return levels ? [bar, levels, content] : [bar, content];
}

function sourceSwitch(sources: string[], current: string, pick: (s: string) => void): HTMLElement | null {
  return sources.length > 1
    ? el("div", { class: "segmented", role: "radiogroup", "aria-label": "Site" },
      ...sources.map((s) => el("button", {
        class: s === current ? "active" : "", type: "button", role: "radio", "aria-checked": String(s === current),
        onClick: () => pick(s),
      }, SOURCE_NAMES[s])))
    : null;
}

function message(text: string, extra: HTMLElement | null = null): HTMLElement {
  return el("div", { class: "card empty-list" }, el("p", { class: "empty-body" }, text), extra);
}

function settingsLink(error: string) {
  return error.includes("Settings") ? button("Open Settings", ICONS.gear, () => openSettings(), "button small") : null;
}

function renderTop(game: Game): HTMLElement[] {
  if (top.key !== game.key) { top = { key: game.key, source: game.sources[0], results: [], loading: false, error: "" }; loadTop(game); }
  const bar = el("div", { class: "search-bar" },
    el("p", { class: "muted small grow" }, `The ${game.key === BEAT_SABER ? "best rated" : "most popular"} ${game.key === MINECRAFT ? (MC_KINDS.find(([k]) => k === mcKind)?.[1] ?? "mods").toLowerCase() : `${game.name} ${modWord(game)}s`} on ${SOURCE_NAMES[top.source]}${game.key === MINECRAFT && detail?.mcTarget ? ` for ${detail.mcTarget.version} · ${mcLoaderName(detail.mcTarget.loader)}` : ""}.`),
    kindSwitch(game, () => { top.results = []; loadTop(game); }),
    sourceSwitch(game.sources, top.source, (s) => { top.source = s; top.results = []; loadTop(game); }),
  );
  let content: HTMLElement;
  if (top.loading) content = message("Loading…");
  else if (top.error) content = message(top.error, settingsLink(top.error));
  else if (!top.results.length) content = message("Nothing here yet.");
  else content = el("ul", { class: "results" }, ...top.results.map((r) => resultCard(game, r)));
  const levels = levelFilter(game, () => { top.results = []; return loadTop(game); });
  return levels ? [bar, levels, content] : [bar, content];
}

/** Counts searches, so a slow answer can't replace a newer one's. */
let topAsked = 0;
let searchAsked = 0;

async function loadTop(game: Game) {
  const mine = ++topAsked;
  stopClip();
  top.loading = true; top.error = "";
  if (currentKey === game.key && tab === "top") renderMain();
  let results: Result[] = [], error = "";
  try { results = await invoke<Result[]>("search_mods", { key: game.key, source: top.source, query: "", kind: game.key === MINECRAFT ? mcKind : null, levels: game.key === BEAT_SABER ? [...songLevels] : null }); }
  catch (e) { error = await logError("top mods", e); }
  if (mine !== topAsked) return;
  top.results = results; top.error = error;
  top.loading = false;
  if (currentKey === game.key && tab === "top") renderMain();
}

/** Sites with collections for this game: Nexus collections and Thunderstore modpacks. */
function collectionSources(game: Game) { return game.sources.filter((s) => s === "nexus" || s === "thunderstore"); }

function renderCollections(game: Game): HTMLElement[] {
  const sources = collectionSources(game);
  if (cols.key !== game.key) { cols = { key: game.key, source: sources[0], list: null, loading: false, error: "" }; loadCollections(game); }
  const label = cols.source === "thunderstore" ? "modpacks" : "collections";
  const bar = el("div", { class: "search-bar" },
    el("p", { class: "muted small grow" }, `Popular ${label} for ${game.name}: sets of mods that work together.`),
    sources.includes("nexus") ? button("Open a collection file…", ICONS.folder, () => openCollectionFile(game), "button small subtle") : null,
    sourceSwitch(sources, cols.source, (s) => { cols.source = s; cols.list = null; loadCollections(game); }),
  );
  let content: HTMLElement;
  if (cols.loading || (!cols.list && !cols.error)) content = message("Loading…");
  else if (cols.error) content = message(cols.error, settingsLink(cols.error));
  else if (!cols.list!.items.length) content = message(`No ${label} for this game yet.`);
  else content = el("ul", { class: "results" }, ...cols.list!.items.map((c) => collectionCard(game, c, cols.list!)));
  const note = cols.list && !cols.list.canInstall && cols.list.installNote ? el("p", { class: "note" }, cols.list.installNote) : null;
  return note ? [bar, note, content] : [bar, content];
}

async function loadCollections(game: Game) {
  cols.loading = true; cols.error = "";
  if (currentKey === game.key && tab === "collections") renderMain();
  try { cols.list = await invoke<CollectionList>("get_collections", { key: game.key, source: cols.source }); }
  catch (e) { cols.error = await logError("collections", e); cols.list = null; }
  cols.loading = false;
  if (currentKey === game.key && tab === "collections") renderMain();
}

function collectionCard(game: Game, c: Collection, list: CollectionList): HTMLElement {
  const img = c.image ? el("img", { class: "result-img", src: c.image, alt: "", loading: "lazy" }) : el("div", { class: "result-img" });
  img.addEventListener("error", () => img.replaceWith(el("div", { class: "result-img" })));
  const meta = [c.author && `by ${c.author}`, plural(c.modCount, "mod"), c.downloads ? `${fmt.format(c.downloads)} downloads` : ""].filter(Boolean).join(" · ");
  return el("li", { class: "result" },
    img,
    el("div", { class: "result-text" },
      el("div", { class: "result-name" }, c.name),
      el("div", { class: "result-meta" }, meta),
      el("p", { class: "result-summary" }, c.summary),
    ),
    el("div", { class: "result-actions" },
      button("See mods", null, () => openCollection(game, c, list.canInstall), "button small primary"),
      button("View", ICONS.arrow, () => call("open_page", { url: c.pageUrl }), "button small subtle"),
    ),
  );
}

// Creator loadouts: mod lists from creators' videos, made by pasting a video link (Modnip reads
// the mod links in its description) or picked from the shared list on GitHub.

type ModLink = { url: string; site: string; siteGame: string; id: string; label: string; group: string; note: string };
type CreatorMod = { link: ModLink; result: Result | null; problem: string | null };
type Video = { id: string; url: string; title: string; channel: string; channelUrl: string; thumbnail: string };
type CreatorDraft = { video: Video | null; name: string | null; mods: CreatorMod[]; foundLinks: number; minecraft?: string; by?: string; description?: string; avatar?: string; byProfile?: string };
type CreatorEntry = {
  id: string; name: string; game: string; creator: string; creatorId: string; creatorUrl: string; videoUrl: string;
  thumbnail: string; summary: string; added: string; minecraft?: string; mods: { url: string; name: string; group: string; note: string }[];
};
type Creator = { id: string; name: string; url: string; bio: string; avatar: string; links: { label: string; url: string }[] };
type Catalogue = { creators: Creator[]; loadouts: CreatorEntry[] };
type CreatorInfo = {
  title: string; creator: string; creatorUrl: string; videoUrl: string; thumbnail: string; fromList: boolean; minecraft?: string; shared?: boolean; heading?: string;
  /** Shown in the side panel. */ summary?: string; avatar?: string;
  /** The sharer's public profile on modnip.app: the name in its address. */ byProfile?: string;
  /** One of your own loadouts, just to look at. */ own?: boolean;
};

/// "1.7.10-forge" → { version: "1.7.10", loader: "forge" }.
function parseMcTarget(id?: string): { version: string; loader: string } | null {
  const i = id?.lastIndexOf("-") ?? -1;
  return id && i > 0 ? { version: id.slice(0, i), loader: id.slice(i + 1) } : null;
}
const MC_LOADER_NAMES: Record<string, string> = { fabric: "Fabric", quilt: "Quilt", forge: "Forge", neoforge: "NeoForge" };

let creators: { key: string; list: Catalogue | null; open: string | null; failed: boolean } = { key: "", list: null, open: null, failed: false };

/** Creators with loadouts for this game. Loadouts whose creator has no entry in the list get one made from their name. */
function creatorsOf(c: Catalogue): Creator[] {
  const list = [...c.creators];
  for (const e of c.loadouts) {
    const id = e.creatorId || `name:${e.creator}`;
    if (!list.some((x) => x.id === id)) list.push({ id, name: e.creator, url: e.creatorUrl, bio: "", avatar: "", links: [] });
  }
  return list.sort((a, b) => a.name.localeCompare(b.name));
}
const loadoutsBy = (c: Catalogue, cr: Creator) => c.loadouts.filter((e) => (e.creatorId || `name:${e.creator}`) === cr.id);

function avatar(cr: Creator, cls: string): HTMLElement {
  const initial = () => el("div", { class: `${cls} creator-initial`, "aria-hidden": "true" }, cr.name.slice(0, 1).toUpperCase());
  if (!cr.avatar) return initial();
  const img = el("img", { class: cls, src: cr.avatar, alt: "", loading: "lazy" });
  img.addEventListener("error", () => img.replaceWith(initial()));
  return img;
}

/** Whether to show the Creators tab: only for games with creator loadouts, once the list says so. */
const hasCreators = (game: Game) => creators.key === game.key && !!creators.list?.loadouts.length;

function renderCreators(game: Game): HTMLElement[] {
  const bar = el("div", { class: "search-bar" },
    el("p", { class: "muted small grow" }, `Creators' mod lists for ${game.name}. To make one from a video, use the + next to Loadout on the Installed tab.`),
  );
  let content: HTMLElement;
  const cat = creators.list!; // the tab only shows once it's loaded
  const open = creatorsOf(cat).find((c) => c.id === creators.open);
  if (open) content = creatorPage(game, cat, open);
  else content = el("ul", { class: "results" }, ...creatorsOf(cat).map((cr) => creatorCard(game, cat, cr)));
  return [bar, content];
}

/** Look for creator loadouts when a game opens, and add the Creators tab if it has any. */
async function loadCreators(key: string) {
  const game = games.find((g) => g.key === key);
  if (!game?.sources.length) return;
  if (creators.key !== game.key) creators = { key, list: null, open: null, failed: false };
  const mine = creators;
  const list = await invoke<Catalogue>("creator_catalogue", { key }).catch((e) => {
    if (!mine.failed) logError("creators", e); // once per game opened, not on every refresh while offline
    mine.failed = true;
    return null;
  });
  if (!list || creators !== mine) return; // offline (the next refresh tries again), or another game was opened
  const had = hasCreators(game);
  creators.list = list;
  if (currentKey !== key || had === hasCreators(game)) return;
  if (tab === "creators") { tab = "installed"; renderMain(); }
  // Only the tab is added or removed: redrawing the page could interrupt a search being typed.
  else if (had) document.getElementById("creators-tab")?.remove();
  else document.querySelector(".tabs .tabs-spacer")?.before(tabButton("creators", "Creators"));
}

/** A mod someone uploaded to Modnip, approved before it shows. */
type UploadedMod = { id: string; game: string; name: string; summary: string; description: string; version: string; by: string; link: string; picture: string; page: string; updated: string; file: { size: number } };
let uploaded: { key: string; mods: UploadedMod[] } = { key: "", mods: [] };
const UPLOADED_TAB = "Uploaded";
const hasUploaded = (game: Game) => uploaded.key === game.key && uploaded.mods.length > 0;

/** Look for uploaded mods when a game opens, and add their tab if it has any. */
async function loadUploaded(key: string) {
  const mods = await invoke<UploadedMod[]>("uploaded_mods", { key }).catch((e) => { logError("uploaded mods", e); return null; });
  if (!mods || currentKey !== key) return;
  const had = uploaded.key === key && uploaded.mods.length > 0;
  uploaded = { key, mods };
  if (had === mods.length > 0) return;
  if (tab === "uploaded") { tab = "installed"; renderMain(); }
  else if (had) document.getElementById("uploaded-tab")?.remove();
  else document.querySelector(".tabs .tabs-spacer")?.before(tabButton("uploaded", UPLOADED_TAB));
}

function renderUploaded(game: Game): HTMLElement[] {
  return [
    el("div", { class: "search-bar" }, el("p", { class: "muted small grow" }, "Made by Modnip users. Each is scanned and approved first.")),
    el("ul", { class: "results" }, ...uploaded.mods.map((m) => uploadedCard(game, m))),
  ];
}

const uploadedResult = (m: UploadedMod): Result => ({ source: "modnip", id: m.id, name: m.name, version: m.version, summary: m.summary, author: m.by, image: m.picture || null, pageUrl: m.page, canInstall: true, installNote: null, downloads: 0 } as unknown as Result);

function uploadedCard(game: Game, m: UploadedMod): HTMLElement {
  const r = uploadedResult(m);
  const installed = detail?.mods.some((x) => x.origin?.source === "modnip" && x.origin.id === m.id);
  const waiting = busy.has(`modnip:${m.id}`);
  const img = m.picture ? el("img", { class: "result-img", src: m.picture, alt: "", loading: "lazy" }) : el("div", { class: "result-img" });
  img.addEventListener("error", () => img.replaceWith(el("div", { class: "result-img" })));
  const open = () => uploadedDetails(game, m);
  return el("li", {
    class: "result clickable", tabindex: "0", role: "button", title: "Show details",
    onClick: (e: Event) => { if (!(e.target as HTMLElement).closest("button, a")) open(); },
    onKeydown: (e: Event) => { const k = (e as KeyboardEvent).key; if ((k === "Enter" || k === " ") && e.target === e.currentTarget) { e.preventDefault(); open(); } },
  },
    img,
    el("div", { class: "result-text" },
      el("div", { class: "result-name" }, m.name, installed ? el("span", { class: "installed-badge" }, "Installed") : null),
      el("div", { class: "result-meta" }, `by ${m.by} · ${m.version}`),
      el("p", { class: "result-summary" }, m.summary)),
    el("div", { class: "result-actions" },
      button(waiting ? "Installing…" : installed ? "Reinstall" : "Install", ICONS.download, () => installResult(game, r), installed ? "button small" : "button small primary", waiting)));
}

function uploadedDetails(game: Game, m: UploadedMod) {
  const close = modal(m.name, [
    m.picture ? el("img", { class: "uploaded-picture", src: m.picture, alt: "" }) : null,
    el("p", { class: "muted small" }, `by ${m.by} · ${m.version} · ${m.updated}`),
    el("p", {}, m.summary),
    m.description ? el("p", { class: "uploaded-about" }, m.description) : null,
  ], [
    button("Report…", null, () => reportMod(m), "button subtle"),
    m.link ? button("Its page", ICONS.arrow, () => call("open_page", { url: m.link }), "button subtle") : null,
    button("Install", ICONS.download, () => { close(); installResult(game, uploadedResult(m)); }, "button primary"),
  ].filter((b) => b !== null), { wide: true });
}

function reportMod(m: UploadedMod) {
  if (!discord) { toast("Sign in with Discord in Settings → Profile to report a mod.", "warn"); return; }
  const why = el("textarea", { class: "input report-text", rows: "3", maxlength: "1000", placeholder: "What's wrong with it?", "aria-label": "What's wrong with it?" }) as HTMLTextAreaElement;
  const error = el("p", { class: "key-error", role: "alert" });
  const close = modal(`Report ${m.name}`, [why, error], [button("Cancel", null, () => close()), button("Send report", null, async () => {
    try { await invoke("report_mod", { id: m.id, name: m.name, reason: why.value }); close(); toast("Report sent"); }
    catch (e) { error.textContent = await logError("report", e); }
  }, "button primary")]);
}

function creatorCard(game: Game, cat: Catalogue, cr: Creator): HTMLElement {
  const count = loadoutsBy(cat, cr).length;
  const open = () => { creators.open = cr.id; renderMain(); };
  return el("li", {
    class: "result clickable", tabindex: "0", role: "button", title: `See ${cr.name}'s loadouts`,
    onClick: (e: Event) => { if (!(e.target as HTMLElement).closest("button, a")) open(); },
    onKeydown: (e: Event) => { const k = (e as KeyboardEvent).key; if ((k === "Enter" || k === " ") && e.target === e.currentTarget) { e.preventDefault(); open(); } },
  },
    avatar(cr, "result-img creator-avatar"),
    el("div", { class: "result-text" },
      el("div", { class: "result-name" }, cr.name),
      el("div", { class: "result-meta" }, `${plural(count, "loadout")} for ${game.name}`),
      cr.bio ? el("p", { class: "result-summary" }, cr.bio) : null,
    ),
    el("div", { class: "result-actions" }, button("See loadouts", null, open, "button small primary")),
  );
}

/** A creator's page: who they are, their links, and their loadouts for this game. */
function creatorPage(game: Game, cat: Catalogue, cr: Creator): HTMLElement {
  const links = [...(cr.url ? [{ label: "Channel", url: cr.url }] : []), ...cr.links];
  return el("div", { class: "creator-page" },
    button("All creators", ICONS.back, () => { creators.open = null; renderMain(); }, "button small subtle creator-back"),
    el("div", { class: "card creator-profile" },
      avatar(cr, "creator-profile-avatar"),
      el("div", { class: "creator-profile-text" },
        el("h3", {}, cr.name),
        cr.bio ? el("p", {}, cr.bio) : null,
        links.length ? el("div", { class: "creator-links" }, ...links.map((l) => button(l.label, ICONS.arrow, () => call("open_page", { url: l.url }), "button small subtle"))) : null,
      ),
    ),
    el("h3", { class: "section-title" }, "Loadouts"),
    el("ul", { class: "results" }, ...loadoutsBy(cat, cr).map((e) => loadoutCard(game, e))),
  );
}

/// Says which Minecraft version a creator loadout is for, and that installing switches to it.
type VersionFit = { target: string; version: string; loader: string; count: number; total: number; missing: string[] };
type McModRef = { source: string; id: string; name: string };

/** Check which Minecraft versions and loaders a set of mods has files for, and pick one. */
function pickMinecraftVersion(mods: McModRef[], current?: string): Promise<VersionFit | null> {
  return new Promise((resolve) => {
    let picked: VersionFit | null = null;
    const loader = el("select", { class: "select", "aria-label": "Mod loader" },
      el("option", { value: "" }, "Any loader"),
      ...MC_LOADERS.map(([id, label]) => el("option", { value: id, selected: !!current && current.endsWith(`-${id}`) }, label))) as HTMLSelectElement;
    const list = el("ul", { class: "card mod-list version-fits" });
    const status = el("p", { class: "muted small" }, "");
    const run = async () => {
      status.className = "muted small";
      status.textContent = `Checking which versions ${plural(mods.length, "mod")} have files for…`;
      list.replaceChildren();
      try {
        const r = await invoke<{ fits: VersionFit[]; unchecked: string[] }>("minecraft_versions_for", { mods, loader: loader.value || null });
        status.textContent = r.unchecked.length ? `Couldn't check ${r.unchecked.join(", ")}, so ${r.unchecked.length === 1 ? "it isn't" : "they aren't"} counted.` : "";
        if (!r.fits.length) { status.textContent = "No Minecraft version found for these mods."; return; }
        list.replaceChildren(...r.fits.map((f) => {
          const all = f.count === f.total;
          const row = el("li", { class: `mod-row clickable${all ? "" : " partial"}`, tabindex: "0", role: "button" },
            el("span", { class: "mod-name" }, `${f.version} · ${mcLoaderName(f.loader)}`, f.target === current ? el("span", { class: "muted small" }, " · current") : null),
            el("span", { class: `mod-state${all ? " ok" : " warn"}`, title: f.missing.join(", ") },
              all ? `All ${plural(f.total, "mod")}` : `${f.count} of ${f.total} · no ${f.missing.slice(0, 3).join(", ")}${f.missing.length > 3 ? ` +${f.missing.length - 3}` : ""}`));
          const choose = () => { picked = f; close(); };
          row.addEventListener("click", choose);
          row.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") choose(); });
          return row;
        }));
      } catch (e) { status.className = "note warn small"; status.textContent = await logError("minecraft", e); }
    };
    loader.addEventListener("change", run);
    const close = modal("Find a version for these mods", [
      el("p", { class: "muted small" }, "Best match first. Pick one to use it."),
      el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Mod loader"), loader),
      list, status,
    ], [button("Cancel", null, () => close(), "button subtle")], { wide: true, onClose: () => resolve(picked) });
    run();
  });
}

function mcNote(id?: string): HTMLElement | null {
  const mc = parseMcTarget(id);
  if (!mc) return null;
  const label = `Minecraft ${mc.version} · ${MC_LOADER_NAMES[mc.loader] ?? mc.loader}`;
  return el("p", { class: "note small" }, `This loadout is for ${label}. Installing it switches Modnip to that version. You also need ${label} in your launcher.`);
}

function loadoutCard(game: Game, e: CreatorEntry): HTMLElement {
  const img = e.thumbnail ? el("img", { class: "result-img creator-thumb", src: e.thumbnail, alt: "", loading: "lazy" }) : el("div", { class: "result-img" });
  img.addEventListener("error", () => img.replaceWith(el("div", { class: "result-img" })));
  const avatar = creators.list?.creators.find((c) => c.id === e.creatorId)?.avatar;
  const info: CreatorInfo = { title: e.name, creator: e.creator, creatorUrl: e.creatorUrl, videoUrl: e.videoUrl, thumbnail: e.thumbnail, fromList: true, minecraft: e.minecraft, summary: e.summary, avatar };
  const open = () => creatorDialog(game, info, invoke<CreatorMod[]>("creator_entry_mods", { key: game.key, id: e.id }));
  // The whole card opens the loadout; its own buttons still do their own thing.
  return el("li", {
    class: "result clickable", tabindex: "0", role: "button", title: `See the mods in ${e.name}`,
    onClick: (ev: Event) => { if (!(ev.target as HTMLElement).closest("button, a")) open(); },
    onKeydown: (ev: Event) => { const k = (ev as KeyboardEvent).key; if ((k === "Enter" || k === " ") && ev.target === ev.currentTarget) { ev.preventDefault(); open(); } },
  },
    img,
    el("div", { class: "result-text" },
      el("div", { class: "result-name" }, e.name),
      el("div", { class: "result-meta" }, [`by ${e.creator}`, plural(e.mods.length, "mod")].join(" · ")),
      e.summary ? el("p", { class: "result-summary" }, e.summary) : null,
    ),
    el("div", { class: "result-actions" },
      button("See mods", null, () => open(), "button small primary"),
      e.videoUrl ? button("Watch", ICONS.arrow, () => call("open_page", { url: e.videoUrl }), "button small subtle") : null,
    ),
  );
}

/** Open the review screen for a draft read from a video, a shared link or a file. */
function openDraft(game: Game, d: CreatorDraft, heading?: string) {
  const v = d.video;
  creatorDialog(game, {
    title: d.name ?? v?.title ?? "Creator loadout", creator: v?.channel ?? d.by ?? "", creatorUrl: v?.channelUrl ?? (d.byProfile ? `https://modnip.app/u/${d.byProfile}` : ""),
    videoUrl: v?.url ?? "", thumbnail: v?.thumbnail ?? "", fromList: false, shared: !v && d.name !== null,
    minecraft: d.minecraft, heading, summary: d.description, avatar: d.avatar, byProfile: d.byProfile,
  }, Promise.resolve(d.mods));
}

/** Paste a video link or its description to make a creator loadout. */
/** Add a loadout someone shared: paste its link, or open its file. It's saved for you only. */
function sharedLoadoutDialog(game: Game) {
  const input = el("input", { class: "text-input", type: "text", spellcheck: "false", "aria-label": "Shared loadout link",
    placeholder: "A shared loadout link, or a YouTube video" }) as HTMLInputElement;
  const status = el("p", { class: "muted small" }, "");
  const busy = (on: boolean, text = "") => {
    (read as HTMLButtonElement).disabled = on; (file as HTMLButtonElement).disabled = on;
    status.className = "muted small"; status.textContent = text;
  };
  const fail = async (e: unknown) => { busy(false); status.className = "note warn small"; status.textContent = await logError("loadouts", e); };
  const show = (d: CreatorDraft) => { close(); openDraft(game, d); };
  const read = button("Open", null, async () => {
    if (/\/s\/[0-9a-z]{10}\b|^modnip:\/\/session\//i.test(input.value.trim())) { close(); openSession(input.value); return; }
    busy(true, "Reading the loadout…");
    try { show(await invoke<CreatorDraft>("read_creator_link", { key: game.key, input: input.value })); }
    catch (e) { await fail(e); }
  }, "button primary");
  const file = button("Open file…", ICONS.folder, async () => {
    const path = await open({ multiple: false, filters: [{ name: "Modnip loadout", extensions: ["modnip-loadout", "json"] }] });
    if (typeof path !== "string") return;
    busy(true, "Reading the loadout…");
    try { show(await invoke<CreatorDraft>("open_loadout_file", { key: game.key, path })); }
    catch (e) { await fail(e); }
  }, "button subtle");
  input.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") (read as HTMLButtonElement).click(); });
  const close = modal("Add a loadout from a link", [
    el("p", {}, `Paste a loadout link, or a YouTube video with ${game.name} mod links in its description. You can check the mods before installing.`),
    input, status,
  ], [file, button("Cancel", null, () => close()), read]);
  input.focus();
}

function watchDownloadsSetting(): HTMLElement {
  const pick = el("select", { class: "select", "aria-label": "Watch Downloads" },
    ...([["ask", "Ask each time"], ["always", "Always watch"], ["never", "Never watch"]] as const).map(([v, label]) =>
      el("option", { value: v, selected: (localStorage.getItem("watchDownloads") ?? "ask") === v }, label)));
  pick.addEventListener("change", () => localStorage.setItem("watchDownloads", (pick as HTMLSelectElement).value));
  return el("div", { class: "nxm-row" },
    el("label", { class: "nxm-label watch-label" }, el("span", {}, "Watch my Downloads folder"), pick),
    el("p", { class: "muted small nxm-note" }, "Adds mods you download by hand. Watches for 30 minutes at a time."));
}

/** Share one of your loadouts: a link anyone with Modnip can open, or a file. */
async function shareLoadoutDialog(game: Game, name: string) {
  // An icon you chose stays yours: the link carries the game's usual one.
  const icons = game.art.icon ? await invoke<Record<string, string>>("get_icons", { usual: true }).catch(() => ({} as Record<string, string>)) : gameIcons;
  const info = await call<{ link: string; short: boolean; included: number; leftOut: string[] }>("share_loadout", { key: game.key, name, icon: icons[game.key] ?? null });
  if (!info) return;
  const field = el("input", { class: "text-input share-link", type: "text", readonly: true, value: info.link, "aria-label": "Share link" }) as HTMLInputElement;
  field.addEventListener("focus", () => field.select());
  const post = button("Post to Discord", null, async () => {
    if (!(await invoke<string | null>("get_discord_webhook").catch(() => null))) { close(); openSettings("channel"); return; }
    post.disabled = true;
    const ok = await call("post_loadout_to_discord", { key: game.key, name, link: info.link }) !== undefined;
    post.disabled = ok;
    if (ok) { post.textContent = "Posted"; toast("Posted to your Discord channel"); }
  }, "button small") as HTMLButtonElement;
  post.title = "Posts the loadout as a card in the channel set in Settings → Discord channel";
  const close = modal(`Share “${name}”`, [
    el("p", {}, `Friends can open this link to see the ${plural(info.included, "mod")} and install them with Modnip. No mod files are sent.`),
    el("p", { class: "muted small" }, info.short
      ? "The name and mod list are stored on modnip.app."
      : "Couldn't reach modnip.app, so this link is longer. It works the same."),
    field,
    el("div", { class: "row-buttons" },
      button("Copy for Discord", ICONS.share, async () => {
        // The link on its own line, so Discord shows its preview card.
        await navigator.clipboard.writeText(`My ${game.name} loadout “${name}” (${plural(info.included, "mod")}), shared from Modnip:\n${info.link}`);
        const opened = await invoke<boolean>("open_discord").catch(() => false);
        toast(opened ? "Copied. Paste it into a chat in Discord." : "Copied. Paste it into a Discord chat.");
      }, "button small"),
      post,
      button("Save as file…", ICONS.download, async () => {
        const path = await save({ defaultPath: `${name.replace(/[\\/:*?"<>|]/g, "")}.modnip-loadout`, filters: [{ name: "Modnip loadout", extensions: ["modnip-loadout"] }] });
        if (!path) return;
        if (await call("save_loadout_file", { key: game.key, name, path }) !== undefined) toast("Loadout file saved");
      }, "button small subtle"),
    ),
    info.leftOut.length ? el("p", { class: "note small" }, `Left out, because they aren't from a mod site: ${info.leftOut.join(", ")}.`) : null,
  ], [
    button("Done", null, () => close()),
    button("Copy link", null, async () => { await navigator.clipboard.writeText(info.link); toast("Link copied"); }, "button primary"),
  ]);
}

/** A modnip:// link (or shared loadout link) opened from outside: switch to its game and show it. */
async function openSharedLink(link: string) {
  if (/^modnip:\/\/signin\b/i.test(link.trim())) { finishSignin(link.trim()); return; }
  if (/^modnip:\/\/session\b/i.test(link.trim())) { openSession(link.trim()); return; }
  if (/^modnip:\/\/(mod|download|collection|video)\b/i.test(link.trim())) { openSiteLink(link.trim()); return; }
  const key = await invoke<string | null>("shared_game", { input: link }).catch(() => null);
  if (!key) { toast("Couldn't read that link. Try copying it again.", "warn"); return; }
  const game = games.find((g) => g.key === key);
  if (!game) { toast("This version of Modnip doesn't know that loadout's game.", "warn"); return; }
  await selectGame(key);
  tab = "installed"; renderMain();
  try { openDraft(game, await invoke<CreatorDraft>("read_creator_link", { key, input: link })); }
  catch (e) { toast(await logError("creators", e), "warn"); }
}

/**
 * A link from the browser extension: modnip://mod?url=<mod page> opens the mod in Modnip;
 * modnip://download?url=<mod page>&file=<file name>&name=<mod> adds a download that just finished.
 */
/** Pick which game a link is for: one found on this PC, the one open now, or ask. */
async function pickGameFor(keys: string[], what: string): Promise<Game | undefined> {
  let options = games.filter((g) => keys.includes(g.key));
  if (options.some((g) => g.found)) options = options.filter((g) => g.found);
  const game = options.find((g) => g.key === currentKey) ?? (options.length === 1 ? options[0] : undefined);
  if (game || !options.length) return game;
  const pick = await choiceDialog("Which game is it for?", `That ${what} fits more than one game.`, options.map((g) => [g.key, g.name]));
  return options.find((g) => g.key === pick);
}

/** A Nexus collection or Modrinth modpack page, from the browser extension. */
async function openCollectionLink(url: string, name: string) {
  const page = await invoke<{ keys: string[]; source: string; id: string; canInstall: boolean } | null>("collection_for_page", { url }).catch(() => null);
  if (!page) { toast("Modnip doesn't support that game.", "warn"); return; }
  const game = await pickGameFor(page.keys, "collection");
  if (!game) return;
  await selectGame(game.key);
  if (page.source === "modrinth") {
    toast("Reading the modpack's mod list…");
    try { openDraft(game, await invoke<CreatorDraft>("modrinth_modpack", { slug: page.id }), "Modrinth modpack"); }
    catch (e) { toast(await logError("modpack", e), "warn"); }
    return;
  }
  openCollection(game, { source: page.source, id: page.id, name: name || page.id, author: "", summary: "", image: null, modCount: 0, downloads: 0, pageUrl: url }, page.canInstall);
}

/** A video with mod links, from the browser extension: read it as a creator loadout. */
async function openVideoLink(url: string, modPage: string) {
  const page = await invoke<{ keys: string[] } | null>("games_for_mod_page", { url: modPage }).catch(() => null);
  if (!page?.keys.length) { toast("Modnip doesn't support the games in that video.", "warn"); return; }
  const game = await pickGameFor(page.keys, "video's mod list");
  if (!game) return;
  await selectGame(game.key);
  tab = "installed"; renderMain();
  toast("Reading the video's mod links…");
  try { openDraft(game, await invoke<CreatorDraft>("read_creator_link", { key: game.key, input: url })); }
  catch (e) { toast(await logError("creators", e), "warn"); }
}

/** Add a mod from its page to a loadout, installing it first if needed. */
async function addPageToLoadout(game: Game, url: string, loadout: string) {
  const found = await invoke<{ result: Result | null; problem: string | null }>("look_up_mod_page", { key: game.key, url })
    .catch(async (e) => ({ result: null, problem: await logError("browser link", e) }));
  const r = found.result;
  if (!r) { toast(found.problem ?? "Modnip couldn't find that mod.", "warn"); return; }
  let have = installedAs(r.source, r.id, r.name);
  if (!have) {
    if (!r.canInstall) { toast(`${r.name}: ${r.installNote ?? "Modnip can't download it."} Download it on the site first, then add it to “${loadout}”.`, "warn"); return; }
    if (!await confirmDialog(`Install ${r.name}?`, `For ${game.name}, in your “${loadout}” loadout.`, "Install and add")) return;
    await installResult(game, r);
    have = installedAs(r.source, r.id, r.name);
    if (!have) return;
  }
  const res = await call<Changed>("add_mod_to_loadout", { key: game.key, loadout, name: have.name });
  if (res) { detail = res.detail; renderMain(); toast(`${have.name} added to “${loadout}”`); }
}

async function openSiteLink(link: string) {
  let u: URL;
  try { u = new URL(link); } catch { toast("Couldn't read that link.", "warn"); return; }
  const kind = (u.hostname || u.pathname.replace(/^\/+/, "").split(/[/?]/)[0]).toLowerCase();
  if (kind === "collection") { openCollectionLink(u.searchParams.get("url") ?? "", (u.searchParams.get("name") ?? "").slice(0, 120)); return; }
  if (kind === "video") { openVideoLink(u.searchParams.get("url") ?? "", u.searchParams.get("mod") ?? ""); return; }
  const page = await invoke<{ keys: string[]; site: string; id: string } | null>("games_for_mod_page", { url: u.searchParams.get("url") ?? "" }).catch(() => null);
  const forKey = u.searchParams.get("game");
  // A download from a site you added in the extension: it names the game itself.
  if (kind === "download" && (!page || !page.keys.length) && forKey) {
    // From a site you added in the extension: it names the game, or several (Flight Simulator 2020 and 2024).
    let targets = forKey.split(",").map((k) => games.find((g) => g.key === k.trim())).filter((g): g is Game => !!g);
    if (!targets.length) { toast("Modnip doesn't know that download's game.", "warn"); return; }
    const name = (u.searchParams.get("name") || u.searchParams.get("file") || "the mod").slice(0, 120);
    if (targets.length > 1) {
      const c = await choiceDialog("Which game is it for?", `Add ${name} to one game, or to all of them.`,
        [...targets.map((g) => [g.key, g.name] as [string, string]), ["all", targets.length === 2 ? "Both" : "All of them"]]);
      if (c === null) return;
      if (c !== "all") targets = targets.filter((g) => g.key === c);
    }
    const file = u.searchParams.get("file") ?? "";
    const ok = [];
    for (const g of targets) if (await call("watch_download", { key: g.key, source: "", id: "", name, file, loadout: null }) !== undefined) ok.push(g.name);
    if (ok.length) toast(`Adding ${name} to ${ok.join(" and ")} from Downloads`);
    return;
  }
  if (!page || !page.keys.length) { toast("Modnip doesn't support that game.", "warn"); return; }
  const game = forKey && page.keys.includes(forKey) ? games.find((g) => g.key === forKey) : await pickGameFor(page.keys, "mod page");
  if (!game) return;
  const loadout = u.searchParams.get("loadout");
  if (kind === "mod" && loadout) {
    await selectGame(game.key);
    addPageToLoadout(game, u.searchParams.get("url") ?? "", loadout.slice(0, 120));
    return;
  }
  if (kind === "download") {
    const name = (u.searchParams.get("name") || u.searchParams.get("file") || "the mod").slice(0, 120);
    const file = u.searchParams.get("file") ?? "";
    if (await call("watch_download", { key: game.key, source: page.site, id: page.id, name, file }) !== undefined)
      toast(`Adding ${name} to ${game.name} from Downloads`);
    return;
  }
  await selectGame(game.key);
  const found = await invoke<{ result: Result | null; problem: string | null }>("look_up_mod_page", { key: game.key, url: u.searchParams.get("url") })
    .catch(async (e) => ({ result: null, problem: await logError("browser link", e) }));
  if (found.result?.canInstall) resultDetails(game, found.result);
  else toast(found.result?.installNote ? `${found.result.name}: ${found.result.installNote} Download it on the site, and Modnip adds it when the download finishes.` : (found.problem ?? "Modnip couldn't find that mod."), "warn");
}

// Mod sessions: friends playing with the same mods and versions.

type SessionStep = {
  index: number; name: string; action: "ready" | "on" | "install" | "change" | "host"; source: string; id: string; version: string;
  from: string | null; installed: string | null; auto: boolean; viaHost: boolean; note: string | null; page: string; fileName: string;
};
type SessionPlan = { steps: SessionStep[]; extras: string[]; switchTo: string | null; switchProblem: string | null; have: number; ready: boolean };
type SessionMember = { name: string; avatar: string; host: boolean; you: boolean; have: number | null; ready: boolean; p: string };
/** Hosting: which files friends can get from you, and who has trouble getting them. */
type SessionSharing = {
  direct: boolean; online: boolean; nexus: string[]; nexusWaiting: string[];
  trouble: { name: string; why: "slow" | "failed" }[]; space: boolean;
  shared: number; toCopy: number; copied: number; doing: string; problem: string | null;
};
type Session = {
  id: string; url: string; key: string; hosting: boolean; joined: boolean; host: { name: string; avatar: string }; expires: number;
  count: number; members: SessionMember[]; mods: number; plan: SessionPlan | null; synced: boolean; loadout: string;
  added: string[]; ended: boolean; removed: boolean; problem: string | null; byHand: string[];
  sharing: SessionSharing | null; shares: boolean; asked: "" | "slow" | "failed"; copyReady: boolean;
};
/** How far a sync is. `got` and `size` are bytes of the mod it's getting now; a size of 0 isn't known. */
type SessionProgress = { done: number; total: number; name: string; from: string; got: number; size: number };
/** The session you're in, on any game. */
let session: Session | null = null;
/** What a sync is doing, while it runs. */
let sessionBusy = "";
let sessionProgress: SessionProgress | null = null;
/** Which mod is being got, and since when, for its speed. */
let sessionPace = { key: "", since: 0 };
let sessionTimer = 0;

function setSession(next: Session | null) {
  const before = session;
  if (JSON.stringify(before) === JSON.stringify(next)) return;
  session = next;
  if (before && next && before.id === next.id && !next.hosting) {
    if (next.removed && !before.removed) toast(`${next.host.name || "The host"} removed you from the session.`, "warn");
    else if (next.ended && !before.ended) toast(`${next.host.name} ended the session, or its 24 hours are up.`, "warn");
    else if (before.plan?.ready && next.plan && !next.plan.ready && !sessionBusy) toast("Your mods no longer match the session. Sync again.", "warn");
  }
  if (before?.id !== next?.id) renderSidebar();
  drawSession();
}

/** Redraw just the session's panel, so nothing else on the page (or a window over it) is disturbed. */
function drawSession() {
  const game = games.find((g) => g.key === currentKey);
  const old = document.getElementById("session-panel");
  if (old && game && session?.key === game.key) { old.replaceWith(sessionPanel(game, session)); return; }
  const wanted = !!game && session?.key === game.key && tab === "installed";
  if (!!old !== wanted) renderMain();
}

/** Look at the session again: who's ready, and whether the mods still match. */
async function checkSession() {
  clearTimeout(sessionTimer);
  if (!sessionBusy) {
    const next = await invoke<Session | null>("check_session").catch(async (e) => { await logError("session", e); return session; });
    // A sync or leaving may have started meanwhile, and knows better.
    if (!sessionBusy) setSession(next);
  }
  clearTimeout(sessionTimer);
  if (session && !session.ended) sessionTimer = window.setTimeout(checkSession, document.hidden ? 60_000 : 15_000);
}

/** Soon after something changed here, rather than at the next look. */
function checkSessionSoon() {
  if (!session || session.ended) return;
  clearTimeout(sessionTimer);
  sessionTimer = window.setTimeout(checkSession, 1500);
}
document.addEventListener("visibilitychange", () => { if (!document.hidden) checkSessionSoon(); });
listen<SessionProgress>("session-progress", (e) => {
  if (!sessionBusy) return;
  const p = sessionProgress = e.payload;
  const key = `${p.done} ${p.from}`;
  if (sessionPace.key !== key) sessionPace = { key, since: Date.now() };
  const old = document.getElementById("session-progress");
  if (old) fillProgress(old); else drawSession();
}).catch(() => {});

/** The bar of a running sync: every mod counts the same, and the one being got counts for the part that's in. */
function progressBar(): HTMLElement {
  const bar = el("div", { id: "session-progress", class: "session-progress" },
    el("div", { class: "session-progress-text" }, el("span", {}), el("span", { class: "muted small" })),
    el("div", { class: "session-bar", role: "progressbar", "aria-label": "Sync progress", "aria-valuemin": "0", "aria-valuemax": "100" }, el("div", {})));
  fillProgress(bar);
  return bar;
}

function fillProgress(bar: HTMLElement) {
  const p = sessionProgress;
  if (!p) return;
  const [what, amount] = bar.querySelectorAll("span");
  const took = (Date.now() - sessionPace.since) / 1000;
  const mb = (n: number) => (n / 1e6).toFixed(n < 1e7 ? 1 : 0);
  what.textContent = `Getting ${p.name}${p.from ? ` from ${p.from}` : ""} (${p.done + 1} of ${p.total})`;
  amount.textContent = p.got ? `${p.size ? `${mb(p.got)} of ${mb(p.size)} MB` : `${mb(p.got)} MB`}${took > 2 ? ` · ${mb(p.got / took)} MB/s` : ""}` : "";
  const percent = Math.floor(((p.done + (p.size ? Math.min(1, p.got / p.size) : 0)) / Math.max(1, p.total)) * 100);
  const track = bar.querySelector<HTMLElement>(".session-bar")!;
  track.setAttribute("aria-valuenow", String(percent));
  (track.firstElementChild as HTMLElement).style.width = `${percent}%`;
}

/** "3 to install, 1 to change to Ann's version, 2 to turn off" */
function planSummary(p: SessionPlan, host: string): string {
  // One that's missing and comes from the host counts as that, not as an install.
  const count = (a: SessionStep["action"]) => p.steps.filter((s) => (s.viaHost && s.action === "install" ? "host" : s.action) === a).length;
  const parts = [
    p.switchTo && `switch to ${p.switchTo}`,
    count("install") && `${count("install")} to install`,
    count("change") && `${count("change")} to change to ${host}'s version`,
    count("on") && `${count("on")} to turn on`,
    p.extras.length && `${p.extras.length} to turn off`,
    count("host") && `${count("host")} to get from ${host}`,
  ].filter(Boolean) as string[];
  const text = parts.join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** What a sync can do by itself. */
const canSync = (p: SessionPlan) => !p.switchProblem && (p.steps.some((s) => s.auto || s.action === "on") || p.extras.length > 0 || !!p.switchTo);

/** The changes one by one: install, change version, turn on, turn off, and what has to be got by hand. */
function planRows(game: Game, s: Session, p: SessionPlan): HTMLElement {
  const host = s.host.name;
  const row = (name: string, what: string, note?: string | null, action?: HTMLElement | null) => el("li", { class: "session-step" },
    el("div", { class: "session-step-main" }, el("strong", {}, name), note ? el("div", { class: "muted small" }, note) : null),
    el("span", { class: "muted small session-step-what" }, what), action ?? null);
  const label = (x: SessionStep) => x.viaHost ? `Get from ${host}${x.version ? ` · ${x.version}` : ""}` : x.action === "install" ? `Install${x.version ? ` ${x.version}` : ""}`
    : x.action === "change" ? (x.from && x.version ? `${x.from} → ${x.version}` : `Change to ${host}'s version`)
    : x.action === "on" ? "Turn on" : `Get from ${host}`;
  const steps = p.steps.filter((x) => x.action !== "ready").map((x) => row(x.name, label(x), x.note,
    s.joined && x.page && !x.auto && (x.action === "install" || x.action === "change") ? button("Open page", ICONS.arrow, () => getByHand(game, x), "button small") : null));
  return el("ul", { class: "session-steps" },
    p.switchTo ? row("Minecraft", `Switch to ${p.switchTo}`, p.switchProblem) : null,
    ...steps,
    ...p.extras.map((n) => row(n, "Turn off", `Not in ${host}'s session. It comes back on when you leave.`)));
}

/** Said before getting files from the host rather than from a mod site. */
function hostFilesNote(s: Session, p: SessionPlan): HTMLElement | null {
  return !s.synced && p.steps.some((x) => x.viaHost) ? el("p", { class: "note small" }, `Mods come straight from ${s.host.name}'s PC. Only sync if you trust ${s.host.name}. You'll see each other's IP address.`) : null;
}

/** After trouble getting mods from the host's PC: what happens now. */
function askedNote(s: Session): HTMLElement | null {
  if (!s.asked) return null;
  const host = s.host.name;
  return el("p", { class: "note small" }, s.copyReady ? `${host} put a copy on modnip.app for you. Sync to get your mods.`
    : `${s.asked === "slow" ? `Getting mods from ${host}'s PC is slow` : `Modnip couldn't get mods from ${host}'s PC`}. ${host} can put a temporary copy on modnip.app for you, or you can sync again.`);
}

/** The host's word that they may send their Nexus mods. Without it, friends get those from Nexus. */
function nexusCheck(names: string[], checked = false) {
  const input = el("input", { type: "checkbox" }) as HTMLInputElement;
  input.checked = checked;
  return { input, row: el("label", { class: "check-row session-check" }, input, el("span", {},
    el("strong", {}, "I have the authors' permission to share my Nexus mods"), el("span", { class: "muted small" }, names.join(", ")),
    el("span", { class: "muted small" }, "Without it, friends get these from Nexus."))) };
}

/** Whether friends get mods from this PC, and which Nexus mods. */
function sharingDialog(s: Session) {
  const now = s.sharing!;
  const on = now.direct;
  const nexus = now.nexus.length ? nexusCheck(now.nexus, on && !now.nexusWaiting.length) : null;
  const status = el("p", { class: "muted small", role: "status" }, "");
  const save = async (next: boolean) => {
    buttons.forEach((b) => { b.disabled = true; });
    status.textContent = next ? "Getting ready…" : "Stopping…";
    try {
      setSession(await invoke<Session | null>("share_session_files", { on: next, nexusConfirmed: next && !!nexus?.input.checked }));
      close();
      checkSessionSoon();
    } catch (e) { status.textContent = await logError("session", e); buttons.forEach((b) => { b.disabled = false; }); }
  };
  const buttons = [on ? button("Stop sending", null, () => save(false), "button subtle") : null,
    !on || nexus ? button(on ? "Save" : "Send my mods", null, () => save(true), "button primary") : null].filter(Boolean) as HTMLButtonElement[];
  const close = modal("Sending mods", [
    el("p", {}, on ? "Friends get your mods straight from this PC while Modnip is open." : "Friends only get mods from mod sites now."),
    nexus?.row ?? null, status,
  ], buttons);
}

/** What the host sees about sharing files. */
function sharingLines(s: Session): (HTMLElement | null)[] {
  const x = s.sharing;
  if (!x) return [];
  if (!x.direct) return [el("p", { class: "note small" }, `You're not sending mods.${s.byHand.length ? ` Friends can't get these: ${s.byHand.join(", ")}.` : ""}`)];
  const names = (why: string) => x.trouble.filter((t) => t.why === why).map((t) => t.name).join(", ");
  const trouble = [names("failed") && `Couldn't get mods from your PC: ${names("failed")}.`, names("slow") && `Getting mods from your PC slowly: ${names("slow")}.`].filter(Boolean).join(" ");
  const keep = (on: boolean) => async () => {
    const next = await call<Session | null>("keep_session_copies", { on });
    if (next) { setSession(next); checkSessionSoon(); }
  };
  const copies = x.online
    ? el("div", { class: "session-help" }, el("p", { class: "small" }, x.doing ? `Copying ${x.doing} to modnip.app (${x.copied} of ${x.toCopy} done).` : `${plural(x.copied, "mod")} on modnip.app, deleted when the session ends.`), button("Delete copies", null, keep(false), "button small subtle"))
    : trouble && x.toCopy ? el("div", { class: "session-help" }, el("p", { class: "note small" }, `${trouble} ${x.space ? "A temporary copy on modnip.app can help. Up to 2 GB, only for this session, deleted when it ends." : "Ask them to try again."}`),
      x.space ? button("Keep a temporary copy", null, keep(true), "button small") : null)
    : null;
  return [
    x.nexusWaiting.length ? el("div", { class: "session-help" }, el("p", { class: "note small" }, `Friends get these from Nexus: ${x.nexusWaiting.join(", ")}.`), button("Send them", null, () => sharingDialog(s), "button small")) : null,
    copies,
    x.problem ? el("p", { class: "note small" }, x.problem) : null,
  ];
}

/** A mod only its site can give: open the page on the host's version, and add that file when it arrives. */
async function getByHand(game: Game, x: SessionStep) {
  if (await call("watch_download", { key: game.key, source: x.source, id: x.id, name: x.name, file: x.fileName || null, loadout: null }) !== undefined)
    toast(`Watching Downloads for ${x.name}${x.version ? ` ${x.version}` : ""}`);
  call("open_page", { url: x.page });
}

function sessionPanel(game: Game, s: Session): HTMLElement {
  const host = s.host.name || "your friend";
  const face = (m: { name: string; avatar: string }) => m.avatar ? el("img", { class: "lv-avatar small", src: m.avatar, alt: "" }) : null;
  const people = s.members.map((m) => el("li", { class: `session-person${m.ready ? " ready" : ""}` }, face(m), el("span", {}, m.you ? "You" : m.name),
    el("span", { class: "session-person-state" }, m.host ? "Host" : m.ready ? "Ready" : m.have === null ? "Not synced" : `${m.have} of ${s.mods}`),
    s.hosting && !s.ended && m.p ? iconButton(`Remove ${m.name}`, ICONS.close, () => removeFromSession(m), "icon-button session-person-remove") : null));
  const others = s.members.filter((m) => !m.host);
  const meta = [plural(s.mods, "mod"), s.expires ? `until ${new Date(s.expires).toLocaleString(undefined, { weekday: "short", hour: "numeric", minute: "2-digit" })}` : ""].filter(Boolean).join(" · ");
  const body: (HTMLElement | null)[] = [];
  const actions: HTMLElement[] = [];
  const p = s.plan;
  if (s.ended) {
    const why = s.removed ? `${s.host.name || "The host"} removed you from this session.` : "This session has ended.";
    body.push(el("p", {}, !s.hosting && s.synced ? `${why} Leave to get your own mods back.` : why));
  } else if (sessionBusy) {
    body.push(sessionProgress ? progressBar() : el("p", { class: "session-status", role: "status" }, sessionBusy));
  } else if (s.hosting) {
    body.push(el("p", {}, !others.length ? "Send friends the link to match your mods."
      : others.every((m) => m.ready) ? "Everyone's ready." : `${others.filter((m) => m.ready).length} of ${plural(others.length, "friend")} ready.`,
      " If you change your mods, they're asked to sync again."));
    body.push(...sharingLines(s));
    if (s.sharing) actions.push(button("Sending mods", ICONS.folder, () => sharingDialog(s), "button small"));
    if (s.url) actions.push(button("Copy link", ICONS.share, () => copySessionLink(game, s), "button small primary"));
  } else if (p?.ready) {
    body.push(el("p", { class: "session-status ok" }, `You're ready: same mods and versions as ${host}.`));
  } else if (p) {
    body.push(el("p", { class: "session-status" }, `${planSummary(p, host)}.`));
    if (p.switchProblem) body.push(el("p", { class: "note small" }, p.switchProblem));
    body.push(hostFilesNote(s, p), askedNote(s));
    body.push(el("details", { class: "session-details", open: s.synced }, el("summary", {}, "See the changes"), planRows(game, s, p)));
    if (canSync(p)) actions.push(button("Sync", ICONS.sync, () => syncSession(game), "button small primary", !game.found));
  }
  if (s.problem) body.push(el("p", { class: "note small" }, s.problem));
  actions.push(button(s.ended && (s.hosting || !s.synced) ? "Close" : s.hosting ? "End session" : "Leave", null, () => leaveSession(s), s.ended && (s.hosting || !s.synced) ? "button small subtle" : "button small danger", !!sessionBusy));
  return el("section", { id: "session-panel", class: "card session-panel", "aria-label": "Mod session" },
    el("div", { class: "session-head" }, icon(ICONS.friends),
      el("div", { class: "session-title" }, el("strong", {}, s.hosting ? "Your mod session" : `Session with ${host}`), el("span", { class: "muted small" }, meta)),
      el("div", { class: "session-actions" }, ...actions)),
    people.length ? el("ul", { class: "session-people" }, ...people) : null,
    ...body);
}

async function copySessionLink(game: Game, s: Session) {
  await navigator.clipboard.writeText(`Play ${game.name} with my mods (${plural(s.mods, "mod")}). Join in Modnip:\n${s.url}`);
  toast("Copied. Paste it into a Discord chat.");
}

/** Get the host's mods and turn the session's loadout on. */
async function syncSession(game: Game) {
  if (sessionBusy) return;
  sessionBusy = "Comparing your mods…";
  sessionProgress = null;
  drawSession();
  const r = await call<{ changed: Changed; view: Session | null }>("sync_session");
  sessionBusy = "";
  sessionProgress = null;
  if (r) {
    session = r.view;
    if (currentKey === game.key) applyChange(r.changed); else r.changed.warnings.forEach((w) => toast(w, "warn"));
    if (game.key === MINECRAFT && currentKey === MINECRAFT) loadMinecraft(true);
    const p = session?.plan;
    if (p?.ready) toast("You're ready to play");
    else if (p) toast(`Synced. Still to do: ${planSummary(p, session!.host.name)}.`, "warn");
  }
  drawSession();
  checkSessionSoon();
}

/** A download for the session arrived: turn it on, if the session's loadout is in use. */
async function sessionDownload(key: string) {
  if (session?.key !== key || session.hosting || !session.synced || sessionBusy) return;
  await checkSession();
  const game = games.find((g) => g.key === key);
  if (game && session?.plan?.steps.some((s) => s.action === "on")) await syncSession(game);
}

/** The host takes someone out of the session. */
async function removeFromSession(m: SessionMember) {
  if (!(await confirmDialog(`Remove ${m.name}?`, "They can't rejoin this session.", "Remove", true))) return;
  const next = await call<Session | null>("remove_from_session", { person: m.p });
  if (next === undefined) return;
  setSession(next);
  toast(`${m.name} was removed`);
}

async function leaveSession(s: Session) {
  let keep = true;
  if (s.hosting) {
    if (!s.ended && !(await confirmDialog("End this session?", "It ends for everyone, and the link stops working. Your mods stay.", "End session"))) return;
  } else if (s.added.length) {
    const c = await choiceDialog("Leave this session?", `You get your own mods back. The session added ${s.added.join(", ")}. Keep ${s.added.length === 1 ? "it" : "them"}, turned off?`,
      [["cancel", "Cancel"], ["remove", s.added.length === 1 ? "Delete it" : "Delete them"], ["keep", s.added.length === 1 ? "Keep it" : "Keep them"]]);
    if (c !== "keep" && c !== "remove") return;
    keep = c === "keep";
  } else if (!s.ended && !(await confirmDialog("Leave this session?", s.synced ? "You get your own mods back." : "Your mods stay as they are.", "Leave"))) return;
  sessionBusy = s.hosting ? "Ending the session…" : "Putting your mods back…";
  drawSession();
  const r = await call<Changed>("leave_session", { keep });
  sessionBusy = "";
  if (!r) { drawSession(); return; }
  clearTimeout(sessionTimer);
  session = null;
  if (currentKey === s.key) { applyChange(r); if (s.key === MINECRAFT) loadMinecraft(true); } else r.warnings.forEach((w) => toast(w, "warn"));
  renderSidebar();
  toast(s.hosting ? "Session ended" : "You left the session");
}

/** Start a session with your mods, or join a friend's from its link. */
function friendsDialog(game: Game) {
  if (session) { toast("Leave the session you're in first.", "warn"); return; }
  const box = el("div", {});
  const draw = () => {
    if (!discord) {
      box.replaceChildren(
        el("p", {}, "Sign in with Discord so everyone can see who's ready. Modnip only gets your username and picture."),
        el("div", { class: "row-buttons" }, button("Sign in with Discord", null, async () => {
          if (await call("start_discord_signin") !== undefined) toast("Finish signing in in your browser.");
        }, "button primary")));
      return;
    }
    const on = detail?.mods.filter((m) => m.enabled).length ?? 0;
    const nexusMods = detail?.mods.filter((m) => m.enabled && m.origin?.source === "nexus").map((m) => m.name) ?? [];
    const nexus = nexusMods.length ? nexusCheck(nexusMods) : null;
    const status = el("p", { class: "muted small", role: "status" }, "");
    const start = button("Start a session", ICONS.friends, async () => {
      start.disabled = true;
      status.textContent = "Checking your mods' versions. This can take a minute…";
      try {
        session = await invoke<Session>("start_session", { key: game.key, nexusConfirmed: !!nexus?.input.checked });
        close(); renderSidebar(); renderMain(); copySessionLink(game, session); checkSessionSoon();
      } catch (e) { status.textContent = await logError("session", e); start.disabled = false; }
    }, "button primary", !on || !game.found);
    const link = el("input", { class: "text-input", type: "text", spellcheck: "false", placeholder: "https://modnip.app/s/…", "aria-label": "Session link" }) as HTMLInputElement;
    const join = () => { if (link.value.trim()) { close(); openSession(link.value); } };
    link.addEventListener("keydown", (e) => { if (e.key === "Enter") join(); });
    box.replaceChildren(
      el("h3", { class: "section-title" }, "Start one"),
      el("p", {}, on ? `Friends get your ${plural(on, "mod")} straight from this PC while Modnip is open. You'll see each other's IP address.` : `Turn on the mods you want to play with first.`),
      ...(nexus ? [nexus.row] : []),
      el("div", { class: "row-buttons" }, start), status,
      el("h3", { class: "section-title" }, "Join a friend's"),
      el("p", {}, "Paste their link. You can check what changes first."),
      el("div", { class: "session-join" }, link, button("Look", null, join)),
      el("p", { class: "muted small" }, "modnip.app keeps the mod list and who's in for up to 24 hours."));
  };
  draw();
  const redraw = () => { if (box.isConnected) draw(); };
  document.addEventListener("account-changed", redraw);
  const close = modal(`Play ${game.name} with friends`, [box], [], { onClose: () => document.removeEventListener("account-changed", redraw) });
}

/** A session link: show whose it is and what would change, then join. */
async function openSession(link: string) {
  if (!discord) {
    const c = await choiceDialog("Sign in to join", "Sign in with Discord so friends can see you're ready. Then open the link again.", [["no", "Not now"], ["yes", "Sign in with Discord"]]);
    if (c === "yes" && await call("start_discord_signin") !== undefined) toast("Finish signing in in your browser, then open the session link again.");
    return;
  }
  toast("Looking at the session…");
  const s = await call<Session>("look_at_session", { input: link });
  if (!s) return;
  const game = games.find((g) => g.key === s.key);
  if (!game) return;
  await selectGame(s.key);
  tab = "installed"; renderMain();
  if (s.joined || s.hosting) { setSession(s); return; }
  const p = s.plan!;
  const status = el("p", { class: "muted small", role: "status" }, "");
  const join = button(canSync(p) ? "Join and sync" : "Join", null, async () => {
    join.disabled = true;
    try {
      session = await invoke<Session>("join_session", { id: s.id });
      close(); renderSidebar(); renderMain();
      if (session.plan && canSync(session.plan)) syncSession(game); else checkSessionSoon();
    } catch (e) { status.textContent = await logError("session", e); join.disabled = false; }
  }, "button primary", !game.found);
  const close = modal(`Play ${game.name} with ${s.host.name}`, [
    el("p", {}, `${plural(s.mods, "mod")}, ${s.count === 1 ? `just ${s.host.name} so far` : `${s.count} people in it`}. `, p.ready ? "You already have the same mods and versions." : `To match: ${planSummary(p, s.host.name).replace(/^./, (c) => c.toLowerCase())}.`),
    p.ready ? null : planRows(game, s, p),
    hostFilesNote(s, p),
    el("p", { class: "muted small" }, `You get your own mods back when you leave. Others see your Discord name, picture and whether you're ready.`),
    game.found ? null : el("p", { class: "note" }, `${game.name} isn't installed on this PC.`),
    status,
  ], [button("Cancel", null, () => close()), join], { wide: true });
}

/** Before opening a mod's page to download it by hand, offer to watch Downloads for it. */
async function openForDownload(game: Game, source: string, id: string, name: string, pageUrl: string) {
  const pref = localStorage.getItem("watchDownloads");
  let watch = pref === "always";
  if (!pref || pref === "ask") {
    const c = await choiceDialog("Add it when it's downloaded?",
      `Modnip can watch your Downloads folder for 30 minutes and add ${name} to ${game.name}. Change this in Settings → General.`,
      [["never", "Never"], ["no", "Not now"], ["always", "Always"], ["yes", "Watch Downloads"]]);
    if (c === null) return;
    if (c === "never" || c === "always") localStorage.setItem("watchDownloads", c);
    watch = c === "yes" || c === "always";
  }
  if (watch && await call("watch_download", { key: game.key, source, id, name, file: null, loadout: null }) !== undefined) toast(`Watching Downloads for ${name}`);
  call("open_page", { url: pageUrl });
}


/** Review a creator's mod list: pick what to install, name it, and save it as a loadout. */
function creatorDialog(game: Game, info: CreatorInfo, load: Promise<CreatorMod[]>) {
  let mods: CreatorMod[] | null = null;
  const chosen = new Set<number>();
  const state = new Map<number, string>();
  const name = el("input", { class: "text-input", type: "text", value: info.title.slice(0, 60), maxlength: "60", "aria-label": "Loadout name" }) as HTMLInputElement;
  const rows = el("ul", { class: "lv-list" }, el("li", { class: "lv-empty muted" }, "Looking up the mods…"));
  const tabs = el("div", {});
  let tabKind = "all";
  const countLine = el("span", {}, "");
  const status = el("p", { class: "muted small" }, "");
  const save = button("Install and save", ICONS.download, () => installAndSave(), "button primary", true);
  const ready = (m: CreatorMod) => !!m.result?.canInstall;
  const have = (m: CreatorMod) => m.result ? installedAs(m.result.source, m.result.id, m.result.name) : undefined;

  const draw = () => {
    if (!mods) return;
    const out: HTMLElement[] = [];
    // Minecraft: All, Mods, Resource Packs, Data Packs, Shaders, for the types this list has.
    const kinds = [...new Set(mods.map((m) => m.result?.kind || "mod"))];
    if (game.key === MINECRAFT && kinds.length > 1) {
      if (tabKind !== "all" && !kinds.includes(tabKind)) tabKind = "all";
      tabs.replaceChildren(el("div", { class: "segmented lv-tabs", role: "radiogroup", "aria-label": "Show" },
        ...[["all", "All"], ...MC_KINDS.filter(([k]) => kinds.includes(k))].map(([k, label]) => el("button", {
          class: k === tabKind ? "active" : "", type: "button", role: "radio", "aria-checked": String(k === tabKind),
          onClick: () => { tabKind = k; draw(); },
        }, label))));
    } else tabs.replaceChildren();
    countLine.textContent = `${plural(mods.length, game.key === MINECRAFT ? "project" : modWord(game))} · ${game.name}`;
    let group = "\u0000";
    mods.forEach((m, i) => {
      if (tabKind !== "all" && (m.result?.kind || "mod") !== tabKind) return;
      if (m.link.group !== group) {
        group = m.link.group;
        if (group) out.push(el("li", { class: "lv-group" }, group));
      }
      const installed = have(m);
      const title = m.result?.name || m.link.label || m.link.id;
      const label = state.get(i) ?? (installed ? "Installed" : ready(m) ? "Ready to install" : m.problem ?? m.result?.installNote ?? "Download from the site");
      const box = el("input", { type: "checkbox", "aria-label": `Install ${title}` }) as HTMLInputElement;
      // Mods already installed go in the loadout too.
      box.checked = (chosen.has(i) && !installed) || !!installed;
      box.disabled = !!installed || !ready(m);
      box.addEventListener("change", () => { box.checked ? chosen.add(i) : chosen.delete(i); update(); });
      const r = m.result;
      const img = r?.image ? el("img", { class: "lv-img", src: r.image, alt: "", loading: "lazy" }) : el("div", { class: "lv-img lv-initial" }, title.slice(0, 1).toUpperCase());
      img.addEventListener("error", () => img.replaceWith(el("div", { class: "lv-img lv-initial" }, title.slice(0, 1).toUpperCase())));
      const stats = [
        r?.downloads ? el("span", { title: "Downloads" }, icon(ICONS.download), fmtShort(r.downloads)) : null,
        r?.likes ? el("span", { title: r.source === "nexus" ? "Endorsements" : "Likes" }, icon(ICONS.heart), fmtShort(r.likes)) : null,
        r?.updated ? el("span", { title: `Updated ${new Date(r.updated).toLocaleDateString()}` }, icon(ICONS.sync), ago(r.updated)) : null,
      ].filter(Boolean) as HTMLElement[];
      const tags = (r?.tags ?? []).filter((x) => !["minecraft", "datapack", "iris", "optifine", "vanilla", "canvas"].includes(x)).slice(0, 5);
      out.push(el("li", { class: `lv-card${installed ? " have" : ""}` },
        box,
        img,
        el("div", { class: "lv-body" },
          el("div", { class: "lv-name" }, el("span", { title }, title), game.key === MINECRAFT ? kindTag(r?.kind) : null, game.key === MINECRAFT ? sideTag(r?.side) : null),
          r?.summary || m.link.note ? el("p", { class: "lv-summary" }, m.link.note ? `${m.link.note}${r?.summary ? " · " : ""}` : "", r?.summary ?? "") : null,
          tags.length ? el("div", { class: "lv-tags" }, ...tags.map((x) => el("span", { class: "lv-tag" }, x.replace(/-/g, " ")))) : null,
        ),
        el("div", { class: "lv-side-col" },
          stats.length ? el("div", { class: "lv-stats" }, ...stats) : null,
          el("span", { class: `mod-state${installed ? " ok" : ready(m) ? "" : " warn"}`, title: label }, label),
          iconButton(`Open ${title} on its site`, ICONS.arrow, () => !installed && !ready(m) && m.result
            ? openForDownload(game, m.result.source, m.result.id, title, m.result.pageUrl)
            : call("open_page", { url: m.result?.pageUrl || m.link.url }), "icon-button subtle"),
        ),
      ));
    });
    rows.replaceChildren(...(out.length ? out : [el("li", { class: "lv-empty muted" }, "Nothing of this type.")]));
    update();
  };
  const update = () => {
    if (!mods || info.own) return;
    const todo = [...chosen].filter((i) => !have(mods![i])).length;
    const kept = mods.filter((m) => have(m)).length;
    save.lastChild!.textContent = todo ? `Install ${plural(todo, "mod")} and save` : "Save loadout";
    (save as HTMLButtonElement).disabled = !name.value.trim() || (todo === 0 && kept === 0);
    const manual = mods.filter((m) => !have(m) && !ready(m) && m.result).length;
    if (!status.dataset.busy) status.textContent = manual
      ? `${plural(manual, "mod")} must be downloaded by hand. Save first, and Modnip helps you with ${manual === 1 ? "it" : "them"}.`
      : "";
  };
  name.addEventListener("input", update);

  async function installAndSave() {
    if (!mods) return;
    (save as HTMLButtonElement).disabled = true;
    status.dataset.busy = "1";
    const todo = [...chosen].filter((i) => !have(mods![i]));
    // A Minecraft loadout made for one version: switch to it first, so the right files come.
    const mc = parseMcTarget(info.minecraft);
    if (mc) {
      const c = await call<Changed>("set_minecraft_target", mc);
      if (!c) { delete status.dataset.busy; update(); return; }
      detail = c.detail;
    }
    let done = 0, failed = 0;
    for (const i of todo) {
      const r = mods[i].result!;
      state.set(i, "Installing…"); draw();
      status.textContent = `Installing ${done + failed + 1} of ${todo.length}…`;
      try {
        const c = await invoke<Changed>("install_mod", { key: game.key, source: r.source, id: r.id, name: r.name, version: r.version });
        detail = c.detail; state.delete(i); done++;
      } catch (e) {
        state.set(i, "Failed"); failed++;
        toast(`${r.name}: ${await logError("install", e)}`, "warn");
        if (String(e).includes("Premium")) break;
      }
      draw();
    }
    const names = mods.map((m) => have(m)?.name).filter((n): n is string => !!n);
    delete status.dataset.busy;
    if (!names.length) { status.textContent = "Nothing was installed, so nothing was saved."; renderMain(); return; }
    const r = await call<Changed>("save_preset_of", { key: game.key, name: name.value.trim(), mods: names, creator: info.fromList ? info.creator || info.title : null, shared: !!info.shared,
      description: info.summary ?? null, by: info.shared ? info.creator || null : null, byProfile: info.shared ? info.byProfile || null : null });
    if (r) {
      detail = r.detail;
      close();
      toast(`Saved the loadout “${name.value.trim()}” with ${plural(names.length, "mod")}${failed ? `; ${failed} failed to install` : ""}.`);
      await offerManualDownloads(name.value.trim());
    }
    renderMain();
  }

  /** Mods Modnip can't download: open their pages, and add each to the loadout once downloaded. */
  async function offerManualDownloads(loadout: string) {
    const manual = (mods ?? []).filter((m) => m.result && !have(m) && !ready(m));
    if (!manual.length) return;
    const list = manual.map((m) => m.result!.name).join(", ");
    const c = await choiceDialog(`Download ${plural(manual.length, "mod")} by hand?`,
      `You need to download ${list} by hand. Modnip can open ${manual.length === 1 ? "its page" : "their pages"}, watch your Downloads folder for 30 minutes, and add ${manual.length === 1 ? "it" : "them"} to “${loadout}”.`,
      [["no", "Not now"], ["yes", "Open and watch"]]);
    if (c !== "yes") return;
    for (const m of manual) {
      const r = m.result!;
      await call("watch_download", { key: game.key, source: r.source, id: r.id, name: r.name, file: null, loadout });
      await call("open_page", { url: r.pageUrl || m.link.url });
    }
    toast(`Watching Downloads for ${plural(manual.length, "mod")}`);
  }

  const headImg = info.thumbnail ? el("img", { class: "lv-head-img", src: info.thumbnail, alt: "" }) : thumb(game, "lv-head-img lv-head-game");
  const head = el("div", { class: "lv-head" },
    headImg,
    el("div", { class: "lv-head-text" },
      el("h3", { class: "lv-title" }, info.title),
      el("p", { class: "muted small" }, countLine),
    ),
  );
  // Who put it together: the creator, you, or Modnip until shared loadouts have accounts.
  const curator = info.own ? { name: myName() || "You", avatar: myPicture() ?? "", url: myPage() }
    : info.creator ? { name: info.creator, avatar: info.avatar ?? "", url: info.creatorUrl }
    : { name: "Modnip", avatar: "/brand/icon.png", url: "" };
  const curatorImg = curator.avatar ? el("img", { class: "lv-avatar", src: curator.avatar, alt: "" }) : el("div", { class: "lv-avatar lv-initial" }, curator.name.slice(0, 1).toUpperCase());
  curatorImg.addEventListener("error", () => curatorImg.replaceWith(el("div", { class: "lv-avatar lv-initial" }, curator.name.slice(0, 1).toUpperCase())));
  const description = info.summary
    || (info.videoUrl ? `The mods linked in ${info.creator ? `${info.creator}'s` : "the"} video.` : "")
    || (info.shared ? "Shared with you. Install the mods to save it as your own loadout." : "")
    || (info.own ? "Your loadout. Turn it on from the Installed tab." : "");
  const side = el("aside", { class: "lv-side" },
    description || info.videoUrl ? el("div", { class: "lv-panel" },
      el("h4", {}, "Description"),
      description ? el("p", {}, description) : null,
      info.videoUrl ? button("Watch the video", ICONS.arrow, () => call("open_page", { url: info.videoUrl }), "button small subtle") : null,
    ) : null,
    el("div", { class: "lv-panel" },
      el("h4", {}, "Curated by"),
      el("div", { class: "lv-curator" }, curatorImg, curator.url
        ? el("a", { href: "#", onClick: (e: Event) => { e.preventDefault(); call("open_page", { url: curator.url }); } }, curator.name)
        : el("span", {}, curator.name)),
    ),
  );
  const actions: HTMLElement[] = [];
  if (info.own) actions.push(button("Share…", ICONS.share, () => { close(); shareLoadoutDialog(game, info.title); }, "button subtle"), button("Close", null, () => close(), "button primary"));
  else actions.push(button("Cancel", null, () => close()), save);
  const noteBox = el("div", { class: "mc-fit" }, mcNote(info.minecraft));
  if (game.key === MINECRAFT) {
    noteBox.append(button("Find a version for all mods", ICONS.search, async () => {
      if (!mods) return;
      const refs = mods.filter((m) => m.result && ["modrinth", "curseforge"].includes(m.result.source)).map((m) => ({ source: m.result!.source, id: m.result!.id, name: m.result!.name }));
      const fit = await pickMinecraftVersion(refs, info.minecraft ?? (detail?.mcTarget ? `${detail.mcTarget.version}-${detail.mcTarget.loader}` : undefined));
      if (!fit) return;
      info.minecraft = fit.target;
      noteBox.firstElementChild?.matches("p") ? noteBox.firstElementChild.replaceWith(mcNote(fit.target)!) : noteBox.prepend(mcNote(fit.target)!);
      const links = mods.map((m) => m.link);
      mods = null;
      rows.replaceChildren(el("li", { class: "lv-empty muted" }, `Looking up the mods for ${fit.version} · ${mcLoaderName(fit.loader)}…`));
      try {
        const list = await invoke<CreatorMod[]>("resolve_mod_links", { key: game.key, links, target: fit.target });
        mods = list; chosen.clear(); state.clear();
        list.forEach((m, i) => { if (ready(m) && !have(m)) chosen.add(i); });
        draw();
      } catch (e) { rows.replaceChildren(el("li", { class: "lv-empty" }, el("span", { class: "note warn small" }, await logError("creators", e)))); }
    }, "button small subtle"));
  }
  if (info.own) { side.append(noteBox); }
  else side.append(
    // A loadout from the shared list keeps its creator's name (the header).
    info.fromList ? el("span", {}) : el("label", { class: "form-field lv-panel" }, el("span", { class: "muted small" }, "Save it as"), name),
    noteBox,
    el("p", { class: "muted small" }, "Saving turns on only these mods. Your others stay installed, but off."),
    status,
  );
  const close = modal(info.heading ?? (info.own ? "Loadout" : info.fromList ? "Creator loadout" : info.shared ? "Shared loadout" : "New loadout"), [
    head,
    el("div", { class: "lv" }, el("div", { class: "lv-main" }, tabs, rows), side),
  ], actions, { wide: true, onClose: () => document.removeEventListener("detail-changed", draw) });
  document.addEventListener("detail-changed", draw);

  load.then((list) => {
    mods = list;
    list.forEach((m, i) => { if (ready(m) && !have(m)) chosen.add(i); });
    draw();
  }).catch(async (e) => {
    rows.replaceChildren(el("li", { class: "lv-empty" }, el("span", { class: "note warn small" }, await logError("creators", e))));
  });
}

/** 1234567 → "1.2M". */
function fmtShort(n: number): string {
  return new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 }).format(n);
}

/** "3 days ago", from an ISO date. */
function ago(iso: string): string {
  const days = Math.round((Date.now() - new Date(iso).getTime()) / 86400000);
  if (!Number.isFinite(days)) return "";
  const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  if (Math.abs(days) < 1) return rtf.format(0, "day");
  if (days < 30) return rtf.format(-days, "day");
  if (days < 365) return rtf.format(-Math.round(days / 30), "month");
  return rtf.format(-Math.round(days / 365), "year");
}


/** The site's id for a mod without its version, so different versions of one mod match. */
function baseId(source: string, id: string) {
  if (source === "thunderstore") return id.split("-").slice(0, 2).join("-");
  return id.split(":")[0];
}

function installedAs(source: string, id: string, name: string): Mod | undefined {
  const want = baseId(source, id);
  return detail?.mods.find((m) => m.origin?.source === source && baseId(source, m.origin.id) === want)
    ?? detail?.mods.find((m) => !m.origin && [squashName(m.name), squashName(withoutVersion(m.name))].includes(squashName(name)));
}

const squashName = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");

/** A mod's name without the version a zip's name often ends with: "Syndicator-296-1-g7a8aa34" is Syndicator. */
function withoutVersion(name: string): string {
  const m = /^(.+?)[-_ ](?=[vV]?\d)/.exec(name);
  return m ? m[1] : name;
}

type CollectionRecipe = { name: string; author: string; domain: string; slug: string; revision: number; mods: CollectionMod[]; skipped: string[] };

/** A collection's mods that are installed, as a loadout. */
async function saveCollectionLoadout(game: Game, name: string, source: string, mods: CollectionMod[]): Promise<number> {
  const names = [...new Set(mods.map((m) => installedAs(source, m.id, m.name)?.name).filter((n): n is string => !!n))];
  if (!names.length) return 0;
  const r = await call<Changed>("save_preset_of", { key: game.key, name, mods: names, creator: null });
  if (r) applyChange(r);
  return r ? names.length : 0;
}

/** A Nexus collection's recipe file (Vortex's collection_….7z, or collection.json). */
async function openCollectionFile(game: Game, path?: string) {
  const picked = path ?? await open({ title: "Open a Nexus collection file", filters: [{ name: "Nexus collection", extensions: ["7z", "json"] }] });
  if (typeof picked !== "string") return;
  try {
    const r = await invoke<CollectionRecipe>("read_collection_file", { key: game.key, path: picked });
    openRecipe(game, r);
  } catch (e) { toast(await logError("collection", e), "warn"); }
}

async function openRecipe(game: Game, r: CollectionRecipe) {
  const canInstall = await invoke<boolean>("nexus_can_install_collections").catch(() => false);
  const domain = r.domain;
  openCollection(game, {
    source: "nexus", id: r.slug, name: r.name || "Nexus collection", author: r.author, summary: "", image: null, modCount: r.mods.length, downloads: 0,
    pageUrl: r.slug && domain ? `https://www.nexusmods.com/games/${domain}/collections/${r.slug}` : "",
  }, canInstall, r.mods, r.skipped);
}

async function openCollection(game: Game, c: Collection, canInstall: boolean, preloaded?: CollectionMod[], skipped: string[] = []) {
  const rows = el("ul", { class: "card mod-list collection-mods" }, el("li", { class: "mod-row" }, el("span", { class: "muted" }, "Loading the mod list…")));
  const status = el("p", { class: "muted small" }, "");
  const installBtn = button("Install missing", ICONS.download, () => installAll(), "button primary", true);
  const saveBtn = button("Save as loadout", null, async () => {
    const n = await saveCollectionLoadout(game, c.name, c.source, mods);
    if (n) toast(`Loadout “${c.name}” saved with ${plural(n, "mod")} and turned on`);
    else toast("None of this collection's mods are installed yet.", "warn");
  }, "button subtle");
  const actions = [saveBtn];
  if (c.pageUrl) actions.unshift(button("Open on site", ICONS.arrow, () => call("open_page", { url: c.pageUrl }), "button subtle"));
  if (canInstall) actions.push(installBtn);
  modal(c.name, [
    el("p", { class: "muted small" }, [c.author && `by ${c.author}`, c.modCount && plural(c.modCount, "mod")].filter(Boolean).join(" · ")),
    skipped.length ? el("p", { class: "note small" }, `Not on Nexus: ${skipped.join(", ")}. Get ${skipped.length === 1 ? "it" : "them"} from the collection's page.`) : null,
    rows, status,
  ], actions, { wide: true });

  let mods: CollectionMod[] = preloaded ?? [];
  if (!preloaded) {
    try { mods = await invoke<CollectionMod[]>("get_collection_mods", { key: game.key, source: c.source, id: c.id }); }
    catch (e) { const m = await logError("collection", e); rows.replaceChildren(el("li", { class: "mod-row" }, el("span", {}, m))); return; }
  }
  const state = new Map<string, string>();
  const draw = () => {
    let missing = 0;
    rows.replaceChildren(...mods.map((m) => {
      const have = installedAs(c.source, m.id, m.name);
      const sameVersion = have?.origin ? have.origin.version === m.version : !!have;
      const label = state.get(m.id) ?? (have ? (sameVersion ? "Installed" : `You have ${have.origin?.version || "another version"}`) : m.optional ? "Optional" : "Not installed");
      if (!have && !m.optional) missing++;
      return el("li", { class: "mod-row" },
        el("span", { class: "mod-name", title: m.name }, m.name),
        el("span", { class: "mod-version" }, m.version),
        el("span", { class: `mod-state${have && sameVersion ? " ok" : have ? " warn" : ""}` }, label),
        iconButton(`View ${m.name}`, ICONS.arrow, () => call("open_page", { url: m.pageUrl }), "icon-button subtle"),
      );
    }));
    installBtn.textContent = missing ? `Install ${plural(missing, "missing mod")}` : "All installed";
    (installBtn as HTMLButtonElement).disabled = missing === 0;
    if (!canInstall) status.textContent = "Download these from the site, then use Add zip.";
  };
  draw();

  async function installAll() {
    (installBtn as HTMLButtonElement).disabled = true;
    const todo = mods.filter((m) => !m.optional && !installedAs(c.source, m.id, m.name));
    let done = 0, failed = 0;
    for (const m of todo) {
      state.set(m.id, "Installing…"); draw();
      status.textContent = `Installing ${done + failed + 1} of ${todo.length}…`;
      try {
        const r = await invoke<Changed>("install_mod", { key: game.key, source: c.source, id: m.id, name: m.name, version: m.version });
        detail = r.detail; state.delete(m.id); done++;
      } catch (e) {
        state.set(m.id, "Failed"); failed++;
        toast(`${m.name}: ${await logError("install", e)}`, "warn");
        if (String(e).includes("Premium")) break;
      }
      draw();
    }
    status.textContent = failed ? `Installed ${done}; ${failed} failed.` : `Installed ${plural(done, "mod")}.`;
    renderMain();
    const names = mods.map((m) => installedAs(c.source, m.id, m.name)?.name).filter((n): n is string => !!n);
    if (names.length && await confirmDialog("Save as a loadout?", `This saves “${c.name}” and turns on only its ${plural(names.length, "mod")}. Your others stay installed, but off.`, "Save loadout")) {
      const r = await call<Changed>("save_preset_of", { key: game.key, name: c.name, mods: names, creator: null });
      if (r) { applyChange(r); toast(`Loadout “${c.name}” saved and turned on`); }
    }
  }
}

async function runSearch(game: Game, query: string) {
  const mine = ++searchAsked;
  stopClip();
  search.query = query;
  search.loading = true;
  search.error = "";
  renderMain();
  let results: Result[] = [], error = "";
  try {
    results = await invoke<Result[]>("search_mods", { key: game.key, source: search.source, query, kind: game.key === MINECRAFT ? mcKind : null, levels: game.key === BEAT_SABER ? [...songLevels] : null });
  } catch (e) {
    error = await logError("search", e);
  }
  if (mine !== searchAsked || search.key !== game.key) return;
  search.results = results;
  search.error = error;
  search.loading = false;
  search.searched = true;
  if (currentKey === game.key && tab === "browse") renderMain();
}

async function installResult(game: Game, r: Result) {
  const installKey = `${r.source}:${r.id}`;
  // A data pack goes in one world.
  const world = game.key === MINECRAFT && r.kind === "datapack" ? await pickWorld(game, r.name) : null;
  if (game.key === MINECRAFT && r.kind === "datapack" && !world) return;
  busy.add(installKey); renderMain();
  const res = await call<Changed>("install_mod", { key: game.key, source: r.source, id: r.id, name: r.name, version: r.version, world, kind: game.key === MINECRAFT ? r.kind ?? null : null });
  busy.delete(installKey);
  if (res) { detail = res.detail; res.warnings.forEach((w) => toast(w, "warn")); toast(`${r.name} installed and turned on`); res.notes?.forEach((n) => toast(n)); }
  renderMain();
}

/** A mod from Browse or Top mods that Modnip can download: its details, what it needs, and Install. */
async function resultDetails(game: Game, r: Result) {
  const installed = !!installedAs(r.source, r.id, r.name);
  const site = SOURCE_NAMES[r.source] ?? r.source;
  const deps = el("div", {}, el("p", { class: "muted small" }, `Asking ${site} ${game.key === BEAT_SABER ? "about it" : "what it needs"}…`));
  const note = r.installNote ? el("p", { class: "note" }, r.installNote) : null;
  const fact = (label: string, value: string | null) => value ? el("div", { class: "fact" }, el("span", { class: "muted small" }, label), el("span", {}, value)) : null;
  let close = () => {};
  const body = [
    el("div", { class: "details-head" },
      r.image ? withClip(r, el("img", { class: "details-image", src: r.image, alt: "" })) : null,
      el("div", {},
        el("strong", { class: "details-title" }, r.name),
        r.author ? el("p", { class: "muted small" }, `by ${r.author}`) : null,
        installed ? el("span", { class: "installed-badge" }, "Installed") : null,
      )),
    r.summary ? el("p", { class: "details-summary" }, r.summary) : null,
    note,
    el("div", { class: "facts" },
      fact("Newest version", r.version || null),
      fact("Downloads", r.downloads ? fmt.format(r.downloads) : null),
      fact("From", site),
      r.side && MC_SIDES[r.side] ? fact("Needed", MC_SIDES[r.side][1]) : null,
    ),
    deps,
  ];
  const actions = [
    button(`Open on ${site}`, ICONS.arrow, () => call("open_page", { url: r.pageUrl }), "button"),
    button(installed ? "Reinstall" : "Install", ICONS.download, () => { close(); installResult(game, r); }, installed ? "button" : "button primary"),
  ];
  close = modal(r.name, body, actions, { wide: true });
  try {
    const info = await invoke<ModSiteInfo | null>("site_details", { key: game.key, source: r.source, id: r.id, name: r.name });
    const list = info?.dependencies ?? [];
    // The song's own description can already say what it needs.
    if (r.installNote && info?.summary.includes(r.installNote)) note?.remove();
    if (info?.summary && info.summary !== r.summary) body[1]?.replaceWith(el("p", { class: "details-summary" }, info.summary));
    deps.replaceChildren(...(list.length
      ? [el("h3", { class: "section-title" }, "Needs"), el("ul", { class: "dep-list" }, ...list.map((d) => el("li", { class: "dep-row", "data-dep": d.name },
          el("span", { class: `dep-dot${d.installed || (d.loader && game.loader?.version) ? " ok" : ""}` }),
          el("span", { class: "dep-name" }, d.name, d.required ? null : el("span", { class: "muted small" }, " · optional")),
          !d.installed && !d.loader && d.installId
            ? button("Install", ICONS.download, async () => {
              const row = deps.querySelector(`[data-dep="${CSS.escape(d.name)}"]`);
              const status = row?.querySelector(".dep-status, button");
              status?.replaceWith(el("span", { class: "dep-status" }, "Installing…"));
              const res = await call<Changed>("install_mod", { key: game.key, source: d.source, id: d.installId, name: d.name, version: d.version });
              row?.querySelector(".dep-status")?.replaceWith(el("span", { class: `dep-status${res ? " ok" : " warn"}` }, res ? "Installed" : "Didn't install"));
              if (res) { applyChange(res); row?.querySelector(".dep-dot")?.classList.add("ok"); }
            }, "button small")
            : el("span", { class: `dep-status${d.installed || d.loader ? " ok" : ""}` },
              d.installed ? "Installed" : d.loader ? (game.loader?.version ? `${game.loader.name} ${game.loader.version} found` : "Mod loader") : "Not installed"),
        )))]
      : [el("p", { class: "muted small" }, info && game.key !== BEAT_SABER ? "No other mods listed as needed." : "")]));
  } catch (e) {
    deps.replaceChildren(el("p", { class: "muted small" }, `Couldn't ask ${site} what it needs: ${await logError("mod details", e)}`));
  }
}

function resultCard(game: Game, r: Result): HTMLElement {
  const installed = !!installedAs(r.source, r.id, r.name);
  const installKey = `${r.source}:${r.id}`;
  const img = r.image ? el("img", { class: "result-img", src: r.image, alt: "", loading: "lazy" }) : el("div", { class: "result-img" });
  img.addEventListener("error", () => img.replaceWith(el("div", { class: "result-img" })));
  const meta = [r.author && `by ${r.author}`, r.downloads ? `${fmt.format(r.downloads)} downloads` : "", r.version].filter(Boolean).join(" · ");
  const actions = el("div", { class: "result-actions" });
  if (r.canInstall) {
    actions.append(button(busy.has(installKey) ? "Installing…" : installed ? "Reinstall" : "Install", ICONS.download, () => installResult(game, r),
      installed ? "button small" : "button small primary", busy.has(installKey)));
  }
  actions.append(button("View", ICONS.arrow, () => call("open_page", { url: r.pageUrl }), "button small subtle"));
  // The whole card opens the mod: its details when Modnip can download it, otherwise its page on the site.
  const open = () => r.canInstall ? resultDetails(game, r) : openForDownload(game, r.source, r.id, r.name, r.pageUrl);
  return el("li", {
    class: "result clickable", tabindex: "0", role: "button",
    title: r.canInstall ? "Show details" : `Open on ${SOURCE_NAMES[r.source] ?? "the site"}`,
    onClick: (e: Event) => { if (!(e.target as HTMLElement).closest("button, a")) open(); },
    onKeydown: (e: Event) => { const k = (e as KeyboardEvent).key; if ((k === "Enter" || k === " ") && e.target === e.currentTarget) { e.preventDefault(); open(); } },
    onContextmenu: (e: Event) => contextMenu(e as MouseEvent, r.name, [
      r.canInstall && { label: installed ? "Reinstall" : "Install", icon: ICONS.download, disabled: busy.has(installKey), run: () => installResult(game, r) },
      r.canInstall && { label: "Details", icon: ICONS.eye, run: open },
      { label: `Open on ${SOURCE_NAMES[r.source] ?? "the site"}`, icon: ICONS.arrow, run: () => call("open_page", { url: r.pageUrl }) },
      { label: "Copy link", icon: ICONS.share, run: async () => { await navigator.clipboard.writeText(r.pageUrl); toast("Link copied"); } },
    ]),
  },
    withClip(r, img),
    el("div", { class: "result-text" },
      el("div", { class: "result-name" }, r.name, kindTag(r.kind), sideTag(r.side), installed ? el("span", { class: "installed-badge" }, "Installed") : null),
      el("div", { class: "result-meta" }, meta),
      el("p", { class: "result-summary" }, r.summary),
      r.installNote ? el("p", { class: "result-note" }, r.installNote) : null,
    ),
    actions,
  );
}

// Settings windows

/** The games a mod site serves, from the games list itself, so it's always current. */
function gamesFor(source: string): string {
  const names = games.filter((g) => g.sources.includes(source)).map((g) => g.name).sort((a, b) => a.localeCompare(b));
  if (names.length === 0) return "No games yet";
  return names.length === 1 ? names[0] : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

const KEY_INFO: Record<string, { title: string; about: string; getUrl: string }> = {
  nexus: {
    title: "Nexus Mods",
    about: "You can search without a key. Any key, even free, makes Nexus's Mod Manager Download button work with Modnip. A Premium key also installs from Browse mods.",
    getUrl: "https://next.nexusmods.com/settings/api-keys",
  },
  curseforge: {
    title: "CurseForge",
    about: "No key needed. Modnip asks CurseForge through modnip.app. You can add your own to ask CurseForge directly.",
    getUrl: "https://console.curseforge.com/#/api-keys",
  },
  steamgriddb: {
    title: "SteamGridDB",
    about: "Game artwork to pick from in each game's settings. The key is free: sign in at SteamGridDB with Steam and copy it from Preferences → API.",
    getUrl: "https://www.steamgriddb.com/profile/preferences/api",
  },
};

/** Your picture, or the first letter of your name. */
function profilePic(cls: string): HTMLElement {
  const pic = myPicture();
  if (pic) return el("img", { class: discord ? cls : `${cls} pixel`, src: pic, alt: "" });
  return el("div", { class: `${cls} lv-initial` }, (myName() || "?").slice(0, 1).toUpperCase());
}

/** Shown when you're signed in with Discord, unless turned off; otherwise only if it was turned on by hand. */
const cardOn = () => !profile.cardHidden && (!!discord || profile.card);

/** Bottom of the sidebar: you and the settings cog, with the profile card on. Otherwise, Settings as usual. */
function renderProfileChip() {
  const settingsButton = $("settings");
  document.querySelector(".profile-chip")?.remove();
  const has = cardOn() && !!(discord || profile.name || profile.avatar);
  settingsButton.hidden = has;
  if (!has) return;
  settingsButton.after(el("div", { class: "profile-chip" },
    el("button", { class: "profile-me", type: "button", title: "Your profile", "aria-haspopup": "dialog", onClick: () => openProfileCard() },
      profilePic("profile-chip-pic"), el("span", { class: "label" }, myName() || "You")),
    el("button", { class: "profile-cog", type: "button", title: "Settings", "aria-label": "Settings", onClick: () => openSettings() }, icon(ICONS.gear))));
}

type ProfileCard = { games: { key: string; mods: number; loadouts: string[] }[]; shares: number; playing: [string, string | null] | null };

/** The badges for a number of loadouts, links shared and games modded: [id, name, why]. */
function badgesFor(loadouts: number, shares: number, keys: string[]): [string, string, string][] {
  const badges: [string, string, string][] = [];
  if (appVersion.includes("nightly")) badges.push(["nightly", "Nightly tester", "Uses Modnip's nightly builds"]);
  if (shares > 0) badges.push(["sharer", "Sharer", `Shared ${plural(shares, "loadout link")}`]);
  if (loadouts >= 5) badges.push(["collector", "Collector", `${loadouts} loadouts`]);
  if (keys.length >= 3) badges.push(["multi", "Multi-modder", `Mods in ${keys.length} games`]);
  if (keys.includes(MINECRAFT)) badges.push(["blockhead", "Blockhead", "Mods Minecraft"]);
  return badges;
}

/** The chosen parts of your profile card, for your public page. Games you added by hand, what you're
 *  playing and your loadouts' names are never in it. */
async function publicCard(parts: (keyof PublicCard)[]): Promise<PublicCard> {
  const data = await invoke<ProfileCard>("profile_card");
  const list = data.games.filter((g) => !g.key.startsWith("custom-"));
  const loadouts = list.reduce((n, g) => n + g.loadouts.length, 0);
  const all: Required<PublicCard> = {
    badges: badgesFor(loadouts, data.shares, list.map((g) => g.key)).map(([id]) => id),
    games: list.map((g) => [g.key, g.mods]),
    totals: { mods: list.reduce((n, g) => n + g.mods, 0), games: list.length, loadouts, shares: data.shares, ...(list[0] ? { top: list[0].key } : {}) },
  };
  return Object.fromEntries(parts.map((k) => [k, all[k]]));
}

/** Your profile card, like a chat app's: what you mod, worked out on this PC. Opening it sends nothing anywhere. */
async function openProfileCard() {
  document.querySelector(".profile-card")?.remove();
  const data = await call<ProfileCard>("profile_card");
  if (!data) return;
  const named = data.games.map((g) => ({ ...g, game: games.find((x) => x.key === g.key) })).filter((g) => g.game) as (ProfileCard["games"][number] & { game: Game })[];
  const mods = named.reduce((n, g) => n + g.mods, 0);
  const loadouts = named.reduce((n, g) => n + g.loadouts.length, 0);
  const badges = badgesFor(loadouts, data.shares, named.map((g) => g.key));
  const playing = data.playing ? games.find((g) => g.key === data.playing![0]) : undefined;
  const close = () => { card.remove(); document.removeEventListener("pointerdown", outside, true); document.removeEventListener("keydown", esc, true); };
  const outside = (e: Event) => { if (!card.contains(e.target as Node) && !(e.target as HTMLElement).closest(".profile-me")) close(); };
  const esc = (e: KeyboardEvent) => { if (e.key === "Escape") close(); };
  const go = (key: string) => { close(); selectGame(key); };
  const editProfile = () => { close(); openSettings("profile"); };
  const banner = el("button", { class: "profile-banner", type: "button", title: "Change your cover", "aria-label": "Change your cover", onClick: editProfile });
  if (profile.cover) banner.style.backgroundImage = `url("${profile.cover}")`;
  const card = el("div", { class: "profile-card", role: "dialog", "aria-label": "Your profile" },
    banner,
    el("button", { class: "profile-card-pic-button", type: "button", title: "Change your picture", "aria-label": "Change your picture", onClick: editProfile }, profilePic("profile-card-pic")),
    el("div", { class: "profile-card-body" },
      el("div", { class: "profile-card-name" }, myName() || "You"),
      discord ? el("div", { class: "muted small profile-discord" }, `@${discord.username} on Discord`) : null,
      badges.length ? el("div", { class: "profile-badges" }, ...badges.map(([, b, why]) => el("span", { class: "profile-badge", title: why }, b))) : null,
      profile.bio ? el("p", { class: "profile-bio" }, profile.bio) : null,
      playing ? el("div", { class: "profile-panel profile-playing" }, thumb(playing, "profile-game-icon"),
        el("div", {}, el("div", { class: "muted small" }, "Playing"), el("strong", {}, playing.name), data.playing![1] ? el("div", { class: "muted small" }, `with “${data.playing![1]}”`) : null)) : null,
      named.length ? el("div", { class: "profile-panel" },
        el("div", { class: "profile-panel-title" }, "Game collection"),
        el("div", { class: "profile-games" }, ...named.map((g) => el("button", { class: "profile-game", type: "button", title: `${g.game.name}: ${plural(g.mods, "mod")}`, onClick: () => go(g.key) }, thumb(g.game, "profile-game-icon"))))) : null,
      el("div", { class: "profile-panel" },
        el("div", { class: "profile-panel-title" }, "Your modding"),
        el("p", { class: "muted small profile-stats" }, `${plural(mods, "mod")} in ${plural(named.length, "game")} · ${plural(loadouts, "loadout")} · ${plural(data.shares, "link")} shared`),
        named[0] ? el("p", { class: "muted small profile-stats" }, "Most modded: ", el("strong", {}, named[0].game.name)) : null),
      el("div", { class: "profile-panel profile-menu" },
        el("button", { type: "button", onClick: editProfile }, icon(ICONS.pencil), "Edit profile"),
        el("button", { type: "button", onClick: () => { close(); myLoadouts(named); } }, icon(ICONS.folder), "My loadouts"),
        discord ? el("button", { type: "button", onClick: () => { close(); sharedLinksDialog(); } }, icon(ICONS.share), "Your shared links") : null,
        myPage() ? el("button", { type: "button", onClick: () => { close(); call("open_page", { url: myPage() }); } }, icon(ICONS.globe), "Your public profile") : null),
    ),
  );
  // Just above you, at the bottom of the sidebar.
  const chip = document.querySelector(".profile-chip")?.getBoundingClientRect();
  if (chip) card.style.bottom = `${Math.max(12, window.innerHeight - chip.top + 8)}px`;
  document.body.append(card);
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("keydown", esc, true);
}

/** Every game's loadouts in one list; picking one opens its game. */
function myLoadouts(list: { key: string; game: Game; loadouts: string[] }[]) {
  const withLoadouts = list.filter((g) => g.loadouts.length);
  const close = modal("My loadouts", withLoadouts.length
    ? withLoadouts.map((g) => el("div", { class: "my-loadouts-game" },
      el("div", { class: "my-loadouts-head" }, thumb(g.game, "profile-game-icon"), el("strong", {}, g.game.name)),
      el("div", { class: "my-loadouts-list" }, ...g.loadouts.map((n) => el("button", { class: "button small subtle", type: "button", title: `Open ${g.game.name}`, onClick: () => { close(); selectGame(g.key); } }, n)))))
    : [el("p", { class: "muted" }, "No loadouts yet. Save one from a game's Installed tab.")],
  [button("Close", null, () => close(), "button primary")]);
}

type SharedLink = { id: string; url: string; name: string; game: string; mods: number; description: string; hidden: boolean; shared: number; edited: number };

/** The loadouts you've shared while signed in with Discord: copy, open, edit or delete each one. */
async function sharedLinksDialog() {
  const body = el("div", { class: "shared-links" }, el("p", { class: "muted" }, "Asking modnip.app…"));
  modal("Your shared links", [
    el("p", { class: "muted small" }, "Loadouts you shared while signed in. Changes keep the same link and can take a minute to show."),
    body,
  ], [], { wide: true });
  let links: SharedLink[];
  try { [links] = await Promise.all([invoke<SharedLink[]>("shared_links"), creatorStatus ?? loadCreatorStatus()]); }
  catch (e) { body.replaceChildren(el("p", { class: "note warn small" }, await logError("shared links", e))); return; }
  const change = (l: SharedLink, now?: SharedLink) => { links = now ? links.map((x) => (x.id === l.id ? now : x)) : links.filter((x) => x.id !== l.id); draw(); };
  const row = (l: SharedLink) => {
    const game = games.find((g) => g.key === l.game);
    const day = (ms: number) => new Date(ms).toLocaleDateString(undefined, { dateStyle: "medium" });
    const facts = [game?.name ?? l.game, plural(l.mods, "mod"), l.shared ? `Shared ${day(l.shared)}` : "", l.edited ? `Changed ${day(l.edited)}` : "", l.hidden && myPage() ? "Not on your profile" : ""];
    return el("div", { class: "shared-link", "data-id": l.id },
      game ? thumb(game, "profile-game-icon") : el("span", {}),
      el("div", { class: "shared-link-text" },
        el("strong", {}, l.name),
        el("div", { class: "muted small" }, facts.filter(Boolean).join(" · ")),
        l.description ? el("div", { class: "small" }, l.description) : null),
      el("div", { class: "shared-link-actions" },
        button("Copy link", null, async () => { await navigator.clipboard.writeText(l.url); toast("Link copied"); }, "button small"),
        creatorStatus?.creator ? iconButton("Send in for the Creators tab", ICONS.star, () => creatorLoadoutDialog(l), "icon-button subtle") : null,
        iconButton("Open its page", ICONS.globe, () => call("open_page", { url: l.url }), "icon-button subtle"),
        iconButton("Edit", ICONS.pencil, () => editSharedLink(l, (now) => change(l, now)), "icon-button subtle"),
        iconButton("Delete", ICONS.trash, async () => {
          const c = await choiceDialog(`Delete “${l.name}”?`, "Its link stops working. Your own loadout stays, and so do copies friends saved.", [["no", "Cancel"], ["yes", "Delete link"]]);
          if (c !== "yes" || await call("delete_shared_link", { id: l.id }) === undefined) return;
          change(l); toast("Shared link deleted");
        }, "icon-button subtle")));
  };
  const draw = () => body.replaceChildren(...(links.length ? links.map(row) : [el("p", { class: "muted" }, "Nothing here yet. Share a loadout to see it here.")]));
  draw();
}

/** Change a shared loadout: its name, description, mods, and whether it's on your public profile. */
async function editSharedLink(l: SharedLink, done: (now: SharedLink) => void) {
  const mine = (await call<ProfileCard>("profile_card"))?.games.find((g) => g.key === l.game)?.loadouts ?? [];
  const name = el("input", { class: "text-input", type: "text", maxlength: "80", value: l.name, "aria-label": "Name" }) as HTMLInputElement;
  const about = el("textarea", { class: "input report-text", rows: "3", maxlength: "300", "aria-label": "Description" }) as HTMLTextAreaElement;
  about.value = l.description;
  const mods = el("select", { class: "select", "aria-label": "Mods" },
    el("option", { value: "" }, `Keep the ${plural(l.mods, "mod")} it has`),
    ...mine.map((n, i) => el("option", { value: String(i) }, `Use the mods in “${n}”`))) as HTMLSelectElement;
  const onProfile = el("input", { type: "checkbox" }) as HTMLInputElement;
  onProfile.checked = !l.hidden;
  const saveButton = button("Save", null, async () => {
    if (!name.value.trim()) { name.focus(); return; }
    saveButton.disabled = true;
    const now = await call<SharedLink>("change_shared_link", { id: l.id, name: name.value, description: about.value, hidden: !onProfile.checked, modsFrom: mods.value ? [l.game, mine[Number(mods.value)]] : null });
    saveButton.disabled = false;
    if (now) { close(); done(now); toast("Shared loadout changed"); }
  }, "button primary") as HTMLButtonElement;
  const close = modal("Edit shared loadout", [
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Name"), name),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Description"), about),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Mods"), mods),
    el("p", { class: "muted small" }, "Mods added from a zip or folder are left out."),
    el("label", { class: "check-row" }, onProfile, el("span", {}, "Show on my public profile")),
  ], [button("Cancel", null, () => close()), saveButton]);
}

type CreatorChannel = { site: string; name: string; url: string };
type Submission = { id: string; kind: string; title: string; status: "waiting" | "approved" | "rejected" | "withdrawn" | "removed"; reason: string; created: number };
/** Where you stand as a creator, and what you've sent in for approval on modnip.app. Null while unknown, or not open yet. */
type CreatorStatus = { creator: boolean; blocked: boolean; channels: CreatorChannel[]; code: string; items: Submission[] };
let creatorStatus: CreatorStatus | null = null;
type MyMod = { id: string; name: string; game: string; version: string; summary: string; description: string; link: string; page: string };
/** What can be uploaded, and your published mods. Null while unknown, or not open yet. */
let uploads: { types: Record<string, string[]>; max: number; mine: MyMod[] } | null = null;
const loadCreatorStatus = async () => {
  [creatorStatus, uploads] = discord ? await Promise.all([
    invoke<CreatorStatus>("creator_status").catch(() => null),
    invoke<typeof uploads>("upload_status").catch(() => null)]) : [null, null];
  return creatorStatus;
};
const SUBMISSION_STATES: Record<Submission["status"], string> = { waiting: "Waiting for approval", approved: "Approved", rejected: "Not approved", withdrawn: "Withdrawn", removed: "Taken down" };

/** Settings → Profile, while signed in: creator signup, and what you've sent in. Empty until modnip.app has it. */
function creatorSection(): HTMLElement {
  const box = el("div", {});
  const draw = () => {
    const s = creatorStatus;
    if (!s || !discord || s.blocked) { box.replaceChildren(); return; }
    const signup = s.items.find((i) => i.kind === "creator");
    const waiting = signup?.status === "waiting";
    const shown = s.items.filter((i) => i.status !== "withdrawn" && !(i.kind === "mod" && i.status === "approved")).slice(0, 10);
    box.replaceChildren(
      el("h3", { class: "section-title" }, "Creators"),
      el("p", { class: "muted small" }, s.creator ? "You're a verified creator. To send in a loadout, share it, then press the star in Your shared links."
        : waiting ? "Your signup is waiting for approval." : "Make videos? Sign up to put your loadouts in the Creators tab."),
      ...(s.creator || waiting ? [] : [el("div", { class: "row-buttons" }, button("Become a creator…", ICONS.star, () => creatorSignupDialog(refresh), "button small"))]),
      ...(shown.length ? [el("div", { class: "submissions" }, ...shown.map((i) => el("div", { class: "submission" },
        el("div", {}, el("strong", {}, i.kind === "creator" ? "Creator signup" : i.title), el("div", { class: "muted small" }, (i.kind === "mod" ? "Mod · " : i.kind === "loadout" ? "Creator loadout · " : "") + SUBMISSION_STATES[i.status] + (i.reason ? `: ${i.reason}` : ""))),
        i.status === "waiting" ? button("Withdraw", null, async () => { if (await call("withdraw_submission", { id: i.id }) !== undefined) { toast("Withdrawn"); refresh(); } }, "button small subtle") : null)))] : []),
      ...(uploads ? [
        el("h3", { class: "section-title" }, "Your mods"),
        el("p", { class: "muted small" }, "Upload mods you made. Each is scanned and approved before it shows in Modnip."),
        el("div", { class: "row-buttons" }, button("Upload a mod…", ICONS.zip, () => uploadDialog(refresh), "button small")),
        uploads.mine.length ? el("div", { class: "submissions" }, ...uploads.mine.map((m) => el("div", { class: "submission" },
          el("div", {}, el("strong", {}, m.name), el("div", { class: "muted small" }, `${gameNames(m.game)} · ${m.version}`)),
          el("div", { class: "row-buttons" },
            button("Update…", null, () => uploadDialog(refresh, m), "button small subtle"),
            button("Take down", null, async () => {
              if (!(await confirmDialog(`Take down ${m.name}?`, "Nobody new can get it. People who have it keep it.", "Take down"))) return;
              if (await call("take_down_mod", { id: m.id }) !== undefined) { toast(`${m.name} was taken down`); refresh(); }
            }, "button small subtle"))))) : null!] : []).filter(Boolean));
  };
  const refresh = async () => { await loadCreatorStatus(); draw(); };
  const changed = () => { if (box.isConnected) refresh(); else document.removeEventListener("account-changed", changed); };
  document.addEventListener("account-changed", changed);
  draw(); refresh();
  return box;
}

/** Sign up as a creator: show which channel is yours, say what you make, and send it in. */
function creatorSignupDialog(done: () => void) {
  const channelBox = el("div", {});
  const channel = el("input", { class: "text-input", type: "text", maxlength: "200", spellcheck: "false", placeholder: "https://www.youtube.com/@you", "aria-label": "Your channel" }) as HTMLInputElement;
  const about = el("textarea", { class: "input report-text", rows: "2", maxlength: "300", placeholder: "What you make, in a line or two", "aria-label": "About your channel" }) as HTMLTextAreaElement;
  const error = el("p", { class: "key-error", role: "alert" });
  let byCode = false;
  const draw = () => {
    const found = creatorStatus?.channels ?? [];
    channelBox.replaceChildren(...(found.length ? found.map((c) => el("p", { class: "key-status ok" }, `${c.site}: ${c.name}`))
      : byCode ? [
        el("p", { class: "small" }, "Put this code in your channel's description until you're approved:"),
        el("div", { class: "row-buttons" }, el("code", { class: "path" }, creatorStatus?.code ?? ""), button("Copy", null, async () => { await navigator.clipboard.writeText(creatorStatus?.code ?? ""); toast("Code copied"); }, "button small subtle")),
        el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Your YouTube or Twitch channel"), channel)]
      : [
        el("p", { class: "small" }, "Show which YouTube or Twitch channel is yours."),
        el("div", { class: "row-buttons" },
          button("Check with Discord", null, async () => { if (await call("creator_connect") !== undefined) toast("Finish in your browser, then come back here."); }, "button small primary"),
          button("Use a code instead", null, () => { byCode = true; draw(); }, "button small subtle"))]));
    send.hidden = !found.length && !byCode;
  };
  // Back from the browser: see whether Discord confirmed a channel.
  const back = async () => { if (creatorStatus?.channels.length) return; await loadCreatorStatus(); if (creatorStatus?.channels.length) draw(); };
  const send = button("Send for approval", null, async () => {
    error.textContent = ""; send.disabled = true;
    try { await invoke("creator_signup", { about: about.value, channel: channel.value }); close(); toast("Sent for approval"); done(); }
    catch (e) { error.textContent = await logError("creators", e); send.disabled = false; }
  }, "button primary") as HTMLButtonElement;
  draw();
  window.addEventListener("focus", back);
  const close = modal("Become a creator", [
    channelBox,
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "About your channel"), about),
    el("p", { class: "muted small" }, "Your channel, this line and your Discord name are sent. If approved, your channel shows in the Creators tab."),
    error,
  ], [button("Cancel", null, () => close()), send], { onClose: () => window.removeEventListener("focus", back) });
}

const gameNames = (key: string) => games.find((g) => g.key === key)?.name ?? key;

/** A picture as a small JPEG (at most 640 x 360, about 60 KB), drawn again so nothing else in the file is sent. */
async function smallPicture(file: File): Promise<string> {
  const img = await createImageBitmap(file);
  const scale = Math.min(1, 640 / img.width, 360 / img.height);
  const canvas = el("canvas", {}) as HTMLCanvasElement;
  canvas.width = Math.max(1, Math.round(img.width * scale)); canvas.height = Math.max(1, Math.round(img.height * scale));
  const g = canvas.getContext("2d")!;
  g.fillStyle = "#fff"; g.fillRect(0, 0, canvas.width, canvas.height); // JPEG has no see-through
  g.drawImage(img, 0, 0, canvas.width, canvas.height);
  for (let q = 0.85; ; q -= 0.15) { const url = canvas.toDataURL("image/jpeg", q); if (url.length < 85_000 || q < 0.2) return url; }
}

/** Upload a mod, or an update to one of yours. */
function uploadDialog(done: () => void, old?: MyMod) {
  const input = (label: string, value: string, max: number, placeholder = "") => el("input", { class: "text-input", type: "text", maxlength: String(max), value, placeholder, "aria-label": label }) as HTMLInputElement;
  const field = (label: string, control: HTMLElement) => el("label", { class: "form-field" }, el("span", { class: "field-label" }, label), control);
  const keys = Object.keys(uploads?.types ?? {}).filter((k) => games.some((g) => g.key === k)).sort((a, b) => gameNames(a).localeCompare(gameNames(b)));
  const game = el("select", { class: "select", "aria-label": "Game" }, ...keys.map((k) => el("option", { value: k, selected: k === (old?.game ?? currentKey) }, gameNames(k)))) as HTMLSelectElement;
  game.disabled = !!old;
  let path = "", picture = "";
  const name = input("Name", old?.name ?? "", 80), version = input("Version", "", 20, old ? `Now ${old.version}` : "1.0"), summary = input("In one line", old?.summary ?? "", 200);
  const link = input("Its page elsewhere (optional)", old?.link ?? "", 300, "https://");
  const about = el("textarea", { class: "input report-text", rows: "3", maxlength: "4000", "aria-label": "Description (optional)" }) as HTMLTextAreaElement;
  about.value = old?.description ?? "";
  const fileName = el("span", { class: "muted small" }, "");
  const allowed = el("p", { class: "muted small" });
  const showTypes = () => { allowed.textContent = `Up to ${Math.floor((uploads?.max ?? 0) / 1048576)} MB. It can hold: ${(uploads?.types[game.value] ?? []).map((t) => `.${t}`).join(", ")}.`; };
  game.addEventListener("change", showTypes); showTypes();
  const pic = el("input", { type: "file", accept: "image/png,image/jpeg,image/webp", "aria-label": "Picture (optional)" }) as HTMLInputElement;
  const error = el("p", { class: "key-error", role: "alert" });
  pic.addEventListener("change", async () => {
    error.textContent = ""; picture = "";
    if (pic.files?.[0]) try { picture = await smallPicture(pic.files[0]); } catch { pic.value = ""; error.textContent = "That picture can't be read."; }
  });
  const mine = el("input", { type: "checkbox" }) as HTMLInputElement;
  const send = button("Send for approval", null, async () => {
    error.textContent = !path ? "Choose the mod's .zip." : !mine.checked ? "Tick the box to say it's yours to share." : "";
    if (error.textContent) return;
    send.disabled = true; send.textContent = "Uploading…";
    try {
      await invoke("upload_mod", { path, about: { game: game.value, name: name.value, version: version.value, summary: summary.value, description: about.value, link: link.value, picture, mine: true, updates: old?.id ?? "" } });
      close(); toast("Sent for approval"); done();
    } catch (e) { error.textContent = await logError("upload", e); send.disabled = false; send.textContent = "Send for approval"; }
  }, "button primary") as HTMLButtonElement;
  const close = modal(old ? `Update ${old.name}` : "Upload a mod", [
    field("Game", game),
    el("div", { class: "row-buttons" }, button("Choose .zip…", ICONS.zip, async () => {
      const picked = await open({ title: "Choose the mod's .zip", filters: [{ name: "Zip", extensions: ["zip"] }] });
      if (typeof picked === "string") { path = picked; fileName.textContent = picked.split(/[\\/]/).pop() ?? picked; }
    }, "button small"), fileName),
    allowed,
    field("Name", name), field("Version", version), field("In one line", summary), field("Description (optional)", about),
    field("Its page elsewhere (optional)", link), field("Picture (optional)", pic),
    el("label", { class: "upload-mine" }, mine, el("span", {}, "I made this, or its author lets me share it.")),
    el("p", { class: "muted small" }, "If approved, it's public with your Discord name."),
    error,
  ], [button("Cancel", null, () => close()), send], { wide: true });
}

/** Send in a shared loadout for the Creators tab, with the video it's from. */
function creatorLoadoutDialog(l: SharedLink) {
  const video = el("input", { class: "text-input", type: "text", maxlength: "300", spellcheck: "false", placeholder: "https://www.youtube.com/watch?v=…", "aria-label": "Video link" }) as HTMLInputElement;
  const about = el("textarea", { class: "input report-text", rows: "2", maxlength: "300", "aria-label": "About this loadout" }) as HTMLTextAreaElement;
  about.value = l.description;
  const version = el("input", { class: "text-input", type: "text", maxlength: "40", spellcheck: "false", placeholder: "1.21.4-fabric", "aria-label": "Minecraft version and loader" }) as HTMLInputElement;
  const error = el("p", { class: "key-error", role: "alert" });
  const send = button("Send for approval", null, async () => {
    error.textContent = ""; send.disabled = true;
    try { await invoke("creator_loadout", { id: l.id, video: video.value, summary: about.value, minecraft: version.value }); close(); toast("Sent for approval"); loadCreatorStatus(); }
    catch (e) { error.textContent = await logError("creators", e); send.disabled = false; }
  }, "button primary") as HTMLButtonElement;
  const close = modal("Send in for the Creators tab", [
    el("p", { class: "muted small" }, `“${l.name}” with its ${plural(l.mods, "mod")}, as it is now.`),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Your video"), video),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "About this loadout"), about),
    l.game === MINECRAFT ? el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Minecraft version and loader"), version) : null,
    error,
  ], [button("Cancel", null, () => close()), send]);
}

/** Settings → Profile: which parts of your profile card are on your public page. Each is off until turned on. */
function publicCardSwitches(): HTMLElement {
  const PARTS: [keyof PublicCard, string, string][] = [
    ["badges", "Show my badges", "The ones on your profile card."],
    ["games", "Show my game collection", "Your games and how many mods each has."],
    ["totals", "Show my totals", "Mods, loadouts and most modded game."],
  ];
  return el("div", {}, ...PARTS.map(([part, label, note]) => switchRow(label, !!publicProfile?.card?.[part], async (want) => {
    const parts = PARTS.map(([k]) => k).filter((k) => (k === part ? want : !!publicProfile?.card?.[k]));
    let card: PublicCard;
    try { card = await publicCard(parts); } catch (e) { toast(await logError("profile", e), "warn"); return false; }
    const p = await call<PublicProfile>("set_public_profile", { on: true, card });
    if (!p) return false;
    publicProfile = p;
    return true;
  }, note)), el("p", { class: "muted small" }, "What you're playing and unshared loadouts always stay private."));
}

const SOCIALS: [string, string, string][] = [
  ["youtube", "YouTube", "@name"], ["twitch", "Twitch", "name"], ["tiktok", "TikTok", "@name"], ["instagram", "Instagram", "name"], ["x", "X", "@name"],
  ["bluesky", "Bluesky", "name.bsky.social"], ["github", "GitHub", "name"], ["kofi", "Ko-fi", "name"], ["website", "Website", "https://…"],
];

/** Settings → Profile: your socials, shown on your public page. modnip.app checks them and makes the links. */
function socialsForm(): HTMLElement {
  const links = publicProfile?.links ?? {};
  const error = el("p", { class: "key-error", role: "alert" });
  const inputs = SOCIALS.map(([key, , hint]) => el("input", { class: "text-input", type: "text", maxlength: "250", autocomplete: "off", spellcheck: "false", value: links[key] ?? "", placeholder: hint, "data-social": key }) as HTMLInputElement);
  const save = button("Save socials", null, async () => {
    error.textContent = ""; save.disabled = true;
    try {
      publicProfile = await invoke<PublicProfile>("set_public_profile", { on: true, links: Object.fromEntries(inputs.map((i) => [i.dataset.social!, i.value.trim()])) });
      // As modnip.app keeps them: just the name, when a whole address was pasted.
      for (const i of inputs) i.value = publicProfile.links?.[i.dataset.social!] ?? "";
      toast("Socials saved");
    } catch (e) { error.textContent = await logError("profile", e); }
    save.disabled = false;
  }, "button small") as HTMLButtonElement;
  for (const i of inputs) i.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") save.click(); });
  return el("div", { class: "socials-form" },
    el("h3", { class: "section-title" }, "Socials"),
    el("p", { class: "muted small" }, "Shown on your page. Type a name or paste a link."),
    el("div", { class: "socials-grid" }, ...SOCIALS.map(([, label], n) => el("label", { class: "form-field" }, el("span", { class: "field-label" }, label), inputs[n]))),
    error, el("div", { class: "row-buttons" }, save));
}

/** Settings → Profile, while signed in: your shared links, and your public profile page. */
function publicProfileSection(): HTMLElement {
  const box = el("div", {});
  const draw = () => {
    if (!discord) { box.replaceChildren(); return; }
    const on = !!publicProfile?.on;
    box.replaceChildren(
      el("h3", { class: "section-title" }, "On modnip.app"),
      el("div", { class: "row-buttons" }, button("Your shared links…", ICONS.share, () => sharedLinksDialog(), "button small")),
      switchRow("Public profile page", on, async (want) => {
        if (want) {
          const c = await choiceDialog("Turn on your public profile?", `Anyone can open modnip.app/u/${discord!.username.toLowerCase()}. It shows your Discord name, username, picture, About you, and every loadout you shared while signed in. To hide one, use Edit in Your shared links first.`, [["no", "Cancel"], ["yes", "Turn on"]]);
          if (c !== "yes") return false;
        }
        const p = await call<PublicProfile>("set_public_profile", { on: want });
        if (!p) return false;
        publicProfile = p; document.dispatchEvent(new Event("public-profile-changed"));
        toast(p.on ? "Your public profile is on" : "Your public profile is off");
        return true;
      }, "A page anyone can open, with your name, picture and shared loadouts."),
      ...(on ? [el("div", { class: "row-buttons" },
        button("Open your page", ICONS.globe, () => call("open_page", { url: publicProfile!.url }), "button small"),
        button("Copy its link", null, async () => { await navigator.clipboard.writeText(publicProfile!.url); toast("Link copied"); }, "button small subtle")),
        // Not there until modnip.app has them.
        ...(publicProfile!.card && publicProfile!.links ? [publicCardSwitches(), socialsForm()] : [])] : []));
  };
  draw();
  const redraw = () => {
    if (box.isConnected) { draw(); return; }
    for (const e of ["account-changed", "public-profile-changed"]) document.removeEventListener(e, redraw);
  };
  for (const e of ["account-changed", "public-profile-changed"]) document.addEventListener(e, redraw);
  return box;
}

/** Settings → Discord channel: the webhook that Share → Post to Discord posts through. */
function discordChannelPane(): HTMLElement {
  const box = el("div", {});
  const draw = async () => {
    const hint = await invoke<string | null>("get_discord_webhook").catch(() => null);
    const input = el("input", { class: "text-input", type: "password", autocomplete: "off", spellcheck: "false", placeholder: "https://discord.com/api/webhooks/…", "aria-label": "Webhook address" }) as HTMLInputElement;
    const error = el("p", { class: "key-error", role: "alert" });
    const add = button("Save", null, async () => {
      error.textContent = ""; add.disabled = true;
      try {
        const name = await invoke<string>("set_discord_webhook", { url: input.value });
        toast(name ? `Webhook “${name}” saved` : "Webhook saved"); draw();
      } catch (e) { error.textContent = await logError("discord", e); add.disabled = false; }
    }, "button primary") as HTMLButtonElement;
    input.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") add.click(); });
    box.replaceChildren(hint
      ? el("div", { class: "key-row" }, el("span", { class: "key-status ok" }, `Webhook saved: ${hint}`),
        button("Remove", null, async () => { if (await call("delete_discord_webhook") !== undefined) { toast("Webhook removed"); draw(); } }, "button small subtle"))
      : el("div", {}, el("div", { class: "key-row" }, input, add), error));
  };
  draw();
  return el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "Post loadouts to a channel"),
    el("p", { class: "muted small" }, "Adds Share → Post to Discord. Modnip only posts when you press it."),
    box,
    el("p", { class: "muted small" }, "In Discord, open the channel's settings → Integrations → Webhooks. Make one, copy its URL and paste it here. You need the Manage Webhooks permission."),
    el("p", { class: "muted small" }, "Anyone with this URL can post in the channel, so keep it private. Modnip stores it on this PC with your API keys and won't show it again."));
}

/** The browser handed back to Modnip after Discord: finish signing in. */
async function finishSignin(link: string) {
  let u: URL;
  try { u = new URL(link); } catch { toast("Couldn't read that sign-in link.", "warn"); return; }
  try {
    discord = await invoke<Account>("finish_discord_signin", { code: u.searchParams.get("code") ?? "", value: u.searchParams.get("app") ?? "" });
    renderProfileChip();
    document.dispatchEvent(new Event("account-changed"));
    toast(`Signed in with Discord as ${discord.name}`);
  } catch (e) { toast(await logError("account", e), "warn"); }
}

/** Settings → Profile → Account: Sign in with Discord, or who you're signed in as. */
function accountSection(): HTMLElement {
  const box = el("div", {});
  const draw = () => {
    if (!discord) {
      box.replaceChildren(
        el("p", { class: "muted small" }, "Shows your Discord name and picture on loadouts you share. Modnip never gets your email, servers or messages."),
        el("div", { class: "row-buttons" }, button("Sign in with Discord", null, async () => {
          if (await call("start_discord_signin") !== undefined) toast("Finish signing in in your browser.");
        }, "button small primary")));
      return;
    }
    const pic = el("img", { class: "lv-avatar profile-avatar", src: discord.avatar, alt: "" });
    box.replaceChildren(
      el("div", { class: "lv-curator" }, pic, el("div", {}, el("strong", {}, discord.name), el("div", { class: "muted small" }, `Signed in with Discord as @${discord.username}`))),
      el("p", { class: "muted small" }, "Your Discord name and picture show on your profile card and loadouts you share."),
      el("div", { class: "row-buttons" },
        button("Sign out", null, async () => {
          if (await call("sign_out_discord") === undefined) return;
          discord = null; renderProfileChip(); document.dispatchEvent(new Event("account-changed")); toast("Signed out");
        }, "button small"),
        button("Delete account…", null, async () => {
          if (!(await confirmDialog("Delete your modnip.app account?", "This deletes your account, public profile and sessions on modnip.app, and takes your name off shared loadouts. Their links still work: to stop that, delete them in Your shared links first. Your mods and settings stay.", "Delete account"))) return;
          if (await call("delete_discord_account") === undefined) return;
          discord = null; renderProfileChip(); document.dispatchEvent(new Event("account-changed")); toast("Account deleted");
        }, "button small danger")));
  };
  draw();
  const redraw = () => { if (!box.isConnected) document.removeEventListener("account-changed", redraw); else draw(); };
  document.addEventListener("account-changed", redraw);
  return box;
}

/** Settings → Profile: a display name and picture, shown as Curated by on your loadouts. */
type AvatarList = { characters: { id: string; name: string }[]; avatars: { id: string; character: string; label: string }[] };

function profilePane(): HTMLElement {
  // Name and picture: yours, or Discord's while you're signed in (then they're not shown here).
  const identity = el("div", {});
  const preview = el("div", { class: "avatar-anchor" });
  const pop = el("div", { class: "avatar-pop", role: "dialog", "aria-label": "Choose a picture", hidden: "" });
  const closePop = () => { pop.hidden = true; document.removeEventListener("pointerdown", outside, true); document.removeEventListener("keydown", onKey, true); };
  const outside = (e: Event) => { if (!preview.contains(e.target as Node)) closePop(); };
  const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); closePop(); } };
  const openPop = () => {
    if (!pop.hidden) { closePop(); return; }
    pop.hidden = false;
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("keydown", onKey, true);
  };
  const picked = async (label: string) => {
    profile = (await call<Profile>("get_profile")) ?? profile;
    closePop(); drawPreview(); renderProfileChip(); toast(label);
  };
  const pickFile = async () => {
    const path = await open({ multiple: false, title: "Choose a picture", filters: [{ name: "Pictures (.png, .jpg, .gif, .webp)", extensions: ["png", "jpg", "jpeg", "gif", "webp"] }] });
    if (typeof path !== "string") return;
    if (await call("set_avatar", { path }) === undefined) return;
    await picked("Picture set");
  };
  const removeButton = button("Remove picture", null, async () => {
    if (await call("set_avatar", { path: null }) === undefined) return;
    profile.avatar = null; closePop(); drawPreview(); renderProfileChip(); toast("Picture removed");
  }, "button small subtle");
  const builtIns = avatarSets(async (data, label) => {
    if (await call("set_avatar_png", { data }) === undefined) return;
    await picked(`Picture set: ${label}`);
  });
  pop.append(
    el("div", { class: "row-buttons" }, button("Choose your own…", ICONS.folder, pickFile, "button small"), removeButton),
    el("p", { class: "muted small" }, "Or pick a Modnip avatar. These are shared with your name. Your own picture stays on this PC."),
    builtIns);
  const drawPreview = () => {
    const pic = profile.avatar ? el("img", { class: "lv-avatar profile-avatar pixel", src: profile.avatar, alt: "" })
      : el("div", { class: "lv-avatar profile-avatar lv-initial" }, (profile.name || "You").slice(0, 1).toUpperCase());
    removeButton.hidden = !profile.avatar;
    preview.replaceChildren(
      el("button", { class: "avatar-button", type: "button", title: "Change picture", "aria-label": "Change picture", "aria-haspopup": "dialog", onClick: openPop }, pic, el("span", { class: "avatar-edit" }, icon(ICONS.pencil))),
      pop);
  };
  drawPreview();
  const nameInput = el("input", { class: "text-input", type: "text", maxlength: "40", value: profile.name, placeholder: "Your name", "aria-label": "Display name" }) as HTMLInputElement;
  nameInput.addEventListener("change", async () => {
    const v = nameInput.value.trim();
    if (v === profile.name) return;
    if (await call("set_display_name", { name: v }) !== undefined) { profile.name = v; drawPreview(); renderProfileChip(); toast(v ? `Display name set to ${v}` : "Display name removed"); }
  });
  nameInput.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") nameInput.blur(); });
  const drawIdentity = () => {
    closePop();
    if (discord) { identity.replaceChildren(); return; }
    identity.replaceChildren(
      el("h3", { class: "section-title" }, "Display name and picture"),
      el("p", { class: "muted small" }, "Shown on your loadouts, including ones you share. Click the picture to change it."),
      el("div", { class: "profile-identity" }, preview,
        el("label", { class: "form-field" }, el("span", { class: "field-label" }, "Display name"), nameInput)));
  };
  const cardSwitch = el("div", {});
  const drawCardSwitch = () => cardSwitch.replaceChildren(switchRow("Show my profile card in the sidebar", cardOn(), async (on) => {
    if (await call("set_profile_card", { on }) === undefined) return false;
    profile.card = on; profile.cardHidden = !on; renderProfileChip(); return true;
  }, discord ? "Your name and picture, at the bottom of the sidebar." : "Your name and picture, at the bottom of the sidebar. Set one above first."));
  drawIdentity();
  drawCardSwitch();
  const redraw = () => { if (!identity.isConnected) document.removeEventListener("account-changed", redraw); else { drawIdentity(); drawCardSwitch(); } };
  document.addEventListener("account-changed", redraw);

  // The profile card's cover: yours, or Modnip's grass field. Yours to change, signed in or not.
  const coverPreview = el("button", { class: "cover-preview profile-banner", type: "button", title: "Choose a cover", "aria-label": "Choose a cover" });
  const drawCover = () => { coverPreview.style.backgroundImage = profile.cover ? `url("${profile.cover}")` : ""; };
  const pickCover = async () => {
    const path = await open({ multiple: false, title: "Choose a cover", filters: [{ name: "Pictures (.png, .jpg, .gif, .webp)", extensions: ["png", "jpg", "jpeg", "gif", "webp"] }] });
    if (typeof path !== "string") return;
    if (await call("set_cover", { path }) === undefined) return;
    profile = (await call<Profile>("get_profile")) ?? profile;
    drawCover(); toast("Cover set");
  };
  coverPreview.addEventListener("click", pickCover);
  drawCover();
  const coverButtons = el("div", { class: "row-buttons" },
    button("Choose cover…", ICONS.folder, pickCover, "button small"),
    button("Use the grass field", null, async () => {
      if (await call("set_cover", { path: null }) === undefined) return;
      profile.cover = null; drawCover(); toast("Back to the grass field");
    }, "button small subtle"));
  const bioInput = el("input", { class: "text-input", type: "text", maxlength: "120", value: profile.bio, placeholder: "One line about you", "aria-label": "About you" }) as HTMLInputElement;
  bioInput.addEventListener("change", async () => {
    const v = bioInput.value.trim();
    if (v !== profile.bio && await call("set_profile_bio", { bio: v }) !== undefined) {
      profile.bio = v; toast(v ? "Saved" : "Removed");
      if (publicProfile?.on) publicProfile = (await call<PublicProfile>("set_public_profile", { on: true })) ?? publicProfile;
    }
  });
  bioInput.addEventListener("keydown", (e) => { if ((e as KeyboardEvent).key === "Enter") bioInput.blur(); });
  return el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "Discord"),
    accountSection(),
    publicProfileSection(),
    creatorSection(),
    identity,
    el("h3", { class: "section-title" }, "Profile card"),
    el("label", { class: "form-field" }, el("span", { class: "field-label" }, "About you"), bioInput),
    el("p", { class: "muted small" }, "Cover: the top of your profile card. It can be animated."),
    coverPreview,
    coverButtons,
    cardSwitch,
  );
}

type ExtensionStatus = { enabled: boolean; listening: boolean; version: string | null; seenAgo: number | null; latest: string };
const EXTENSION_DOWNLOAD = "https://github.com/Modnip/modnip/releases";

/** True when version a is newer than b ("0.4.0" vs "0.3.0"). */
function versionNewer(a: string, b: string): boolean {
  const pa = a.split(".").map((n) => parseInt(n, 10) || 0), pb = b.split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) if ((pa[i] ?? 0) !== (pb[i] ?? 0)) return (pa[i] ?? 0) > (pb[i] ?? 0);
  return false;
}

/** Settings → Browser extension: whether it's connected, its version and updates, and the service it talks to. */
function extensionPane(): HTMLElement {
  const state = el("p", { class: "ext-state" }, "Checking…");
  const update = el("div", {});
  const refresh = async () => {
    const s = await invoke<ExtensionStatus>("extension_status").catch(() => null);
    if (!s) return;
    const recent = s.seenAgo !== null && s.seenAgo < 15 * 60;
    state.className = `ext-state ${s.enabled && s.listening && recent ? "on" : ""}`;
    state.textContent = !s.enabled ? "Turned off: the extension can't see your mods."
      : !s.listening ? "Not connected: another copy of Modnip is answering the extension."
      : recent ? `Connected · extension ${s.version}`
      : s.version ? `Not heard from lately · extension ${s.version}`
      : "Not connected yet. Open a mod page in your browser.";
    update.replaceChildren(s.version && s.latest && versionNewer(s.latest, s.version)
      ? el("p", { class: "note small" }, `Version ${s.latest} is out. Download it, replace the old folder, then click the reload arrow on your browser's extensions page.`,
        " ", button("Get the update", ICONS.download, () => call("open_page", { url: EXTENSION_DOWNLOAD }), "button small"))
      : s.version ? el("p", { class: "muted small" }, "The extension is up to date.") : el("span", {}));
  };
  refresh();
  const timer = setInterval(() => { if (!state.isConnected) clearInterval(timer); else refresh(); }, 5000);
  const pane = el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "Status"),
    state, update,
    el("h3", { class: "section-title" }, "What it does"),
    el("p", { class: "muted small" }, "Shows which mods you have on Nexus Mods, CurseForge, Thunderstore and Modrinth, and opens them in Modnip. Sends your downloads to the right game. Works with collections, modpacks and YouTube videos too."),
    el("div", { class: "row-buttons" }, button("Get the extension", ICONS.download, () => call("open_page", { url: EXTENSION_DOWNLOAD }), "button small primary")),
    el("p", { class: "muted small" }, "Download the zip for your browser from the latest release. Chrome or Edge: unzip it, turn on Developer mode on the extensions page, choose Load unpacked and pick the folder. Firefox: open about:debugging → This Firefox → Load Temporary Add-on and pick the zip. Firefox removes it when it closes."),
    el("h3", { class: "section-title" }, "Privacy"),
    switchRow("Let the extension see which mods you have", true, async (on) => {
      const ok = await call("set_extension_service", { on }) !== undefined;
      if (ok) { toast(on ? "The extension can see your mods" : "The extension can't see your mods"); refresh(); }
      return ok;
    }, "Only shared with the extension, on this PC. When off, it can still send downloads, but can't show what's installed."),
  );
  invoke<ExtensionStatus>("extension_status").then((s) => { const box = pane.querySelector<HTMLInputElement>("input[role=switch]"); if (box) box.checked = s.enabled; }).catch(() => {});
  return pane;
}

async function openSettings(start = "themes") {
  const [keys, loaded] = await Promise.all([call<KeyStatus[]>("get_api_keys"), call<Settings>("get_settings")]);
  if (!keys || !loaded) return;
  let settings = loaded;
  const list = el("div", { class: "key-list" });
  const rootPath = el("code", { class: "path" }, settings.modsRoot);
  const syncPath = el("code", { class: "path" }, "");
  const syncNote = el("p", { class: "muted small" }, "");
  const chooseSync = button("Choose…", ICONS.folder, async () => {
    const picked = await open({ directory: true, title: "Choose a backup folder" });
    if (typeof picked === "string") await setSync(picked);
  }, "button small");
  const shareSync = button("Network share…", ICONS.sync, async () => {
    const s = await shareDialog(settings);
    if (!s) return;
    settings = s;
    renderSync(s);
    await checkSync();
    if (await confirmDialog("Sync now?", "This copies your mods, loadouts and artwork both ways. Nothing is deleted.", "Sync now")) {
      await runSync();
      const after = await call<Settings>("get_settings");
      if (after) renderSync(after);
    }
  }, "button small");
  const removeSync = button("Stop using it", null, () => setSync(null), "button small subtle");
  const syncNow = button("Sync now", ICONS.sync, async () => {
    await runSync();
    const after = await call<Settings>("get_settings");
    if (after) renderSync(after);
  }, "button small");
  const syncBarHolder = el("div", {});
  const drawSyncing = () => {
    if (!syncBarHolder.isConnected && syncBarHolder.dataset.shown && !document.querySelector(".settings-layout")) { document.removeEventListener("sync-running", drawSyncing); return; }
    syncBarHolder.dataset.shown = "1";
    syncBarHolder.replaceChildren(...(syncing ? [syncBar()] : []));
    syncNow.toggleAttribute("disabled", syncing);
  };
  document.addEventListener("sync-running", drawSyncing);
  drawSyncing();
  const render = (ks: KeyStatus[]) => list.replaceChildren(...ks.map((k) => keyCard(k, render)), thunderstoreCard());
  render(keys);
  const panes: Record<string, [string, HTMLElement]> = {
    themes: ["Themes", el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "Appearance"),
    el("p", { class: "muted small" }, "System follows your PC's light or dark setting."),
    appearancePicker(),
    el("h3", { class: "section-title" }, "Theme"),
    el("p", { class: "muted small" }, "Every theme works in light and dark."),
    palettePicker(),
    )],
    general: ["General", el("div", { class: "settings-pane" },
      el("h3", { class: "section-title" }, "Startup and closing"),
      switchRow("Open Modnip when you sign in to Windows", settings.openAtLogin, async (on) => {
        const ok = await call("set_open_at_login", { on }) !== undefined;
        if (ok) { settings.openAtLogin = on; toast(on ? "Modnip will open when you sign in" : "Modnip won't open at sign-in"); }
        return ok;
      }, "Starts in the background."),
      switchRow("Close to the system tray", settings.closeToTray, async (on) => {
        const ok = await call("set_close_to_tray", { on }) !== undefined;
        if (ok) { settings.closeToTray = on; closeToTray = on; toast(on ? "Closing the window keeps Modnip in the tray" : "Closing the window quits Modnip"); }
        return ok;
      }, "Keeps Modnip running near the clock, so automatic updates keep working. To quit, right-click its icon."),
      el("h3", { class: "section-title" }, "Downloading by hand"),
      watchDownloadsSetting(),
    )],
    keys: ["Mod sites", el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "API keys"),
    el("p", { class: "muted" }, "Keys stay on this PC, encrypted with your Windows account. To remove them when uninstalling, tick “Delete the application data”."),
    list,
    )],
    profile: ["Profile", profilePane()],
    channel: ["Discord channel", discordChannelPane()],
    extension: ["Browser extension", extensionPane()],
    folders: ["Folders", el("div", { class: "settings-pane" },
    el("h3", { class: "section-title" }, "Global mods folder"),
    rootPath,
    el("div", { class: "row-buttons" }, button("Change…", ICONS.folder, () => changeRoot(), "button small")),
    el("p", { class: "muted small" }, "Your mods are kept here. You can choose a different folder in a game's settings."),
    el("h3", { class: "section-title" }, "Backup folder"),
    syncPath,
    el("div", { class: "row-buttons" }, chooseSync, shareSync, removeSync, syncNow),
    syncBarHolder,
    syncNote,
    el("p", { class: "muted small" }, "Copies your mods, loadouts and artwork to a folder or network share. Use the same one on another PC to get everything there too. Syncing never deletes mods. The newest copy wins."),
    importBackupSection(),
    )],
    about: ["About", el("div", { class: "settings-pane" },
      el("div", { class: "about-card" },
        aboutParsnip(),
        el("div", {},
          el("strong", {}, "Modnip"),
          el("p", { class: "muted small about-version" }, `Version ${appVersion} · Beta · ${BUILD_NAMES[buildKind]}`),
          el("p", { class: "muted small about-made" }, "Vibe coded in Minnesota with ♥"),
          el("p", { class: "muted small" }, "Free and open source (GPL-3.0)."),
        ),
      ),
      el("h3", { class: "section-title" }, "Updates"),
      el("p", { class: "muted small" }, "Checks for updates at start and every 6 hours. Nightly gets changes first, but may have more bugs."),
      channelPicker(),
      el("h3", { class: "section-title" }, "Troubleshooting"),
      el("p", { class: "muted small" }, "Modnip is in beta, and reports help. Include the error code, like E-7F3A. The log never holds API keys or passwords."),
      el("div", { class: "row-buttons" },
        button("Report a problem", ICONS.flag, () => reportDialog(), "button small"),
        button("Copy diagnostics", null, () => copyDiagnostics(), "button small"),
        button("Save diagnostics file", ICONS.download, () => saveDiagnostics(), "button small"),
        button("Open log folder", ICONS.folder, () => call("open_log_folder"), "button small"),
      ),
      el("h3", { class: "section-title" }, "Support"),
      el("p", { class: "muted small" }, "Like Modnip? Buy Parsnip a treat."),
      el("div", { class: "row-buttons" },
        button("Support on Ko-fi", ICONS.heart, () => call("open_page", { url: "https://ko-fi.com/modnip" }), "button small primary"),
        button("modnip.app", ICONS.globe, () => call("open_page", { url: "https://modnip.app/" }), "button small"),
      ),
    el("h3", { class: "section-title" }, "Welcome screen"),
    el("p", { class: "muted small" }, "See the welcome screen again."),
    el("div", { class: "row-buttons" }, button("Show welcome screen", null, async () => {
      closeSettings();
      const now = await call<Settings>("get_settings");
      if (now) welcome(now, true);
    }, "button small")),

    )],
  };
  // Always start at the top of the list, so moving through it reads downward.
  let settingsTab = panes[start] ? start : "themes";
  const navButtons = Object.entries(panes).map(([id, [label]]) =>
    el("button", { class: "settings-tab", type: "button", "data-id": id, onClick: () => showPane(id) }, label));
  const holder = el("div", { class: "settings-content" });
  function showPane(id: string) {
    settingsTab = id;
    for (const b of navButtons) {
      const on = b.dataset.id === id;
      b.classList.toggle("selected", on);
      b.setAttribute("aria-current", on ? "page" : "false");
    }
    holder.replaceChildren(panes[id][1]);
    holder.scrollTop = 0;
  }
  showPane(settingsTab);
  const closeSettings = modal("Settings", [
    el("div", { class: "settings-layout" }, el("nav", { class: "settings-nav", "aria-label": "Settings categories" }, ...navButtons), holder),
  ], [], { wide: true });
  function renderSync(s: Settings) {
    syncPath.textContent = s.syncDir || "None chosen";
    syncPath.classList.toggle("muted", !s.syncDir);
    removeSync.hidden = !s.syncDir;
    syncNow.hidden = !s.syncDir;
    const who = s.syncShareUser ? `Signed in as ${s.syncShareUser}. ` : "";
    syncNote.textContent = s.syncDir ? who + (s.lastSync ? `Last synced ${new Date(s.lastSync * 1000).toLocaleString()}.` : "Not synced yet.") : "";
  }
  renderSync(settings);
  async function setSync(path: string | null) {
    const s = await call<Settings>("set_sync_dir", { path });
    if (!s) return;
    settings = s;
    renderSync(s);
    await checkSync();
    if (path && await confirmDialog("Sync now?", "This copies your mods, loadouts and artwork both ways. Nothing is deleted.", "Sync now")) {
      await runSync();
      const after = await call<Settings>("get_settings");
      if (after) renderSync(after);
    }
  }
  async function changeRoot() {
    const picked = await open({ directory: true, title: "Choose the global mods folder" });
    if (typeof picked !== "string") return;
    const r = await moveModsRoot(picked);
    if (r) rootPath.textContent = r.modsRoot;
  }
}

/** Switch the global mods folder, asking whether to bring the mods along. */
async function moveModsRoot(picked: string): Promise<Settings | undefined> {
  const current = await call<Settings>("get_settings");
  if (!current) return;
  let moveMods = false;
  if (current.modsInRoot > 0) {
    const choice = await choiceDialog("Move your mods too?",
      `There ${current.modsInRoot === 1 ? "is 1 mod" : `are ${current.modsInRoot} mods`} in the current folder. Mods that are on stay on.`,
      [["cancel", "Cancel"], ["leave", "Leave them"], ["move", "Move mods"]]);
    if (choice === "cancel" || choice === null) return;
    moveMods = choice === "move";
  }
  const r = await call<Settings>("set_mods_root", { path: picked, moveMods });
  if (r) {
    toast(moveMods ? "Mods moved to the new global folder" : "Global mods folder changed");
    await refresh();
  }
  return r;
}

function keyCard(k: KeyStatus, rerender: (ks: KeyStatus[]) => void): HTMLElement {
  const info = KEY_INFO[k.id];
  const input = el("input", { class: "text-input", type: "password", placeholder: k.id === "curseforge" ? "Your own API key (optional)" : "Paste your API key", "aria-label": `${info.title} API key`, autocomplete: "off" });
  const unset = k.id === "curseforge" ? "Not needed" : "Not set";
  const status = el("span", { class: "key-status" }, k.hint ? `Saved ${k.hint}` : unset);
  const problem = el("p", { class: "key-error", role: "alert" }, "");
  const save = button("Save", null, async () => {
    if (!input.value.trim()) return;
    save.disabled = true; status.textContent = "Checking…"; problem.textContent = "";
    try {
      const r = await invoke<KeyStatus[]>("set_api_key", { id: k.id, value: input.value });
      rerender(r); toast(`${info.title} key saved`);
    } catch (e) {
      // Shown right here in Settings, so it isn't hidden behind the window.
      problem.textContent = await logError(`${k.id} key`, e);
      status.textContent = k.hint ? `Saved ${k.hint}` : unset;
    } finally { save.disabled = false; }
  }, "button small primary");
  input.addEventListener("input", () => { problem.textContent = ""; });
  input.addEventListener("keydown", (e) => { if (e.key === "Enter") save.click(); });
  return el("div", { class: "key-card" },
    el("div", { class: "key-head" },
      el("strong", {}, info.title),
      status,
      el("div", { class: "toolbar-spacer" }),
      button("Get a key", ICONS.arrow, () => call("open_page", { url: info.getUrl }), "button small subtle"),
    ),
    el("p", { class: "key-games" }, el("span", { class: "muted" }, "For: "), k.id === "steamgriddb" ? "Artwork for every game" : gamesFor(k.id)),
    el("p", { class: "muted small" }, info.about),
    k.note ? el("p", { class: "key-note" }, k.note) : null,
    k.id === "nexus" ? nxmSwitch() : null,
    el("div", { class: "key-row" }, input, save,
      k.hint ? iconButton(`Remove ${info.title} key`, ICONS.trash, async () => {
        const r = await call<KeyStatus[]>("delete_api_key", { id: k.id });
        if (r) rerender(r);
      }, "icon-button subtle") : null),
    problem,
  );
}

/** A labelled on/off switch. `change` returns false to put the switch back. */
function switchRow(label: string, on: boolean, change: (on: boolean) => Promise<boolean>, note?: string): HTMLElement {
  const input = el("input", { type: "checkbox", role: "switch", "aria-label": label }) as HTMLInputElement;
  input.checked = on;
  input.addEventListener("change", async () => {
    input.disabled = true;
    if (!await change(input.checked)) input.checked = !input.checked;
    input.disabled = false;
  });
  return el("div", { class: "nxm-row" },
    el("label", { class: "nxm-label" }, el("span", { class: "switch" }, input, el("span", { class: "track" }, el("span", { class: "thumb" }))), el("span", {}, label)),
    note ? el("p", { class: "muted small nxm-note" }, note) : null);
}

type NxmHandler = { ours: boolean; other: string | null };

/// "Open Nexus download buttons in Modnip": takes over nxm:// links, and gives them back
/// to the app that had them (such as Vortex) when turned off.
function nxmSwitch(): HTMLElement {
  const input = el("input", { type: "checkbox", role: "switch", "aria-label": "Open Nexus Mod Manager Download buttons in Modnip" }) as HTMLInputElement;
  const note = el("p", { class: "muted small nxm-note" }, "");
  const show = (h: NxmHandler) => {
    input.checked = h.ours;
    note.textContent = h.ours
      ? "On. Turn it off to give the button back to the app that had it before."
      : h.other
        ? `Mod Manager Download opens in ${h.other}. Turn this on to use Modnip instead.`
        : "Makes Mod Manager Download on Nexus install to Modnip.";
  };
  call<NxmHandler>("get_nxm_handler").then((h) => h && show(h));
  input.addEventListener("change", async () => {
    input.disabled = true;
    const h = await call<NxmHandler>("set_nxm_handler", { enabled: input.checked });
    input.disabled = false;
    if (h) { show(h); toast(h.ours ? "Nexus download buttons now open in Modnip" : "Nexus download buttons handed back"); }
    else input.checked = !input.checked;
  });
  return el("div", { class: "nxm-row" },
    el("label", { class: "nxm-label" },
      el("span", { class: "switch" }, input, el("span", { class: "track" }, el("span", { class: "thumb" }))),
      el("span", {}, "Open Nexus download buttons in Modnip")),
    note);
}

function thunderstoreCard(): HTMLElement {
  return el("div", { class: "key-card" },
    el("div", { class: "key-head" }, el("strong", {}, "Thunderstore"), el("span", { class: "key-status ok" }, "No key needed")),
    el("p", { class: "key-games" }, el("span", { class: "muted" }, "For: "), gamesFor("thunderstore")),
    el("p", { class: "muted small" }, "No key needed."),
  );
}

function gameSettings(game: Game) {
  if (!detail) return;
  const d = detail;
  const headIcon = el("span", { class: "head-icon" }, thumb(game, "game-thumb"));
  const body: (Node | string)[] = [
    el("h3", { class: "section-title" }, "Artwork"),
    el("p", { class: "muted" }, "Pick your own pictures. They sync with your backup folder."),
    artworkSection(game.key, () => headIcon.replaceChildren(thumb(game, "game-thumb"))),
    el("h3", { class: "section-title" }, "Where mods are kept"),
    el("code", { class: "path" }, d.modsDir),
    el("p", { class: "muted" }, isFreelancer(game) && !game.flmm ? "Mods you turn on are copied from here into the game." : "Mods always stay here. Turning one on links it into the game, and turning it off removes the link."),
    el("div", { class: "row-buttons" },
      button("Move to another folder…", ICONS.folder, async () => {
        const picked = await open({ directory: true, title: `Choose where to keep ${game.name} mods` });
        if (typeof picked !== "string") return;
        const r = await call<Changed>("set_mods_folder", { key: game.key, path: picked });
        if (r) { close(); applyChange(r); toast("Mods moved"); }
      }, "button small"),
      !d.modsDirIsDefault ? button("Move back to global folder", null, async () => {
        const r = await call<Changed>("set_mods_folder", { key: game.key, path: null });
        if (r) { close(); applyChange(r); toast("Mods moved back"); }
      }, "button small subtle") : "",
    ),
  ];
  if (isFreelancer(game) && !game.flmm) {
    // No mods folder to choose: mods go into the game's own files.
    if (game.found) body.push(
      el("h3", { class: "section-title" }, "How mods go in"),
      el("p", { class: "muted" }, "Modnip changes the game's own files. The originals are kept in “Modnip originals” and go back when you turn a mod off."),
      el("code", { class: "path" }, game.installDir ?? ""),
      game.custom ? "" : el("div", { class: "row-buttons" }, button("Use Freelancer Mod Manager instead", null, async () => { if (await switchFlmm(true)) close(); }, "button small subtle")),
    );
  } else if (game.found) {
    body.push(
      el("h3", { class: "section-title" }, "Game's mods folder"),
      el("p", { class: "muted" }, game.flmm
        ? "Freelancer Mod Manager's mods folder. Turn mods on here, then activate them there."
        : game.key === BG3
          ? "Where the game loads .pak files from."
          : "Where the game loads mods from."),
      el("code", { class: "path" }, game.targetDir ?? "Not found"),
      el("div", { class: "row-buttons" },
        button("Change…", ICONS.folder, async () => {
          const picked = await open({ directory: true, title: `Choose the folder ${game.name} loads mods from`, defaultPath: game.targetDir ?? game.installDir ?? undefined });
          if (typeof picked !== "string") return;
          const r = await call<Changed>("set_mods_target", { key: game.key, path: picked });
          if (r) { close(); applyChange(r); await refresh(true); if (game.key === MINECRAFT) loadMinecraft(true); toast("Mods folder changed"); }
        }, "button small"),
        game.targetChosen ? button("Use the one Modnip finds", null, async () => {
          const r = await call<Changed>("set_mods_target", { key: game.key, path: null });
          if (r) { close(); applyChange(r); await refresh(true); if (game.key === MINECRAFT) loadMinecraft(true); toast("Mods folder changed back"); }
        }, "button small subtle") : "",
      ),
    );
  }
  if (game.needsManualInstall) {
    body.push(
      el("h3", { class: "section-title" }, "Game folder"),
      el("code", { class: "path" }, game.installDir ?? "Not set"),
      el("div", { class: "row-buttons" }, button(game.found ? "Change…" : "Choose…", ICONS.folder, async () => { close(); await chooseInstallFolder(game); }, "button small")),
    );
  }
  if (game.sources.length) {
    body.push(
      el("h3", { class: "section-title" }, "Mod updates"),
      switchRow("Update mods automatically", d.autoUpdate, async (on) => {
        if (on && !await confirmDialog("Update mods automatically?",
          `Modnip will update ${game.name} mods about once an hour, but never while the game is running. An update can change how a mod works or break a save. Some mods still need updating by hand.`,
          "Turn on")) return false;
        const ok = await call("set_auto_update", { key: game.key, on }) !== undefined;
        if (ok) { d.autoUpdate = on; toast(on ? `${game.name} mods will update automatically` : "Automatic updates off"); if (on) runAutoUpdates(); }
        return ok;
      }, "Never while the game is running."),
    );
  }
  if (game.custom) {
    body.push(
      el("h3", { class: "section-title" }, "Remove game"),
      el("p", { class: "muted" }, isFreelancer(game) ? `Turns its mods off. The copy stays in ${game.installDir}, and Modnip keeps its mods.` : "Turns its mods off. Modnip keeps the mod files."),
      el("div", { class: "row-buttons" }, button("Remove this game", ICONS.trash, async () => {
        if (!await confirmDialog(`Remove ${game.name}?`, "This turns its mods off. Modnip keeps the mod files.", "Remove")) return;
        const kept = await call<string>("remove_custom_game", { key: game.key });
        if (kept === undefined || kept === null) return;
        close();
        currentKey = null;
        await refresh(true);
        toast(`Removed. Its mods are still in ${kept}`);
      }, "button small danger")),
    );
  }
  const close = modal(`${game.name} settings`, body, [], { wide: true, icon: headIcon });
}

const ART_SLOTS: { slot: ArtSlot; label: string; what: string; note: string }[] = [
  { slot: "icon", label: "Icon", what: "an icon", note: "Turned into pixel art." },
  { slot: "hero", label: "Hero image", what: "a hero image", note: "The wide picture on the game's page. 1920 × 620 fits best." },
  { slot: "logo", label: "Logo", what: "a logo", note: "Shown on the hero image. A see-through PNG works best." },
];

/** After a picture changed: read the choices again and redraw with them. */
async function artChanged() {
  await refresh(true);
  await loadIcons();
  renderMain();
  checkSync();
}

/** Game settings → Artwork: what's used now, Change and Reset for the icon, hero image and logo. */
function artworkSection(key: string, changed: () => void): HTMLElement {
  const rows = el("div", { class: "art-rows" });
  const draw = () => {
    const game = games.find((g) => g.key === key);
    if (!game) return;
    rows.replaceChildren(...ART_SLOTS.map(({ slot, label, note }) => {
      const src = slot === "hero" ? heroUrl(game) : slot === "logo" ? logoUrl(game) : null;
      const picture = slot === "icon" ? thumb(game, "game-thumb") : src ? el("img", { src, alt: "" }) : null;
      if (picture instanceof HTMLImageElement && slot !== "icon") picture.addEventListener("error", () => picture.remove());
      const own = !!game.art[slot];
      return el("div", { class: "art-row" },
        el("div", { class: `art-preview art-${slot}` }, picture),
        el("div", { class: "art-text" }, el("strong", {}, label), own ? el("span", { class: "muted small" }, " · Your choice") : null, el("div", { class: "muted small" }, note)),
        el("div", { class: "art-buttons" },
          own ? button("Reset", null, async () => {
            if (await call("clear_artwork", { key, slot }) === undefined) return;
            await artChanged(); draw(); changed(); toast(`${label} changed back`);
          }, "button small subtle") : null,
          el("button", { class: "button small", type: "button", "aria-label": `Change the ${label.toLowerCase()}`, onClick: () => artworkDialog(game, slot, () => { draw(); changed(); }) }, "Change…")),
      );
    }));
  };
  draw();
  return rows;
}

/** Choose a picture for one slot: your own, or one from SteamGridDB. */
async function artworkDialog(game: Game, slot: ArtSlot, done: () => void) {
  const { label, what } = ART_SLOTS.find((s) => s.slot === slot)!;
  const key = (await call<KeyStatus[]>("get_api_keys"))?.find((k) => k.id === "steamgriddb");
  if (!key) return;
  let saving = false;
  const use = async (cmd: string, args: Record<string, unknown>, tile?: HTMLElement) => {
    if (saving) return;
    saving = true; tile?.classList.add("saving");
    const ok = await call(cmd, { key: game.key, slot, ...args }) !== undefined;
    saving = false; tile?.classList.remove("saving");
    if (!ok) return;
    close();
    await artChanged(); done(); toast(`${label} changed`);
  };
  const own = button("Use my own picture…", ICONS.folder, async () => {
    const extensions = slot === "icon" ? ["png", "jpg", "jpeg", "ico"] : ["png", "jpg", "jpeg", "webp", "gif"];
    const picked = await open({ title: `Choose ${what} for ${game.name}`, filters: [{ name: "Pictures", extensions }] });
    if (typeof picked === "string") await use("set_artwork_file", { path: picked });
  }, "button small");
  const grid = el("div", {});

  const browse = () => {
    const input = el("input", { class: "text-input", type: "search", value: game.name, "aria-label": "Search SteamGridDB for a game" });
    const which = el("select", { class: "select", "aria-label": "Game on SteamGridDB" });
    const tiles = el("div", { class: `art-grid art-grid-${slot}` });
    const status = el("p", { class: "muted small", role: "status" }, "");
    const more = button("Show more", null, () => load(page + 1), "button small");
    let page = 0;
    // Only the newest request may fill the list.
    let turn = 0;
    const fail = async (area: string, e: unknown, mine: number) => { const text = await logError(area, e); if (mine === turn) status.textContent = text; };
    const load = async (next: number) => {
      const mine = ++turn;
      if (!next) tiles.replaceChildren();
      more.hidden = true; status.textContent = "Loading pictures…";
      try {
        const r = await invoke<{ items: GridImage[]; more: boolean }>("artwork_images", { slot, game: Number(which.value), page: next });
        if (mine !== turn) return;
        page = next;
        tiles.append(...r.items.map((i) => {
          const by = i.author ? ` by ${i.author}` : "";
          const size = i.width && i.height ? `${i.width} × ${i.height}` : "";
          const tile = el("button", { class: "art-tile", type: "button", title: `${size}${by}`.trim(), "aria-label": `${label}${by}${size && `, ${size}`}`, onClick: () => use("set_artwork_url", { url: i.url }, tile) },
            el("img", { src: i.thumb, alt: "", loading: "lazy" }));
          return tile;
        }));
        more.hidden = !r.more;
        status.textContent = tiles.childElementCount ? "" : `SteamGridDB has no ${label.toLowerCase()}s for this game yet.`;
      } catch (e) { await fail("artwork_images", e, mine); }
    };
    const find = async (query: string | null) => {
      const mine = ++turn;
      tiles.replaceChildren(); more.hidden = true; which.hidden = true; status.textContent = "Looking for the game…";
      try {
        const found = await invoke<GridGame[]>("artwork_games", { key: game.key, query });
        if (mine !== turn) return;
        if (!found.length) { status.textContent = "Game not found. Try a shorter name."; return; }
        which.replaceChildren(...found.map((g) => el("option", { value: String(g.id) }, g.year ? `${g.name} (${g.year})` : g.name)));
        which.hidden = false;
        await load(0);
      } catch (e) { await fail("artwork_games", e, mine); }
    };
    which.addEventListener("change", () => load(0));
    const go = () => { if (input.value.trim()) find(input.value.trim()); };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter") go(); });
    grid.replaceChildren(
      el("div", { class: "key-row" }, input, button("Search", ICONS.search, go, "button small")),
      el("div", { class: "art-which" }, which),
      tiles, status, el("div", { class: "row-buttons center" }, more),
      el("p", { class: "muted small" }, "From SteamGridDB's community. Point at a picture to see who made it."),
    );
    find(null);
  };
  const close = modal(`Choose ${what}`, [
    el("div", { class: "row-buttons" }, own),
    el("h3", { class: "section-title" }, "SteamGridDB"),
    grid,
  ], [], { wide: true, icon: thumb(game, "game-thumb") });
  if (key.hint) browse();
  else grid.replaceChildren(keyCard(key, (ks) => { if (ks.find((k) => k.id === "steamgriddb")?.hint) browse(); }));
}

/** Parsnip, the app's mascot, saying hello. Same portrait and colours everywhere. */
/** Parsnip in About: click him for a bounce and a little chiptune "mrrp". */
function aboutParsnip(): HTMLElement {
  const img = el("img", { class: "about-parsnip", src: "/brand/parsnip.png", alt: "" });
  const b = el("button", { class: "about-parsnip-button", type: "button", title: "Parsnip", "aria-label": "Say hi to Parsnip" }, img);
  b.addEventListener("click", () => {
    meow();
    img.classList.remove("boing");
    void img.offsetWidth; // restart the animation
    img.classList.add("boing");
  });
  return b;
}

let audio: AudioContext | null = null;
/** A short square-wave "mrrp", made in code: a quick trill up, then a fall. */
function meow() {
  audio ??= new AudioContext();
  const ctx = audio, now = ctx.currentTime;
  const notes: [number, number, number][] = [[660, 0, 0.05], [880, 0.05, 0.05], [990, 0.1, 0.07], [740, 0.17, 0.16]];
  for (const [freq, at, len] of notes) {
    const osc = ctx.createOscillator(), gain = ctx.createGain();
    osc.type = "square";
    osc.frequency.setValueAtTime(freq, now + at);
    if (at > 0.15) osc.frequency.exponentialRampToValueAtTime(freq * 0.7, now + at + len);
    gain.gain.setValueAtTime(0.0001, now + at);
    gain.gain.exponentialRampToValueAtTime(0.06, now + at + 0.01);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + at + len);
    osc.connect(gain).connect(ctx.destination);
    osc.start(now + at);
    osc.stop(now + at + len + 0.02);
  }
}

const reducedMotion = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;

/**
 * The welcome scene: a pixel-art field at night, grass waving in the wind and clouds
 * drifting past, with Parsnip popping up from a JRPG-style text box whose words type out.
 * Click the box to finish a line or go to the next one.
 */
function parsnipHello(): HTMLElement {
  const lines = ["Hi, I'm Parsnip!", "I'll keep your mods tidy, so your games stay happy.", "First, let's pick where your mods live."];
  const canvas = el("canvas", { class: "field", width: "200", height: "76", "aria-hidden": "true" }) as HTMLCanvasElement;
  const text = el("p", { class: "jrpg-text", "aria-live": "polite" });
  const more = el("span", { class: "jrpg-more", "aria-hidden": "true" }, "◆");
  const box = el("div", { class: "jrpg-box", role: "button", tabindex: "0", "aria-label": "Parsnip's message. Click to continue." },
    el("span", { class: "jrpg-name" }, "Parsnip"), text, more);
  // Parsnip stands in a frame at the left of the box, and his head pokes out over its top edge.
  const portrait = el("div", { class: "jrpg-frame" },
    el("img", { class: "jrpg-portrait", src: "/brand/parsnip-cutout.png", alt: "Parsnip, an orange tabby cat with a teal collar" }));
  box.prepend(portrait);
  const scene = el("div", { class: "parsnip-scene" }, canvas, el("div", { class: "jrpg" }, box));

  // Typed dialogue
  let line = 0, shown = 0, timer = 0;
  const type = () => {
    const full = lines[line];
    if (reducedMotion()) shown = full.length;
    text.textContent = full.slice(0, shown);
    box.classList.toggle("done", shown >= full.length);
    box.classList.toggle("last", line === lines.length - 1);
    if (shown < full.length) timer = window.setTimeout(() => { shown++; type(); }, ".,!".includes(full[shown - 1] ?? "") ? 180 : 34);
  };
  const advance = () => {
    window.clearTimeout(timer);
    if (shown < lines[line].length) { shown = lines[line].length; type(); }
    else if (line < lines.length - 1) { line++; shown = 0; type(); }
  };
  box.addEventListener("click", advance);
  box.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); advance(); } });
  window.setTimeout(type, reducedMotion() ? 0 : 650); // after Parsnip pops up

  // Field and sky, drawn at 200×64 and scaled up with hard pixel edges
  const ctx = canvas.getContext("2d")!;
  const W = 200, H = 76;
  const stars = Array.from({ length: 22 }, (_, i) => [(i * 53 + 7) % W, (i * 29 + 3) % 40, i % 3]);
  const clouds = [
    { x: 10, y: 8, w: 26, speed: 3.2 }, { x: 92, y: 15, w: 34, speed: 2.1 }, { x: 150, y: 5, w: 20, speed: 4.0 },
  ];
  const blades = Array.from({ length: 110 }, (_, i) => ({ x: (i * 37) % W + (i % 2), h: 5 + ((i * 7) % 9), shade: i % 3, phase: (i * 0.61) % 6.28 }));
  const cloudShape = (x: number, y: number, w: number) => {
    const px = (cx: number, cy: number, cw: number, ch: number, col: string) => { ctx.fillStyle = col; ctx.fillRect(Math.round(cx), Math.round(cy), cw, ch); };
    px(x, y + 3, w, 4, "#2c4a66");
    px(x + 3, y + 1, w - 8, 3, "#2c4a66");
    px(x + w * 0.35, y - 1, w * 0.35, 3, "#2c4a66");
    px(x + 2, y + 3, w - 4, 1, "#3a5c7c");
    px(x + 4, y + 1, w - 12, 1, "#3a5c7c");
    px(x, y + 7, w, 1, "#20394f");
  };
  const draw = (time: number) => {
    const s = time / 1000;
    ctx.fillStyle = "#193147"; ctx.fillRect(0, 0, W, H);
    for (const [x, y, k] of stars) {
      const twinkle = reducedMotion() ? 1 : (Math.sin(s * 1.7 + x) + 1) / 2;
      ctx.fillStyle = k === 0 ? "#f4ede1" : twinkle > 0.5 ? "#c9d6e3" : "#4f6b86";
      ctx.fillRect(x, y, 1, 1);
    }
    ctx.fillStyle = "#e0d7b8"; ctx.fillRect(176, 5, 4, 6); ctx.fillRect(175, 6, 6, 4); // moon
    ctx.fillStyle = "#c9bf9c"; ctx.fillRect(177, 7, 1, 1); ctx.fillRect(178, 9, 1, 1);
    for (const cl of clouds) cloudShape(((cl.x + s * cl.speed) % (W + cl.w)) - cl.w, cl.y, cl.w);
    // hills, then the field
    ctx.fillStyle = "#1f3d36";
    for (let x = 0; x < W; x++) { const hy = 52 + Math.round(Math.sin(x / 23) * 3 + Math.sin(x / 9) * 1); ctx.fillRect(x, hy, 1, H - hy); }
    ctx.fillStyle = "#2b4a3a"; ctx.fillRect(0, 58, W, H - 58);
    ctx.fillStyle = "#335a45"; ctx.fillRect(0, 66, W, H - 66);
    const colors = ["#3f6e52", "#4c8160", "#5c946c"];
    for (const b of blades) {
      const gust = reducedMotion() ? 0 : Math.sin(s * 1.6 + b.phase + b.x / 30) * 1.6 + Math.sin(s * 0.7 + b.x / 50);
      ctx.fillStyle = colors[b.shade];
      for (let i = 0; i < b.h; i++) {
        const lean = Math.round(gust * (i / b.h) * (i / b.h) * 2.2);
        ctx.fillRect(b.x + lean, H - 1 - i, 1, 1);
      }
    }
  };
  const loop = (time: number) => {
    if (!canvas.isConnected) return;
    draw(time);
    if (!reducedMotion()) requestAnimationFrame(loop);
  };
  requestAnimationFrame((time) => { draw(time); requestAnimationFrame(loop); });
  return scene;
}

function welcome(settings: Settings, again = false) {
  // Shown again from Settings: start from the current choices, and only change what's picked.
  let root = again ? settings.modsRoot : settings.defaultModsRoot;
  let backup = again ? settings.syncDir : "";
  let viaShare = false;
  const path = el("code", { class: "path" }, root);
  const backupPath = el("code", { class: `path${backup ? "" : " muted"}` }, backup || "None");
  const close = modal("Welcome to Modnip", [
    parsnipHello(),
    el("p", {}, "Modnip keeps your mods in one folder and links the ones you turn on into each game."),
    el("h3", { class: "section-title" }, "Theme"),
    el("p", { class: "muted small" }, "Pick a look. You can change it later in Settings → Themes."),
    appearancePicker(),
    el("div", { class: "welcome-theme" }, palettePicker()),
    el("h3", { class: "section-title" }, "Global mods folder"),
    path,
    el("p", { class: "muted small" }, "The default is fine for most people. You can change it later."),
    el("div", { class: "row-buttons" }, button("Choose another folder…", ICONS.folder, async () => {
      const picked = await open({ directory: true, title: "Choose the global mods folder" });
      if (typeof picked === "string") { root = picked; path.textContent = picked; }
    }, "button small")),
    el("h3", { class: "section-title" }, "Backup folder (optional)"),
    el("p", { class: "muted small" }, "Have a Modnip backup from another PC? Choose its folder. You can also do this later in Settings."),
    backupPath,
    el("div", { class: "row-buttons" }, button("Choose backup folder…", ICONS.folder, async () => {
      const picked = await open({ directory: true, title: "Choose a backup folder" });
      if (typeof picked === "string") { backup = picked; backupPath.textContent = picked; backupPath.classList.remove("muted"); }
    }, "button small")),
    el("div", { class: "row-buttons" }, button("Network share…", ICONS.sync, async () => {
      const s = await shareDialog(settings);
      if (s) { backup = s.syncDir; viaShare = true; backupPath.textContent = s.syncDir; backupPath.classList.remove("muted"); }
    }, "button small")),
  ], [
    button(again ? "Done" : "Get started", null, async () => {
      if (again) {
        close();
        if (root !== settings.modsRoot) await moveModsRoot(root);
        if (backup && (viaShare || backup !== settings.syncDir) && await call("set_sync_dir", { path: backup }) !== undefined) await runSync();
        return;
      }
      if (await call("finish_setup", { modsRoot: root }) === undefined) return;
      close();
      if (backup && await call("set_sync_dir", { path: backup }) !== undefined) await runSync();
    }, "button primary"),
  ], { dismissable: again, wide: true });
}

// Actions

async function refresh(quiet = false) {
  const newGames = (await (quiet ? invoke<Game[]>("get_games").catch(() => undefined) : call<Game[]>("get_games"))) ?? games;
  const newDetail = currentKey ? await invoke<Detail>("get_detail", { key: currentKey }).catch(() => undefined) : undefined;
  const changed = JSON.stringify([newGames, newDetail]) !== JSON.stringify([games, detail]);
  const iconsOf = (list: Game[]) => JSON.stringify(list.map((g) => g.art.icon ?? ""));
  const newIcons = games.length > 0 && iconsOf(newGames) !== iconsOf(games);
  games = newGames;
  if (newIcons) loadIcons();
  if (newDetail) detail = newDetail;
  if (!games.some((g) => g.key === currentKey)) {
    currentKey = games.find((g) => g.found)?.key ?? games[0]?.key ?? null;
    if (currentKey) detail = await invoke<Detail>("get_detail", { key: currentKey });
  }
  await loadArt(games.find((g) => g.key === currentKey));
  if (changed || !quiet) {
    renderSidebar();
    // Don't redraw under someone who's typing or has a window open.
    const typing = document.activeElement instanceof HTMLInputElement && document.activeElement.type !== "checkbox";
    if (!document.querySelector(".overlay") && !typing) renderMain();
  }
  // All are cached, so calling them on every refresh only asks the sites now and then.
  if (currentKey) { refreshModCheck(currentKey); refreshLoaderUpdate(currentKey); loadCreators(currentKey); loadUploaded(currentKey); }
  // Minecraft open at start: its version and launcher details.
  if (currentKey === MINECRAFT && !mcInfo) loadMinecraft();
}

async function selectGame(key: string) {
  // One that isn't installed joins the sidebar under Not installed.
  if (!listedGames.has(key) || removedGames.has(key)) { listedGames.add(key); removedGames.delete(key); saveListed(); }
  if (key !== currentKey) { tab = "installed"; selected.clear(); }
  currentKey = key;
  localStorage.setItem("lastGame", key);
  lastOpened[key] = Date.now();
  localStorage.setItem("lastOpened", JSON.stringify(lastOpened));
  const [next] = await Promise.all([call<Detail>("get_detail", { key }), loadArt(games.find((g) => g.key === key))]);
  if (key !== currentKey) return; // another game was picked meanwhile
  detail = next ?? null;
  renderSidebar();
  renderMain();
  refreshModCheck(key);
  refreshLoaderUpdate(key);
  loadCreators(key); loadUploaded(key);
  if (key === MINECRAFT) loadMinecraft();
}

/** Minecraft: add .jar mods and .zip resource packs, shaders and data packs as they are. */
async function addMinecraftFile(game: Game, path: string): Promise<boolean> {
  const file = path.split(/[\\/]/).pop() ?? path;
  let kind = await invoke<string | null>("inspect_mc_file", { path }).catch(() => null);
  if (!kind && /\.zip$/i.test(file)) {
    kind = await choiceDialog(`What is ${file}?`, "Modnip couldn't tell.", [["resourcepack", "Resource pack"], ["shader", "Shader"], ["datapack", "Data pack"]]);
    if (!kind) return false;
  }
  if (!kind) { toast(`${file}: Minecraft uses .jar files for mods and .zip files for packs.`, "warn"); return false; }
  const world = kind === "datapack" ? await pickWorld(game, file) : null;
  if (kind === "datapack" && !world) return false;
  return !!(await call<string>("add_mc_file", { key: game.key, path, kind, world }));
}

async function addPaths(game: Game, paths: string[]) {
  let added = 0;
  for (const path of paths) {
    if (game.key === MINECRAFT ? await addMinecraftFile(game, path) : await call<string>("add_mod", { key: game.key, path })) added++;
  }
  if (added) {
    toast(added === 1 ? "Mod added. Turn it on below." : `${added} mods added. Turn them on below.`);
    tab = "installed";
    await selectGame(game.key);
  }
}

async function addMod(game: Game, folder: boolean) {
  const downloads = folder ? undefined : await downloadDir().catch(() => undefined);
  const picked = await open(folder
    ? { directory: true, multiple: true, title: "Choose mod folders" }
    : game.key === MINECRAFT
      ? { multiple: true, title: "Choose mods, resource packs, shaders or data packs", defaultPath: downloads, filters: [{ name: "Minecraft mods (.jar) and packs (.zip)", extensions: ["jar", "zip"] }] }
      : game.key === BG3
        ? { multiple: true, title: "Choose mods", defaultPath: downloads, filters: [{ name: "Mods (.zip, .7z, .pak)", extensions: ["zip", "7z", "pak"] }] }
        : isFreelancer(game)
        ? { multiple: true, title: "Choose mods", defaultPath: downloads, filters: [{ name: "Mods (.flmod, .zip, .7z)", extensions: ["flmod", "zip", "7z"] }] }
        : { multiple: true, title: "Choose mod archives", defaultPath: downloads, filters: [{ name: "Mod archives (.zip, .7z)", extensions: ["zip", "7z"] }] });
  if (!picked) return;
  await addPaths(game, Array.isArray(picked) ? picked : [picked]);
}

/** Asks before removing mods and, when they have copies in the backup folder, whether those go too. */
async function askRemove(game: Game, names: string[]): Promise<{ copies: string[] } | null> {
  const one = names.length === 1;
  const title = `Remove ${one ? names[0] : `${names.length} mods`}?`;
  const about = one ? "This deletes it from this PC. Loadouts that use it will skip it."
    : "This deletes them from this PC. Loadouts that use them will skip them.";
  // A share that's off can take a long time to say so.
  const copies = syncInfo && !syncInfo.available ? null : await Promise.race([
    invoke<string[]>("backed_up", { key: game.key, names }).catch(() => null),
    new Promise<null>((done) => setTimeout(() => done(null), 4000)),
  ]);
  if (!copies) return await confirmDialog(title, `${about} Can't reach your backup folder, so any copy there is kept.`, "Remove", true) ? { copies: [] } : null;
  if (!copies.length) return await confirmDialog(title, about, "Remove", true) ? { copies } : null;
  const single = copies.length === 1;
  const pick = await choiceDialog(title, `${about} ${one ? "It also has a copy" : copies.length === names.length ? "They also have copies" : `${copies.length} of them also ${single ? "has a copy" : "have copies"}`} in your backup folder. Keep it to bring ${one ? "the mod" : "those mods"} back later from Import. If another PC still has ${one ? "the mod" : "them"}, its next sync makes a new backup.`,
    [["cancel", "Cancel"], ["keep", "Keep backup"], ["delete", "Delete backup too"]], true);
  return pick === "keep" ? { copies: [] } : pick === "delete" ? { copies } : null;
}

/** Delete mods' copies in the backup folder, after removing them here. */
async function deleteCopies(game: Game, names: string[]): Promise<boolean> {
  if (!names.length) return true;
  const errors = await call<string[]>("delete_backup_copies", { key: game.key, names });
  for (const e of errors ?? []) toast(e, "warn");
  return errors?.length === 0;
}

async function removeMod(game: Game, mod: Mod) {
  const ask = await askRemove(game, [mod.name]);
  if (!ask) return;
  const r = await call<Changed>("remove_mod", { key: game.key, name: mod.name });
  if (!r) return;
  applyChange(r);
  if (await deleteCopies(game, ask.copies)) toast(`${mod.name} removed${ask.copies.length ? ", with its backup copy" : ""}`);
  checkSync();
}

async function removeSelected(game: Game) {
  const names = [...selected];
  if (!names.length) return;
  const what = names.length === 1 ? names[0] : `${names.length} mods`;
  const ask = await askRemove(game, names);
  if (!ask) return;
  const r = await call<Changed>("remove_mods", { key: game.key, names });
  if (!r) return;
  selected.clear();
  applyChange(r);
  if (await deleteCopies(game, ask.copies)) toast(`Removed ${what}${ask.copies.length ? `, with ${plural(ask.copies.length, "backup copy", "backup copies")}` : ""}`);
  checkSync();
}

async function chooseInstallFolder(game: Game) {
  const picked = await open({ directory: true, title: `Choose the ${game.name} folder` });
  if (typeof picked !== "string") return;
  await call("set_install_folder", { key: game.key, path: picked });
  await refresh();
  if (game.key === MINECRAFT) loadMinecraft(true);
}

// Drag and drop zips or folders onto the window.
getCurrentWebview().onDragDropEvent(async (event) => {
  const hint = $("drop-hint");
  const game = games.find((g) => g.key === currentKey);
  if (event.payload.type === "enter" || event.payload.type === "over") hint.hidden = !game;
  else if (event.payload.type === "leave") hint.hidden = true;
  else if (event.payload.type === "drop") {
    hint.hidden = true;
    if (game) await addPaths(game, event.payload.paths);
  }
});

type NxmInstalled = { key: string; game: string; name: string; detail: Detail; warnings: string[]; session: boolean };

/// Install what a Nexus "Mod Manager Download" link points at. Links are handled one at a time.
let linkQueue: Promise<void> = Promise.resolve();
/** Nexus's "Add collection" button: show that revision of the collection, with what's installed. */
async function openNexusCollectionLink(url: string) {
  try {
    const c = await invoke<{ key: string; domain: string; id: string; slug: string; revision: number | null; canInstall: boolean }>("nxm_collection", { url });
    const game = games.find((g) => g.key === c.key);
    if (!game) return;
    await selectGame(game.key);
    tab = "collections"; renderMain();
    openCollection(game, {
      source: "nexus", id: c.id, name: c.revision ? `Collection ${c.slug} (revision ${c.revision})` : `Collection ${c.slug}`, author: "", summary: "", image: null, modCount: 0, downloads: 0,
      pageUrl: `https://www.nexusmods.com/games/${c.domain}/collections/${c.slug}`,
    }, c.canInstall);
  } catch (e) { toast(await logError("nexus link", e), "warn"); }
}

function handleNexusLink(url: string) {
  if (/^nxm:\/\/[^/]+\/collections\//i.test(url.trim())) { openNexusCollectionLink(url.trim()); return; }
  linkQueue = linkQueue.then(async () => {
    toast("Downloading from Nexus Mods…");
    const r = await call<NxmInstalled>("handle_nxm", { url });
    if (!r) return;
    tab = "installed";
    await refresh();
    await selectGame(r.key);
    r.warnings.forEach((w) => toast(w, "warn"));
    if (r.session) { toast(`${r.name} is here for the session`); sessionDownload(r.key); return; }
    toast(`${r.name} is installed for ${r.game} and turned on.`);
  });
}
listen<string>("nxm-link", (e) => handleNexusLink(e.payload)).catch(() => {});
listen<string>("modnip-link", (e) => openSharedLink(e.payload)).catch(() => {});

// Mods downloaded by hand, added by the Downloads watcher.
async function downloadsChanged(key: string) {
  if (key !== currentKey) return;
  const d = await invoke<Detail>("get_detail", { key }).catch(() => undefined);
  if (d) { detail = d; renderMain(); document.dispatchEvent(new Event("detail-changed")); }
}
listen<{ key: string; name: string; mod: string; file: string; loadout?: string | null; updated?: boolean }>("download-added", (e) => {
  toast(`${e.payload.updated ? "Updated" : "Added"} ${e.payload.mod} from your Downloads${e.payload.loadout ? ` to “${e.payload.loadout}”` : ""}`); downloadsChanged(e.payload.key); sessionDownload(e.payload.key);
}).catch(() => {});
listen<{ key: string; mod: string; file: string; error: string }>("download-failed", (e) => toast(`${e.payload.mod}: ${e.payload.error}`, "warn")).catch(() => {});
listen<{ file: string }>("download-unmatched", (e) => toast(`${e.payload.file} downloaded, but Modnip doesn't know which mod it is. Use Add zip.`, "warn")).catch(() => {});

$("add-game").addEventListener("click", () => addGameDialog());
$("rescan").addEventListener("click", async () => { await refresh(); await loadIcons(); toast("Games rescanned"); });

function setCollapsed(collapsed: boolean) {
  document.querySelector(".app")!.classList.toggle("collapsed", collapsed);
  const b = $("collapse");
  const label = collapsed ? "Expand sidebar" : "Collapse sidebar";
  b.setAttribute("aria-label", label);
  b.title = label;
  localStorage.setItem("sidebarCollapsed", collapsed ? "1" : "");
}
setCollapsed(localStorage.getItem("sidebarCollapsed") === "1");

/** Drag the sidebar's edge to make the game list wider or narrower; remembered. */
(() => {
  const app = document.querySelector(".app") as HTMLElement;
  const setWidth = (w: number) => {
    const width = Math.round(Math.min(440, Math.max(200, w)));
    app.style.setProperty("--sidebar-width", `${width}px`);
    return width;
  };
  const saved = Number(localStorage.getItem("sidebarWidth"));
  if (saved) setWidth(saved);
  const handle = el("div", { class: "sidebar-resize", role: "separator", "aria-orientation": "vertical", title: "Drag to resize. Double-click to reset." });
  handle.addEventListener("pointerdown", (e) => {
    if (app.classList.contains("collapsed")) return;
    e.preventDefault();
    handle.setPointerCapture(e.pointerId);
    app.classList.add("resizing");
    const move = (ev: PointerEvent) => localStorage.setItem("sidebarWidth", String(setWidth(ev.clientX)));
    const up = () => { app.classList.remove("resizing"); handle.removeEventListener("pointermove", move); handle.removeEventListener("pointerup", up); };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  });
  handle.addEventListener("dblclick", () => { app.style.removeProperty("--sidebar-width"); localStorage.removeItem("sidebarWidth"); });
  document.querySelector(".sidebar")!.append(handle);
})();
// Quiet links at the bottom of the sidebar: report a problem, and Ko-fi.
document.querySelector(".sidebar-footer")!.append(el("div", { class: "footer-links" },
  el("button", { class: "footer-link", type: "button", title: "Report a problem", onClick: () => reportDialog() }, icon(ICONS.flag), el("span", { class: "label" }, "Report a problem")),
  el("button", { class: "footer-link kofi", type: "button", title: "Support Modnip on Ko-fi", onClick: () => call("open_page", { url: "https://ko-fi.com/modnip" }) }, icon(ICONS.heart), el("span", { class: "label" }, "Support")),
));
// Mod updates across all games: shortly after starting, then every 6 hours.
setTimeout(() => refreshAllUpdateCounts(), 10_000);
setInterval(() => refreshAllUpdateCounts(), 6 * 3600_000);

const sortSelect = $("sort") as HTMLSelectElement;
sortSelect.value = sortBy;
sortSelect.addEventListener("change", () => {
  sortBy = sortSelect.value === "recent" ? "recent" : "name";
  localStorage.setItem("sortBy", sortBy);
  renderSidebar();
});
$("collapse").addEventListener("click", () => setCollapsed(!document.querySelector(".app")!.classList.contains("collapsed")));

async function loadIcons() {
  const next = await invoke<Record<string, string>>("get_icons").catch(() => null);
  if (next && JSON.stringify(next) !== JSON.stringify(gameIcons)) { gameIcons = next; renderSidebar(); }
}
$("settings").addEventListener("click", () => openSettings());

// Notice changes made outside the app (a loader installed, mods copied into the folder):
// check when the window comes back into focus, and every few seconds while it's visible.
window.addEventListener("focus", () => { refresh(true); checkSync(); });
setInterval(() => { if (document.visibilityState === "visible") checkSync(); }, 60000);
setInterval(() => { if (document.visibilityState === "visible") refresh(true); }, 4000);

// Updates: checked quietly at start and every few hours. A new version downloads in the
// background; then a small "Update ready" button appears, and it's installed when the
// app closes if it hasn't been already. The channel (stable or nightly) can be switched
// in Settings → About, which says what it would install and asks first. Test builds
// (built by hand) never update by themselves.
type AppUpdate = { version: string };
type Channel = "stable" | "nightly";
let channel: Channel = (localStorage.getItem("channel") as Channel | null) ?? "stable";
getVersion().then((v) => {
  if (!localStorage.getItem("channel")) channel = v.includes("nightly") ? "nightly" : "stable";
  // A nightly that's new here while on Stable was installed by hand (switching in the app sets
  // the channel itself), so follow Nightly rather than an older choice.
  if (v !== localStorage.getItem("lastVersion") && v.includes("nightly") && channel === "stable") {
    channel = "nightly";
    localStorage.setItem("channel", channel);
  }
  localStorage.setItem("lastVersion", v);
}).catch(() => {});
const CHANNEL_NAMES: Record<Channel, string> = { stable: "Stable", nightly: "Nightly" };
let pendingUpdate: AppUpdate | null = null;
let closeToTray = false;

function showUpdateReady(u: AppUpdate) {
  pendingUpdate = u;
  const b = $("update");
  b.hidden = false;
  b.title = `Modnip ${u.version} is ready. Restart to finish updating.`;
  document.dispatchEvent(new Event("update-ready"));
}

const readyNote = (u: AppUpdate) => `Modnip ${u.version} is ready to install.`;

/** Looks for a new version and downloads it. Returns what happened, for Settings → About. */
async function checkForUpdate(): Promise<string> {
  if (pendingUpdate) return readyNote(pendingUpdate);
  if (buildKind === "test") return "Test builds don't update. Pick Stable or Nightly to install a published version.";
  try {
    const u = await invoke<AppUpdate | null>("check_app_update", { channel, switching: false, download: true });
    if (!u) return `You're up to date (${appVersion}, ${CHANNEL_NAMES[channel]}).`;
    showUpdateReady(u);
    return readyNote(u);
  } catch (e) {
    // Offline, or no release yet: the timer tries again later.
    return `Couldn't check for updates: ${e}`;
  }
}

/** Installs the downloaded update and restarts. False when it didn't install. */
async function installUpdate(): Promise<boolean> {
  if (!pendingUpdate) return false;
  const b = $("update") as HTMLButtonElement;
  b.disabled = true;
  b.querySelector(".label")!.textContent = "Updating…";
  try {
    await invoke("install_app_update");
    await relaunch();
    return true;
  } catch (e) {
    // The failed download is used up, so the next check gets it again.
    pendingUpdate = null;
    b.hidden = true;
    b.disabled = false;
    b.querySelector(".label")!.textContent = "Update ready · Restart";
    toast(`The update didn't install: ${await logError("update", e)}`, "error");
    return false;
  }
}

/** Settings → About: what's running, and Stable or Nightly. Switching says which version it
 *  installs and asks first; the channel only changes once that's agreed. */
function channelPicker(): HTMLElement {
  const now = el("p", { class: "muted small channel-now" });
  const result = el("p", { class: "muted small update-result", role: "status" }, "");
  const seg = el("div", { class: "segmented", role: "radiogroup", "aria-label": "Update channel" });
  let working = false;
  const follows = (c: Channel) => buildKind !== "test" && channel === c;
  const draw = () => {
    seg.replaceChildren(...(["stable", "nightly"] as Channel[]).map((c) =>
      el("button", { type: "button", role: "radio", "aria-checked": String(follows(c)), class: follows(c) ? "active" : "", disabled: working, onClick: () => pick(c) }, CHANNEL_NAMES[c])));
    check.disabled = working;
    check.hidden = !!pendingUpdate;
    install.hidden = !pendingUpdate;
    install.disabled = working;
    if (pendingUpdate) install.lastChild!.textContent = `Restart and update to ${pendingUpdate.version}`;
    now.textContent = `You're running ${appVersion}, a ${buildKind} build. ` + (
      buildKind === "test" ? "A test build. It doesn't update by itself."
        : channel === "nightly" ? "You get every nightly, and newer stable versions."
        : buildKind === "nightly" ? "You keep this nightly until a newer stable version is out. Pick Stable again to go back now, or Nightly to keep getting nightlies."
        : "You only get finished versions.");
  };
  const setChannel = (c: Channel) => { channel = c; localStorage.setItem("channel", c); };
  const work = async (what: () => Promise<string>) => {
    working = true; result.textContent = "Checking…"; draw();
    try { result.textContent = await what(); }
    catch (e) { result.textContent = `Couldn't check for updates: ${await logError("update", e)}`; }
    working = false; draw();
  };
  const pick = (c: Channel) => work(async () => {
    const u = await invoke<AppUpdate | null>("check_app_update", { channel: c, switching: true, download: false });
    // Already on that channel's version: only what comes next changes.
    if (!u) { setChannel(c); return `You're on ${CHANNEL_NAMES[c]}, and ${appVersion} is the newest.`; }
    result.textContent = "";
    const kind = u.version.includes("nightly") ? "nightly" : "stable";
    const older = buildKind === "nightly" && kind === "stable" && c === "stable" && u.version !== appVersion.replace(/-.*$/, "");
    const ok = await confirmDialog(`Install ${kind} ${u.version}?`,
      `This installs ${kind} ${u.version} and restarts Modnip. Your mods, loadouts and settings stay.`
      + (older ? " Stable is older, so you lose nightly-only features until the next stable release." : "")
      + (/^0\.11\./.test(u.version) ? ` ${u.version} can't switch back: to return, download a nightly from GitHub.` : "")
      + (kind === "nightly" && buildKind !== "nightly" ? " Nightlies may have more bugs." : ""),
      "Install and restart");
    if (!ok) return "Nothing changed.";
    result.textContent = `Downloading ${u.version}…`;
    const got = await invoke<AppUpdate | null>("check_app_update", { channel: c, switching: true, download: true });
    if (!got) return "That version is gone. Try again.";
    pendingUpdate = got;
    // Saved before installing, since the installer closes Modnip.
    const before = channel;
    setChannel(c);
    // So reinstalling this same nightly by hand later still counts as new here.
    localStorage.removeItem("lastVersion");
    if (await installUpdate()) return `Restarting into ${got.version}…`;
    setChannel(before);
    return `${got.version} didn't install, so nothing changed.`;
  });
  const check = button("Check for updates", ICONS.sync, () => work(checkForUpdate), "button small") as HTMLButtonElement;
  const install = button("Restart and update", ICONS.download, () => work(async () => {
    const version = pendingUpdate?.version;
    result.textContent = `Installing ${version}…`;
    return await installUpdate() ? `Restarting into ${version}…` : `${version} didn't install. Check for updates to try again.`;
  }), "button small primary") as HTMLButtonElement;
  draw();
  if (pendingUpdate) result.textContent = readyNote(pendingUpdate);
  const box = el("div", {}, now, el("div", { class: "row-buttons" }, seg, check, install), result);
  // One found by the timer while Settings is open.
  const found = () => {
    if (!document.querySelector(".settings-layout")) { document.removeEventListener("update-ready", found); return; }
    if (!working) { draw(); if (pendingUpdate) result.textContent = readyNote(pendingUpdate); }
  };
  document.addEventListener("update-ready", found);
  return box;
}

$("update").addEventListener("click", () => installUpdate());
getCurrentWindow().onCloseRequested(async (event) => {
  // With Close to the tray on, Modnip hides the window and keeps running (the update
  // installs on Quit). Cancel here too, or this handler would close the window anyway.
  if (closeToTray) { event.preventDefault(); return; }
  if (!pendingUpdate) return;
  event.preventDefault();
  await installUpdate();
}).catch(() => {});
setTimeout(checkForUpdate, 5000);
setInterval(checkForUpdate, 6 * 60 * 60 * 1000);

// Automatic mod updates for games that have them on: at start and about once an hour.
type AutoUpdated = { key: string; game: string; updated: string[]; failed: string[] };
async function runAutoUpdates() {
  const r = await invoke<AutoUpdated[]>("auto_update_mods").catch(() => null);
  if (!r?.length) return;
  for (const g of r) {
    if (g.updated.length) toast(`Updated ${g.updated.length} ${g.game} mod${g.updated.length === 1 ? "" : "s"}: ${g.updated.join(", ")}`);
    if (g.failed.length) toast(`Couldn't update ${g.failed.join(", ")} for ${g.game}. See Settings → About → Troubleshooting.`, "warn");
  }
  await refresh(true);
  refreshAllUpdateCounts();
}
setTimeout(runAutoUpdates, 20000);
setInterval(runAutoUpdates, 3600_000);

(async () => {
  const settings = await call<Settings>("get_settings");
  hidden = new Set(settings?.hiddenGames ?? []);
  closeToTray = settings?.closeToTray ?? false;
  if (currentKey && hidden.has(currentKey)) currentKey = null;
  await refresh();
  loadIcons();
  checkSession();
  if (settings && !settings.setupDone) welcome(settings);
  else checkSync();
  const link = await call<string | null>("take_pending_link");
  if (link) link.trim().toLowerCase().startsWith("modnip://") ? openSharedLink(link) : handleNexusLink(link);
})();
