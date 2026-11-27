// A model schema bump re-blesses the goldens of the current schema (a land-check step; the real case:
// the mask-list merge raised the schema 11 → 12 and left crates/fin-wasm/tests/golden/fonts.json
// at 11, so fin-wasm's `fonts` test failed on integration).
//
//   node scripts/check-golden-schema.mjs [--root <dir>] [--base <rev>] [--head <rev>]
//
// Base: `--base`, else LAND_BASE; head: `--head`, else LAND_HEAD, else HEAD. When the generated
// schema's `x-schemaVersion` (packages/core-types/schema/fin-core.schema.json, the tree's
// SCHEMA_VERSION) differs between them, every tracked JSON or NDJSON file that at base carried
// `"schemaVersion": <base's version>` (a golden of the schema then current) and is byte-for-byte
// the same at head (nobody re-blessed it) is reported, unless it is exempt below. A file that
// changed, moved or went away is taken as handled; its own test judges its content. Without a
// bump it passes; a tree whose version it cannot read fails (exit 2).
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { SCHEMA, schemaVersionOf, withoutGitVars } from "./check-skew-pin.mjs";

/** Files that stay at an older schema by design: each with the reason. */
export const EXEMPT = [
  {
    test: (p) => p === "third_party/skew-client.json",
    reason: "the N-1 client pin sits one schema behind on purpose; scripts/check-skew-pin.mjs moves it with every bump",
  },
  {
    test: (p) => p.split("/").includes("upgrade_golden"),
    reason: "upgrade inputs and outputs at the schema they were written at: the upcasters' fixtures, never re-blessed",
  },
  {
    test: (p) => /_v\d+\.json$/.test(p),
    reason: "its name pins the schema it was written at (fin-store's expected_v<N>.json upgrade snapshots)",
  },
  {
    test: (p) => /^crates\/fin-store\/tests\/fixtures\/[^/]+\/folder\//.test(p),
    reason: "a store as an older Finisher wrote it: fin-store's upgrade input, opened through the upcaster",
  },
  {
    test: (p) => p.startsWith("crates/fin-audio/tests/a0/plans/"),
    reason: "A0 inputs read through the snapshot upcaster; their hashes are frozen by AUDIO_VERSION (check-a0-history.mjs)",
  },
  {
    test: (p) => p === "crates/fin/tests/view_golden/project.json",
    reason: "the `fin view` goldens' input project, read through the snapshot upcaster (at schema 2 since 4C)",
  },
];

/** The exemption reason for `path`, or null. */
export function exemption(path, exempt = EXEMPT) {
  return exempt.find((e) => e.test(path))?.reason ?? null;
}

/** Whether JSON `text` carries `"schemaVersion": <version>` anywhere. */
export function carriesVersion(text, version) {
  return new RegExp(`"schemaVersion"\\s*:\\s*${version}(?![0-9.])`).test(text);
}

/**
 * The stale goldens of a bump. `base`: [{path, blob, text}] the JSON files at base; `headBlob`:
 * path → the blob id at head (undefined: gone). Returns {stale: [path], exempt: [{path, reason}]}.
 */
export function staleGoldens({ oldVersion, base, headBlob, exempt = EXEMPT }) {
  const stale = [];
  const skipped = [];
  for (const f of base) {
    if (!carriesVersion(f.text, oldVersion) || headBlob(f.path) !== f.blob) continue;
    const reason = exemption(f.path, exempt);
    if (reason) skipped.push({ path: f.path, reason });
    else stale.push(f.path);
  }
  return { stale: stale.sort(), exempt: skipped };
}

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 30, env: withoutGitVars() });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")} failed: ${(r.stderr ?? "").trim()}`);
  return r.stdout;
}

/** The golden files read: JSON and NDJSON (fin's RPC fixtures carry `schemaVersion` per line). */
export const GOLDEN = /\.(json|ndjson)$/;

/** path → blob id of every golden file in `rev`'s tree. */
function jsonBlobs(root, rev) {
  const map = new Map();
  for (const line of git(root, ["ls-tree", "-r", "-z", "--full-tree", rev]).split("\0")) {
    const m = /^\d+ blob ([0-9a-f]+)\t(.+)$/s.exec(line);
    if (m && GOLDEN.test(m[2])) map.set(m[2], m[1]);
  }
  return map;
}

