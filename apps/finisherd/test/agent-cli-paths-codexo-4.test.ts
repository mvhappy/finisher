// Review-only probes. Every file opened below is a dummy in this test's temporary fake home.
import { mkdirSync, mkdtempSync, writeFileSync, symlinkSync, rmSync, readFileSync, realpathSync, renameSync, unlinkSync, linkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { beforeEach, afterEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";
let root: string, home: string, cfg: string, ws: string;
const dummy = "DUMMY-CODEXO-4";
const host = process.platform;
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
function link(target: string, at: string, dir = false) { mkdirSync(dirname(at), { recursive: true }); symlinkSync(target, at, dir ? host === "win32" ? "junction" : "dir" : "file"); }
beforeEach(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-4-")));
  home = join(root, "home"); cfg = join(home, ".claude-work"); ws = join(root, "workspace");
  mkdirSync(cfg, { recursive: true }); mkdirSync(ws);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
async function rule(mode: boolean, extra: NodeJS.ProcessEnv = {}) {
  const h = (await resolveCliHome("claudeCode", host, { [host === "win32" ? "USERPROFILE" : "HOME"]: home, CLAUDE_CONFIG_DIR: cfg, ...extra }))!;
  return ruleFor(cliHomeRule(h, ws, host), mode);
}
for (const mode of [false, true]) {
  test(`chain to a secret and secret chain into exception denied (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "backing.json"));
    const middle = join(root, "middle"); link(backing, middle); link(middle, join(cfg, ".credentials.json"));
    const alias = join(ws, "chain"); link(middle, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe("aliased");
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });
  test(`new fixed and listed credential links invalidate a prior snapshot (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "backing.json"));
    const other = put(join(cfg, "skills", "other.json"));
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    link(backing, join(cfg, ".credentials.json"));
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe("aliased");
    link(other, join(home, ".config", "anthropic", "credentials", "default.json"));
    expect(cliHomeVerdict(r, ws, "Read", { file_path: other })).toBe("aliased");
  });
  test(`outside link to a secret does not make its target readable (${mode})`, async () => {
    const secret = put(join(cfg, ".credentials.json"));
    const alias = join(ws, "external-alias"); link(secret, alias);
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: alias })).not.toBe(false);
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });
  test(`exception folder symlink to a guarded folder is denied (${mode})`, async () => {
    const secret = put(join(cfg, "private", "secret.json"));
    link(dirname(secret), join(cfg, "skills"), true);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: join(cfg, "skills", "secret.json") })).not.toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: join(cfg, "skills"), pattern: "**/*" })).not.toBe(false);
  });
  test(`file links in searches: explicit root denied; recursive non-following scan allowed (${mode})`, async () => {
    const secret = put(join(cfg, ".credentials.json"));
    const alias = join(cfg, "skills", "alias"); link(secret, alias);
    const r = await rule(mode);
    for (const tool of ["Glob", "Grep"]) {
      expect(cliHomeVerdict(r, ws, tool, { path: alias, pattern: "**/*" })).not.toBe(false);
      expect(cliHomeVerdict(r, ws, tool, { path: dirname(alias), pattern: "**/*" })).toBe(false);
    }
  });
  for (const nested of [false, true]) test(`GAP directory link in credential inventory nested=${nested} (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    const credentials = join(home, ".config", "anthropic", "credentials");
    const sourceDir = nested ? join(credentials, "org") : credentials;
    link(dirname(backing), sourceDir, true);
    const r = await rule(mode);
    const source = join(sourceDir, "default.json");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).not.toBe(false);
    // Characterise the gap, not an endorsement: these should deny after a fix.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).toBe(mode && !nested ? "home" : false);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  });
  test(`GAP listed folder link created after snapshot still leaves target readable (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    link(dirname(backing), join(home, ".config", "anthropic", "credentials"), true);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).toBe(false);
  });
  test(`credential variable outside listed folders follows a file symlink (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "env-backing.json"));
    const source = join(root, "outside", "identity-token"); link(backing, source);
    const r = await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source });
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
  });
  test(`GAP env secret retargeted after backing rename keeps a stale target cache (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "before.json"));
    const source = join(root, "outside", "identity-token"); link(backing, source);
    const r = await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source });
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
    const moved = join(cfg, "skills", "after.json"); renameSync(backing, moved);
    unlinkSync(source); link(moved, source);
    // Same inode, link count, size and mtime; all changes precede a new guard decision.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: moved })).toBe(false);
    expect(cliHomeVerdict(await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source }), ws, "Read", { file_path: moved })).toBe(mode ? "aliased" : false);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  });
  test(`GAP legacy state staging alias is not inventoried (${mode})`, async () => {
    const staging = put(join(cfg, ".config.json.tmp.123.abcdefabcdef"));
    const alias = join(cfg, "skills", "legacy-staging.json"); mkdirSync(dirname(alias)); linkSync(staging, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: staging })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(alias), pattern: "**/*" })).toBe(false);
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });
  test(`workspace target scope differs intentionally between modes (${mode})`, async () => {
    const backing = put(join(ws, "backing.json")); link(backing, join(cfg, ".credentials.json"));
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
  });
}
