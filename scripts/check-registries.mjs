// Drift gate (#230, XCUT-8 Task 2): regenerates every registry index and mirror into a temp copy
// of the emitters' inputs, both stages in order (index, then mirror, each on disk before the next),
// and compares each declared output with the working tree (REGISTRIES_DRIFT). Needs no network and
// writes nothing in the tree. History checks (the class and name ledgers) are not this gate's.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { STAGES, loadEmitters } from "./gen-registries.mjs";
import { report, rootArg } from "./walk.mjs";

const GEN = fileURLToPath(new URL("./gen-registries.mjs", import.meta.url));
const SKIP = new Set(["node_modules", "target", ".git"]);

/** Copies `rel` (a file or directory) from root to tmp, and links the node_modules of it and of
 * every directory above it, so a mirror emitter's imports resolve as they do in the tree. */
function stageInput(root, tmp, rel) {
  const src = join(root, rel);
  if (!existsSync(src)) return;
  mkdirSync(dirname(join(tmp, rel)), { recursive: true });
  cpSync(src, join(tmp, rel), { recursive: true, filter: (p) => !SKIP.has(basename(p)) });
  for (let d = rel; ; d = dirname(d)) {
    const dir = d === "." ? "" : d;
    const nm = join(root, dir, "node_modules");
    const link = join(tmp, dir, "node_modules");
    if (existsSync(nm) && !existsSync(link)) {
      mkdirSync(dirname(link), { recursive: true });
      symlinkSync(nm, link, "junction");
    }
    if (dir === "") break;
  }
}

export async function check(root) {
  let emitters;
  try {
    emitters = await loadEmitters(join(root, "scripts/registries"));
  } catch (e) {
    return [`REGISTRIES_DRIFT: ${e.message}`];
  }
  const tmp = mkdtempSync(join(tmpdir(), "fin-registries-"));
  try {
    for (const e of emitters) {
      for (const rel of e.inputs) stageInput(root, tmp, rel);
      // The committed outputs too: a mirror reads the index (regenerated below), and an emitter
      // never sees a missing file the tree has.
      for (const f of e.files) if (existsSync(join(root, f.path))) stageInput(root, tmp, f.path);
    }
    for (const stage of STAGES) {
      const run = spawnSync(process.execPath, [GEN, "--root", tmp, "--emitters", join(root, "scripts/registries"), "--stage", stage, "--write"], {
        cwd: root,
        encoding: "utf8",
      });
      if (run.status !== 0) return [`REGISTRIES_DRIFT: the ${stage} stage failed\n${run.stdout}${run.stderr}`];
    }
    const violations = [];
    for (const e of emitters) {
      for (const { path } of e.files) {
        const committed = existsSync(join(root, path)) ? readFileSync(join(root, path), "utf8") : null;
        if (committed !== readFileSync(join(tmp, path), "utf8")) violations.push(`REGISTRIES_DRIFT: ${path} differs; run pnpm regen`);
      }
    }
    return violations;
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  // The repository holding this script unless `--root` says otherwise (not the cwd).
  report(await check(resolve(process.argv.includes("--root") ? rootArg() : join(dirname(fileURLToPath(import.meta.url)), ".."))));
}
