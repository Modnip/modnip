// Builds the browser extension for each browser from extension/:
//   dist-extension/<browser>/          a folder to load unpacked
//   dist-extension/Modnip-extension-<browser>-<version>.zip   to upload to that browser's store
// Chrome and Edge get a service worker; Firefox gets background scripts, its add-on id and
// its data statement. The code itself is the same everywhere.
import { readFileSync, writeFileSync, mkdirSync, rmSync, readdirSync, statSync, copyFileSync } from "node:fs";
import { join, relative } from "node:path";
import { deflateRawSync, crc32 } from "node:zlib";

const src = "extension";
const out = "dist-extension";
const base = JSON.parse(readFileSync(join(src, "manifest.json"), "utf8"));
const skip = new Set(["manifest.json", "README.md"]);

const chromium = () => {
  const m = structuredClone(base);
  m.background = { service_worker: "background.js" };
  delete m.browser_specific_settings;
  return m;
};
const firefox = () => {
  const m = structuredClone(base);
  m.background = { scripts: ["mods.js", "background.js"] };
  m.browser_specific_settings = {
    gecko: {
      id: base.browser_specific_settings?.gecko?.id ?? "extension@modnip.app",
      // 140: the first Firefox that shows the statement below when installing.
      strict_min_version: "140.0",
      // Mod page addresses, mod names and links from those pages, and which mod downloads finished
      // go to Modnip on the same PC. Mozilla counts anything handled outside
      // the browser, even by an app on the same PC, so "none" would be wrong.
      data_collection_permissions: { required: ["browsingActivity", "websiteContent", "websiteActivity"] },
    },
  };
  return m;
};
const builds = { chrome: chromium(), edge: chromium(), firefox: firefox() };

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? files(p) : [p];
  });
}

/** A plain zip (deflate), with forward-slash paths and no leading "./", as the stores want. */
function zip(entries) {
  const parts = [], central = [];
  let offset = 0;
  const time = 0, date = (2026 - 1980) << 9 | 1 << 5 | 1; // fixed date, so builds match
  for (const [name, data] of entries) {
    const n = Buffer.from(name, "utf8");
    const packed = deflateRawSync(data, { level: 9 });
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0); local.writeUInt16LE(20, 4); local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(8, 8); local.writeUInt16LE(time, 10); local.writeUInt16LE(date, 12);
    local.writeUInt32LE(crc, 14); local.writeUInt32LE(packed.length, 18); local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(n.length, 26); local.writeUInt16LE(0, 28);
    parts.push(local, n, packed);
    const c = Buffer.alloc(46);
    c.writeUInt32LE(0x02014b50, 0); c.writeUInt16LE(20, 4); c.writeUInt16LE(20, 6); c.writeUInt16LE(0x0800, 8);
    c.writeUInt16LE(8, 10); c.writeUInt16LE(time, 12); c.writeUInt16LE(date, 14);
    c.writeUInt32LE(crc, 16); c.writeUInt32LE(packed.length, 20); c.writeUInt32LE(data.length, 24);
    c.writeUInt16LE(n.length, 28); c.writeUInt32LE(offset, 42);
    central.push(c, n);
    offset += local.length + n.length + packed.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(entries.length, 8); end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(dir.length, 12); end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, dir, end]);
}

rmSync(out, { recursive: true, force: true });
// Chrome refuses an upload whose description is longer than this.
if (base.description.length > 132) throw new Error(`The extension's description is ${base.description.length} characters; Chrome allows 132.`);
const made = [];
for (const [browser, manifest] of Object.entries(builds)) {
  const folder = join(out, browser);
  const entries = [["manifest.json", Buffer.from(JSON.stringify(manifest, null, 2) + "\n")]];
  for (const f of files(src).sort()) {
    const rel = relative(src, f).split("\\").join("/");
    if (skip.has(rel)) continue;
    entries.push([rel, readFileSync(f)]);
  }
  for (const [rel, data] of entries) {
    mkdirSync(join(folder, rel, ".."), { recursive: true });
    writeFileSync(join(folder, rel), data);
  }
  const file = join(out, `Modnip-extension-${browser}-${base.version}.zip`);
  writeFileSync(file, zip(entries));
  made.push(file);
}
console.log(made.join("\n"));
