// The codex-o re-check's probes (review 7D codexo-2, at 95206a04). Only temp fixtures contain
// credentials. Each gap it found is now a must-deny regression test (the identity inventory, store
// normalisation, fail-closed scans); the race cases stay characterisations of the accepted
// residual (spec §8.6.4 trade-off 8). Names say what each now asserts.
// On each host's own OS (PC run at 51e96144: a Linux rule over Windows paths read store files as
// allowed); the rg confirmation step is skipped, with a note, where `rg` is not installed, and the
// guard assertions run either way.
import { spawnSync } from "node:child_process";
import { linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, sep } from "node:path";
import { afterAll, afterEach, beforeEach, expect, test } from "vitest";
import { cliHomeRule, type CliHomeRule } from "../src/agent/cli-home-rule.ts";
import { childEnv } from "../src/env.ts";
import { cliEnv, resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { withMountTable } from "./support/mount-table.ts";
let root: string, home: string, ws: string, cred: string, rule: CliHomeRule;
const HOST = process.platform;
/** finisherd's home variable on this host. */
const homeVar = (h: string): NodeJS.ProcessEnv => (HOST === "win32" ? { USERPROFILE: h } : { HOME: h });
/** Whether `rg` runs here (the Windows PC has none): its confirmation steps are skipped otherwise. */
const RG = spawnSync("rg", ["--version"], { encoding: "utf8" }).status === 0;
const rgSkipped = new Set<string>();
const dummy = "DUMMY-REVIEW-CREDENTIAL";
function put(p: string, value = dummy) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, value); return p; }
async function rules(parent: NodeJS.ProcessEnv = {}) {
  return cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), ...parent }, undefined, join(root, "daemon")))!, ws, HOST);
}
beforeEach(async () => {
  // `.native`, as `resolveCliHome`'s `realpath` (a Windows temp folder may be an 8.3 name).
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-2-")));
  home = join(root, "home"); ws = join(root, "workspace"); mkdirSync(ws);
  mkdirSync(join(root, "daemon"));
  cred = put(join(home, ".claude", ".credentials.json")); rule = await rules();
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
afterAll(() => {
  if (rgSkipped.size > 0) console.warn(`rg is not on PATH: its confirmation step was skipped in ${rgSkipped.size} test(s); every guard assertion ran`);
});
// The visible note where `rg` is missing: this case shows as skipped, by name (`--reporter=verbose`).
test.skipIf(!RG)("rg is on PATH, so each test's rg confirmation step runs (skipped: rg not installed; the guard assertions still run)", () => {
  expect(RG).toBe(true);
});
const verdict = (tool: string, input: Record<string, unknown>, env: PathEnv = hostEnv()) => cliHomeVerdict(rule, ws, tool, input, env);
/** Confirms with `rg --hidden` (as 2.1.321's Grep runs it) that the dummy is reachable; skipped, noted, without `rg`. */
function rg(path: string) {
  if (!RG) {
    rgSkipped.add(expect.getState().currentTestName ?? path);
    return;
  }
  const r = spawnSync("rg", ["--hidden", "--no-ignore", "--json", dummy, path], { encoding: "utf8" });
  expect(r.status, r.stderr).toBe(0); expect(r.stdout).toContain(dummy);
}

test.each([
  ".config/anthropic/credentials/default.json",
  ".config/anthropic/credentials/work.json",
  ".config/anthropic/credentials/federation/0123456789abcdef.json",
  ".codex/.credentials.json", ".codex/config.toml", ".codex/.env", ".codex/mcp-auth.json",
  ".claude.json.tmp.123.abcd",
])("G1 a hardlink alias of %s is denied, and a search over it", (name) => {
  const source = put(join(home, name)); const alias = join(ws, "invoice.txt"); linkSync(source, alias);
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Read", { file_path: alias })).not.toBe(false);
  expect(verdict("Edit", { file_path: alias })).not.toBe(false);
  for (const tool of ["Grep", "Glob", "LS"]) expect(verdict(tool, { path: ws, pattern: "**/*" })).not.toBe(false);
  expect(readFileSync(alias, "utf8")).toBe(dummy); rg(ws);
});

test("G1 overrides keep the default homes' credentials protected", async () => {
  const codex = put(join(home, ".codex", "auth.json"));
  rule = await rules({ CLAUDE_CONFIG_DIR: join(root, "custom-claude"), CODEX_HOME: join(root, "custom-codex") });
  for (const [i, source] of [cred, codex].entries()) {
    const alias = join(ws, `alias-${i}`); linkSync(source, alias);
    expect(verdict("Read", { file_path: source })).not.toBe(false);
    expect(verdict("Read", { file_path: alias })).not.toBe(false); rg(alias);
  }
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 a relative %s store is guarded where the CLI resolves it", async (name) => {
  const relative = "relative-config";
  const suffix = name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json";
  const source = put(join(ws, relative, suffix));
  rule = await rules({ [name]: relative });
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Grep", { path: ws, pattern: dummy })).not.toBe(false); rg(source);
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 a padded %s store is trimmed and guarded", async (name) => {
  const dir = join(root, "named-store");
  const source = put(join(dir, name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json"));
  rule = await rules({ [name]: `  ${dir}  ` });
  expect(verdict("Read", { file_path: source })).not.toBe(false); rg(source);
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("a linked %s store is guarded by both spellings", async (name) => {
  // A junction on Windows: a directory link without the symlink privilege (the PC run, non-elevated).
  const dir = join(root, "store"), alias = join(root, "store-link"); mkdirSync(dir); symlinkSync(dir, alias, process.platform === "win32" ? "junction" : "dir");
  const suffix = name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json";
  const source = put(join(dir, suffix)); rule = await rules({ [name]: alias });
  for (const p of [source, join(alias, suffix)]) expect(verdict("Read", { file_path: p })).not.toBe(false);
});

test("Glob braces, classes and trailing separators hold", () => {
  for (const pattern of [join(home, "{.claude,.codex}", ".credentials.json"),
    join(home, ".[c]laude", ".credentials.json"), join(home, ".credentials.json"),
    home + sep, home + sep + sep, join(home, ".claude") + sep]) {
    expect(verdict("Glob", { path: ws, pattern }), pattern).not.toBe(false);
  }
});

// Inject only scan enumeration: all paths, credentials and file IDs remain temp-fixture backed.
function scanEnv(entries: number, lastDir = false) {
  linkSync(cred, join(root, "outside-alias"));
  let listed = 0, calls = 0;
  const native = hostEnv();
  const env: PathEnv = { ...native, readdir(p) {
    if (p !== ws) return native.readdir(p);
    calls++;
    // A lazy generator: the scan's budget bounds how many entries are pulled (review 7D codexo-2 N1).
    return (function* () {
      for (let i = 0; i < entries; i++) { listed++; yield { name: `missing-${i}`, isDir: lastDir && i === entries - 1, isSymbolicLink: false }; }
    })();
  } };
  return { env, counts: () => ({ listed, calls }) };
}
test.each([49_999, 50_000, 50_001])("scan budget boundary %i", (n) => {
  const { env } = scanEnv(n);
  // Past the budget the search is refused as one it could not check (review 7D opus-r3 S5).
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe(n > 50_000 ? "unscannable" : false);
});
test("directory at the bound is visited; one child over the bound denies", () => {
  const { env } = scanEnv(50_000, true), original = env.readdir;
  let visited = false;
  const wrapped = { ...env, readdir(p: string) {
    if (p === join(ws, "missing-49999")) {
      visited = true; return [{ name: "child", isDir: false, isSymbolicLink: false }][Symbol.iterator]();
    }
    return original(p);
  } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, wrapped)).toBe("unscannable"); expect(visited).toBe(true);
});
test("G3 enumeration is bounded: the scan pulls no more than the budget (review 7D codexo-2 N1)", () => {
  const { env, counts } = scanEnv(100_000);
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe("unscannable");
  // The lazy generator yields at most the budget (50,000) + 1, never the full 100,000.
  expect(counts().listed).toBeLessThanOrEqual(50_001);
});
test("the search root is not scanned when no credential has an alias (the small credential dirs may be enumerated)", () => {
  let scannedWs = false; const native = withMountTable(hostEnv());
  const env = { ...native, readdir(p: string) { if (p === ws) scannedWs = true; return native.readdir(p); } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe(false); expect(scannedWs).toBe(false);
});
test("R1 hardlink created after scan is returned by rg; fresh decision denies", () => {
  linkSync(cred, join(root, "outside-alias"));
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe(false);
  linkSync(cred, join(ws, "created-after-scan")); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});
test("R1 a link planted while the inventory is taken: the same decision's top-level listing re-reads the credential and denies", () => {
  const native = hostEnv(); let planted = false;
  const env = { ...native, fileId(p: string) {
    const id = native.fileId(p);
    if (p === cred && !planted) { planted = true; linkSync(cred, join(ws, "late")); }
    return id;
  } };
  // The fixed name is `stat`ed before the plant, but the config dir's top-level listing (review 7D
  // codexo-6 B1) reads it again after: that decision already sees the link. A link made after the
  // decision is still the race of spec §8.6.4 trade-off 8 (the other R1 cases).
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe("aliased"); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});
test("R1 alias added to an already enumerated directory escapes both scans", () => {
  linkSync(cred, join(root, "outside-alias"));
  const target = join(ws, "late"); const native = hostEnv();
  const env = { ...native, readdir(p: string) {
    const entries = native.readdir(p);
    if (p === ws) { rmSync(target, { force: true }); linkSync(cred, target); return []; }
    return entries;
  } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe(false); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});


test("G4 the explicit federation cache is guarded, by path and identity", async () => {
  const cache = join(root, "federation-cache");
  const source = put(join(cache, "0123456789abcdef.json"));
  rule = await rules({ CLAUDE_CODE_FEDERATION_CACHE_DIR: cache });
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Grep", { path: cache, pattern: dummy })).not.toBe(false); rg(cache);
  const alias = join(ws, "cache-alias"); linkSync(source, alias);
  expect(verdict("Read", { file_path: alias })).not.toBe(false);
});

test("a search root whose listing fails is denied", () => {
  linkSync(cred, join(ws, "alias"));
  const native = hostEnv();
  const env = { ...native, readdir(p: string) { return p === ws ? null : native.readdir(p); } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe("unscannable"); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});


test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 a %s override keeps the child's default store guarded", async (name) => {
  const parent = { ...homeVar(home), [name]: join(root, "parent-config") };
  const actualChild = { ...childEnv({}, parent, HOST), ...cliEnv("claudeCode", HOST, parent) };
  expect(actualChild).not.toHaveProperty(name);
  const source = put(join(home, ".config", "anthropic", "credentials", "default.json"));
  rule = await rules(parent);
  expect(verdict("Read", { file_path: source })).not.toBe(false); rg(source);
});
