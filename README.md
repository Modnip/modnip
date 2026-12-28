# Modnip

One app for managing mods across Steam games, World of Warcraft addons and Flight Simulator, for Windows. Built with [Tauri](https://tauri.app): a Rust backend with a web-based interface, about 5 MB to install.

Modnip is in **beta**: it works, but expect rough edges. Please use **Report a problem** in the app when something goes wrong.

![Modnip showing World of Warcraft: Forever](docs/screenshot.png)

## Games

| Game | Store | Mod loader | Mods go into |
|---|---|---|---|
| Stardew Valley | Steam | SMAPI | `Mods` |
| Hollow Knight | Steam | | `hollow_knight_Data\Managed\Mods` |
| Hollow Knight: Silksong | Steam | BepInEx (can be installed for you) | `BepInEx\plugins` |
| Valheim | Steam | BepInEx (can be installed for you) | `BepInEx\plugins` |
| Railroader | Steam | Unity Mod Manager (can be set up for you) | `Mods` |
| Beat Saber (beta) | Steam | | `Beat Saber_Data\CustomLevels` (songs) |
| Hogwarts Legacy (beta) | Steam | | `Phoenix\Content\Paks\~mods` |
| Baldur's Gate 3 (beta) | Steam | Script Extender (only some mods need it; can be installed for you, from GitHub) | `%LOCALAPPDATA%\Larian Studios\Baldur's Gate 3\Mods` |
| Farming Simulator 22 | Steam | | `Documents\My Games\FarmingSimulator2022\mods` |
| Flight Simulator 2020 | Steam | | `Community` |
| Flight Simulator 2024 | Steam | | `Community` |
| World of Warcraft | Battle.net | | `_retail_\Interface\AddOns` |
| World of Warcraft: Forever | Battle.net | | `_forever_\Interface\AddOns` |
| Halo: Combat Evolved (2003 PC, beta) | PC disc | HaloCEVR (can be installed for you, from GitHub) | the game folder |
| Freelancer (beta) | PC disc | None (Freelancer Mod Manager optional) | The game's own files, with the originals kept |
| Minecraft: Java Edition (beta) | Minecraft Launcher | Fabric, NeoForge, Forge or Quilt (all four can be installed for you) | `.minecraft\mods` |

The sidebar lists the games you have installed. **Add a game** lists every supported game (with a search box), including ones that aren't installed, and lets you add any other game by hand. A game you uninstall, open from Add a game or added by hand is listed under **Not installed** until you remove it (the ✕ beside it, or right-click); its mods and loadouts are kept.

**Right-click** a game, a mod, a search result or the loadout in use for a menu: play, update, favorites, settings and folders for a game; on or off, add to a loadout, details, folder, page and remove for a mod (or for all the selected ones).

Any game's mods folder can be changed in that game's settings.

## What it does

- Finds your Steam games automatically, including extra Steam library drives, and shows their Steam artwork and logo. Finds World of Warcraft and WoW Forever through Battle.net and shows Blizzard artwork.
- **Your own artwork:** a game's settings (with its icon beside the title) change its icon, hero image (the wide picture at the top) and logo, each with **Reset** to go back. Use a picture from your PC, or pick one from [SteamGridDB](https://www.steamgriddb.com) with your own free API key (Settings → Mod sites, or right in the picker); search for another game when the match is wrong. Works for games added by hand too. Icons become 16-bit sprites like the rest, and also take .ico files; hero images and logos also take WebP and GIF. Your choices stay on your PC and, if you use one, in your backup folder: loadouts you share carry the game's usual icon.
- **Play** starts the game through Steam or Battle.net.
- Keeps each game's mods in one folder. Add mods from a .zip or .7z file or a folder (Add zip opens in your Downloads folder), drag them onto the window, or search and install them from the Browse mods tab.
- Nexus's **Mod Manager Download** button can install straight into Modnip, for free and Premium accounts alike. Turn it on in Settings → Mod sites; it needs your Nexus API key. Only one app can own these links, so Modnip remembers the app that had them (such as Vortex) and gives them back when you turn it off or uninstall.
- Turning a mod on links it into the game's mods folder with a folder junction, so each mod lives in one place. Turning it off removes only the link. WoW addon downloads with several addon folders get one link per folder.
- Loadouts (called presets before 0.11): save the mods that are on under a name, and switch between loadouts in one click. The Installed list shows the loadout in use's mods (plus any turned on since), and **Show all mods** brings back the rest. The pencil next to a loadout renames it and changes which mods it turns on. Click a loadout's icon to change it: one of Modnip's avatars, or your own picture made into pixel art. It's backed up with the loadout, but loadouts you share carry the game's icon.
- Top mods: each game's most popular mods on each site, without searching.
- Collections: popular Nexus collections and Thunderstore modpacks. See exactly which mods and versions are in one, which you already have, and install the missing ones in one go (Thunderstore always; Nexus with a Premium key). Afterwards the collection can be saved as a loadout, and **Save as loadout** saves the mods of it you already have.
  - **Nexus's "Add collection" button** opens that exact revision in Modnip, when Modnip opens Nexus links (Settings → Mod sites).
  - **Open a collection file…** reads a collection's recipe: the `collection_….7z` Vortex downloads (in `%APPDATA%\Vortex\downloads\<game>`), or a `collection.json`. It lists every mod with its exact file, which ones you have, and installs the missing ones (with Premium) or links to them.
- Creator loadouts: the **Creators** tab (shown only for games that have some) lists creators with mod lists for the game, from the shared [Creator Loadouts](https://github.com/Modnip/creator-loadouts) list on GitHub, which updates without an app update. Creator loadouts are made by Modnip, or sent in by verified creators and approved first. To become one, sign in with Discord and press **Become a creator** in Settings → Profile: Discord confirms your YouTube or Twitch channel, or you put a code in its description. Then the star in **Your shared links** sends in a loadout. Shows once modnip.app has signups turned on.
- Uploaded mods: signed in with Discord, **Upload a mod** in Settings → Profile sends in a .zip for approval. Each is scanned, then approved by a person, and shows in the game's **Uploaded** tab (only for games that have some). Only file types without programs or code libraries are taken, so no .dll or .jar. Files are on GitHub, and Modnip installs one only if it's exactly the file that was approved. You can update or take down your own, and report others; if one is taken down for a reason, Modnip tells people who have it. Not open yet: `REPO` in `src-tauri/src/community.rs` is empty until the GitHub repo for it exists. Each creator has a page with a short bio, their channel and links, and their loadouts. Only mod links are kept, with the creator credited and the video linked; never the description itself.
- Your own loadout from a video: the **+** next to Loadout reads a YouTube link (or a pasted description), finds its Nexus Mods, CurseForge and Thunderstore links with their headings, and shows which mods Modnip can install, which you have, and which need downloading by hand. Name it, install the mods, and it's saved as one of your loadouts.
- Loadouts shown like collections: creator and shared loadouts, Modrinth modpacks open with a header, a card for each mod (its icon, summary, downloads, likes, last update and the site's categories), **All / Mods / Resource packs / Data packs / Shaders** tabs on Minecraft, and a side panel with the description and **Curated by**: the creator, your display name, or the sharer's name ("Modnip" when they haven't set one).
- The loadout in use shows above its mods: its description (add or edit it there), how many mods, **Curated by**, and **Share**. Mod rows show each mod's icon and summary from its site.
- Profile (Settings → Profile, with Sign in with Discord at the top): a display name and picture, shown as Curated by on your loadouts. Click the picture for a small box to choose your own (it stays on your PC), remove it, or pick one of Modnip's avatars: Parsnip, Pip, Hoot, Nigel and Bolt in every theme's colours (those are tiny, so they're shared along with your name).
- **Sign in with Discord** (Settings → Profile, at the top): sign-in happens in your browser on modnip.app, which comes back to Modnip through a `modnip://signin` link. Modnip only gets your Discord ID, name and picture, never email, servers or messages. While signed in, your Discord name and picture show on your profile card and on loadouts you share, and the display name and picture options are hidden; About you and the cover can still be changed. The session is kept with the API keys, encrypted. **Sign out** ends it, and **Delete account** removes your modnip.app account and public profile, and takes your name and picture off loadouts you shared.
- Profile card: when you're signed in with Discord, the bottom of the sidebar shows you (with the settings cog beside you) instead of the Settings button. Settings → Profile → **Show my profile card in the sidebar** hides it, or turns it on without Discord once you've set a name or picture. Without either, nothing changes, and Modnip never asks you to make a profile. Clicking you opens a card with a cover (yours, or by default the grass field from the welcome screen: day in light mode, night in dark), your picture, name, a line about you, badges (Nightly tester, Sharer, Collector, Multi-modder, Blockhead), the game you're playing and its loadout, your game collection (click one to open it), your modding in numbers, **Edit profile** and **My loadouts**. It's all worked out on your PC; nothing is sent anywhere. Clicking the cover or picture opens Settings → Profile, where both can be changed; pictures and covers can be animated (GIF, animated PNG or WebP; up to 2 MB for a picture and 6 MB for a cover). Still ones are resized: pictures to 128 × 128, covers to at most 1200 px wide.
- Shared loadouts carry their description, the game's icon and the sharer's name (and avatar, when it's a Modnip one), shown on the share page; Thunderstore mods get their icons and summaries there too.
- Share a loadout: the **Share** button next to a loadout makes a link (or a .modnip-loadout file) for a friend. **Copy for Discord** copies a ready-to-paste message with the link and brings Discord up, if it's installed. The link is short, like `modnip.app/l/EgswHD7y`, and shows a preview with the loadout's name, game and mods in Discord, iMessage and other apps. It opens a page on modnip.app listing the loadout's mods with an **Open in Modnip** button, and the same page can be embedded on a website as a small widget. Opening it in Modnip (or pasting the link, or opening the file, with the **+** next to Loadout) shows the loadout's mods to review, and they install them from their own sites: no mod files are sent. It's saved as their own loadout, marked "shared" in the list, and only for them. To keep the link short, the loadout's name and mod list are stored on modnip.app (nothing else: no account or address). If modnip.app can't be reached, Share gives a long link that holds the whole loadout instead, and long links keep working. Creator loadouts, by contrast, come from Modnip's own list and stay up to date for everyone. Mods added from a zip or folder are left out, since they have no site to download from.
- **Post to Discord** (in Share): posts the loadout to a Discord channel as a card with its description, its mods and an **Open in Modnip** link. Paste the channel's webhook once in Settings → Discord channel (you need the Manage Webhooks permission in that server). It's kept with the API keys, encrypted, and never shown again or written to the log. Modnip only posts when you press the button, and names in a loadout never ping anyone.
- **Your shared links** (Settings → Profile, signed in with Discord): the loadouts you've shared while signed in, in one list. Copy or open a link, change its name, description or mods (from any of your loadouts for that game) while the link stays the same, or delete it so the link stops working.
- **Public profile page** (off unless you turn it on, in Settings → Profile while signed in with Discord): `modnip.app/u/<your Discord username>` shows your Discord name, username and picture, your About you line and the loadouts you've shared while signed in. Edit one in Your shared links to keep it off the page. With it on, **Curated by** links to it on your shared loadouts, on modnip.app and in Modnip. You can add socials, and show your profile card's badges, game collection and totals, each off until you turn it on.
- **Play with friends** (signed in with Discord): start a mod session from a game's page, and Modnip copies a link (`modnip.app/s/…`) to paste into Discord. Friends who open it see what would change first (install, change to your version, turn off extras), then **Join and sync** gets the same mods in the same versions. It goes into a separate session loadout: a mod they have in another version is installed beside theirs, and their own mods come back when they leave. Everyone sees who's ready, checked against the installed files (settings files don't count), and when you change your mods your friends are asked to sync again. Mods come straight from the host's PC, from every site and ones added from a zip or folder, so **Sync** is all a friend presses. When the host's PC can't send one, Modnip downloads it from its site instead where it can (Nexus needs Premium for that; otherwise **Open page** opens the right version and Modnip adds it when the download finishes). Sessions last 24 hours, for up to 64 people and 400 mods, and you can be in one at a time. The host can remove someone with the **×** by their name: they stop getting files, and the link doesn't let them back into that session. modnip.app keeps the mod list and who's in it.
- **Sending mods** (in a session you host, on from the start): mods go straight from your PC to your friends', encrypted, while Modnip is open (through a relay server that can't read them when the PCs can't reach each other; otherwise your PCs can see each other's IP address). Nexus mods are only sent after you tick that you have permission from their authors, and ones you add later need it again; until then friends get them from Nexus. Settings files are never sent, so a mod from another site that has .ini or .cfg files is downloaded from its site instead, to arrive whole. When sending a mod that has to come from you is slow (under 1 MB/s with more than a minute to go) or fails, you're offered **Keep a temporary copy** on modnip.app (up to 2 GB a session, only for people in it, deleted when the session ends and after 24 hours at the latest). modnip.app stops keeping copies before it runs out of free storage; PC to PC goes on. **Sending mods → Stop sending** turns it off. Modnip only adds files with the hash the session names.
- Mods you download by hand: when a mod can only be downloaded on its site (Nexus without Premium, or authors who only allow their own site), Modnip offers to watch your Downloads folder for 30 minutes and adds the mod to the game as soon as the download finishes, remembering which mod it is so update checks work. Ask each time, always, or never, in Settings → General.
- Remembers where each installed mod came from and its version, and shows the version in the mod list.
- Click a mod's name for its details: the site's title, author, picture and summary, installed and newest version, when it was added, its files and size, and buttons to open its folder or its page.
- Dependencies: the details show what a mod needs and whether you have it. Missing mods can be installed in one click (or opened on their site), and a mod that's missing something gets a **needs** tag in the list.
- Mod updates: mods installed from Nexus, Thunderstore or CurseForge are checked for newer versions when the app starts, every 6 hours and when you open a game. Mods with one show an **Update** button that swaps in the new version and keeps it on or off as it was; the sidebar shows a count per game. When more than one mod can be updated, **Update all** above the list does them one after another. Nexus free accounts get a link to the mod's Files page instead, as Nexus only allows Premium accounts to download from apps. Mods added from your own zips or folders can't be checked.
- **Automatic mod updates** (off by default, per game, in the game's settings): Modnip installs new versions of that game's mods by itself when it starts and about once an hour. It asks first, warning that a new version can change how a mod works or break a save. It never updates while the game is running: it checks before each mod, and tries again later. Mods that can only be downloaded on the site's page are left for you.
- Select several mods (or all) and remove them at once. **Turn all off** (or **Turn all on**) switches every mod of a game in one click.
- Never deletes a mod unless you remove it, and never touches a real folder that's in the way.
- **Import** (above the mod list, always there) brings in mods you already have:
  - **From Vortex:** copies the mods in Vortex's staging folder (found automatically, or choose it), reading the Nexus mod id and version from each folder's name. Vortex isn't changed. If Vortex has mods deployed in the game, Modnip says to Purge them in Vortex first.
  - **Vortex collections:** collections Vortex downloaded or installed are listed in Import, and after importing from Vortex, Modnip offers to save each as a loadout of its mods you imported. A collection's own folder in Vortex is its recipe, not a mod, so it isn't imported as one.
  - **From the CurseForge app (Minecraft):** lists the app's profiles that have mods, and copies the ones you tick, kept for the profile's Minecraft version and loader. Which mod each file is comes from the app's own list, so update checks work. The profile isn't changed, and the mods start turned off. Tried with a made-up profile, not yet with the real app.
  - **From the game's folder:** mods the CurseForge app (or you) put straight into the game's mods folder. Modnip moves them into its own folder, links them back and turns them on, so the game sees the same files. The originals go to a backup folder in Modnip's data, not the bin. When the import finishes, Modnip shows the backup's size and offers **Delete backup** once you've checked the game works (also in Settings → Folders, which counts backups from earlier imports too). Where each came from is read from its files: a WoW addon's .toc (its CurseForge project, with all of a project's folders kept together), a Stardew mod's manifest.json (its Nexus update key), or a Thunderstore-style folder.
- **Halo: Combat Evolved** shows a "Get Halo ready for VR" checklist: Halo PC found (not Custom Edition), the 1.0.10 patch, not installed in Program Files, SteamVR, HaloCEVR, and optionally Chimera. Each step that isn't done has a button to fix it. Modnip can install HaloCEVR and Chimera for you, and sets Chimera up the way HaloCEVR needs (font override off, recommended settings in `chimera_preferences.txt`). Modnip doesn't supply the game itself: it has to be the original 2003 PC edition.
- **Play in VR** brings Halo's window to the front once it opens, since HaloCEVR's menus only take input while Halo is the active window on the desktop.
- **Halo, one click at a time:** the checklist downloads and runs Bungie's official 1.0.10 patch (checked against the exact file first), installs HaloCEVR, and can move Halo out of Program Files to a folder like `C:\Games\Halo` (copying it, then repointing Halo's registry entry and shortcuts and removing the old copy, with one Windows prompt). HaloCEVR and Chimera show when a newer version is out, including a HaloCEVR you installed yourself.
- **Play in VR or on the monitor:** once HaloCEVR is installed, Halo's page has both buttons. Play on monitor renames HaloCEVR's `d3d9.dll` (as its guide suggests) so Halo starts normally, Play in VR puts it back, and the HaloCEVR pill shows "VR off" in between. Installing Chimera keeps Halo's own `Strings.dll` as `strings-old.dll`, as Chimera's guide asks, so it can be uninstalled by renaming it back.
- **Hogwarts Legacy** (beta): .pak mods from Nexus are linked into the game's `~mods` folder. UE4SS (Lua) mods and replacement movies still have to be installed by hand, and Modnip says so when you turn one on. Mods that change looks and were made before the game's January 30, 2025 patch can stop it from starting.
- **Hogwarts Legacy in VR** (beta, Windows): **Install the VR mod** on the game's page downloads [jbusfield's first-person VR mod](https://github.com/jbusfield/HL_UEVR) from GitHub, with [UEVR](https://github.com/praydog/UEVR) and the mod's own launcher. They're kept in Modnip's data folder (`tools\hogwarts-legacy-vr`), not the game's. Play then becomes **Play in VR**, which has that launcher start the game through Steam and bring VR on, or **Play on monitor**, the normal game. The checklist shows which VR software (OpenXR runtime) your PC uses, says when an antivirus has removed one of UEVR's files, and offers newer versions of the mod. The launcher puts the mod's settings in `%APPDATA%\UnrealVRMod\HogwartsLegacy`, which stays after Modnip is uninstalled.
- **Baldur's Gate 3** (beta, Patch 7 and later): turning a mod on puts its .pak file in the game's Mods folder and adds it to the game's own mod list, `modsettings.lsx`, using the ID, name and version read from inside the .pak. Mods go after the ones they need, and otherwise in the order you turned them on. Mods from the in-game mod manager (or another mod manager) keep their files, entries and order. Modnip says when a mod needs another one that isn't on, or the Script Extender. Add mods as .zip, .7z or .pak. While the game is running nothing is changed; **Play** puts your changes in first. Mods without a .pak (loose files, or DLLs for the `bin` folder) still have to be installed by hand, and Modnip says so.
- **Baldur's Gate 3 Script Extender:** installed in one click from [its GitHub releases](https://github.com/Norbyte/bg3se/releases). It's one file, `DWrite.dll`, in the game's `bin` folder, which stays there after Modnip is uninstalled. It updates itself when the game starts, and Modnip shows the version it has. On Linux, Modnip shows the Steam launch option it needs.
- **Minecraft: Java Edition** (beta), with mods from Modrinth and CurseForge. A Minecraft mod is made for one Minecraft version and one mod loader, so a bar above the tabs shows what you play, like **Minecraft 1.21.4 with Fabric**, whether it's ready, and what to pick in the launcher. **Get it ready** does everything that's missing in one go (adds the mod loader to the Minecraft Launcher and downloads your mods' files for that version), and **Change** lists what's on this PC and any other version (Minecraft releases from Modrinth's list). Browse mods, Top mods, installs and update checks follow it. Each mod keeps a file for every version you use (`<mod>\1.21.4-fabric\<file>.jar` in Modnip's folder), so switching versions only swaps which files are in the game, and switching back needs no downloads; a mod with no file for the version you're on is marked **not for 1.21.4** and stays out of the game until you download one. Those fold away at the end of the list under **Not for 1.21.4 with Fabric**. After a switch Modnip offers to get the new version ready. Installing a mod also installs the mods it needs (Fabric API, for example). A loadout remembers its Minecraft version and loader and switches to them when you pick it. Modnip installs any of the four loaders for you as a new launcher installation called, for example, "Fabric 1.21.4" (with a one-time backup of the launcher's profiles file). Fabric and Quilt are added the way their own installers do. For Forge and NeoForge, Modnip downloads the official installer: Forge before Minecraft 1.13 (like 1.7.10) is set up directly, and newer versions run the installer with the Java the Minecraft Launcher downloaded, which takes a minute or two. Minecraft only loads .jar files sitting directly in its mods folder, so Modnip puts files there rather than folder links: hard links where Windows allows them (same drive), otherwise copies, and it remembers each one's size and date, so it only ever removes files it put there and still unchanged. Jars you put in the mods folder yourself are left alone. **Play** opens the Minecraft Launcher, where you choose the installation for your version. Modnip finds `.minecraft` automatically (`%APPDATA%\.minecraft`, or `~/.minecraft` and the Flatpak launcher's folder on Linux); a folder Modnip doesn't find can be chosen in the game's settings.
- **Minecraft in VR** (beta), with [Vivecraft](https://www.vivecraft.org/): **More → Play in VR** on the Minecraft page opens a checklist like Halo's: a Minecraft version Vivecraft works on, the mod loader, Vivecraft, SteamVR, and optionally Sodium for speed. **Set up for VR** does the parts Modnip can in one go: it switches to the newest version Vivecraft has a file for when yours has none (new Minecraft releases often don't at first), adds the loader to the Minecraft Launcher, and installs Vivecraft from Modrinth. In a Prism or CurseForge instance the version stays that launcher's to change, and the checklist says so. It also warns when the game's folder has letters SteamVR can't read. Once Vivecraft is on, Play becomes **Play in VR** or **Play on monitor**: Modnip sets `vrEnabled` in Vivecraft's own `config\vivecraft-client-config.json` (and `rememberVr` for VR), leaves its other settings alone, and opens the launcher as usual.
- **Minecraft installs and instances:** the Minecraft page shows which is in use, and **Change** lists the Minecraft Launcher's installations (those with a mod loader, or a game folder of their own), Prism Launcher's instances and the CurseForge app's profiles, each with its version and loader. They're found from the launchers' own files, which Modnip only reads, including a moved instances folder. Each folder keeps its own mods on, version and loadout, so switching leaves the others' files in place, and an instance used for the first time starts with none of Modnip's mods on. The mods already in an instance stay there: Modnip only removes files it put there. Updating or removing a mod in Modnip reaches every instance it's on in. An instance's version is set in its launcher, and Modnip follows it. **Play** starts a Prism instance directly, and opens the CurseForge app for one of its profiles. Portable copies of Prism aren't found by themselves.
- **Find a version for all mods:** not every mod has a file for every Minecraft version. On a loadout being added (a creator or shared loadout, or a modpack) and under **Change** on the Minecraft page (**Find the newest version all my mods work on**), Modnip checks which Minecraft versions and loaders each mod has files for, on Modrinth and CurseForge, and lists the newest versions that the most mods work on, with the mods that don't. Picking one switches to it, or looks the loadout's mods up again for it.
- **Resource packs, shaders and data packs:** Minecraft's Browse mods and Top mods have **Mods**, **Resource packs**, **Data packs** and **Shaders** tabs, for Modrinth and CurseForge. A data pack belongs to one world, so Modnip asks which (from `.minecraft\saves`) and puts it in that world's `datapacks` folder; picking one in the Data packs tab installs the data pack even when the project is also a mod. Resource packs go in `.minecraft\resourcepacks` and shaders in `.minecraft\shaderpacks`, turned on and off like mods and kept per Minecraft version. A pack made for another version is still used if there's none for yours, since Minecraft loads it anyway. Shaders need Iris (Fabric or Quilt) or Oculus (Forge, NeoForge), which install like any other mod. Once there's more than one type, the Installed tab can show **All** or one type at a time, with how many of each, and every pack and shader is tagged. They're only for players' games, so server exports leave them out (data packs too, since they live in the world).
- **Adding Minecraft files by hand:** **Add file** (or dropping files on the window) keeps them as they are: a .jar is a mod for the chosen Minecraft version, and a .zip is sorted by what's inside it (`shaders/` for a shader, `pack.mcmeta` with `data/` for a data pack, `pack.mcmeta` for a resource pack). When Modnip can't tell, it asks. Packs added by hand work for every version.
- **Client or server:** Minecraft mods show where they're needed, as Modrinth says: **Client** (only the player's game), **Server**, **Client + server** (friends joining need it too) or **Either**.
- **Set up a server** (under **More** on the Minecraft page) takes a loadout, or the mods that are on, and leaves out the mods only players need. It lists the mods friends need too, and gives the server's mods three ways: **Copy to a folder…** (like the server's `mods` folder on a NAS share), **Save as zip…**, or a **Docker Compose file** for the itzg/minecraft-server image that downloads the same mods from Modrinth, at the same versions, each time the server starts.
- **Browser extension** (in `extension/`, for Chrome, Edge and Firefox; `node scripts/build-extension.mjs` builds each browser's version), on Nexus Mods, CurseForge, Thunderstore and Modrinth:
  - a button on mod pages that shows **Installed** or **Update available**, opens the mod in Modnip, and adds it to one of your loadouts
  - **In Modnip** badges next to mods you have in search results, lists and shared loadout pages
  - **Open collection in Modnip** on Nexus collections and Modrinth modpacks, and **Open as a loadout** on YouTube videos that link to mods
  - mods you download by hand are sent to Modnip, which adds them to the right game, or updates the copy you already have; it asks the first time for each site, with Always and Never
  - **flightsim.to** is built in for Flight Simulator 2020 and 2024: the extension reads the mod page's 2020 and 2024 badges and sends the download to the game it works with, or asks (with Both) when it works with both. **Remember for this mod** skips the question next time.
  - **Your sites:** add any other site in the extension's settings and pick a game: mods you download from it go to that game. Add it again with another game for a site with mods for several games, and you're asked which one on the page (or in Modnip, if the browser isn't allowed to show it there). Modnip can't check those mods for updates.
  - **Settings → Browser extension** in Modnip shows whether it's connected and its version, says when a newer extension is out, links to the download (a zip for Chrome, Edge and Firefox on each release), and can turn off the service it uses to see your mods. The extension's own menu shows its version and **Update** when there's a newer one.

  The browser downloads files as usual; the extension never skips a site's wait. It talks only to Modnip on your PC, through a small read-only service that answers only the extension. See [extension/README.md](extension/README.md).
- **Beat Saber** (beta) songs from [BeatSaver](https://beatsaver.com): **Browse songs** searches by song, artist or mapper (or paste a BeatSaver link or a `!bsr` code), and **Top songs** lists the best rated ones that need no mods. Press the button on a song's cover to hear a short preview, and pick difficulties (Easy to Expert+) to see only songs that have one of them. **Play in VR** checks for a headset before it starts the game. Each song shows its length, speed, difficulties and mapper, and installs into the game's own `CustomLevels` folder, where Beat Saber plays custom songs without any mods. Songs turn on and off, go in loadouts and get updates when their mapper publishes a new version, like mods do. A map that needs a mod (Noodle Extensions, Mapping Extensions or Vivify) says so; Modnip doesn't install Beat Saber mods yet. **Import** takes in songs already in `CustomLevels`, and recognises the ones named the way BeatSaver names them.
- **Freelancer** (beta) works without Freelancer Mod Manager (FLMM). The game has no mods folder, so Modnip changes its own files: it copies a mod's files in, makes the .ini edits in its `script.xml`, and builds the .dll that holds its in-game names and descriptions. Each file's original is kept in the game's `Modnip originals` folder and goes back when no mod needs it changed.
  - The game's page lists the mods that are on, with each one's options and their order. When two mods change the same thing, the lower one wins, and Modnip says so when a mod replaces a file another one changes.
  - **Add a separate copy** makes a clean copy of the game with its own sidebar entry and mods, for big conversions like Discovery, Crossfire and HD Edition, or adds a Freelancer folder you already have. Saved games are shared between copies.
  - Mods can be .flmod, .zip, .7z or a folder (a .flmod that's a RAR inside has to be unpacked first). Browse mods searches Nexus, the Mod site menu also opens The Starport and ModDB, and Import copies mods from FLMM.
  - If FLMM has mods on, deactivate them there first. Anyone already using Modnip with FLMM stays on it until they choose **Let Modnip do it** on the game's page, and can switch back in the game's settings.
- The folder a game loads mods from can be changed in its settings (and changed back to the one Modnip finds).
- Games in Program Files (older disc games like Halo and Freelancer, and Freelancer Mod Manager) can't normally be written to. **Allow Modnip to write here** on the game's page asks Windows once (an admin prompt) to let your account change that folder, so Modnip can link mods and install loaders there.
- **Add a game** (bottom of the sidebar): every game Modnip supports, searchable, marked "In your sidebar" or "Not installed". Picking one that isn't installed opens its page to see what it needs or point Modnip at its folder. **Add a game by hand…** covers games Modnip doesn't know: its folder, the folder it loads mods from, and optionally its .exe for Play. Games added this way can be removed in their settings; their mods are turned off and kept.
- Shows the mod loader at the top right: SMAPI for Stardew Valley, BepInEx for Silksong and Valheim, Unity Mod Manager for Railroader, with its version when found and a link to get it when it's missing. When a newer loader is out, the pill shows **Update** (BepInEx updates in place; SMAPI opens its download page, and Unity Mod Manager is updated from the zip you download from Nexus).
- **Get Railroader ready for mods** on Railroader's page checks the game, its folder and Unity Mod Manager, with a button for each step that isn't done. **Set up Unity Mod Manager** downloads it from its author's Dropbox (or takes the zip you got from Nexus) and puts its files where its own installer's DoorstopProxy method does. The checklist notices when a game update stops Unity Mod Manager starting with the game, shows whether it has run, and names mods made for Railloader, which Unity Mod Manager can't load. These files stay in the game's folder after Modnip is uninstalled.
- BepInEx can be installed for you, from the box above the mod list in Valheim and Silksong or the pill at the top right: Modnip downloads the right pack from Thunderstore and puts it next to the game's .exe, keeping any BepInEx settings you already have. It warns first that these files stay in the game's folder after Modnip is uninstalled. Or follow the step-by-step instructions to install it yourself.
- Notices changes made outside the app (a loader installed, mods copied in) within a few seconds.
- **Mod site** opens the game's page on its mod site, with a menu to pick the site when a game has more than one.
- Each game's page shows its store (Steam or Battle.net), linking to its store page.
- Backup folder: copies mods, loadouts and custom artwork to a folder you choose, on this PC or on a network share Modnip signs in to itself, and brings in what other PCs added. When the two differ, a pill at the bottom of the window says so, with **Sync now**; hide it and it stays away until something changes. While it syncs, a progress bar there (and in Settings → Folders) shows which mod is being copied and how much is left. See below.
- Sidebar icons are 16-bit pixel sprites made from each game's own icon (its .exe, Steam's icon, or Blizzard's for WoW), so every game has the same look. The sidebar can be collapsed to just icons, or made wider or narrower by dragging its edge (double-click the edge to reset).
- Sort the sidebar by name or by recently opened, and star games to pin them to a Favorites group. Click a group's heading (Favorites, Installed) to fold it; the app remembers which are folded.
- The window opens at the size and place it had last time (or maximized), as long as that's still on a connected screen.
- Game artwork is the same height in every theme, with crisp edges.
- After importing from Vortex or the CurseForge app, Modnip offers to uninstall that app by opening its own uninstaller (also in Settings → Folders → Other mod managers). For Vortex it reminds you to Purge mods first, so Vortex's copies leave your game folders.
- **Open at login** and **Close to the system tray** (Settings → General). Open at login uses Windows' own startup list, so it also shows in Task Manager → Startup apps; Modnip then starts in the tray, or minimized. With Close to the tray on, closing the window keeps Modnip running near the clock (for automatic mod updates); click the icon to open it, or right-click → Quit Modnip. Uninstalling removes the startup entry.
- Settings, top to bottom: **Themes** (Appearance: System, Light or Dark; Theme: Modnip, Lilac, Kettle, Buddy (an airy sky-blue look with glossy buttons, in the style of instant messengers from around 2010), Nudge (glass windows on a teal swirl with green-framed artwork and a glossy blue toolbar, a bolder take on the same era) or Lounge (layered charcoal greys with a soft indigo accent and round game icons, in the style of modern chat apps)), **Mod sites** (API keys, each listing the games it's for; a key a site refuses shows the site's reason under it), **General** (Open at login, Close to the tray), **Folders** (the global mods folder, the backup folder, the import backup and other mod managers) and **About** (version, the Stable or Nightly update channel, Check for updates, Troubleshooting, Report a problem, Ko-fi, the welcome screen again).
- Updates itself: new versions download in the background, a small **Update ready · Restart** button appears in the sidebar, and the update installs when you click it, press **Restart and update** in Settings → About, or close the app. Updates are signed, and the app only installs ones signed with Modnip's key. Settings → About says which version and kind of build you're running, and switches between the **Stable** and **Nightly** channels: Modnip names the version it would install and asks first, and Cancel leaves everything as it was. Going from a nightly back to stable installs the older stable version. A build you made yourself is called a test build: it never updates by itself, and picking a channel there installs that channel's published version.
- **Report a problem** (bottom of the sidebar, and in About) opens a GitHub issue with the app version, Windows version and current game filled in.
- Welcome screen: Parsnip, the app's mascot, greets you in a JRPG-style text box over a pixel-art field at night (waving grass, drifting clouds), with his head popping out over the top of the box. Click to go through his lines. Below him you pick a theme (System, Light or Dark, and any of the themes), which changes as you click, then the global mods folder and an optional backup folder. Turning off animations in Windows shows a still version. Click Parsnip in About for a bounce and a chiptune "mrrp". See [docs/BRAND.md](docs/BRAND.md) for how he's drawn.
- Folder paths and versions use JetBrains Mono (bundled under the SIL Open Font License).

## Support

Modnip is free and open source (GPL-3.0), and every feature is free. If it saves you time, you can support it at [ko-fi.com/modnip](https://ko-fi.com/modnip). The website is [modnip.app](https://modnip.app).

## Mod sites

| Site | Games | Key | Installs in the app |
|---|---|---|---|
| Nexus Mods | Stardew Valley, Hollow Knight, Silksong, Valheim, Railroader, Hogwarts Legacy, Baldur's Gate 3, Farming Simulator 22, Flight Simulator 2020 and 2024 | Optional for searching; needed to install | Any account through the Mod Manager Download button; from Browse mods with Premium only (Nexus's rule) |
| CurseForge | World of Warcraft, WoW Forever (CurseForge's Forever flavor) | Required (free, from console.curseforge.com) | When the author allows it |
| Thunderstore | Silksong, Valheim | None | Yes |
| Modrinth | Minecraft: Java Edition (for the Minecraft version and loader you choose) | None | Yes |

World of Warcraft: Forever gets its addons from CurseForge (Forever flavor), or by zip or folder.

Keys are entered in Settings, checked with the site, and stored encrypted with Windows DPAPI in the app's data folder.

## Backup folder

Choose a backup folder in Settings, or on first launch to bring in mods from another PC. Inside it the app keeps:

| Path | Contents |
|---|---|
| `<Game name>\\<mod>\\` | One folder per game, named so it's easy to browse |
| `.modnip\\presets.json` | Every game's loadouts |
| `.modnip\\art\\` | Custom artwork |
| `.modnip\\artwork.json` | Which artwork each game uses; the newest choice wins, resets included |

- **Sync now** copies mods that are only on one side to the other. When a mod is on both sides with different files, the copy that changed most recently wins. Syncing never deletes a mod from either side.
- **Removing a mod that's backed up** asks whether to delete its copy in the backup folder too. If you keep the copy, syncing doesn't bring the mod back to this PC; **Import** lists it, to bring back or delete. Another PC that still has a mod backs it up again.
- Loadouts merge by name; the most recently saved copy wins.
- The app checks the folder when its window comes to the front and once a minute, and shows a banner on a game's page when the folder has mods this PC doesn't (or the other way round).
- **Network share…** (in Settings and on the welcome screen) uses a folder on a NAS or home server: enter its address (like `\\server\share\Modnip`), a username and a password. Modnip signs in to the share itself, with no drive letter and nothing to set up in File Explorer, and signs in again whenever it needs the folder. Folders inside the share that don't exist yet are created.
- The username and password are kept in Windows Credential Manager, tied to your Windows account, never in Modnip's settings file or the backup. Choosing another backup folder (or Stop using it) signs out and removes them. Windows allows one sign-in per server per Windows account, so if File Explorer is already signed in to that server as someone else, Modnip says so.
- A share Windows already has a saved login for also works through **Choose…**. If the folder can't be reached, the banner says so.
- The folder starts empty in every install; the path you choose is saved only in your own settings file.

## Troubleshooting

- **Error codes:** error messages end in a code like `E-7F3A`. The same code marks the matching line in Modnip's log, so quoting it in a report points straight at what went wrong.
- **The log** is in `%APPDATA%\app.modnip\logs\modnip.log` (on Linux, `~/.config/app.modnip/logs`). It records errors, crashes and when Modnip starts, and keeps up to three files of about 1 MB. It never holds API keys or passwords: they're removed before anything is written, your user folder shows as `~`, and network share server names are hidden.
- **Report a problem** (sidebar, or Settings → About → Troubleshooting) opens a GitHub issue with a preview of what's added: Modnip and system versions, the games found with their mod loaders and mod counts, whether each mod-site key is set (never the key) and the newest errors. You can edit the preview before sending.
- **Copy diagnostics** and **Save diagnostics file** give the same details for Discord or a message, or to attach when the report is long. Nothing leaves the PC unless you send it.
- Reports started on GitHub use a form with the same fields.

## Clean uninstall

- Settings, keys and (by default) mods all live in `%APPDATA%\\app.modnip`. Ticking “Delete the application data” in the uninstaller removes that folder.
- Before removing files, the uninstaller runs `modnip.exe --remove-links`, which removes every link the app made in game folders (only recorded links are removed), puts Freelancer's original files back, takes its mods out of Baldur's Gate 3's mod list and gives Nexus download links back to the app that had them before.
- If you keep mods somewhere else (chosen at first launch or in a game's settings), that folder is yours and stays.

## Install

Download `Modnip_<version>_x64-setup.exe` from [Releases](https://github.com/Modnip/modnip/releases) and run it, or run `src-tauri\target\release\bundle\nsis\Modnip_<version>_x64-setup.exe` after building. Windows SmartScreen may say it doesn't recognise the app, because it isn't code-signed yet: choose **More info → Run anyway**.

Modnip updates itself. When a new version is out, an **Update ready · Restart** button appears in the sidebar; the update also installs the next time you close the app. It installs for your user only, with a Start menu shortcut. No admin rights needed.

**Nightly builds** are marked *Pre-release* on the Releases page. They have the newest features before they're finished. A nightly install updates to newer nightlies and to the next stable version; stable installs never get nightlies. Installing a nightly by hand puts you on the Nightly channel. Stable 0.11.0 has no Stable and Nightly switch, so coming back from it means downloading a nightly here.

### Linux (alpha)

An early Linux build is on the [Releases](https://github.com/Modnip/modnip/releases) page as a pre-release.

- **AppImage** (`Modnip_<version>_amd64.AppImage`): runs on most distributions, including Bazzite, SteamOS desktop mode and other immutable systems. Make it executable (file manager → Properties → Permissions → *Allow executing as program*, or `chmod +x`), then run it.
- **.deb** (`Modnip_<version>_amd64.deb`): for Ubuntu, Debian, Linux Mint and Pop!_OS.
- Finds Steam in `~/.steam/steam` and `~/.local/share/Steam`, with extra library drives. Windows games run through Proton work: mods go in the game's folder as usual, and games that keep mods under Documents (Farming Simulator) use the Documents folder inside the game's Proton prefix.
- SMAPI is recognised both as the Linux version (native Stardew Valley) and the Windows version (Stardew Valley through Proton).
- **BepInEx games (Valheim, Silksong) need one Steam setting on Linux**, or BepInEx won't load and mods do nothing. In Steam, right-click the game → Properties → Launch options:
  - native Linux game (like Valheim): `./start_game_bepinex.sh %command%`. That script comes with Valheim's BepInEx pack; if the file isn't in the game's folder, use the Linux BepInEx pack instead.
  - through Proton: `WINEDLLOVERRIDES="winhttp=n,b" %command%`
- **Links open Modnip**: `modnip://` links (the browser extension, shared loadouts) and, once you choose it in Settings, Nexus's *Mod Manager Download* button (`nxm://`). Modnip adds small desktop files to `~/.local/share/applications` and makes them the default in `~/.config/mimeapps.list`; giving `nxm://` back returns it to the app that had it before. If you move the AppImage, start it once from its new place so links follow it.
- **Open at login** adds `~/.config/autostart/modnip.desktop`.
- **API keys** are kept in the system keyring (GNOME Keyring or KWallet). Without one running, they're kept in a file only your user can read.
- Not in the alpha yet: World of Warcraft, Halo and Freelancer; signing in to network shares (point the backup folder at a share that's already mounted); automatic updates.

## Build it

Needs Rust (rustup), Node.js LTS, and the Visual Studio C++ build tools. WebView2 is already part of Windows 11.

On Linux (or WSL with Ubuntu), install Tauri's libraries first: `sudo apt install build-essential curl wget file pkg-config libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`. Then `npx tauri build --bundles appimage,deb` makes the AppImage and .deb (add `--config '{"bundle":{"createUpdaterArtifacts":false}}'` if you don't have the update signing key).

    npm install
    npm run tauri dev       # run with live reload while developing
    npm run tauri build     # make the installer

Run the tests:

    cd src-tauri
    cargo test
    cargo test -- --ignored   # live tests that talk to the mod sites and Thunderstore

Publish a release (maintainers): `node scripts/release.mjs` builds a signed installer and creates the GitHub release with the `latest.json` the updater reads. `node scripts/release.mjs --nightly` publishes a nightly pre-release (`<version>-nightly.<date>`) and points the nightly update channel at it. It needs the update signing key, which is kept outside the repo (`%USERPROFILE%\.tauri\modnip-updater.key`, or set `TAURI_SIGNING_PRIVATE_KEY_PATH`). Installs only accept updates signed with that key. The script sets `MODNIP_RELEASE` for the build; without it, a build with a plain version number calls itself a test build.

## Code layout

| Path | What's in it |
|---|---|
| `src-tauri/src/vdf.rs` | Reads Steam's KeyValues files |
| `src-tauri/src/steam.rs` | Finds Steam, its libraries and installed games |
| `src-tauri/src/battlenet.rs` | Finds World of Warcraft through Battle.net and starts it |
| `src-tauri/src/games.rs` | Game definitions: mod folders, mod sites, loaders |
| `src-tauri/src/bg3.rs` | Baldur's Gate 3: reading .pak files, the game's mod list (`modsettings.lsx`) and the Script Extender |
| `src-tauri/src/freelancer.rs` | Freelancer without FLMM: working out each game file with the mods that are on, keeping and restoring originals, and separate copies |
| `src-tauri/src/flscript.rs` | Freelancer: reading a mod's `script.xml` and the game's .ini files, and making the edits |
| `src-tauri/src/flres.rs` | Freelancer: writing the .dll that holds mods' in-game texts |
| `src-tauri/src/linker.rs` | Junctions, and the rule that only links are removed; for Minecraft, files (hard links or copies) that are only removed while unchanged |
| `src-tauri/src/loaders.rs` | Installs loaders: BepInEx packs from Thunderstore, HaloCEVR from GitHub, and checks for newer versions |
| `src-tauri/src/state.rs` | Saved state in `%APPDATA%\app.modnip\state.json` |
| `src-tauri/src/fileinfo.rs` | Reads a file's version number (for loader versions) |
| `src-tauri/src/keys.rs` | Encrypted API key storage |
| `src-tauri/src/icons.rs` | Sidebar icons: finds a game's main .exe and saves its icon as a PNG |
| `src-tauri/src/pixel.rs` | Turns any icon into a 24×24, 15-bit colour pixel sprite |
| `src-tauri/src/share.rs` | Shared loadouts: links, codes and files |
| `src-tauri/src/account.rs` | Sign in with Discord, your shared links and your public profile, through modnip.app |
| `src-tauri/src/discord.rs` | Posting a loadout to a Discord channel through its webhook |
| `src-tauri/src/session.rs` | Mod sessions: exact versions, comparing your mods with the host's, and talking to modnip.app |
| `src-tauri/src/peer.rs` | Sending mods in a session from PC to PC (iroh), and through a temporary copy on modnip.app |
| `src-tauri/src/session_app.rs` | Starting, joining, syncing and leaving a mod session, and putting your own mods back |
| `src-tauri/src/sync.rs` | The backup folder: compare, copy both ways, merge loadouts |
| `src-tauri/src/netshare.rs` | Signing in to a network share for the backup folder, and keeping that sign-in in Windows Credential Manager |
| `src-tauri/src/platforms.rs` | Search and download from Nexus, CurseForge, Thunderstore and Modrinth |
| `src-tauri/src/beatsaver.rs` | Beat Saber songs: searching BeatSaver, naming song folders, and which maps need mods |
| `extension/` | The browser extension: the Modnip button and badges on mod sites, collections, YouTube videos, and finished downloads matched to the mod page they came from |
| `src-tauri/src/local.rs` | The read-only service on 127.0.0.1:47683 that tells the extension which mods are installed |
| `src-tauri/src/minecraft.rs` | Minecraft: finding `.minecraft`, the launcher's installed versions and loaders, installing Fabric or Quilt in the launcher, and keeping mod files by Minecraft version |
| `src-tauri/src/mcinstances.rs` | Minecraft installs and instances: finding the Minecraft Launcher's, Prism's and the CurseForge app's, and keeping which mods are on for each |
| `src-tauri/src/mcvr.rs` | Minecraft in VR: Vivecraft's checklist, and starting in VR or on the monitor |
| `src-tauri/src/access.rs` | Program Files folders: checking whether Modnip can write there, and asking Windows for permission |
| `src-tauri/src/railroader.rs` | Railroader's mod checklist, and setting up Unity Mod Manager |
| `src-tauri/src/halo.rs` | Halo's VR checklist, and installing and setting up Chimera |
| `src-tauri/src/import.rs` | Import: reads Vortex's staging folder and mods already in a game's folder |
| `src-tauri/src/nxm.rs` | Nexus `nxm://` download links: reading them, and taking over or giving back the link handler |
| `src-tauri/src/service.rs` | Ties it together, without the window |
| `src-tauri/src/lib.rs` | Commands the interface calls, and the updater |
| `src-tauri/windows/hooks.nsh` | Uninstaller step that removes links |
| `src/main.ts`, `src/styles.css`, `index.html` | The interface |
| `public/` | WoW artwork, Parsnip images, the bundled font |
| `scripts/make-icons.mjs` | Draws every app icon size (`node scripts/make-icons.mjs`) |
| `scripts/release.mjs` | Builds a signed stable or nightly release and publishes it on GitHub |
| `docs/BRAND.md` | How Parsnip and the app icon are drawn |

## Where things live

- State: `%APPDATA%\app.modnip\state.json` (moved automatically from the Python version's `%APPDATA%\ModManager` location).
- Mods: `%APPDATA%\app.modnip\mods\<game key>\` by default; each game can use its own folder.
- Keys: `%APPDATA%\app.modnip\keys.dat`, encrypted.
- Sidebar icon sprites: `%APPDATA%\app.modnip\icons\`.
- Window size and place: `%APPDATA%\app.modnip\window.json`.
- Log: `%APPDATA%\app.modnip\logs\`.
- The window's own storage (favorites, sort order, collapsed sidebar, theme): `%LOCALAPPDATA%\app.modnip`.

## Things to check before trusting it

Mod folder paths in `src-tauri/src/games.rs` marked VERIFY need checking against each game's mod documentation, especially:

- Hollow Knight, which depends on its mod loader.
- Baldur's Gate 3, which has only been tried with stand-in mods and a stand-in game folder.
- Freelancer, whose changed files match FLMM 1.31's for two of its sample mods, and go back exactly for all 14, but which hasn't been played with them yet.
- Railroader, where setting up Unity Mod Manager gives the same files as its own installer in a stand-in game folder, but hasn't been tried with the real game.
- Farming Simulator 22, whose mods folder is in Documents.
- Flight Simulator 2020 and 2024, where the Steam Community folder may differ from the Microsoft Store version.

World of Warcraft and WoW Forever have been tested with a real addon (WeakAuras, 5 folders), linked into each and removed again.

## Roadmap

Soon:
- Try a mod session between two PCs with Thunderstore, CurseForge and Nexus mods, and with shared files over the internet.
- A Modnip bot for Discord servers (after mod sessions): `/session` showing who's ready in the channel, and `/mods @friend` for people who turn on sharing. Not before sessions: shared links already preview well in Discord, and Discord's buttons can't open `modnip://` links.
- Modnip's Discord server: a Join the Discord link in the sidebar footer and About, and Report a problem offering the server's bugs channel alongside a GitHub issue. New GitHub issues can also be posted to that channel by GitHub itself, so no Discord webhook (which anyone could misuse) is built into the app.
- Railroader: try the Unity Mod Manager setup and a mod with the real game.
- Tags for your own mods (like "graphics" or "with friends"): add them to one mod or several, and filter the Installed list by them.
- Beat Saber mods: their loader (BSIPA) has to match the exact game version.
- Halo: check that SteamVR is running before playing.
- Hogwarts Legacy: UE4SS (Lua and blueprint) mods, replacement movies, and a load order for .pak mods. Trying the VR setup and mods with the real game comes first.
- Baldur's Gate 3: changing the load order by hand. Trying mods with the real game comes first.
- Themes from a GitHub repo: new and updated themes are published there, and Settings → Themes lists them to install and picks up their updates, without an app update. Later, make your own theme in the app (pick colours, see a preview) and export it.
- Freelancer: trying mods in the real game, and script.xml edits that pick a section by its heading (`header=`), which Modnip refuses for now.
- Creator loadouts from GitHub, Gist or web pages, not just YouTube. (Modrinth links in video descriptions are read now.)
- Minecraft: moving a data pack to another world, Modrinth modpacks (.mrpack), and shared loadouts that carry their Minecraft version.
- Game definitions in the same catalogue, so new games arrive without an app update.
- Catalogue lists for sites without an API, starting with Freelancer (The Starport and ModDB): each mod's name, author, description, version and page link. A catalogue tab lists and searches them; **Get** opens the mod's page so it's downloaded the normal way, and the sites and authors keep their visits and credit. Mod files aren't copied to GitHub. Mods whose authors host them on GitHub, or allow it, get direct downloads.
- Paste a mod's download link to install it.
- Sign in with Nexus, so the Mod Manager Download button works without pasting an API key (needs Nexus to register Modnip as an app).
- Install guides for SMAPI and BepInEx on modnip.app, linked from the loader pill.
- A mock-up of the modnip.app website, hosted locally first. The share page for loadouts moves there from GitHub Pages.
- Leave chosen games or mods out of the backup folder.
- Browse the backup folder (a NAS or home server share) from another PC, with Upload and Download buttons and a block list of mods that never get uploaded; automatic two-way sync becomes a setting you can turn off.
- Adding non-Steam games to Steam, with their artwork.
- New custom 16-bit game icons, hand-made where the generated ones don't read well (Farming Simulator, Flight Simulator).
- Merge mods when moving a game's own folder back into the global mods folder, asking before replacing a mod that's in both.
- Shared loadouts with exact versions: on opening one, show what's missing or different and download the matching versions where the site allows it.
- Choose when sharing whether a loadout goes on your public profile. (Now it does, when your profile is on, until you turn it off in Your shared links → Edit.)

Later:
- Raft, Demeo, and Demeo x Dungeons & Dragons: Battlemarked.
- Modnip as a Minecraft launcher, like Modrinth's app or Prism: start the game without opening the Minecraft Launcher, then create and manage instances. One project, since both need signing in with Microsoft.
- LocalSend: send mods and loadouts to other devices on your network with it.
- More on the profile card, such as whether your games are backed up and in sync, and choosing what it shows.
- EmuVR: browse and add 3D assets and room content (consoles, TVs, posters, furniture) to EmuVR, like mods. EmuVR isn't on Steam, so Modnip asks where it's installed. Needs research into how it loads custom objects and where they're shared; only assets and room content, never games or ROMs.
- Join a mod session without Discord: the host still signs in and shares a short code, and friends join by typing a name.
- Mod ratings that other Modnip users can see. Needs sign-in and somewhere shared to store them; a start could use reactions on the GitHub catalogue's entries.
- Game servers: manage them from Modnip (start, stop and update a Minecraft or Valheim server, for example one running in Docker), and keep its mods matched to a loadout so friends joining get the same mods and versions. (Exporting a Minecraft loadout for a server works now.)
- Mac, and finishing Linux: the Steam Deck, network share sign-in, signed builds with automatic updates, and the Windows-only games through Wine or Lutris.
- On Linux, guide setting up SMAPI for Stardew Valley run through Proton (the Windows SMAPI installer run inside the game's Proton prefix).
- Minecraft Bedrock, and other launchers (Epic, GOG, Xbox app).
- List games in your Steam library that support mods, not just installed ones (needs a Steam Web API key).
- Match existing mod or backup folders to games when their names don't follow Modnip's scheme.
- Discord: sign in, update posts in a channel, and commands to look up friends' mod lists with open-in-Modnip links.
- Sync mods between friends' PCs without a network share, by signing in (for example with Discord): each PC downloads the shared mod list's mods from the original sites, so nothing is re-hosted.
- A phone app (iOS and Android) to browse and control Modnip on the PC; a web page served by Modnip could come first.
- See friends' and other people's mod lists (playlists) in the app. Needs a small sharing service; mod-list sharing by file or code comes first.
- Publish the browser extension in the Chrome Web Store (a one-time $5 developer fee), Microsoft Edge Add-ons and Firefox Add-ons, so it updates by itself.
- .rar archives (.zip and .7z work).
- Airport or map features for flight sims.
- A Parsnip dino-style mini game.
- Creator signups: built, waiting for the website half to go live.
- A loadout builder on the website (the "companion app" idea): search mods, arrange them into groups and submit, with nothing to install. Until then, the + next to Loadout does most of it from a video link.
- Mod uploads: built, waiting for the website half to go live. Later: mods with code (.dll, .jar), once there's a safe way to check them.

## History

- 0.11.0 (beta): Nexus's Mod Manager Download button installs into Modnip, for free accounts too (turn it on in Settings → Mod sites). Mods can be added from .7z archives. Clicking a link while Modnip is open goes to the open window instead of starting a second copy. Nightly update channel.
  Later nightly: API key errors now show inside Settings; CurseForge key checks use CurseForge's simplest call and say why a key is refused; Installed and Not installed fold up in the sidebar; Turn all off / Turn all on for a game's mods; Appearance setting (System, Light or Dark, title bar included).
  Later nightly: mod details, dependencies with one-click installs, mod update checks with an Update button and sidebar counts, loader update checks (SMAPI, BepInEx, Unity Mod Manager), Check for updates and the update channel in About, Report a problem and Support moved to the bottom of the sidebar so they no longer cover the mod list, and help finding the right CurseForge API key.
  Later nightly: Lilac theme (light and dark) in Settings → Games; Import from Vortex and from mods already in a game's folder (the CurseForge app's WoW addons, for example); Add a game for games not on the list, with Play and Remove; Halo: Combat Evolved (2003 PC) with HaloCEVR installed from GitHub (beta).
  Later nightly: Halo's "Get Halo ready for VR" checklist, with Chimera installed and set up for VR; Freelancer (beta), linking mods into Freelancer Mod Manager's mods folder, with Nexus search and The Starport and ModDB in the Mod site menu; the folder a game loads mods from can be changed in its settings.
  Later nightly: WoW Forever addons from CurseForge (Browse mods and update checks); drag the sidebar's edge to resize it; Allow Modnip to write here for games and FLMM in Program Files; FLMM found through its registry entry; clearer errors when Windows blocks a write; spacing fix under Halo's checklist.
  Later nightly: Orbit theme (light and dark) in Settings → Games: an indigo night sky with blurple light, broad capital headings and rounder corners (removed in 0.12).
  Later nightly: Kettle theme (light and dark) in Settings → Games: dark slate and bright blue with square corners, tighter rows and a green Play button; the game's artwork runs to the edges and tints the page behind the mod list.
  Then: Halo's 1.0.10 patch installed in one click, moving Halo out of Program Files, one-click HaloCEVR, HaloCEVR and Chimera update checks, a Play button with In VR or On the monitor and a headset check; Open Freelancer Mod Manager; editing loadouts; presets renamed to loadouts; the sidebar lists installed games, with every game in Add a game; Settings → Themes with Buddy, Nudge and Lounge, and a theme choice on the welcome screen; artwork the same height in every theme; the window reopens where it was; backup folders on a network share that Modnip signs in to itself (the cloud-folder shortcuts are gone); World of Warcraft: Forever.
- 0.12.0 (in progress, `dev` branch): Minecraft: Java Edition with Modrinth (beta), resource packs, shaders and data packs with type tabs, Minecraft files added by hand, loadouts shown like collections, a Profile with display name and picture, Copy for Discord when sharing, keeping mods by Minecraft version and loader, installing Fabric or Quilt in the launcher, and loadouts that remember their version, finding the newest version all of a loadout's mods work on, Nexus collection links and Vortex collection files (and Vortex collections saved as loadouts on import), your own sites in the extension, Modrinth modpacks, client and server tags, and exporting a loadout for a server (folder, zip or Docker Compose); a browser extension (installed and update badges, add to a loadout, Nexus collections and Modrinth modpacks, YouTube videos, per-site download choices) with downloads sent to Modnip; automatic mod updates per game, a Stable/Nightly channel switch, Open at login and Close to the tray, Delete backup after imports and an offer to uninstall Vortex or the CurseForge app, Linux alpha, the new app icon (drawn at every Windows size, so it's sharp at 4K), Linux links (modnip:// and nxm://), Open at login and API keys in the keyring, clickable mod cards with a details view, Orbit theme removed, short shared-loadout links (modnip.app/l/…) with previews in Discord and iMessage, creator loadouts made by Modnip only, Settings → Browser extension (status, updates, an off switch), flightsim.to built into the extension for both Flight Simulators, sites with several games, Minecraft installs and instances (the Minecraft Launcher, Prism Launcher and the CurseForge app) with a switcher, clearer CurseForge key errors, and a troubleshooting log with error codes, diagnostics in Report a problem and a GitHub report form; Sign in with Discord (through modnip.app, with a privacy policy and terms at modnip.app/privacy and /terms), Modnip avatars (Parsnip, Pip, Hoot, Nigel and Bolt in every theme's colours), animated pictures and covers, an experimental profile card in the sidebar (off by default), loadout descriptions on shared links, **All mods** in the loadout menu, and the browser extension built separately for Chrome, Edge and Firefox (0.4.4 is ready for their stores: a shorter description, and Firefox 140 or newer, where installing shows which data it uses). Your own icon, hero image and logo for each game, from a picture or SteamGridDB, synced through the backup folder. Import is always above the mod list, the backup folder notice is a pill at the bottom, and Minecraft mods that aren't for the version being played fold away. Nightlies notice newer nightlies again (every one looked older than the build running, so none was offered), and switching between Stable and Nightly says what it installs, keeps your channel when you cancel, and works from a test build. Mods updated from a manual download replace the copy you have (keeping its loadouts and whether it's on) instead of showing twice, with CurseForge updates offered for releases rather than alphas. Minecraft in VR: a Vivecraft checklist with one-click setup, and Play in VR or on the monitor. Modnip no longer offers to download a Minecraft mod for a version its author has not released it for, and a download it already added is not picked up again by the next one. The extension's popup no longer says Modnip isn't open while it is (extension 0.4.4, and older ones once Modnip is updated), and says when Modnip has it turned off. The Creators tab shows only for games with creator loadouts. Railroader has a **Get Railroader ready for mods** checklist, and Modnip can set up Unity Mod Manager for it. The Minecraft page is simpler: one bar says what you play and whether it's ready, **Get it ready** does every missing step, **Change** has every install and version in one window, and VR and servers are under **More**. Settings → Profile has creator signups, and verified creators can send in shared loadouts for the Creators tab (shows once modnip.app has it). Signed-in people can also upload mods for approval, once that opens. Prompts, hints and errors across the app are shorter and plainer.
  Hogwarts Legacy (beta): .pak mods from Nexus, and Play in VR or on the monitor, with jbusfield's VR mod and UEVR installed in one click. Not tried with the real game yet.
  Post a loadout to a Discord channel, change or delete the loadouts you've shared, and an optional public profile page on modnip.app that Curated by links to. The page can show your socials, badges, game collection and totals.
  Baldur's Gate 3 (beta): .pak mods from Nexus, kept in step with the game's own mod list, and the Script Extender installed in one click. Not tried with the real game yet.
  Freelancer without Freelancer Mod Manager (beta): mods go straight into the game with their options and order, the original files are kept and put back, and separate copies of the game get their own mods. Not tried in the game yet.
  Play with friends: mod sessions that give everyone the host's mods in the same versions, show who's ready, and put your own mods back when you leave. Temporary copies aren't turned on at modnip.app yet, so files only go from PC to PC. Tried between two test accounts with real Modrinth mods; not yet with Thunderstore, CurseForge or Nexus mods, or between two PCs. Friends press Sync and get every mod straight from the host's PC, with mod sites as the backup; when sending is slow or fails, the host can keep a temporary copy on modnip.app. A progress bar shows how far a sync is. The host can remove people. Tried between two test accounts on one PC, not yet over the internet.
  Beat Saber songs from BeatSaver (beta): search and top rated songs, installed into the game's own `CustomLevels` folder, with updates, loadouts and import, song previews, a difficulty filter and Play in VR. Tried with real downloads from BeatSaver; not in the game yet.
  The box asking Windows to let Modnip change a game's folder in Program Files shows only once you have mods for that game, and no longer because the mods folder isn't made yet. A mod you install before allowing it stays in your list and goes in the game once you do.
  Fixes: backing up waits and tries again when Windows or a network share briefly holds on to a file ("Access is denied"), keeps the older copy if the new one can't be put in place, and logs what went wrong. Import names CurseForge for the games it covers and reads its Minecraft profiles. Removing a mod asks about its backup copy, and a removed mod no longer comes back at the next sync. The modnip.app button in Settings opens the site, as do links to Modrinth, BeatSaver, YouTube videos, creators' pages and the Minecraft loaders' sites, which were refused as unknown.
  Update all for a game's mods, updating Modnip from Settings, a progress bar for backups, a Not installed section in the sidebar, right-click menus, your own loadout icons, and the profile card shown by default when signed in with Discord.
  CurseForge works without an API key: searches, updates and downloads go through modnip.app, which keeps the key. Your own key still works, and Modnip falls back to modnip.app if CurseForge refuses it. Downloads now send the key, as CurseForge has required since July 2026.
- 0.10.0: First public release; the repository is now public. Updates itself: a quiet **Update ready · Restart** button appears in the sidebar when a new version has downloaded, and it installs when you click it or close the app. Settings opens on Games and goes top to bottom (Games, Mod sites, Folders, About), and keeps the same height in every category. Mod sites lists the games each key is for, worked out from the games list. modnip.app shows as coming soon. Release script for signed builds.
- 0.9.0: Renamed everywhere to Modnip: the program is modnip.exe and the app id is app.modnip. Valheim, with BepInEx. BepInEx can be installed for you from Thunderstore (Silksong and Valheim), with a warning that its files stay in the game's folder after Modnip is uninstalled, or by hand with step-by-step instructions. Beta tag for the whole app. Report a problem (bottom right and in About) opens a GitHub issue with the app's version filled in. Parsnip's portrait frame now lines up with the dialogue box.
- 0.8.0: World of Warcraft and WoW Forever are found through Battle.net (both live in one folder, as _retail_ and _forever_), start from Play through Battle.net, and are no longer Beta; a real addon (WeakAuras, 5 folders) was linked into each and removed again. Store tag moved to the end of the tab row. Mod site has a menu when a game has several sites. Softer edges on game artwork. Dialogs keep their title and close button in place, with fades while scrolling. Bigger game settings button. Add zip opens in Downloads. The sidebar header is just the collapse button. Welcome screen: a pixel field at night with waving grass and drifting clouds, and a JRPG-style text box where Parsnip's head pops out over the top and his lines type out. Click Parsnip in About for a bounce and a chiptune "mrrp".
- 0.7.0: 16-bit pixel icons for every game, store shown on each game's page, Parsnip on the welcome screen (hopping after a butterfly), Favorites and sorting in the sidebar, Settings split into categories, Show welcome screen, Ko-fi link, JetBrains Mono for paths and versions.
- 0.6.0: Sidebar icons from each game's .exe (or Steam's icon), collapsible sidebar, Browse mods tab moved before Top mods and Collections, artwork no longer shifts when switching tabs.
- 0.5.0: Top mods and Collections tabs (Nexus collections, Thunderstore modpacks, exact versions), mod versions in the list, select and remove several mods, Beta tag for the WoW games.
- 0.4.0: Backup folder with two-way sync of mods, presets and artwork, Railroader, choose which games show in the sidebar, change the global mods folder from Settings.
- 0.3.0: Clean uninstall, first-launch setup, per-game mods folder, presets, Settings with API keys, Browse mods (Nexus, CurseForge, Thunderstore), remove mods, Steam logos, Blizzard art for WoW, BepInEx check for Silksong, auto-refresh.
- 0.2.0: Rewritten in Tauri (Rust and a web interface). New look, toggles that link straight away, drag and drop, Steam artwork, loader status pill, app icon, dark mode.
- 0.1.1: Tested on Windows. FS22 no longer shows as found when it isn't installed. Stardew Valley warns when SMAPI is missing. Steam app IDs verified. Shows SMAPI's version.
- 0.1.0: First version, in Python with Tkinter.
