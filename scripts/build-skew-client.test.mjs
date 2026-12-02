import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { basename, delimiter, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot } from "./gate-helpers.mjs";
import { seamMissing } from "./build-skew-client.mjs";

const SCRIPT = fileURLToPath(new URL("./build-skew-client.mjs", import.meta.url));
const SCHEMA = "packages/core-types/schema/fin-core.schema.json";
const PIN = "third_party/skew-client.json";
const WASM_JS = "packages/preview/dist/wasm/fin_wasm.js";
const SNAPSHOT_JS = "packages/preview/dist/session/snapshot.js";
const SEAM = {
  "packages/preview/src/session/rpc.ts": ["PreviewRpc"],
  [SNAPSHOT_JS]: ["PreviewSession"],
  [WASM_JS]: ["Session", "Session.fromSnapshot", "Session.apply", "Session.stateHash"],
};

function git(root, ...args) {
  const r = spawnSync(
    "git",
    ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args],
    { cwd: root, encoding: "utf8" },
  );
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

function put(root, path, text) {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), text);
}

function commit(root, msg) {
  git(root, "add", ".");
  git(root, "commit", "-q", "-m", msg);
  return git(root, "rev-parse", "HEAD");
}

const WASM_FULL = [
  "export class Session {",
  "  static fromSnapshot(project_json, rev) { return new Session(); }",
  "  apply(tx) { return 1; }",
  "  stateHash() { return 'h'; }",
  "}",
  "",
].join("\n");
const WASM_NO_STATE_HASH = "export class Session {\n  static fromSnapshot(p) { return new Session(); }\n  apply(tx) { return 1; }\n}\n";

/** The old tree's two build scripts: each logs its run (and the CARGO_TARGET_DIR it saw) and
 * writes its half of dist/; build-preview fails when STUB_FAIL is set. */
function stubs(root, wasmJs) {
  const log = `import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
const log = (what) => appendFileSync(process.env.STUB_LOG, what + " " + process.env.CARGO_TARGET_DIR + " " + (process.env.FIN_WASM_DIR ?? "-") + "\\n");
`;
  put(
    root,
    "scripts/build-wasm.mjs",
    `${log}log("build-wasm");
mkdirSync("packages/preview/dist/wasm", { recursive: true });
writeFileSync(${JSON.stringify(WASM_JS)}, ${JSON.stringify(wasmJs)});
`,
  );
  put(
    root,
    "scripts/build-preview.mjs",
    `${log}log("build-preview");
if (process.env.STUB_FAIL) process.exit(3);
mkdirSync("packages/preview/dist/session", { recursive: true });
writeFileSync(${JSON.stringify(SNAPSHOT_JS)}, "export class PreviewSession {}\\n");
`,
  );
  put(root, "packages/preview/src/session/rpc.ts", "export interface PreviewRpc {\n  call(): void;\n}\n");
}

const schema = (root, v) => put(root, SCHEMA, JSON.stringify({ "x-schemaVersion": v }) + "\n");

/** A repository at schema 9 whose first commit (schema 8, with the stub build scripts) is pinned;
 * `wasmJs` is what that commit's build-wasm writes. */
function repo({ wasmJs = WASM_FULL, nullPin = false } = {}) {
  const root = fixtureRoot({ "README.md": "x\n" });
  git(root, "init", "-q", "-b", "main");
  schema(root, 8);
  stubs(root, wasmJs);
  const old = commit(root, "c0");
  if (!nullPin) {
    schema(root, 9);
    commit(root, "step");
  }
  put(root, PIN, JSON.stringify({ commit: nullPin ? null : old, schemaVersion: 8, firstClientSchema: 8, seam: SEAM }, null, 2) + "\n");
  commit(root, "pin");
  return { root, old };
}

