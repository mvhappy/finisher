// Independent characterizations at 95206a04. Only temp fixtures contain credentials.
// The gap characterisations are now must-deny regression tests (the guard was hardened for
// review 7D codexo-2: identity coverage of the credential-store inventory, store normalisation,
// fail-closed scans). Race cases stay characterisations of the accepted residual.
import { spawnSync } from "node:child_process";
import { linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { cliHomeRule, type CliHomeRule } from "../src/agent/cli-home-rule.ts";
import { childEnv } from "../src/env.ts";
import { cliEnv, resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
let root: string, home: string, ws: string, cred: string, rule: CliHomeRule;
const dummy = "DUMMY-REVIEW-CREDENTIAL";
function put(p: string, value = dummy) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, value); return p; }
async function rules(parent: NodeJS.ProcessEnv = {}) {
  return cliHomeRule((await resolveCliHome("claudeCode", "linux", { HOME: home, ...parent }, undefined, join(root, "daemon")))!, ws, "linux");
}
beforeEach(async () => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "fin-codexo-2-")));
  home = join(root, "home"); ws = join(root, "workspace"); mkdirSync(ws);
  mkdirSync(join(root, "daemon"));
  cred = put(join(home, ".claude", ".credentials.json")); rule = await rules();
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
const verdict = (tool: string, input: Record<string, unknown>, env: PathEnv = hostEnv()) => cliHomeVerdict(rule, ws, tool, input, env);
function rg(path: string) {
  const r = spawnSync("rg", ["--hidden", "--no-ignore", "--json", dummy, path], { encoding: "utf8" });
  expect(r.status, r.stderr).toBe(0); expect(r.stdout).toContain(dummy);
}

test.each([
  ".config/anthropic/credentials/default.json",
  ".config/anthropic/credentials/work.json",
  ".config/anthropic/credentials/federation/0123456789abcdef.json",
  ".codex/.credentials.json", ".codex/config.toml", ".codex/.env", ".codex/mcp-auth.json",
  ".claude.json.tmp.123.abcd",
])("G1 path-only secret alias: %s", (name) => {
  const source = put(join(home, name)); const alias = join(ws, "invoice.txt"); linkSync(source, alias);
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Read", { file_path: alias })).not.toBe(false);
  expect(verdict("Edit", { file_path: alias })).not.toBe(false);
  for (const tool of ["Grep", "Glob", "LS"]) expect(verdict(tool, { path: ws, pattern: "**/*" })).not.toBe(false);
  expect(readFileSync(alias, "utf8")).toBe(dummy); rg(ws);
});

