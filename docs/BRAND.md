# Brand: Parsnip

Parsnip is Modnip's mascot (the name is a play on his). Keep him the same everywhere.

## Who he is

- An orange male tabby cat.
- Big green eyes, pink inner ears, white muzzle and chest, darker orange stripes.
- A teal collar with a round gold tag that reads "Parsnip".
- Friendly and upbeat: open-mouthed smile, ears up.

## Style

- 16-bit, SNES-era JRPG pixel art: crisp pixels, a dark outline, limited palette, simple cel shading.
- Never smooth, painted, 3D or photo-real. Never blur or smooth-scale him; scale by whole numbers with nearest-neighbour, or show him with `image-rendering: pixelated`.
- When he has a background, it is the flat navy below, with no scenery, unless a scene is the point (like the welcome screen's grass strip).

## Colours

| Use | Colour |
|---|---|
| Background navy | `#193147` |
| Outline / deep navy | `#0c1824` |
| Collar teal | `#2a9d9a` (approx.) |
| Tag gold | `#e0a93b` |
| Grass strip | `#2b4a3a` / `#335a45` |

## App icon

<img src="brand/app-icon-1024.png" width="128" alt="Modnip app icon: a white pixel cat head on a lavender circle"> <img src="../src-tauri/icons/64x64.png" width="64" alt="The icon at 64 px"> <img src="../src-tauri/icons/32x32.png" width="32" alt="The icon at 32 px">

- Parsnip's head as one flat shape: white `#fdfcfe` on a lavender `#ab9ff2` circle, with nothing behind the circle.
- The head's edges always sit on whole pixels; only the circle's edge is smoothed.
- For a small icon, use the file drawn at that size instead of shrinking a big one. `src-tauri/icons/icon.ico` holds 18 sizes, from 16 to 256 px.
- For store pages, profile pictures and anything large, use `docs/brand/app-icon-1024.png` or the SVG.

## Files

- `public/brand/parsnip.png`: the portrait on navy (512×512, from the full-size original).
- `public/brand/parsnip-cutout.png`: the same portrait with the navy removed, for animation (256×256).
- `docs/brand/app-icon.svg`: the app icon master, the Modnip logo (Parsnip's head as a white pixel mark, `#fdfcfe`) on a lavender circle (`#ab9ff2`). The icon files are drawn by `node scripts/make-icons.mjs`, which holds the same shape and redraws it for each size with every edge on a whole pixel. Don't use `npx tauri icon`: it shrinks one master, which blurs the edges at taskbar sizes. If the shape changes, change both. Until 0.12 the app icon was Parsnip's full-colour face on navy; that version is in the Git history.
- `docs/brand/app-icon-1024.png`: the app icon at 1024 px, for anything large.
- `public/brand/icon.png`: the app icon at 128 px.
- Discord server icon: upload `docs/brand/app-icon-1024.png` (Server Settings → Overview). It is already a circle, so Discord's round crop keeps all of it.
- Don't blow up the small files; scale down from the originals instead.

## Avatars

<img src="brand/avatars/parsnip-lilac.svg" width="48" alt="Parsnip on lilac"> <img src="brand/avatars/parsnip-modnip.svg" width="48" alt="Parsnip on the Modnip theme's orange"> <img src="brand/avatars/parsnip-kettle-dark.svg" width="48" alt="Parsnip in green on Kettle's dark blue"> <img src="brand/avatars/parsnip-tabby.svg" width="48" alt="Parsnip in orange on navy"> <img src="brand/avatars/pip-buddy.svg" width="48" alt="Pip"> <img src="brand/avatars/hoot-nudge.svg" width="48" alt="Hoot"> <img src="brand/avatars/nigel-lounge.svg" width="48" alt="Nigel"> <img src="brand/avatars/bolt-modnip.svg" width="48" alt="Bolt">

Profile pictures people can pick in Settings → Profile. Each is a one-colour head on the logo's grid (13 × 11 cells), centred on a 19 × 19 tile like the app icon, in a theme's colours.

- **Parsnip:** his logo head, in each theme's light colours (accent background, light head) and dark ones (dark background, accent head), plus **Tabby**: an orange head on his navy `#193147`.
- **Pip** (a bunny), **Hoot** (an owl), **Nigel** (a frog) and **Bolt** (a robot): Parsnip's friends, drawn the same way, one per theme. They're original characters: never copies of another game's.
- `node scripts/avatars.mjs` draws them all from the grids in that script: `public/avatars/<id>.png` (128 px, used by the app; about 330 bytes each, small enough to travel with shared loadouts) and `docs/brand/avatars/<id>.svg` (scalable, for anything else). `public/avatars/index.json` lists them. Change a character there, never by hand.
- Same rules as the logo: whole pixels, no smoothing, one colour for the head, eyes and other holes show the background.

## Prompt for new images of him

> Parsnip, an orange male tabby cat with big green eyes, pink inner ears, white muzzle and chest, wearing a teal collar with a round gold tag that says "Parsnip". 16-bit SNES-style JRPG pixel art, crisp pixels, dark outline, limited palette, simple cel shading, flat navy (#193147) background.

Change only the pose, expression or scene; keep everything else in that prompt.

## Game icons

Sidebar icons follow the same look: each game's own icon is turned into a 24×24 sprite with a 12-colour palette snapped to 15-bit (SNES) colours, hard edges and a `#0c1824` outline, on a navy `#193147` tile (see `src-tauri/src/pixel.rs`).
