import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { rootArg, walk } from "./walk.mjs";

// Test hooks must never reach a shipped binary.
// - `test-hooks` features (`fin-store/test-hooks`: fault injection, the passive follower;
//   `fin/test-hooks`: `FIN_OFFLINE_SNAPSHOT`, `FIN_TEST_COMMIT_GATE`) and
//   `fin-registry/test-http` (the HTTP transport for `tuf-conformance`): the normal (non-dev)
//   feature graph of the workspace's default members must not enable one (TEST_HOOKS_IN_BUILD).
//   Only dev-dependencies (fin's self dev-dependency), `fin-store-xhost`, built alone, and
//   `fin-registry`'s own tests and conformance example do.
// - fin's hook variables (`FIN_OFFLINE_SNAPSHOT`, any `FIN_TEST_*`) are read only through
//   `backend::test_hook`, which is off without the feature: a direct `env::var`/`var_os` of
//   one in `crates/fin/src`, by name or through its `*_ENV` constant, is TEST_HOOK_UNGUARDED.
const root = rootArg();
// Test-only features: any crate's `test-hooks` or `test-http`, and `fin-compositor`'s CPU
// reference (spec 6 §13.2: the oracle never ships; 6D Task 25 review) and software-adapter
// `oracle` harness (8H Task 20).
const TEST_ONLY_LINE = /(?: feature "(?:test-hooks|test-http)"|^fin-compositor feature "(?:reference|oracle)")/;
const TEST_ONLY = new RegExp(TEST_ONLY_LINE.source, "m");
let failed = false;
const r = spawnSync(
  "cargo",
  ["tree", "-e", "features,normal", "--prefix", "none", "--manifest-path", join(root, "Cargo.toml")],
  { encoding: "utf8" },
);
if (r.error || r.status !== 0) {
  process.stdout.write(r.stdout ?? "");
  process.stderr.write(r.stderr ?? "");
  console.log(`TEST_HOOKS_IN_BUILD: cargo tree failed${r.error ? ` (${r.error.message})` : ""}`);
  failed = true;
} else if (TEST_ONLY.test(r.stdout)) {
  const lines = r.stdout.split("\n").filter((l) => TEST_ONLY_LINE.test(l));
  console.log(`TEST_HOOKS_IN_BUILD: the default members' build enables ${[...new Set(lines)].join(", ")}; keep crates that enable them out of default-members`);
  failed = true;
}

// `cargo tree` does not show a root package's own features: no manifest may turn
// `test-hooks` on by default.
const DEFAULT_HOOKS = /^\s*default\s*=\s*\[[^\]]*"test-hooks"/m;
for (const file of walk(root)) {
  if (!/^crates\/[^/]+\/Cargo\.toml$/.test(file)) continue;
  if (DEFAULT_HOOKS.test(readFileSync(join(root, file), "utf8"))) {
    console.log(`TEST_HOOKS_IN_BUILD: ${file} enables "test-hooks" by default`);
    failed = true;
  }
}

