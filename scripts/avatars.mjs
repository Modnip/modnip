// Writes Modnip's built-in avatars: public/avatars/<id>.png (128 px, for the app and for sharing)
// and docs/brand/avatars/<id>.svg (scalable), plus public/avatars/index.json listing them.
// Each is a one-colour pixel head on a 13 x 11 grid, centred on a 19 x 19 tile like the app
// icon, in each theme's colours. Run: node scripts/avatars.mjs
import { writeFileSync, mkdirSync } from "node:fs";
import { deflateSync, crc32 } from "node:zlib";

// Parsnip's head is the logo's grid; keep it the same as Emblem.tsx and make-icons.mjs.
const CHARACTERS = {
  parsnip: { name: "Parsnip", grid: [
    ".##.......##.",
    ".###.....###.",
    ".####...####.",
    ".###########.",
    "#############",
    "###.#####.###",
    "###.#####.###",
    "#############",
    "######.######",
    ".###########.",
    "...#######...",
  ] },
  pip: { name: "Pip", grid: [
    "..##.....##..",
    "..##.....##..",
    "..##.....##..",
    ".###########.",
    "#############",
    "###.#####.###",
    "#############",
    "#####.#.#####",
    ".###########.",
    "..#########..",
    "....#####....",
  ] },
  hoot: { name: "Hoot", grid: [
    "##.........##",
    "###.......###",
    "#############",
    "##...###...##",
    "##.#.###.#.##",
    "##...###...##",
    "######.######",
    "#############",
    ".###########.",
    ".#.#######.#.",
    "...#######...",
  ] },
  nigel: { name: "Nigel", grid: [
    ".###.....###.",
    "##.##...##.##",
    "#############",
    "#############",
    "#############",
    "##.........##",
    "###.......###",
    "#############",
    ".###########.",
    "..#########..",
    ".............",
  ] },
  bolt: { name: "Bolt", grid: [
    "......#......",
    "......#......",
    "..#########..",
    ".###########.",
    ".##..###..##.",
    ".##..###..##.",
    ".###########.",
    ".###.....###.",
    ".###########.",
    "..#########..",
    "...##...##...",
  ] },
};

// Each theme's colours (from its swatch in Settings → Themes): [background, head].
const WHITE = "#fdfcfe";
const THEMES = [
  ["modnip", "Modnip", ["#d97757", "#faf9f5"], ["#262624", "#d97757"]],
  ["lilac", "Lilac", ["#ab9ff2", WHITE], ["#14111c", "#ab9ff2"]],
  ["kettle", "Kettle", ["#1a9fff", WHITE], ["#171d25", "#4dc731"]],
  ["buddy", "Buddy", ["#3d95e8", "#f4f9fe"], ["#5cbf2a", "#f4f9fe"]],
  ["nudge", "Nudge", ["#3cc2ae", WHITE], ["#1678b4", "#5cbf2a"]],
  ["lounge", "Lounge", ["#7682f5", WHITE], ["#26272c", "#7682f5"]],
];

const avatars = [];
for (const [theme, label, light, dark] of THEMES) {
  avatars.push({ id: `parsnip-${theme}`, character: "parsnip", label: `Parsnip · ${label}`, colors: light });
  avatars.push({ id: `parsnip-${theme}-dark`, character: "parsnip", label: `Parsnip · ${label} dark`, colors: dark });
}
// Parsnip in his own colours: an orange head on his navy.
avatars.push({ id: "parsnip-tabby", character: "parsnip", label: "Parsnip · Tabby", colors: ["#193147", "#f2a65a"] });
for (const c of ["pip", "hoot", "nigel", "bolt"]) {
  for (const [theme, label, light] of THEMES) avatars.push({ id: `${c}-${theme}`, character: c, label: `${CHARACTERS[c].name} · ${label}`, colors: light });
}

const SIZE = 128, SCALE = 6, TILE = 19; // 19 cells x 6 = 114 px, centred
const OFFSET = Math.floor((SIZE - TILE * SCALE) / 2);
const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const on = (grid, x, y) => grid[y - 4]?.[x - 3] === "#"; // head 3 cells in, 4 down

function png(rgb) {
  const raw = Buffer.alloc((SIZE * 3 + 1) * SIZE);
  for (let y = 0; y < SIZE; y++) rgb.copy(raw, y * (SIZE * 3 + 1) + 1, y * SIZE * 3, (y + 1) * SIZE * 3);
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(td) >>> 0);
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(SIZE, 0); ihdr.writeUInt32BE(SIZE, 4); ihdr[8] = 8; ihdr[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

function svg(grid, [bg, head]) {
  // One rectangle per run of filled cells, on whole cells of a 19 x 19 tile.
  const runs = grid.flatMap((row, y) => [...row.matchAll(/#+/g)].map((m) => `M${m.index + 3} ${y + 4}h${m[0].length}v1h-${m[0].length}z`)).join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${TILE} ${TILE}" shape-rendering="crispEdges"><rect width="${TILE}" height="${TILE}" fill="${bg}"/><path fill="${head}" d="${runs}"/></svg>\n`;
}

mkdirSync("public/avatars", { recursive: true });
mkdirSync("docs/brand/avatars", { recursive: true });
for (const a of avatars) {
  const { grid } = CHARACTERS[a.character];
  const [bg, head] = a.colors.map(hex);
  const rgb = Buffer.alloc(SIZE * SIZE * 3);
  for (let y = 0; y < SIZE; y++) for (let x = 0; x < SIZE; x++) {
    const cx = Math.floor((x - OFFSET) / SCALE), cy = Math.floor((y - OFFSET) / SCALE);
    rgb.set(x >= OFFSET && y >= OFFSET && on(grid, cx, cy) ? head : bg, (y * SIZE + x) * 3);
  }
  writeFileSync(`public/avatars/${a.id}.png`, png(rgb));
  writeFileSync(`docs/brand/avatars/${a.id}.svg`, svg(grid, a.colors));
}
const characters = Object.entries(CHARACTERS).map(([id, c]) => ({ id, name: c.name }));
writeFileSync("public/avatars/index.json", JSON.stringify({ characters, avatars: avatars.map(({ id, character, label }) => ({ id, character, label })) }, null, 2) + "\n");
console.log(`Wrote ${avatars.length} avatars.`);
