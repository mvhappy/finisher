// The codex-o probing re-check 7D codexo-5 (at b38127f5, `home/review-7d-guard-codexo-5`): its GAP
// characterisations are now must-deny regressions. Every opened file is a temp dummy. One rule (spec
// §7.4 point 3d): an inventory incomplete for any reason fails closed for every in-scope decision;
// listed folders are walked whole, each with its own budget, and no walk stands in for another.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, readFileSync, realpathSync, unlinkSync, linkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { performance } from "node:perf_hooks";
import { beforeEach, afterEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { GUARD_DEADLINE_MS } from "../src/agent/path-worker.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root: string, home: string, cfg: string, ws: string, creds: string;
const dummy = "DUMMY-CODEXO-5";
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
const link = linkOrSkip;
beforeEach(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-5-")));
  home = join(root, "home"); cfg = join(home, ".claude-work"); ws = join(root, "workspace");
  creds = join(home, ".config", "anthropic", "credentials");
  mkdirSync(cfg, { recursive: true }); mkdirSync(ws);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
/**
 * The file system calls a check may make beyond 3 per listed link (spec §8.6.7 R10): measured on
 * Linux 47 confined and 84 unconfined, on macOS 59 and 94 (2026-11-26); the rest is room, still far
 * below one more call per link (2,000). Windows is unmeasured (it also does more `stat` calls,
 * `fileId` not being memoised by one check), so there the bound is a hang guard until the calls are
 * measured (owed, #219).
 */
const CALL_CONSTANT = 150;
const MEASURED = process.platform === "linux" || process.platform === "darwin";
/** The unmeasured hosts' wall-clock hang guard: the bound before the call count (7e65fcafa). */
const HANG_GUARD_MS = 10_000;
/** The host's env with each file system call counted by kind. */
function countedEnv() {
  const native = hostEnv();
  const calls = { realpath: 0, lstat: 0, readlink: 0, fileId: 0, readdir: 0 };
  const env: PathEnv = {
    ...native,
    realpath: (p) => (calls.realpath++, native.realpath(p)),
    lstat: (p) => (calls.lstat++, native.lstat(p)),
    readlink: (p) => (calls.readlink++, native.readlink(p)),
    fileId: (p) => (calls.fileId++, native.fileId(p)),
    readdir: (p) => (calls.readdir++, native.readdir(p)),
  };
  return { env, calls };
}
async function rule(mode: boolean) {
  const h = (await resolveCliHome("claudeCode", process.platform, { [process.platform === "win32" ? "USERPROFILE" : "HOME"]: home, CLAUDE_CONFIG_DIR: cfg }))!;
  return ruleFor(cliHomeRule(h, ws, process.platform), mode);
}
for (const mode of [false, true]) {
  test(`directory chain and cycle terminate and retain protected targets (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    const middle = join(root, "middle"); link(dirname(backing), middle, true); link(middle, creds, true);
    link(dirname(backing), join(dirname(backing), "cycle"), true);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    expect(readFileSync(join(creds, "default.json"), "utf8")).toBe(dummy);
    const loop = join(ws, "loop"); link(loop, loop);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: loop })).toBe("unresolvable");
  });
  test(`decision/open swap remains a documented residual; next decision denies (${mode})`, async () => {
    const secret = put(join(cfg, ".credentials.json"));
    const plain = put(join(cfg, "skills", "plain"));
    const alias = join(cfg, "skills", "swap"); link(plain, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
    unlinkSync(alias); link(secret, alias);
    // Ordinary dummy open only, NOT an end-to-end claim about Claude's own no-follow checks.
    expect(readFileSync(alias, "utf8")).toBe(dummy);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).not.toBe(false);
  });
  test(`S1 a linked child folder below any depth is walked: its target is refused (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "deep", "token.json"));
    link(dirname(backing), join(creds, "org", "linked"), true);
    const r = await rule(mode);
    const inv = inventory(r, hostEnv());
    expect(inv.incomplete).toEqual([]);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    // Structural coverage evidence: ordinary profile names cannot contain '/' (not an active default-profile exploit).
    expect(readFileSync(join(creds, "org", "linked", "token.json"), "utf8")).toBe(dummy);
  });
  test(`B2 a prefix-only walk of a folder does not stand in for its whole-folder walk (${mode})`, async () => {
    const source = put(join(cfg, "default.json"));
    const backing = join(cfg, "skills", "default-alias.json"); mkdirSync(dirname(backing)); linkSync(source, backing);
    const r = await rule(mode);
    link(cfg, creds, true); // after initial root resolution; before the next decision
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    const inv = inventory(r, hostEnv());
    expect(inv.targets.has(cfg)).toBe(true);
    // The default profile's inode is counted too, so an alias outside the home is refused unconfined.
    const outside = join(ws, "outside-alias.json"); linkSync(source, outside);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: outside })).toBe(mode ? "aliased" : false);
    expect(readFileSync(join(creds, "default.json"), "utf8")).toBe(dummy);
    for (const tool of ["Grep", "Glob"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).toBe("aliased");
  });
  test(`listed folder replaced by file, then directory link (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    put(creds); const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: creds })).not.toBe(false);
    unlinkSync(creds); link(dirname(backing), creds, true);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    unlinkSync(creds); put(creds);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
  });
  test(`fixed file replaced by directory and restored as secret link (${mode})`, async () => {
    const secret = put(join(cfg, ".credentials.json"));
    const backing = put(join(cfg, "skills", "backing.json"));
    const r = await rule(mode);
    unlinkSync(secret); mkdirSync(secret);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: secret })).not.toBe(false);
    rmSync(secret, { recursive: true }); link(backing, secret);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
  });
  test(`B1 a large prefix-only folder does not starve the credential folder; its own overflow fails the check closed (${mode})`, async () => {
    // The config directory is prefix-filtered, but unrelated entries consume the shared walk budget.
    // Everything below is real filesystem metadata; no fake PathEnv or ordering assumption.
    for (let i = 0; i < SCAN_BUDGET + 30; i++) writeFileSync(join(cfg, `p${i}`), "");
    const backing = put(join(cfg, "skills", "backing.json"));
    const source = join(creds, "default.json"); link(backing, source);
    const r = await rule(mode);
    const ordered = hostEnv();
    const inv = inventory(r, ordered);
    // The credential folder has its own budget: its profile link was seen and its target kept.
    expect(inv.targets.has(backing)).toBe(true);
    // The config folder overflowed its own: incomplete, so every in-scope decision is refused.
    expect(inv.incomplete.length).toBeGreaterThan(0);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing }, ordered)).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Grep", { path: dirname(backing), pattern: "DUMMY" }, ordered)).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: put(join(cfg, "skills", "plain.md")) }, ordered)).toBe("incomplete");
    const alias = join(cfg, "skills", "hard-alias"); linkSync(backing, alias);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias }, ordered)).not.toBe(false);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  }, 60_000);
  test(`B1 an oversized credential folder fails the check closed, whatever the enumeration order (${mode})`, async () => {
    mkdirSync(creds, { recursive: true });
    for (let i = 0; i < SCAN_BUDGET + 30; i++) writeFileSync(join(creds, `p${i}.json`), "");
    const env = hostEnv();
    const late = [...env.readdir(creds)!].at(-1)!.name;
    const source = join(creds, late);
    const backing = put(join(cfg, "skills", "late-profile.json"));
    unlinkSync(source); link(backing, source);
    // Directory order is unspecified. The host puts the replacement first, so explicitly
    // exercise a permitted adverse order; all entries and metadata remain real temp files.
    const ordered = { ...env, readdir: (p: string) => {
      const es = env.readdir(p);
      return p === creds && es !== null ? [...es].sort((a,b) => Number(a.name === late) - Number(b.name === late)) : es;
    } };
    const r = await rule(mode);
    const start = performance.now();
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing }, ordered)).toBe("incomplete");
    console.log(JSON.stringify({ mode, wideReadMs: performance.now() - start }));
    expect(inventory(r, ordered).incomplete.length).toBeGreaterThan(0);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  }, 60_000);
  test(`many planted links: inventory bound and workspace non-following search (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "backing.json"));
    const tree = join(ws, "links"); mkdirSync(tree);
    for (let i = 0; i < 2000; i++) link(ws, join(tree, `link${i}`), true);
    link(tree, creds, true);
    const r = await rule(mode);
    // Spec §8.6.7 R10: on Linux and macOS, where it was measured, CI holds the cost by the check's file system
    // calls, whatever the host's speed: each listed link costs a `realpath`, a `stat` and a `readlink`
    // (Windows PC run at af4889d3), so at most 3 per link plus a small constant; and its time by the
    // path worker's run bound (below). On Windows only a hang guard, until the calls are measured there.
    const { env, calls } = countedEnv();
    const start = performance.now();
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing }, env)).toBe(false);
    const elapsed = performance.now() - start;
    const total = Object.values(calls).reduce((a, b) => a + b, 0);
    console.log(JSON.stringify({ mode, links: 2000, readMs: elapsed, calls, total }));
    if (MEASURED) expect(total).toBeLessThanOrEqual(3 * 2000 + CALL_CONSTANT);
    // The 1 s deadline holds on Linux; on macOS only with FIN_STRICT_TIMING=1 (measured on one Mac,
    // 136-433 ms at load 20, never on a hosted runner), the repository's pattern for timing bounds.
    const timed = process.platform === "linux" || (MEASURED && process.env.FIN_STRICT_TIMING === "1");
    expect(elapsed).toBeLessThan(timed ? GUARD_DEADLINE_MS : HANG_GUARD_MS);
    // No alias identities: recursive workspace symlinks aren't followed by scanForAlias.
    // The tree is the credential folder by identity (the home links it), so a search of it is one of
    // that folder in both modes (identity first, owner 2026-11-16); confined it used to be allowed.
    expect(cliHomeVerdict(r, ws, "Grep", { path: tree, pattern: "DUMMY" })).toBe("home");
  });
}

