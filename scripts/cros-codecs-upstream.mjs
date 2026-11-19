// Developer tool: what would re-trimming a newer `cros-codecs` change? (6B-2 plan Task 2)
//   node scripts/cros-codecs-upstream.mjs <version> [--diff]
// Downloads <version> from crates.io into `archive/cros-codecs/` (git-ignored), prints its
// registry metadata (licence, publication date and age: a new dependency must be at least
// 7 days old, and the licence must still be BSD-3-Clause), runs the trim over it, and compares
// the result with the committed copy: files added, removed and changed (with changed-line
// counts), plus upstream files the trim does not keep under `codec/` (a new codec module, say).
// Writes nothing outside `archive/`. A trim step that no longer applies is reported as the
// reason a re-trim needs the script updated first. Run at each 6x plan revision and before
// release (Gitea issue #119); the copy's owner is the media sub-project.
import { mkdirSync, readFileSync, existsSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { COPY_DIR, parseManifest } from "./check-cros-codecs-trim.mjs";
import { extract, fetchTarball, trim } from "./trim-cros-codecs.mjs";

const repo = join(dirname(fileURLToPath(import.meta.url)), "..");
const [version, ...flags] = process.argv.slice(2);
if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
  console.error("usage: node scripts/cros-codecs-upstream.mjs <version> [--diff]");
  process.exit(2);
}

const meta = await (await fetch(`https://crates.io/api/v1/crates/cros-codecs/${version}`, { headers: { "user-agent": "finisher-upstream-tool" } })).json();
const v = meta.version;
if (!v) {
  console.error(`crates.io has no cros-codecs ${version}`);
  process.exit(1);
}
const ageDays = Math.floor((Date.now() - Date.parse(v.created_at)) / 86_400_000);
console.log(`cros-codecs ${v.num}: published ${v.created_at}, ${ageDays} day(s) old${ageDays < 7 ? "  ** under 7 days: not allowed yet **" : ""}`);
console.log(`licence: ${v.license}${v.license === "BSD-3-Clause" ? "" : "  ** not BSD-3-Clause: stop and ask the owner **"}; yanked: ${v.yanked}`);

const tarball = await fetchTarball(repo, version, null);
const files = extract(tarball, join(repo, "archive", "cros-codecs", `x-${version}`));
const kept = new Set();
let fresh;
try {
  fresh = trim(files);
  for (const p of fresh.keys()) kept.add(p);
} catch (e) {
  console.log(`the trim no longer applies to ${version}: ${e.message}\nupdate scripts/trim-cros-codecs.mjs first`);
  process.exit(1);
}
const unkept = [...files.keys()].filter((p) => p.startsWith("src/codec/") && !kept.has(p) && p.endsWith(".rs"));
console.log(`upstream codec sources the copy does not keep: ${unkept.length ? unkept.join(", ") : "none"}`);

const dest = join(repo, COPY_DIR);
const committed = existsSync(join(dest, "MANIFEST")) ? parseManifest(readFileSync(join(dest, "MANIFEST"), "utf8")) : new Map();
const scratch = join(repo, "archive", "cros-codecs", `trim-${version}`);
let changed = 0;
for (const [p, text] of fresh) {
  const old = committed.has(p) ? readFileSync(join(dest, p), "utf8") : null;
  if (old === text) continue;
  changed++;
  if (old === null) console.log(`+ ${p} (new)`);
  else {
    const out = join(scratch, p);
    mkdirSync(dirname(out), { recursive: true });
    const r = spawnSync("diff", ["-u", join(dest, p), "-"], { input: text, encoding: "utf8" });
    const n = (r.stdout ?? "").split("\n").filter((l) => /^[+-][^+-]/.test(l)).length;
    console.log(`~ ${p} (${n} changed line(s))`);
    if (flags.includes("--diff")) console.log(r.stdout);
  }
}
for (const p of committed.keys()) if (!fresh.has(p)) { changed++; console.log(`- ${p} (no longer in the trim)`); }
console.log(changed ? `${changed} file(s) would change: re-trim with the new SHA-256 pinned in scripts/trim-cros-codecs.mjs, re-apply PATCHES.md, update UPSTREAM.md` : `the trim of ${version} equals the committed copy`);
