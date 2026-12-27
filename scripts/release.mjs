// Build a signed release and publish it on GitHub, with the latest.json the app's
// updater reads. Run from the repo root:
//
//   node scripts/release.mjs            stable release of the version in tauri.conf.json
//   node scripts/release.mjs --nightly  nightly (pre-release) build of that version
//
// Two update channels:
// - Stable installs read releases/latest/download/latest.json. GitHub's "latest" release
//   skips pre-releases, so stable users never get a nightly.
// - Nightly installs are built to read the latest.json on the rolling "nightly" release.
//   Every release (stable or nightly) updates that file, so nightly users also move on to
//   the next stable version once it's out (0.11.0 counts as newer than 0.11.0-nightly.*).
//
// Needs the update signing key, kept outside the repo (default
// %USERPROFILE%\.tauri\modnip-updater.key, or set TAURI_SIGNING_PRIVATE_KEY_PATH),
// and the GitHub CLI signed in with access to the repo.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, existsSync, mkdtempSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const repo = "Modnip/modnip";
const nightly = process.argv.includes("--nightly");
const base = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8")).version.replace(/-.*$/, "");
const stamp = new Date().toISOString().slice(0, 10).replace(/-/g, "");
const version = nightly ? `${base}-nightly.${process.env.NIGHTLY_NUMBER ?? stamp}` : base;
const tag = `v${version}`;
const channelUrl = `https://github.com/${repo}/releases/download/nightly/latest.json`;

const keyPath = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ?? join(homedir(), ".tauri", "modnip-updater.key");
if (!existsSync(keyPath)) throw new Error(`No signing key at ${keyPath}`);
// MODNIP_RELEASE tells the app it's a published build. Without it, it calls itself a test build.
const env = { ...process.env, MODNIP_RELEASE: "1", TAURI_SIGNING_PRIVATE_KEY: readFileSync(keyPath, "utf8"), TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "" };
const run = (cmd, args, opts = {}) => execFileSync(cmd, args, { stdio: "inherit", ...opts });
const gh = (args, opts = {}) => execFileSync("gh", args, { encoding: "utf8", ...opts });

// A nightly build gets its version and the nightly update channel through a config
// overlay, so tauri.conf.json stays as it is.
const work = mkdtempSync(join(tmpdir(), "modnip-release-"));
const buildArgs = ["tauri", "build"];
if (nightly) {
  const overlay = join(work, "nightly.conf.json");
  writeFileSync(overlay, JSON.stringify({ version, plugins: { updater: { endpoints: [channelUrl] } } }));
  buildArgs.push("--config", overlay);
}
run("npx", buildArgs, { env, shell: process.platform === "win32" });

const assetName = `Modnip_${version}_x64-setup.exe`;
const exe = join("src-tauri/target/release/bundle/nsis", assetName);
const manifest = {
  version,
  notes: process.env.RELEASE_NOTES ?? `Modnip ${version}`,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": { signature: readFileSync(`${exe}.sig`, "utf8").trim(), url: `https://github.com/${repo}/releases/download/${tag}/${assetName}` } },
};
// The browser extension, one zip each for Chrome, Edge and Firefox (scripts/build-extension.mjs).
const extZips = execFileSync(process.execPath, ["scripts/build-extension.mjs"], { encoding: "utf8" }).trim().split(/\r?\n/);

const latest = join(work, "latest.json");
writeFileSync(latest, JSON.stringify(manifest, null, 2));

// Tag the commit this build came from (on whatever branch), not the default branch's tip.
// It must already be on GitHub, so the tag points at code people can see.
const commit = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
const pushed = execFileSync("git", ["branch", "-r", "--contains", commit], { encoding: "utf8" }).trim();
if (!pushed) { console.error("Push this commit to GitHub before releasing."); process.exit(1); }
const notesFile = process.env.RELEASE_NOTES_FILE;
const title = nightly ? `Modnip ${version} (nightly)` : `Modnip ${version} (beta)`;
run("gh", ["release", "create", tag, exe, ...extZips, ...(nightly ? [] : [latest]), "--repo", repo, "--title", title, "--target", commit,
  ...(nightly ? ["--prerelease"] : []),
  ...(notesFile ? ["--notes-file", notesFile] : ["--notes", manifest.notes])]);

// Point the nightly channel at this build.
let channelExists = true;
try { gh(["release", "view", "nightly", "--repo", repo], { stdio: "ignore" }); } catch { channelExists = false; }
if (!channelExists) {
  run("gh", ["release", "create", "nightly", "--repo", repo, "--prerelease", "--title", "Nightly update channel",
    "--notes", "Holds the update file nightly builds check. To install a nightly build, download it from its own release."]);
}
run("gh", ["release", "upload", "nightly", latest, "--repo", repo, "--clobber"]);
console.log(`Released ${tag}`);
