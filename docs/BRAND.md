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

## Files

- `public/brand/parsnip.png`: the portrait on navy (512×512, from the full-size original).
- `public/brand/parsnip-cutout.png`: the same portrait with the navy removed, for animation (256×256).
- `docs/brand/app-icon-1024.png`: the app icon master, his face on a rounded navy square. Every app icon size is made from it with `npx tauri icon docs/brand/app-icon-1024.png -o src-tauri/icons`.
- `public/brand/icon.png`: the app icon at 128 px, used in the sidebar.
- `docs/brand/discord/server-icon-1024.png` and `server-icon-512.png`: Discord server icon. The app icon master on a full navy square, shrunk a little so his ear tips survive Discord's circle crop. Upload the 1024 one (Server Settings → Overview).
-
- Don't blow up the small files; scale down from the originals instead.

## Prompt for new images of him

> Parsnip, an orange male tabby cat with big green eyes, pink inner ears, white muzzle and chest, wearing a teal collar with a round gold tag that says "Parsnip". 16-bit SNES-style JRPG pixel art, crisp pixels, dark outline, limited palette, simple cel shading, flat navy (#193147) background.

Change only the pose, expression or scene; keep everything else in that prompt.

## Game icons

Sidebar icons follow the same look: each game's own icon is turned into a 24×24 sprite with a 12-colour palette snapped to 15-bit (SNES) colours, hard edges and a `#0c1824` outline, on a navy `#193147` tile (see `src-tauri/src/pixel.rs`).
