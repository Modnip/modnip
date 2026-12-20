// Build a signed release and publish it on GitHub, with the latest.json the app's
// updater reads. Run from the repo root: node scripts/release.mjs
//
// Needs the update signing key, kept outside the repo (default
// %USERPROFILE%\.tauri\modnip-updater.key, or set TAURI_SIGNING_PRIVATE_KEY_PATH),
// and the GitHub CLI signed in with access to the repo.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const repo = "Modnip/modnip";
const version = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version;
const keyPath = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ?? join(homedir(), ".tauri", "modnip-updater.key");
if (!existsSync(keyPath)) throw new Error(`No signing key at ${keyPath}`);
const env = { ...process.env, TAURI_SIGNING_PRIVATE_KEY: readFileSync(keyPath, "utf8"), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "" };
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { stdio: "inherit", shell: process.platform === "win32", ...opts });

run("npx", ["tauri", "build"], { env });

const dir = "src-tauri/target/release/bundle/nsis";
const exe = join(dir, `Modnip_${version}_x64-setup.exe`);
const sig = readFileSync(`${exe}.sig`, "utf8").trim();
const assetName = `Modnip_${version}_x64-setup.exe`;
const manifest = {
  version,
  notes: process.env.RELEASE_NOTES ?? `Modnip ${version}`,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature: sig, url: `https://github.com/${repo}/releases/download/v${version}/${assetName}` } },
};
const latest = join(tmpdir(), "latest.json");
writeFileSync(latest, JSON.stringify(manifest, null, 2));

const notesFile = process.env.RELEASE_NOTES_FILE;
run("gh", ["release", "create", `v${version}`, exe, latest, "--repo", repo, "--title", `Modnip ${version} (beta)`,
  ...(notesFile ? ["--notes-file", notesFile] : ["--notes", manifest.notes])], { shell: false });
console.log(`Released v${version}`);