const WIN = process.platform === "win32";
/** The environment's own spelling of PATH (`Path` on Windows), so the stub's dir is not a second key. */
const PATH_KEY = Object.keys(process.env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";

/** A fresh target dir and a PATH whose `pnpm` only logs its arguments. */
function env(extra = {}) {
  const dir = fixtureRoot({});
  const bin = join(dir, "bin");
  const log = join(dir, "log.txt");
  writeFileSync(log, "");
  mkdirSync(bin);
  // The script runs `pnpm` through the shell on Windows, which finds `pnpm.cmd` (#719).
  if (WIN) writeFileSync(join(bin, "pnpm.cmd"), `@>>"${log}" echo pnpm %*\r\n`); // redirect first: a final digit argument is not a handle
  else writeFileSync(join(bin, "pnpm"), `#!/bin/sh\necho "pnpm $*" >> "${log}"\n`);
  if (!WIN) chmodSync(join(bin, "pnpm"), 0o755);
  const target = join(dir, "target");
  return {
    target,
    log,
    bin,
    vars: {
      ...process.env,
      [PATH_KEY]: `${bin}${delimiter}${process.env[PATH_KEY]}`,
      CARGO_TARGET_DIR: target,
      FIN_WASM_DIR: join(dir, "elsewhere"),
      FIN_SKEW_MIN_FREE_GB: "0",
      STUB_LOG: log,
      ...extra,
    },
  };
}

function run(root, e, ...args) {
  const r = spawnSync(process.execPath, [SCRIPT, "--root", root, ...args], { encoding: "utf8", env: e.vars });
  return { code: r.status, out: r.stdout + r.stderr };
}

const worktrees = (root) => git(root, "worktree", "list", "--porcelain").split("\n").filter((l) => l.startsWith("worktree "));
const logLines = (e) => readFileSync(e.log, "utf8").split(/\r?\n/).filter(Boolean); // `pnpm.cmd` echoes CRLF

test("null_pin_builds_nothing", () => {
  const { root } = repo({ nullPin: true });
  const e = env();
  const r = run(root, e);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /no N-1 client: the tree is at firstClientSchema 8/);
  assert.equal(existsSync(e.target), false);
  assert.deepEqual(logLines(e), []);
  assert.equal(worktrees(root).length, 1);
});

test("a null pin past firstClientSchema is refused, not skipped", () => {
  const { root } = repo({ nullPin: true });
  schema(root, 9);
  commit(root, "step");
  const e = env();
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_STEP/);
  assert.deepEqual(logLines(e), []);
});

test("builds_into_target_subdir_only", () => {
  const { root, old } = repo();
  const e = env();
  const r = run(root, e);
  assert.equal(r.code, 0, r.out);
  // The script works under the target dir's real path (macOS `/tmp` and `/var` are links).
  const out = join(realpathSync.native(e.target), "skew-client", old);
  const dist = join(out, "src/packages/preview/dist");
  assert.match(r.out, new RegExp(dist.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")));
  assert.ok(existsSync(join(dist, "wasm/fin_wasm.js")));
  assert.deepEqual(readdirSync(e.target), ["skew-client"]);
  assert.deepEqual(readdirSync(join(e.target, "skew-client")), [old]);
  // The old tree's own target dir, never the caller's; FIN_WASM_DIR does not redirect its dist.
  assert.deepEqual(logLines(e), [
    "pnpm install --frozen-lockfile --offline",
    `build-wasm ${join(out, "target")} -`,
    `build-preview ${join(out, "target")} -`,
  ]);
  assert.equal(git(root, "status", "--porcelain"), "");
});

test("FIN_SKEW_CLIENT_ONLINE=1 installs the old tree online, still from its frozen lockfile", () => {
  const { root } = repo();
  const e = env({ FIN_SKEW_CLIENT_ONLINE: "1" });
  const r = run(root, e);
  assert.equal(r.code, 0, r.out);
  assert.equal(logLines(e)[0], "pnpm install --frozen-lockfile");
});

test("a node under a path with spaces runs the node build steps (#738)", () => {
  const { root } = repo();
  const e = env();
  // As the default Windows install (`C:\\Program Files\\nodejs`): the steps run this node.
  const spaced = join(dirname(e.target), "node with spaces");
  mkdirSync(spaced);
  const node = join(spaced, basename(process.execPath));
  try {
    linkSync(process.execPath, node);
  } catch {
    copyFileSync(process.execPath, node);
  }
  const r = spawnSync(node, [SCRIPT, "--root", root], { encoding: "utf8", env: e.vars });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.deepEqual(logLines(e).map((l) => l.split(" ")[0]), ["pnpm", "build-wasm", "build-preview"]);
});

test("a hook's GIT_DIR / GIT_INDEX_FILE do not redirect the parent's git calls", () => {
  const { root, old } = repo();
  const other = repo().root;
  const e = env({ GIT_DIR: join(other, ".git"), GIT_INDEX_FILE: join(other, ".git/index"), GIT_WORK_TREE: other });
  const r = run(root, e);
  assert.equal(r.code, 0, r.out);
  assert.equal(worktrees(root).length, 2);
  assert.equal(worktrees(other).length, 1);
  assert.ok(existsSync(join(e.target, "skew-client", old, "built.json")));
  const clean = run(root, e, "--clean");
  assert.equal(clean.code, 0, clean.out);
  assert.equal(worktrees(root).length, 1);
});

test("the default profile dirs and a target inside the checkout are refused", () => {
  const { root } = repo();
  const cases = [
    { CARGO_TARGET_DIR: "" },
    { CARGO_TARGET_DIR: join(env().target, "debug") },
    { CARGO_TARGET_DIR: join(env().target, "release") },
    { CARGO_TARGET_DIR: join(root, "target") },
  ];
  for (const extra of cases) {
    const e = env(extra);
    const r = run(root, e);
    assert.equal(r.code, 1, `${extra.CARGO_TARGET_DIR}: ${r.out}`);
    assert.match(r.out, /SKEW_BUILD_TARGET: /);
    assert.deepEqual(logLines(e), []);
  }
  assert.equal(worktrees(root).length, 1);
});

test("second_run_reuses_cache", () => {
  const { root } = repo();
  const e = env();
  assert.equal(run(root, e).code, 0);
  const before = logLines(e).length;
  const r = run(root, e);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /cached/);
  assert.equal(logLines(e).length, before);
});

test("a cached build whose dist lost a seam export fails and is dropped", () => {
  const { root, old } = repo();
  const e = env();
  assert.equal(run(root, e).code, 0);
  writeFileSync(join(e.target, "skew-client", old, "src", WASM_JS), WASM_NO_STATE_HASH);
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_SEAM_MISSING: .*Session\.stateHash/);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
  assert.equal(worktrees(root).length, 1);
});

