# Modnip browser extension

For Chrome, Edge and Firefox. On Nexus Mods, CurseForge, Thunderstore and Modrinth:

- **The Modnip button** in the corner of a mod's page shows whether you have the mod: **Installed · 1.2.0**, or **Update available**. Clicking it opens the mod in Modnip, with its details and an Install button when Modnip can download it. The × hides it on that page.
- **Add to a loadout:** the ▾ next to the button lists your loadouts for that game. Picking one adds the mod to it, installing the mod first if you don't have it (Modnip asks before installing).
- **Badges in lists:** search results, lists and shared loadout pages get a small **✓ In Modnip** or **↑ Update in Modnip** badge next to mods you have.
- **Collections and modpacks:** on a Nexus collection or Modrinth modpack page, **Open collection in Modnip** shows its mods, which ones you have, and installs the missing ones. A Modrinth modpack becomes a loadout set to the pack's Minecraft version and loader.
- **YouTube:** on a video whose description links to mods, **Open N mods as a loadout** reads the video in Modnip, the same as pasting its address under the + next to Loadout.
- **Downloads go to Modnip:** when you download a mod by hand from its page (Nexus's Manual download, or a CurseForge addon whose author only allows downloads from the site), the extension asks whether to send it to Modnip, which adds it to the right game. Choose **Always** or **Never** for each site; the toolbar button changes that later.

- **flightsim.to, built in:** a download goes to Flight Simulator 2020 or 2024, going by the mod page's 2020 and 2024 badges. When it works with both, you're asked (Game, other game, Both), with **Remember for this mod**.

- **Your sites:** add any other mod site in the toolbar button's settings and pick a game. Mods you download from it go to that game in Modnip. For a site with mods for several games, add it again with each game: the browser asks to let the extension work on that site, so it can ask on the page which game a download is for (otherwise Modnip asks). Modnip can't check these mods for updates.

- **Updates:** the toolbar menu shows the extension's version, and **Update** when Modnip knows of a newer one. Installed from a browser's store, it updates by itself and says so there. From a zip, download the zip from the latest release, replace the folder, and click the reload arrow on its card. Then refresh pages that were already open.

The browser downloads the file as usual, and you click the site's own buttons: the extension never downloads anything itself or skips a site's wait. The first time, your browser asks whether the site may open Modnip.

"Installed", badges and the loadout menu need Modnip to be open; without it the button still opens Modnip. Everything can be turned off from the extension's button in the toolbar, which also shows whether Modnip is open.

## Install it (until it's in the stores)

Each Modnip release has a zip for each browser: `Modnip-extension-chrome-<version>.zip`, `…-edge-…` and `…-firefox-…`.

- **Chrome or Edge:** unzip yours, open `chrome://extensions` (or `edge://extensions`), turn on **Developer mode**, choose **Load unpacked**, and pick the unzipped folder. After an update, click the reload arrow on Modnip's card.
- **Firefox (140 or newer):** open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on…**, and pick the Firefox zip. Firefox removes temporary add-ons when it closes. If the extension's menu says Firefox needs your OK, click **Allow on mod sites**.

From the code, `extension/` itself loads in all three browsers. `node scripts/build-extension.mjs` writes the three store-ready versions to `dist-extension/` (a folder and a zip each): Chrome and Edge get a service worker, and Firefox gets background scripts, its add-on id (`extension@modnip.app`) and a statement of the data it uses: browsing activity, website content and website activity (mod page addresses, names and links from those pages, and finished mod downloads, which go to Modnip on your PC and nowhere else). Keep `description` in `manifest.json` to 132 characters: Chrome refuses longer ones, and the script checks.

Modnip must be installed and opened at least once, so your browser knows it opens `modnip://` links.

## Privacy

The extension runs on the four mod sites, on YouTube video pages (only to read the description's links), and on Modnip's shared loadout pages. It remembers the mod pages you visited in the last 30 minutes, inside your browser, so it can tell which mod a download is.

It only talks to Modnip on your own PC: `modnip://` links it opens, and questions to Modnip's local service at `127.0.0.1:47683` ("is this mod installed?"), which sends the addresses of mod pages you're looking at. Nothing goes anywhere else. No analytics.

## How it works

| File | What it does |
| --- | --- |
| `manifest.json` | Manifest V3. Permissions: `downloads` (to see finished downloads) and `storage` (settings and recent mod pages), on the four sites and Modnip's local service only. |
| `mods.js` | Which mod or collection a page address is: the same rules Modnip uses for mod links. |
| `content.js`, `content.css` | The Modnip button and loadout menu, the collection button, the "send to Modnip?" question, and opening links for the background script. |
| `ui.js` | Puts the button, its menu and the questions in their own shadow root, so a site's styles can't stretch or restyle them. |
| `badges.js` | The "In Modnip" badges next to links to mods you have. |
| `youtube.js` | The button on YouTube videos with mod links. |
| `background.js` | Asks Modnip's local service about mod pages, and matches a finished `.zip` or `.7z` download to the mod page it came from (the download's referrer, or the latest mod page on the same site), then opens `modnip://download?url=…&file=…&name=…`. |
| `sites.js` | On flightsim.to and sites you add with several games: reads which game a mod page says it works with, or asks which game a download is for. |
| `popup.html`, `popup.js` | The settings, per-site download choices, your sites, the extension's version and updates, and whether Modnip is open. |

### Modnip's side

- **Local service:** while Modnip runs it answers `POST http://127.0.0.1:47683/v1/lookup` with `{"urls": [...]}` (up to 300 mod pages): for each, the games it belongs to, whether it's installed, its version, whether an update was found, and your loadouts. It only answers requests from browser extensions (by their `Origin`) addressed to `127.0.0.1` or `localhost`, and it can't change anything. Each request carries the extension's version in `X-Modnip-Extension`, shown in Settings → Browser extension. `GET /v1/ping` says it's there and which extension version is newest (`extensionLatest`), and `POST /v1/games` lists the games found on the PC (for your sites).
- **Links:**
  - `modnip://mod?url=<mod page>` shows the mod; add `&loadout=<name>&game=<key>` to add it to that loadout.
  - `modnip://download?url=<mod page>&file=<file name>&name=<mod>` watches the Downloads folder for exactly that file. From one of your sites it's `modnip://download?game=<key>&file=…&name=…` instead; `game` can list several (`msfs2020,msfs2024`), and Modnip asks which.
  - `modnip://collection?url=<collection or modpack page>&name=<name>` opens a Nexus collection or Modrinth modpack.
  - `modnip://video?url=<YouTube video>&mod=<one mod page from it>` reads the video as a loadout (the mod page tells Modnip which game).