/** Older trees: the model's own constant (`REAL_SCHEMA_VERSION`, before it `SCHEMA_VERSION`). */
export const MODEL_SOURCES = ["crates/fin-core/src/model/mod.rs", "crates/fin-core/src/model.rs"];

/** The literal schema version a model source declares, or null. */
export function modelVersionOf(text) {
  const m = /\bREAL_SCHEMA_VERSION: u32 = (\d+)/.exec(text) ?? /\bSCHEMA_VERSION: u32 = (\d+)/.exec(text);
  return m ? Number(m[1]) : null;
}

/** The tree's schema version at `rev`: the generated schema's `x-schemaVersion`, else the
 * model's constant (a tree from before the schema carried it), else null. */
export function versionAt(root, rev) {
  const show = (path) => {
    const r = spawnSync("git", ["show", `${rev}:${path}`], { cwd: root, encoding: "utf8", maxBuffer: 1 << 30, env: withoutGitVars() });
    return r.status === 0 ? r.stdout : null;
  };
  const schema = show(SCHEMA);
  const v = schema === null ? null : schemaVersionOf(schema);
  if (v !== null) return v;
  for (const path of MODEL_SOURCES) {
    const text = show(path);
    const m = text === null ? null : modelVersionOf(text);
    if (m !== null) return m;
  }
  return null;
}

/** The check over a repository: {from, to, stale, exempt} (from === to: no bump). */
export function check(root, baseRev, headRev) {
  const from = versionAt(root, baseRev);
  const to = versionAt(root, headRev);
  // A tree whose schema version cannot be read must not pass as "no bump".
  if (from === null || to === null) throw new Error(`cannot read the schema version at ${from === null ? baseRev : headRev} (${SCHEMA} or ${MODEL_SOURCES.join(", ")})`);
  if (from === to) return { from, to, stale: [], exempt: [] };
  const baseBlobs = jsonBlobs(root, baseRev);
  const headBlobs = jsonBlobs(root, headRev);
  // Only files that mention the old version are read (git grep over the base tree).
  const g = spawnSync("git", ["grep", "-l", "-E", `"schemaVersion"[[:space:]]*:[[:space:]]*${from}([^0-9.]|$)`, baseRev, "--", "*.json", "*.ndjson"], {
    cwd: root, encoding: "utf8", maxBuffer: 1 << 30, env: withoutGitVars(),
  });
  if (g.status !== 0 && g.status !== 1) throw new Error(`git grep failed: ${(g.stderr ?? "").trim()}`);
  const prefix = `${baseRev}:`;
  const base = g.stdout.split("\n").filter(Boolean).map((l) => {
    const path = l.startsWith(prefix) ? l.slice(prefix.length) : l;
    return { path, blob: baseBlobs.get(path), text: git(root, ["cat-file", "blob", baseBlobs.get(path)]) };
  });
  return { from, to, ...staleGoldens({ oldVersion: from, base, headBlob: (p) => headBlobs.get(p) }) };
}

function arg(argv, name) {
  const i = argv.indexOf(name);
  return i === -1 ? undefined : argv[i + 1];
}

function main(argv = process.argv) {
  const root = arg(argv, "--root") ?? process.cwd();
  const baseRev = arg(argv, "--base") ?? process.env.LAND_BASE;
  const headRev = arg(argv, "--head") ?? process.env.LAND_HEAD ?? "HEAD";
  if (!baseRev) {
    console.error("check-golden-schema: give --base <rev> (or LAND_BASE)");
    process.exitCode = 2;
    return;
  }
  let r;
  try {
    r = check(root, baseRev, headRev);
  } catch (e) {
    console.error(`check-golden-schema: ${e.message}`);
    process.exitCode = 2;
    return;
  }
  if (r.from === r.to) {
    console.log(`check-golden-schema: no schema bump (${r.from} → ${r.to}): nothing to check`);
    return;
  }
  for (const e of r.exempt) console.log(`check-golden-schema: exempt ${e.path} (${e.reason})`);
  for (const p of r.stale) {
    console.log(`check-golden-schema: ${p} still carries "schemaVersion": ${r.from} after the bump ${r.from} → ${r.to}: re-bless it (or exempt it in scripts/check-golden-schema.mjs with a reason)`);
  }
  console.log(`check-golden-schema: schema ${r.from} → ${r.to}: ${r.stale.length} stale golden(s), ${r.exempt.length} exempt`);
  process.exitCode = r.stale.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