test("a cached dist changed after its build fails and is dropped", () => {
  const { root, old } = repo();
  const e = env();
  assert.equal(run(root, e).code, 0);
  const file = join(e.target, "skew-client", old, "src", WASM_JS);
  writeFileSync(file, readFileSync(file, "utf8") + "\n// rebuilt from another tree\n");
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_DIST_SHA: the cached .* changed since it was built/);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
});

test("failed_build_leaves_no_worktree", () => {
  const { root, old } = repo();
  const e = env({ STUB_FAIL: "1" });
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_BUILD_FAILED: .*build-preview/);
  assert.equal(worktrees(root).length, 1);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
  // A later run starts again from a clean slate.
  const again = run(root, { ...e, vars: { ...e.vars, STUB_FAIL: "" } });
  assert.equal(again.code, 0, again.out);
});

// POSIX signals only: Windows has no SIGTERM to kill a step with.
test("a build step killed by a signal drops the worktree and exits 128 + the signal", { skip: WIN }, () => {
  const { root, old } = repo();
  const e = env();
  writeFileSync(join(e.bin, "pnpm"), "#!/bin/sh\nkill -TERM $$\n");
  const r = run(root, e);
  assert.equal(r.code, 143, r.out);
  assert.match(r.out, /SKEW_BUILD_INTERRUPTED: .*SIGTERM/);
  assert.equal(worktrees(root).length, 1);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
});

test("seam_export_missing_fails", () => {
  const { root, old } = repo({ wasmJs: WASM_NO_STATE_HASH });
  const e = env();
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_SEAM_MISSING: .*fin_wasm\.js.*Session\.stateHash/);
  assert.doesNotMatch(r.out, /Session\.apply/);
  assert.equal(worktrees(root).length, 1);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
});

test("a distSha256 that does not match fails", () => {
  const { root, old } = repo();
  const pin = JSON.parse(readFileSync(join(root, PIN), "utf8"));
  put(root, PIN, JSON.stringify({ ...pin, distSha256: "0".repeat(64) }) + "\n");
  const e = env();
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_DIST_SHA: /);
  assert.equal(existsSync(join(e.target, "skew-client", old)), false);
});

test("--clean removes every skew-client worktree and its directory", () => {
  const { root } = repo();
  const e = env();
  assert.equal(run(root, e).code, 0);
  assert.equal(worktrees(root).length, 2);
  const r = run(root, e, "--clean");
  assert.equal(r.code, 0, r.out);
  assert.equal(worktrees(root).length, 1);
  assert.equal(existsSync(join(e.target, "skew-client")), false);
});

