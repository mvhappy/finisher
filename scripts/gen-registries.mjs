// The registry generator (#230, XCUT-8; arch §7). Runs one stage of the emitters and writes, checks
// or lists that stage's files. An emitter is a file `scripts/registries/<name>.mjs` (discovered by
// listing that directory, sorted; `*.test.mjs` excluded) with fixed exports and no side effects:
//   name     its name, for messages;
//   inputs   the paths it reads, relative to the root (check-registries.mjs copies them);
//   files    its declared outputs `[{ path, empty, stage }]`: `stage` is "index" (a source index,
//            from file names and file text only) or "mirror" (from the contracts barrel or stage 2's
//            exported JSON); `empty` is a valid stand-in a merge bootstraps from when HEAD lacks the
//            file (`regen.mjs`). One emitter may declare files of both stages;
//   outputs(root, stage): Promise<[{ path, text }]>, exactly its declared files of that stage.
// Imports: an emitter module may statically import only `node:` builtins. Repository code is
// loaded only by a mirror emitter, by a dynamic `import()` inside `outputs(root, "mirror")`. While
// the modules load (every run, `--list` included) and while the index stage runs, any resolution of
// another specifier from an emitter module is refused: GEN_REGISTRIES_INDEX_IMPORT <emitter>
// <specifier>. It is enforced by a resolve hook (`module.registerHooks`) rather than a scan of the
// source: the hook sees what Node actually resolves, including computed `import()` specifiers and
// `createRequire`, which a text scan misses or misreads; it fires before the target is read, so a
// conflicted barrel is never parsed.
// Usage:
//   gen-registries.mjs --stage <index|mirror> --write   write the stage's outputs (only changed files)
//   gen-registries.mjs --stage <index|mirror>           check: GEN_REGISTRIES_STALE <path>, exit 1
//   gen-registries.mjs --list --stage <index|mirror>    print the stage's `[{ path, empty }]`
//                                                       (runs no `outputs`)
// `--root <dir>` (default: the repository holding this script, whatever the cwd) is where inputs
// are read and outputs go; `--emitters <dir>` (default: <root>/scripts/registries) is where
// emitters are found; none there is GEN_REGISTRIES_NO_EMITTERS. A stage's outputs are all computed
// before any is written, and never collected across stages.
import { existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, writeFileSync } from "node:fs";
import { registerHooks } from "node:module";
import { dirname, isAbsolute, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const STAGES = ["index", "mirror"];
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..");

class Fail extends Error {
  constructor(message, code = 1) {
    super(message);
    this.code = code;
  }
}

// The import guard: emitter module URL -> label; `open` only while a mirror's outputs run.
const guard = { emitters: new Map(), open: false, refused: [] };
let hooked = false;
function armGuard() {
  if (hooked) return;
  hooked = true;
  registerHooks({
    resolve(specifier, context, nextResolve) {
      const label = guard.emitters.get(context.parentURL);
      if (label !== undefined && !guard.open && !specifier.startsWith("node:")) {
        const message = `GEN_REGISTRIES_INDEX_IMPORT ${label} ${specifier}`;
        guard.refused.push(message);
        throw new Fail(message);
      }
      return nextResolve(specifier, context);
    },
  });
}
/** A refusal wins over whatever the emitter made of it (it may have caught the error). */
function throwRefused() {
  if (guard.refused.length) throw new Fail(guard.refused[0]);
}

const USAGE = "usage: gen-registries [--root <dir>] [--emitters <dir>] (--list --stage <index|mirror> | --stage <index|mirror> [--write])";

function parseArgs(argv) {
  const opts = { root: REPO, emitters: null, stage: null, write: false, list: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--write") opts.write = true;
    else if (a === "--list") opts.list = true;
    else if ((a === "--root" || a === "--emitters" || a === "--stage") && i + 1 < argv.length) opts[a.slice(2)] = argv[++i];
    else throw new Fail(`GEN_REGISTRIES_USAGE: unknown argument ${a}; ${USAGE}`, 2);
  }
  if (!STAGES.includes(opts.stage)) throw new Fail(`GEN_REGISTRIES_USAGE: --stage must be ${STAGES.join(" or ")}; ${USAGE}`, 2);
  if (opts.list && opts.write) throw new Fail(`GEN_REGISTRIES_USAGE: --list writes nothing; ${USAGE}`, 2);
  opts.root = resolve(opts.root);
  opts.emitters = resolve(opts.emitters ?? join(opts.root, "scripts/registries"));
  return opts;
}

const relPath = (p) => typeof p === "string" && p !== "" && !isAbsolute(p) && !normalize(p).startsWith("..") && !p.includes("\\");

function validate(file, m) {
  const bad = (why) => new Fail(`GEN_REGISTRIES_BAD_EMITTER ${file}: ${why}`);
  if (typeof m.name !== "string" || !m.name) throw bad("exports no `name`");
  if ("stage" in m) throw bad("a module-level `stage` is not read; declare `stage` on each of `files`");
  if (!Array.isArray(m.inputs) || !m.inputs.every(relPath)) throw bad("`inputs` must be an array of relative paths");
  if (!Array.isArray(m.files) || !m.files.length) throw bad("`files` must declare at least one output");
  for (const f of m.files) {
    if (!relPath(f?.path) || typeof f.empty !== "string" || !STAGES.includes(f.stage)) {
      throw bad(`each of \`files\` is \`{ path, empty, stage }\`: a relative path, a string, ${STAGES.join(" or ")}`);
    }
  }
  if (typeof m.outputs !== "function") throw bad("exports no `outputs(root, stage)`");
  return { file, name: m.name, inputs: m.inputs, files: m.files, outputs: m.outputs };
}

/** Every emitter in `dir` (all stages), sorted by file name; one declared file has one owner.
 * Loads them under the import guard; none is GEN_REGISTRIES_NO_EMITTERS. */
export async function loadEmitters(dir, label = (f) => f) {
  const names = existsSync(dir)
    ? readdirSync(dir)
        .filter((f) => f.endsWith(".mjs") && !f.endsWith(".test.mjs"))
        .sort()
    : [];
  if (!names.length) throw new Fail(`GEN_REGISTRIES_NO_EMITTERS ${dir} holds no emitter (scripts/registries/<name>.mjs)`);
  armGuard();
  const emitters = [];
  const owner = new Map();
  for (const f of names) {
    // Node names a loaded module by its real path (the parentURL the hook sees), so key by that.
    const url = pathToFileURL(realpathSync(join(dir, f))).href;
    guard.emitters.set(url, label(f));
    let m;
    try {
      m = await import(url);
    } catch (err) {
      throwRefused();
      throw err;
    }
    throwRefused();
    const e = validate(label(f), m);
    for (const { path } of e.files) {
      if (owner.has(path)) throw new Fail(`GEN_REGISTRIES_BAD_EMITTER ${e.file}: ${path} is declared by both ${owner.get(path)} and ${e.name}`);
      owner.set(path, e.name);
    }
    emitters.push(e);
  }
  return emitters;
}

/** Runs one stage's emitters; returns `[{ path, text }]` for all of them, nothing written. */
async function compute(root, emitters, stage) {
  const out = [];
  for (const e of emitters) {
    const declared = new Set(e.files.filter((f) => f.stage === stage).map((f) => f.path));
    if (!declared.size) continue;
    let produced;
    guard.open = stage === "mirror";
    try {
      produced = await e.outputs(root, stage);
    } catch (err) {
      throwRefused();
      throw err instanceof Fail ? err : new Fail(`GEN_REGISTRIES_EMITTER_FAILED ${e.name}: ${err?.message ?? err}`);
    } finally {
      guard.open = false;
    }
    throwRefused();
    const seen = new Set();
    for (const o of produced ?? []) {
      if (!declared.has(o?.path)) throw new Fail(`GEN_REGISTRIES_UNDECLARED ${e.name}: ${o?.path} is not one of its ${stage} files`);
      if (typeof o.text !== "string") throw new Fail(`GEN_REGISTRIES_EMITTER_FAILED ${e.name}: ${o.path} has no text`);
      seen.add(o.path);
      out.push(o);
    }
    const missing = [...declared].filter((p) => !seen.has(p));
    if (missing.length) throw new Fail(`GEN_REGISTRIES_EMITTER_FAILED ${e.name}: produced no ${missing.join(", ")}`);
  }
  return out;
}

const read = (full) => (existsSync(full) ? readFileSync(full, "utf8") : null);

export async function main(argv) {
  const opts = parseArgs(argv);
  const label = (f) => {
    const full = join(opts.emitters, f);
    return full.startsWith(opts.root + sep) ? full.slice(opts.root.length + 1).split(sep).join("/") : f;
  };
  const emitters = await loadEmitters(opts.emitters, label);
  if (opts.list) {
    const files = emitters.flatMap((e) => e.files.filter((f) => f.stage === opts.stage));
    console.log(JSON.stringify(files.map(({ path, empty }) => ({ path, empty }))));
    return;
  }
  const outputs = await compute(opts.root, emitters, opts.stage);
  const stale = outputs.filter((o) => read(join(opts.root, o.path)) !== o.text);
  if (!opts.write) {
    for (const o of stale) console.log(`GEN_REGISTRIES_STALE ${o.path}`);
    if (stale.length) process.exitCode = 1;
    return;
  }
  for (const o of stale) {
    const full = join(opts.root, o.path);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, o.text);
    console.log(`gen-registries: wrote ${o.path}`);
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).catch((e) => {
    console.log(e instanceof Fail ? e.message : `GEN_REGISTRIES_FAILED: ${e.stack ?? e}`);
    process.exitCode = e instanceof Fail ? e.code : 1;
  });
}
