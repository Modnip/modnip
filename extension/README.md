# Modnip browser extension

For Chrome, Edge and Firefox. On Nexus Mods, CurseForge, Thunderstore and Modrinth:

- **The Modnip button** in the corner of a mod's page shows whether you have the mod: **Installed · 1.2.0**, or **Update available**. Clicking it opens the mod in Modnip, with its details and an Install button when Modnip can download it. The × hides it on that page.
- **Add to a loadout:** the ▾ next to the button lists your loadouts for that game. Picking one adds the mod to it, installing the mod first if you don't have it (Modnip asks before installing).
- **Badges in lists:** search results, lists and shared loadout pages get a small **✓ In Modnip** or **↑ Update in Modnip** badge next to mods you have.
- **Collections and modpacks:** on a Nexus collection or Modrinth modpack page, **Open collection in Modnip** shows its mods, which ones you have, and installs the missing ones. A Modrinth modpack becomes a loadout set to the pack's Minecraft version and loader.
- **YouTube:** on a video whose description links to mods, **Open N mods as a loadout** reads the video in Modnip, the same as pasting its address under Creators.
- **Downloads go to Modnip:** when you download a mod by hand from its page (Nexus's Manual download, or a CurseForge addon whose author only allows downloads from the site), the extension asks whether to send it to Modnip, which adds it to the right game. Choose **Always** or **Never** for each site; the toolbar button changes that later.

- **Your sites:** add any other mod site (like flightsim.to) in the toolbar button's settings and pick a game. Mods you download from it go to that game in Modnip. (Modnip can't check those for updates.)

The browser downloads the file as usual, and you click the site's own buttons: the extension never downloads anything itself or skips a site's wait. The first time, your browser asks whether the site may open Modnip.

"Installed", badges and the loadout menu need Modnip to be open; without it the button still opens Modnip. Everything can be turned off from the extension's button in the toolbar, which also shows whether Modnip is open.

## Install it (until it's in the stores)

Download or clone this repository, then:

- **Chrome or Edge:** open `chrome://extensions` (or `edge://extensions`), turn on **Developer mode**, choose **Load unpacked**, and pick the `extension` folder. After an update, click the reload arrow on Modnip's card.
- **Firefox:** open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on…**, and pick `extension/manifest.json`. Firefox removes temporary add-ons when it closes.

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
| `badges.js` | The "In Modnip" badges next to links to mods you have. |
| `youtube.js` | The button on YouTube videos with mod links. |
| `background.js` | Asks Modnip's local service about mod pages, and matches a finished `.zip` or `.7z` download to the mod page it came from (the download's referrer, or the latest mod page on the same site), then opens `modnip://download?url=…&file=…&name=…`. |
| `popup.html`, `popup.js` | The settings, per-site download choices, and whether Modnip is open. |

### Modnip's side

- **Local service:** while Modnip runs it answers `POST http://127.0.0.1:47683/v1/lookup` with `{"urls": [...]}` (up to 300 mod pages): for each, the games it belongs to, whether it's installed, its version, whether an update was found, and your loadouts. It only answers requests from browser extensions (by their `Origin`) addressed to `127.0.0.1` or `localhost`, and it can't change anything. `GET /v1/ping` says it's there, and `POST /v1/games` lists the games found on the PC (for your sites).
- **Links:**
  - `modnip://mod?url=<mod page>` shows the mod; add `&loadout=<name>&game=<key>` to add it to that loadout.
  - `modnip://download?url=<mod page>&file=<file name>&name=<mod>` watches the Downloads folder for exactly that file. From one of your sites it's `modnip://download?game=<key>&file=…&name=…` instead.
  - `modnip://collection?url=<collection or modpack page>&name=<name>` opens a Nexus collection or Modrinth modpack.
  - `modnip://video?url=<YouTube video>&mod=<one mod page from it>` reads the video as a loadout (the mod page tells Modnip which game).