test("too little free disk refuses before building", () => {
  const { root } = repo();
  const e = env({ FIN_SKEW_MIN_FREE_GB: "1000000000" });
  const r = run(root, e);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_BUILD_DISK: /);
  assert.deepEqual(logLines(e), []);
});

test("a .js seam is checked by import: a comment, an alias or a call line is not an export", async () => {
  const seam = { "w.js": ["Session", "Session.fromSnapshot", "Session.stateHash"] };
  const cases = {
    // The class only inside a comment and a template string.
    comment: "// export class Session { static fromSnapshot() {} stateHash() {} }\nexport const t = `export class Session { stateHash() {} }`;\n",
    // `Session` exported under another class's name.
    alias: "class Session {\n  static fromSnapshot() {}\n  stateHash() {}\n}\nclass Other {}\nexport { Other as Session };\n",
    // `stateHash(` only as a call line inside another method.
    call: "export class Session {\n  static fromSnapshot() {}\n  apply(tx) {\n    stateHash(tx);\n  }\n}\nfunction stateHash() {}\n",
  };
  const want = {
    comment: ["w.js: Session", "w.js: Session.fromSnapshot", "w.js: Session.stateHash"],
    alias: ["w.js: Session.fromSnapshot", "w.js: Session.stateHash"],
    call: ["w.js: Session.stateHash"],
  };
  for (const [name, text] of Object.entries(cases)) {
    const src = fixtureRoot({ "w.js": text });
    assert.deepEqual(await seamMissing(src, seam), want[name], name);
  }
});

test("a .js seam finds getters and statics without running them; a .ts seam keeps the text check", async () => {
  const src = fixtureRoot({
    // A wasm-bindgen getter that would throw on the bare prototype, and a module that throws on
    // import is reported, not crashed on.
    "w.js": "export class Session {\n  static fromSnapshot() {}\n  get rev() { throw new Error('no init'); }\n  stateHash() {}\n}\n",
    "bad.js": "throw new Error('boom');\n",
    "i.ts": "export interface PreviewRpc {\n  call(): void;\n}\n",
  });
  const missing = await seamMissing(src, {
    "w.js": ["Session", "Session.fromSnapshot", "Session.rev", "Session.stateHash"],
    "bad.js": ["X"],
    "i.ts": ["PreviewRpc", "Missing"],
    "gone.js": ["Y"],
  });
  assert.deepEqual(missing, ["bad.js: X (import failed: boom)", "i.ts: Missing", "gone.js: Y (file missing)"]);
});

test("the old tree's build keeps a caller's WASM_BINDGEN only at its own locked version", async () => {
  const { oldTreeEnv } = await import("./build-skew-client.mjs");
  const env = { WASM_BINDGEN: "/tools/wb", FIN_WASM_DIR: "/x", RUSTUP_TOOLCHAIN: "stable", GIT_DIR: "/g", KEEP: "1" };
  const versionOf = (p) => (p === "/tools/wb" ? "0.2.129" : null);
  const same = oldTreeEnv(env, { target: "/t", tools: "/tr", locked: "0.2.129", versionOf });
  assert.equal(same.WASM_BINDGEN, "/tools/wb");
  assert.equal(same.CARGO_TARGET_DIR, "/t");
  assert.equal(same.FIN_TOOLS_ROOT, "/tr");
  for (const k of ["FIN_WASM_DIR", "RUSTUP_TOOLCHAIN", "GIT_DIR"]) assert.equal(same[k], undefined, k);
  assert.equal(same.KEEP, "1");
  // Another version (HEAD's, after a wasm-bindgen bump): the old tree finds its own in its tools root.
  assert.equal(oldTreeEnv(env, { target: "/t", tools: "/tr", locked: "0.2.120", versionOf }).WASM_BINDGEN, undefined);
  // Nothing locked there, or an unreadable binary: dropped too.
  assert.equal(oldTreeEnv(env, { target: "/t", locked: undefined, versionOf }).WASM_BINDGEN, undefined);
  assert.equal(oldTreeEnv({ WASM_BINDGEN: "/gone" }, { target: "/t", locked: "0.2.129", versionOf }).WASM_BINDGEN, undefined);
});