test("G1 overrides omit fixed credentials in default homes", async () => {
  const codex = put(join(home, ".codex", "auth.json"));
  rule = await rules({ CLAUDE_CONFIG_DIR: join(root, "custom-claude"), CODEX_HOME: join(root, "custom-codex") });
  for (const [i, source] of [cred, codex].entries()) {
    const alias = join(ws, `alias-${i}`); linkSync(source, alias);
    expect(verdict("Read", { file_path: source })).not.toBe(false);
    expect(verdict("Read", { file_path: alias })).not.toBe(false); rg(alias);
  }
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 relative new home: %s", async (name) => {
  const relative = "relative-config";
  const suffix = name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json";
  const source = put(join(ws, relative, suffix));
  rule = await rules({ [name]: relative });
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Grep", { path: ws, pattern: dummy })).not.toBe(false); rg(source);
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 trimmed new home: %s", async (name) => {
  const dir = join(root, "named-store");
  const source = put(join(dir, name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json"));
  rule = await rules({ [name]: `  ${dir}  ` });
  expect(verdict("Read", { file_path: source })).not.toBe(false); rg(source);
});

test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("absolute symlinked new home holds: %s", async (name) => {
  const dir = join(root, "store"), alias = join(root, "store-link"); mkdirSync(dir); symlinkSync(dir, alias);
  const suffix = name === "XDG_CONFIG_HOME" ? "anthropic/credentials/default.json" : "credentials/default.json";
  const source = put(join(dir, suffix)); rule = await rules({ [name]: alias });
  for (const p of [source, join(alias, suffix)]) expect(verdict("Read", { file_path: p })).not.toBe(false);
});

test("Glob braces, classes and trailing separators hold", () => {
  for (const pattern of [join(home, "{.claude,.codex}", ".credentials.json"),
    join(home, ".[c]laude", ".credentials.json"), join(home, ".credentials.json"),
    home + "/", home + "//", join(home, ".claude") + "/"]) {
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
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe(n > 50_000 ? "aliased" : false);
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
  expect(verdict("Grep", { path: ws, pattern: dummy }, wrapped)).toBe("aliased"); expect(visited).toBe(true);
});
test("G3 enumeration is bounded: the scan pulls no more than the budget (review 7D codexo-2 N1)", () => {
  const { env, counts } = scanEnv(100_000);
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe("aliased");
  // The lazy generator yields at most the budget (50,000) + 1, never the full 100,000.
  expect(counts().listed).toBeLessThanOrEqual(50_001);
});
test("the search root is not scanned when no credential has an alias (the small credential dirs may be enumerated)", () => {
  let scannedWs = false; const native = hostEnv();
  const env = { ...native, readdir(p: string) { if (p === ws) scannedWs = true; return native.readdir(p); } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).toBe(false); expect(scannedWs).toBe(false);
});
test("R1 hardlink created after scan is returned by rg; fresh decision denies", () => {
  linkSync(cred, join(root, "outside-alias"));
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe(false);
  linkSync(cred, join(ws, "created-after-scan")); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});
test("R1 a link planted during the inventory snapshot is caught by the re-stat, and a fresh decision denies", () => {
  const native = hostEnv(); let planted = false;
  const env = { ...native, fileId(p: string) {
    const id = native.fileId(p);
    if (p === cred && !planted) { planted = true; linkSync(cred, join(ws, "late")); }
    return id;
  } };
  // The credential-dir walk re-stats the credential after the plant (nlink > 1), so the inventory
  // then holds its identity and the search scan finds the alias. A fresh decision denies too.
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).not.toBe(false); rg(ws);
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


test("G4 explicit federation cache outside new home is not guarded", async () => {
  const cache = join(root, "federation-cache");
  const source = put(join(cache, "0123456789abcdef.json"));
  rule = await rules({ CLAUDE_CODE_FEDERATION_CACHE_DIR: cache });
  expect(verdict("Read", { file_path: source })).not.toBe(false);
  expect(verdict("Grep", { path: cache, pattern: dummy })).not.toBe(false); rg(cache);
  const alias = join(ws, "cache-alias"); linkSync(source, alias);
  expect(verdict("Read", { file_path: alias })).not.toBe(false);
});

test("scan readdir failure is fail-open, even with a known linked identity", () => {
  linkSync(cred, join(ws, "alias"));
  const native = hostEnv();
  const env = { ...native, readdir(p: string) { return p === ws ? null : native.readdir(p); } };
  expect(verdict("Grep", { path: ws, pattern: dummy }, env)).not.toBe(false); rg(ws);
  expect(verdict("Grep", { path: ws, pattern: dummy })).toBe("aliased");
});


test.each(["ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME"])("G2 override removes the actual child default store: %s", async (name) => {
  const parent = { HOME: home, [name]: join(root, "parent-config") };
  const actualChild = { ...childEnv({}, parent, "linux"), ...cliEnv("claudeCode", "linux", parent) };
  expect(actualChild).not.toHaveProperty(name);
  const source = put(join(home, ".config", "anthropic", "credentials", "default.json"));
  rule = await rules(parent);
  expect(verdict("Read", { file_path: source })).not.toBe(false); rg(source);
});
