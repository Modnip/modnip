# Modnip browser extension

For Chrome, Edge and Firefox. It does two things on Nexus Mods, CurseForge, Thunderstore and Modrinth:

- **Open in Modnip:** a small button in the corner of a mod's page. It opens the mod in Modnip, with its details and an Install button when Modnip can download it. The × hides it on that page.
- **Downloads go to Modnip:** when you download a mod by hand from its page (Nexus's Manual download, or a CurseForge addon whose author only allows downloads from the site), the extension tells Modnip which mod the file is once the download finishes, and Modnip adds it to the right game.

The browser downloads the file as usual, and you click the site's own buttons: the extension never downloads anything itself or skips a site's wait. The first time, your browser asks whether the site may open Modnip.

Both can be turned off from the extension's button in the toolbar.

## Install it (until it's in the stores)

Download or clone this repository, then:

- **Chrome or Edge:** open `chrome://extensions` (or `edge://extensions`), turn on **Developer mode**, choose **Load unpacked**, and pick the `extension` folder.
- **Firefox:** open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on…**, and pick `extension/manifest.json`. Firefox removes temporary add-ons when it closes.

Modnip must be installed and opened at least once, so your browser knows it opens `modnip://` links.

## Privacy

The extension only runs on the four mod sites. It remembers the mod pages you visited in the last 30 minutes, inside your browser, so it can tell which mod a download is. It sends nothing anywhere except the `modnip://` links it opens in Modnip on your own PC: the mod page's address, the downloaded file's name and the mod's name. No analytics.

## How it works

| File | What it does |
| --- | --- |
| `manifest.json` | Manifest V3. Permissions: `downloads` (to see finished downloads) and `storage` (settings and recent mod pages), on the four sites only. |
| `mods.js` | Which mod a page address is: the same rules Modnip uses for mod links. |
| `content.js`, `content.css` | The Open in Modnip button, and opening links for the background script. |
| `background.js` | Matches a finished `.zip` or `.7z` download to the mod page it came from (the download's referrer, or the latest mod page on the same site), then opens `modnip://download?url=…&file=…&name=…`. |
| `popup.html`, `popup.js` | The two settings. |

Modnip handles `modnip://mod?url=<mod page>` (show the mod) and `modnip://download?url=<mod page>&file=<file name>&name=<mod>` (watch the Downloads folder for exactly that file, which only it is matched to).