// Each trigger of an incomplete inventory fails the check closed (spec §7.4 point 3d): a plain
// single-link file in scope is refused `incomplete`, confined (inside the home) and unconfined.
for (const mode of [false, true]) {
  const plain = () => put(join(cfg, "skills", "plain.md"));
  test(`incomplete: an unreadable credential folder (${mode})`, async () => {
    mkdirSync(creds, { recursive: true });
    const env = hostEnv();
    const r = await rule(mode);
    const failing = { ...env, readdir: (p: string) => (p === creds ? null : env.readdir(p)) };
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() }, failing)).toBe("incomplete");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() })).toBe(false);
  });
  test(`incomplete: a secret whose identity cannot be read (${mode})`, async () => {
    const secret = put(join(cfg, ".credentials.json"));
    const env = hostEnv();
    const r = await rule(mode);
    const failing = { ...env, fileId: (p: string) => { if (p === secret) throw Object.assign(new Error("EACCES"), { code: "EACCES" }); return env.fileId(p); } };
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() }, failing)).toBe("incomplete");
  });
  test(`incomplete: a secret whose resolution fails (a link loop) (${mode})`, async () => {
    const at = join(creds, "default.json");
    link(at, at);
    const r = await rule(mode);
    // A self-loop in a credential folder cannot be followed (`stat` fails with ELOOP): incomplete.
    expect(inventory(r, hostEnv()).incomplete.length).toBeGreaterThan(0);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() })).toBe("incomplete");
    unlinkSync(at);
    // Nor can an existing secret whose `realpath` fails.
    const env = hostEnv();
    const secret = put(join(cfg, ".credentials.json"));
    const failing = { ...env, realpath: (p: string) => { if (p === secret) throw Object.assign(new Error("ELOOP"), { code: "ELOOP" }); return env.realpath(p); } };
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() }, failing)).toBe("incomplete");
  });
  test(`incomplete: a credential folder past its own budget (${mode})`, async () => {
    mkdirSync(creds, { recursive: true });
    const env = hostEnv();
    const many = { ...env, readdir: (p: string) => (p === creds ? (function* () { for (let i = 0; i <= SCAN_BUDGET; i++) yield { name: `p${i}.json`, isDir: false, isSymbolicLink: false }; })() : env.readdir(p)) };
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: plain() }, many)).toBe("incomplete");
    // Confined, the workspace stays the OS's: not in the home's scope.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: put(join(ws, "a.txt")) }, many)).toBe(mode ? "incomplete" : false);
  });
}
