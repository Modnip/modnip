// Draws every app icon size. Run: node scripts/make-icons.mjs
//
// The logo is a 19×19 pixel mark, and no Windows icon size is a multiple of 19, so scaling one
// master down leaves half-covered, blurry pixels. Here each size is drawn on its own, with every
// edge of the head moved to a whole pixel and kept symmetrical. Only the circle is smoothed.
import { writeFileSync } from "node:fs";
import { deflateSync, crc32 } from "node:zlib";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const LAVENDER = [0xab, 0x9f, 0xf2];
const WHITE = [0xfd, 0xfc, 0xfe];
const GRID = 19;

// The mark in grid units: [left, top, right, bottom], the same shape as docs/brand/app-icon.svg.
const HEAD = [
  [4, 4, 6, 8], [6, 5, 7, 8], [7, 6, 8, 8], // left ear
  [13, 4, 15, 8], [12, 5, 13, 8], [11, 6, 12, 8], // right ear
  [4, 7, 15, 14], [3, 8, 16, 13], [6, 14, 13, 15],
];
const FACE = [[6, 9, 7, 11], [12, 9, 13, 11], [9, 12, 10, 13]]; // eyes, nose

// Windows uses 16 px (title bar, tray), 24 px (taskbar) and 32/48/256 px (desktop, Explorer),
// each multiplied by the display scale: 100, 125, 150, 175, 200, 250, 300 %.
const ICO_SIZES = [16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 56, 60, 64, 72, 80, 96, 128, 256];

function draw(size) {
  const px = new Uint8Array(size * size * 4);
  const mid = size / 2;
  // Whole-pixel position of a grid line, mirrored around the middle.
  const snap = (v) => {
    const d = v - GRID / 2;
    const away = size % 2 ? Math.floor((Math.abs(d) * size) / GRID) + 0.5 : Math.max(1, Math.round((Math.abs(d) * size) / GRID));
    return mid + Math.sign(d) * away;
  };
  const inside = (rects, x, y) => rects.some(([l, t, r, b]) => x >= l && x < r && y >= t && y < b);
  const head = HEAD.map((r) => r.map(snap));
  const face = FACE.map(([l, t, r, b]) => {
    const top = snap(t);
    return [snap(l), top, snap(r), Math.max(snap(b), top + 1)];
  });
  const N = 16; // samples per side for the circle's edge
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const far = Math.hypot(x + 0.5 - mid, y + 0.5 - mid);
      let hit = far < mid - 1 ? N * N : 0;
      if (Math.abs(far - mid) <= 1) for (let j = 0; j < N; j++) for (let i = 0; i < N; i++) {
        if (Math.hypot(x + (i + 0.5) / N - mid, y + (j + 0.5) / N - mid) <= mid) hit++;
      }
      const white = inside(head, x, y) && !inside(face, x, y);
      px.set([...(white ? WHITE : LAVENDER), Math.round((hit / (N * N)) * 255)], (y * size + x) * 4);
    }
  }
  return px;
}

function png(size) {
  const px = draw(size);
  const rows = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) rows.set(px.subarray(y * size * 4, (y + 1) * size * 4), y * (size * 4 + 1) + 1);
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(size, 0);
  head.writeUInt32BE(size, 4);
  head.set([8, 6, 0, 0, 0], 8); // 8 bits per channel, RGBA
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", head), chunk("IDAT", deflateSync(rows, { level: 9 })), chunk("IEND", Buffer.alloc(0)),
  ]);
}

function ico(sizes) {
  const images = sizes.map(png);
  const dir = Buffer.alloc(6 + 16 * sizes.length);
  dir.writeUInt16LE(1, 2);
  dir.writeUInt16LE(sizes.length, 4);
  let offset = dir.length;
  sizes.forEach((size, i) => {
    const at = 6 + 16 * i;
    dir[at] = dir[at + 1] = size % 256; // 0 means 256
    dir.writeUInt16LE(1, at + 4);
    dir.writeUInt16LE(32, at + 6);
    dir.writeUInt32LE(images[i].length, at + 8);
    dir.writeUInt32LE(offset, at + 12);
    offset += images[i].length;
  });
  return Buffer.concat([dir, ...images]);
}

const icons = `${root}/src-tauri/icons/`;
writeFileSync(`${icons}icon.ico`, ico(ICO_SIZES));
const files = { "32x32": 32, "64x64": 64, "128x128": 128, "128x128@2x": 256, icon: 512, StoreLogo: 50 };
for (const s of [30, 44, 71, 89, 107, 142, 150, 284, 310]) files[`Square${s}x${s}Logo`] = s;
for (const [name, size] of Object.entries(files)) writeFileSync(`${icons}${name}.png`, png(size));
writeFileSync(`${root}/public/brand/icon.png`, png(128));
writeFileSync(`${root}/docs/brand/app-icon-1024.png`, png(1024));
// The browser extension's toolbar, menu and store icons, and the in-page button's.
for (const size of [16, 32, 48, 64, 128]) writeFileSync(`${root}/extension/icons/${size}.png`, png(size));
