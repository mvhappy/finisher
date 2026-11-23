// The registry generator (#230, XCUT-8; arch §7). Runs the emitters of one stage and writes, checks
// or lists their outputs. An emitter is a file `scripts/registries/<name>.mjs` (discovered by
// listing that directory, sorted; `*.test.mjs` excluded) with fixed exports and no side effects:
//   name     its name, for messages;
//   stage    "index" (reads only file names and file text; imports no repository code) or
//            "mirror" (may import the contracts barrel or read stage 2's exported JSON);
//   inputs   the paths it reads, relative to the root (check-registries.mjs copies them);
//   files    its declared outputs `[{ path, empty }]`: `empty` is a valid stand-in a merge
//            bootstraps from when HEAD lacks the file (`regen.mjs`);
//   outputs(root): Promise<[{ path, text }]>, exactly the declared files.
// Usage:
//   gen-registries.mjs --stage <index|mirror> --write   write the stage's outputs (only changed files)
//   gen-registries.mjs --stage <index|mirror>           check: GEN_REGISTRIES_STALE <path>, exit 1
//   gen-registries.mjs --list --stage <index|mirror>    print `[{ path, empty }]` (runs no emitter)
// `--root <dir>` (default: cwd) is where inputs are read and outputs go; `--emitters <dir>`
// (default: <root>/scripts/registries) is where emitters are found. A stage's outputs are all
// computed before any is written, and never collected across stages.
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const STAGES = ["index", "mirror"];

class Fail extends Error {
  constructor(message, code = 1) {
    super(message);
    this.code = code;
  }
}

const USAGE = "usage: gen-registries [--root <dir>] [--emitters <dir>] (--list --stage <index|mirror> | --stage <index|mirror> [--write])";

function parseArgs(argv) {
  const opts = { root: process.cwd(), emitters: null, stage: null, write: false, list: false };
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
  if (!STAGES.includes(m.stage)) throw bad(`\`stage\` must be ${STAGES.join(" or ")}`);
  if (!Array.isArray(m.inputs) || !m.inputs.every(relPath)) throw bad("`inputs` must be an array of relative paths");
  if (!Array.isArray(m.files) || !m.files.length) throw bad("`files` must declare at least one output");
  for (const f of m.files) {
    if (!relPath(f?.path) || typeof f.empty !== "string") throw bad("each of `files` is `{ path, empty }` with a relative path and a string");
  }
  if (typeof m.outputs !== "function") throw bad("exports no `outputs(root)`");
  return { file, name: m.name, stage: m.stage, inputs: m.inputs, files: m.files, outputs: m.outputs };
}

/** Every emitter in `dir` (all stages), sorted by file name; one declared file has one owner. */
export async function loadEmitters(dir, label = (f) => f) {
  if (!existsSync(dir)) return [];
  const names = readdirSync(dir)
    .filter((f) => f.endsWith(".mjs") && !f.endsWith(".test.mjs"))
    .sort();
  const emitters = [];
  const owner = new Map();
  for (const f of names) {
    const e = validate(label(f), await import(pathToFileURL(join(dir, f)).href));
    for (const { path } of e.files) {
      if (owner.has(path)) throw new Fail(`GEN_REGISTRIES_BAD_EMITTER ${e.file}: ${path} is declared by both ${owner.get(path)} and ${e.name}`);
      owner.set(path, e.name);
    }
    emitters.push(e);
  }
  return emitters;
}

/** Runs one stage's emitters; returns `[{ path, text }]` for all of them, nothing written. */
async function compute(root, emitters) {
  const out = [];
  for (const e of emitters) {
    let produced;
    try {
      produced = await e.outputs(root);
    } catch (err) {
      throw new Fail(`GEN_REGISTRIES_EMITTER_FAILED ${e.name}: ${err?.message ?? err}`);
    }
    const declared = new Set(e.files.map((f) => f.path));
    const seen = new Set();
    for (const o of produced ?? []) {
      if (!declared.has(o?.path)) throw new Fail(`GEN_REGISTRIES_UNDECLARED ${e.name}: ${o?.path} is not in its \`files\``);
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
    const rel = join(opts.emitters, f).slice(opts.root.length + 1);
    return join(opts.emitters, f).startsWith(opts.root + sep) ? rel.split(sep).join("/") : f;
  };
  const emitters = (await loadEmitters(opts.emitters, label)).filter((e) => e.stage === opts.stage);
  if (opts.list) {
    console.log(JSON.stringify(emitters.flatMap((e) => e.files.map(({ path, empty }) => ({ path, empty })))));
    return;
  }
  const outputs = await compute(opts.root, emitters);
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
