// The nightly fuzz job runs every fuzz target (6B-2 Task 8): for each `crates/<name>/fuzz/`
// crate (outside the workspace, its own `[workspace]` table), `.github/workflows/nightly.yml`
// - has a step with `working-directory: crates/<name>/fuzz` running `cargo fuzz run <bin>` for
//   each of its `[[bin]]` targets, bounded by `-max_total_time=`, `-timeout=` and
//   `-rss_limit_mb=2048` (6B-2 Global Constraints), and no such step for a target the crate
//   does not have;
// - fetches its committed `Cargo.lock` with `cargo fetch --locked --manifest-path …` (`cargo
//   fuzz` has no `--locked`), and prints its crashes (`crates/<name>/fuzz/artifacts/`).
// And a fuzz crate's lockfile takes `cros-codecs` from the trimmed copy (a path, no `source`):
// the root workspace's `[patch.crates-io]` does not reach a crate with a workspace of its own,
// and crates.io's `cros-codecs` carries H.264 and HEVC (6B-2 OD1).
// Findings: `FUZZ crates/<name>/fuzz: …`.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const WORKFLOW = ".github/workflows/nightly.yml";

/** The `[[bin]]` names of a fuzz crate's `Cargo.toml`. */
export function bins(toml) {
  const out = [];
  let inBin = false;
  for (const line of toml.split("\n")) {
    const header = line.match(/^\s*\[\[?([^\]]+)\]\]?\s*$/);
    if (header) inBin = /^\s*\[\[bin\]\]/.test(line);
    else if (inBin) {
      const m = line.match(/^\s*name\s*=\s*"([^"]+)"/);
      if (m) out.push(m[1]);
    }
  }
  return out;
}

/** A workflow's steps: `{ dir, run }`, the working directory and the step's text. */
export function steps(yaml) {
  const out = [];
  let cur = null;
  let indent = -1;
  for (const line of yaml.split("\n")) {
    const m = line.match(/^(\s*)-\s+(name|uses|run):/);
    if (m && (indent === -1 || m[1].length <= indent)) {
      indent = m[1].length;
      cur = { dir: null, run: "" };
      out.push(cur);
    } else if (/^\S/.test(line) || (/^\s+\w[\w-]*:/.test(line) && indent !== -1 && line.search(/\S/) < indent)) {
      // A new job or a key of the job: steps end.
      cur = null;
      indent = -1;
      continue;
    }
    if (!cur) continue;
    const dir = line.match(/^\s*working-directory:\s*(\S+)/);
    if (dir) cur.dir = dir[1];
    cur.run += `${line}\n`;
  }
  return out;
}

/** The findings for the tree at `root`. */
export function findings(root) {
  const out = [];
  const crates = join(root, "crates");
  const yaml = existsSync(join(root, WORKFLOW)) ? readFileSync(join(root, WORKFLOW), "utf8") : "";
  const all = steps(yaml);
  const names = existsSync(crates) ? readdirSync(crates, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort() : [];
  for (const name of names) {
    const dir = `crates/${name}/fuzz`;
    if (!existsSync(join(root, dir, "Cargo.toml"))) continue;
    const at = (what) => out.push(`FUZZ ${dir}: ${what}`);
    const targets = bins(readFileSync(join(root, dir, "Cargo.toml"), "utf8"));
    const runs = [];
    for (const s of all.filter((s) => s.dir === dir)) {
      for (const m of s.run.matchAll(/cargo fuzz run\s+([\w-]+)[^\n]*/g)) runs.push({ bin: m[1], line: m[0] });
    }
    for (const t of targets) {
      const r = runs.filter((x) => x.bin === t);
      if (r.length === 0) at(`target ${t} has no \`cargo fuzz run ${t}\` step (working-directory: ${dir})`);
      for (const { line } of r) {
        for (const flag of ["-max_total_time=", "-timeout=", "-rss_limit_mb=2048"]) if (!line.includes(flag)) at(`\`cargo fuzz run ${t}\` has no ${flag}`);
      }
    }
    for (const { bin } of runs) if (!targets.includes(bin)) at(`\`cargo fuzz run ${bin}\` runs no target of this crate`);
    const fetch = `cargo fetch --locked --manifest-path ${dir}/Cargo.toml`;
    if (!yaml.includes(fetch)) at(`the lockfile is not fetched with \`${fetch}\``);
    if (!yaml.includes(`${dir}/artifacts/`)) at(`its crashes are not printed (${dir}/artifacts/)`);
    const lockPath = join(root, dir, "Cargo.lock");
    if (!existsSync(lockPath)) {
      at("no committed Cargo.lock (the nightly job builds from it)");
      continue;
    }
    for (const pkg of readFileSync(lockPath, "utf8").split("[[package]]")) {
      if (/^name = "cros-codecs"$/m.test(pkg) && /^source = /m.test(pkg)) {
        at("Cargo.lock takes cros-codecs from a registry (patch it to third_party/cros-codecs)");
      }
    }
  }
  // A step in a fuzz crate's directory that no crate has.
  for (const s of all) {
    if (!s.dir || !/^crates\/[^/]+\/fuzz$/.test(s.dir) || existsSync(join(root, s.dir, "Cargo.toml"))) continue;
    out.push(`FUZZ ${s.dir}: a nightly step runs in a fuzz crate that does not exist`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(findings(rootArg()));
