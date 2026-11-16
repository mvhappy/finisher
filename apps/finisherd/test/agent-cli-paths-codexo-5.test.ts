// Review-only adversarial characterizations: every opened file is a temp dummy.
import { mkdirSync, mkdtempSync, writeFileSync, symlinkSync, rmSync, readFileSync, realpathSync, unlinkSync, linkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { performance } from "node:perf_hooks";
import { beforeEach, afterEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root: string, home: string, cfg: string, ws: string, creds: string;
const dummy = "DUMMY-CODEXO-5";
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
function link(target: string, at: string, dir = false) { mkdirSync(dirname(at), { recursive: true }); symlinkSync(target, at, dir ? process.platform === "win32" ? "junction" : "dir" : "file"); }
beforeEach(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-5-")));
  home = join(root, "home"); cfg = join(home, ".claude-work"); ws = join(root, "workspace");
  creds = join(home, ".config", "anthropic", "credentials");
  mkdirSync(cfg, { recursive: true }); mkdirSync(ws);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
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
  test(`GAP depth limit silently omits a linked child target (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "deep", "token.json"));
    link(dirname(backing), join(creds, "org", "linked"), true);
    const r = await rule(mode);
    const inv = inventory(r, hostEnv());
    expect(inv.unknown.size).toBe(0);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    // Structural coverage evidence: ordinary profile names cannot contain '/' (not an active default-profile exploit).
    expect(readFileSync(join(creds, "org", "linked", "token.json"), "utf8")).toBe(dummy);
  });
  test(`GAP already visited prefixed directory hides whole-folder target (${mode})`, async () => {
    const source = put(join(cfg, "default.json"));
    const backing = join(cfg, "skills", "default-alias.json"); mkdirSync(dirname(backing)); linkSync(source, backing);
    const r = await rule(mode);
    link(cfg, creds, true); // after initial root resolution; before the next decision
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    expect(inventory(r, hostEnv()).targets.has(cfg)).toBe(false);
    expect(readFileSync(join(creds, "default.json"), "utf8")).toBe(dummy);
    for (const tool of ["Grep", "Glob"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).toBe(false);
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
  test(`GAP entry budget fails closed for hardlinks but allows unseen credential symlink target (${mode})`, async () => {
    // The config directory is prefix-filtered, but unrelated entries consume the shared walk budget.
    // Everything below is real filesystem metadata; no fake PathEnv or ordering assumption.
    for (let i = 0; i < SCAN_BUDGET + 30; i++) writeFileSync(join(cfg, `p${i}`), "");
    const backing = put(join(cfg, "skills", "backing.json"));
    const source = join(creds, "default.json"); link(backing, source);
    const r = await rule(mode);
    const ordered = hostEnv();
    const inv = inventory(r, ordered);
    expect(inv.unknown.size).toBeGreaterThan(0);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing }, ordered)).toBe(false);
    expect(cliHomeVerdict(r, ws, "Grep", { path: dirname(backing), pattern: "DUMMY" }, ordered)).toBe(false);
    console.log(JSON.stringify({ mode, naturalOrderRead: cliHomeVerdict(r, ws, "Read", { file_path: backing }) }));
    const alias = join(cfg, "skills", "hard-alias"); linkSync(backing, alias);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias }, ordered)).toBe("incomplete");
    expect(readFileSync(source, "utf8")).toBe(dummy);
  }, 60_000);
  test(`GAP wide credential folder with adversarial enumeration order omits profile link (${mode})`, async () => {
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
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing }, ordered)).toBe(false);
    console.log(JSON.stringify({ mode, wideReadMs: performance.now() - start }));
    expect(inventory(r, ordered).unknown.size).toBeGreaterThan(0);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  }, 60_000);
  test(`many planted links: inventory bound and workspace non-following search (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "backing.json"));
    const tree = join(ws, "links"); mkdirSync(tree);
    for (let i = 0; i < 2000; i++) link(ws, join(tree, `link${i}`), true);
    link(tree, creds, true);
    const r = await rule(mode);
    const start = performance.now();
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    const elapsed = performance.now() - start;
    expect(elapsed).toBeLessThan(10_000);
    console.log(JSON.stringify({ mode, links: 2000, readMs: elapsed }));
    // No alias identities: recursive workspace symlinks aren't followed by scanForAlias.
    expect(cliHomeVerdict(r, ws, "Grep", { path: tree, pattern: "DUMMY" })).toBe(mode ? "home" : false);
  });
}