// Hook names: `FIN_OFFLINE_SNAPSHOT` and every `FIN_TEST_*`, as literals or through the
// `*_ENV` constants fin defines for them.
const HOOK_NAME = /^(FIN_OFFLINE_SNAPSHOT|FIN_TEST_[A-Z0-9_]+)$/;
const finSources = [...walk(root)].filter((f) => f.startsWith("crates/fin/src/") && f.endsWith(".rs"));
const texts = new Map(finSources.map((f) => [f, readFileSync(join(root, f), "utf8")]));
const hookConsts = new Set();
for (const text of texts.values()) {
  for (const m of text.matchAll(/const\s+([A-Z0-9_]+_ENV)\s*:\s*&str\s*=\s*"([A-Z0-9_]+)"/g)) {
    if (HOOK_NAME.test(m[2])) hookConsts.add(m[1]);
  }
}
const READ = /env::var(?:_os)?\(\s*(?:"([A-Z0-9_]+)"|(?:[a-z_][a-z0-9_]*::)*([A-Z0-9_]+_ENV)\b)/g;
for (const [file, text] of texts) {
  text.split("\n").forEach((line, i) => {
    for (const m of line.matchAll(READ)) {
      if ((m[1] !== undefined && HOOK_NAME.test(m[1])) || (m[2] !== undefined && hookConsts.has(m[2]))) {
        console.log(`TEST_HOOK_UNGUARDED: ${file}:${i + 1} reads a test hook directly; use backend::test_hook`);
        failed = true;
      }
    }
  });
}
// (The analysis hooks' rule is at the end.)
// finisherd's test hooks: the egress broker's resolver and address exception
// (`egress-test-hooks.ts`, sp8b Task 8) are made only by tests; an import of that file from
// any other source of an app is TEST_HOOK_UNGUARDED (the broker also refuses hooks unless
// fin-node is its `test-hooks` build).
const TS_HOOK_IMPORT = /(?:from\s*|import\s*\(\s*|import\s+)["'][^"']*\/egress-test-hooks(?:\.ts)?["']/;
for (const file of walk(root)) {
  if (!/^apps\/[^/]+\/src\/.*\.(?:ts|mts|js|mjs)$/.test(file) || file.endsWith("/egress-test-hooks.ts")) continue;
  readFileSync(join(root, file), "utf8").split("\n").forEach((line, i) => {
    if (TS_HOOK_IMPORT.test(line)) {
      console.log(`TEST_HOOK_UNGUARDED: ${file}:${i + 1} imports the egress test hooks; only tests may`);
      failed = true;
    }
  });
}
// The speech languages hook (8C Task 21, Decision 24): `FIN_TEST_SPEECH_LANGUAGES` is named only
// by `apps/finisherd/src/analysis/test-hooks.ts`, which must gate on fin-node's `testHooks`; no
// other source under `apps/*/src` names it, and no other file under `apps/finisherd/src/analysis/`
// reads any `FIN_TEST_*` (tests set it freely).
const ANALYSIS_HOOKS = "apps/finisherd/src/analysis/test-hooks.ts";
const SPEECH_HOOK = /FIN_TEST_SPEECH_LANGUAGES/;
const ANY_HOOK = /\bFIN_TEST_[A-Z0-9_]+/;
for (const file of walk(root)) {
  if (!/^apps\/[^/]+\/src\/.*\.(?:ts|mts|js|mjs)$/.test(file)) continue;
  const text = readFileSync(join(root, file), "utf8");
  if (file === ANALYSIS_HOOKS) {
    if (!/\btestHooks\b/.test(text)) {
      console.log(`TEST_HOOK_UNGUARDED: ${file} does not check testHooks (fin-node's test-hooks build)`);
      failed = true;
    }
    continue;
  }
  const analysis = file.startsWith("apps/finisherd/src/analysis/");
  text.split("\n").forEach((line, i) => {
    if (SPEECH_HOOK.test(line) || (analysis && ANY_HOOK.test(line))) {
      console.log(`TEST_HOOK_UNGUARDED: ${file}:${i + 1} reads a test hook; analysis hooks are read only in ${ANALYSIS_HOOKS}`);
      failed = true;
    }
  });
}
// The media workers' hang-scale hook (#1033): `FIN_TEST_HANG_SCALE` is named only by
// `apps/finisherd/src/jobs/test-hang-scale.ts`, which must gate on fin-node's `testHooks`; no
// other source under `apps/*/src` names it (tests and vitest.config.ts set it freely).
const HANG_SCALE_HOOKS = "apps/finisherd/src/jobs/test-hang-scale.ts";
for (const file of walk(root)) {
  if (!/^apps\/[^/]+\/src\/.*\.(?:ts|mts|js|mjs)$/.test(file)) continue;
  const text = readFileSync(join(root, file), "utf8");
  if (file === HANG_SCALE_HOOKS) {
    if (!/\btestHooks\b/.test(text)) {
      console.log(`TEST_HOOK_UNGUARDED: ${file} does not check testHooks (fin-node's test-hooks build)`);
      failed = true;
    }
    continue;
  }
  text.split("\n").forEach((line, i) => {
    if (/FIN_TEST_HANG_SCALE/.test(line)) {
      console.log(`TEST_HOOK_UNGUARDED: ${file}:${i + 1} names FIN_TEST_HANG_SCALE; only ${HANG_SCALE_HOOKS} may`);
      failed = true;
    }
  });
}
if (failed) process.exitCode = 1;
