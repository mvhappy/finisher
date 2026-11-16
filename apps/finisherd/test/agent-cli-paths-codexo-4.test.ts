// The codex-o probing re-check 7D codexo-4 (at f5d0799d, `home/review-7d-guard-codexo-4`): its GAP
// characterisations are now must-deny regressions. Every file opened below is a dummy in this
// test's temporary fake home. The inventory is recomputed on every check (no cache that can go
// stale): secrets reached through directory links (B1), a repointed secret (S1) and the legacy
// state file's staging siblings (S2) are refused on the very next decision of the same rule.
import { mkdirSync, mkdtempSync, writeFileSync, symlinkSync, rmSync, readFileSync, realpathSync, renameSync, unlinkSync, linkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { beforeEach, afterEach, expect, test, type TestContext } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict } from "../src/agent/cli-paths.ts";
let root: string, home: string, cfg: string, ws: string;
const dummy = "DUMMY-CODEXO-4";
const host = process.platform;
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
/** The running test (`beforeEach`): a file link this host may not make skips it, with a visible note. */
let current: TestContext;
function link(target: string, at: string, dir = false) {
  mkdirSync(dirname(at), { recursive: true });
  try {
    symlinkSync(target, at, dir ? (host === "win32" ? "junction" : "dir") : "file");
  } catch (e) {
    // Windows without the symlink privilege (the PC run at b38127f5, non-elevated): junctions need none.
    if (host === "win32" && !dir && (e as NodeJS.ErrnoException).code === "EPERM") current.skip("no file symlink privilege on this host (EPERM); the guard was not asked");
    throw e;
  }
}
beforeEach((ctx) => {
  current = ctx;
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
  for (const nested of [false, true]) test(`B1 a credential folder linked into an exception: its files and the folder are refused, nested=${nested} (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    const credentials = join(home, ".config", "anthropic", "credentials");
    const sourceDir = nested ? join(credentials, "org") : credentials;
    link(dirname(backing), sourceDir, true);
    const r = await rule(mode);
    const source = join(sourceDir, "default.json");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: source })).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).not.toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).not.toBe(false);
    // A sibling of the linked store in the same exception stays readable.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: put(join(cfg, "skills", "plain.md")) })).toBe(false);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  });
  test(`B1 a credential folder linked after an earlier decision is refused on the next one (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "store", "default.json"));
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    link(dirname(backing), join(home, ".config", "anthropic", "credentials"), true);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).not.toBe(false);
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(backing), pattern: "**/*" })).not.toBe(false);
  });
  test(`credential variable outside listed folders follows a file symlink (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "env-backing.json"));
    const source = join(root, "outside", "identity-token"); link(backing, source);
    const r = await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source });
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
  });
  test(`S1 a secret repointed after a same-inode rename is refused at its new target by the same rule (${mode})`, async () => {
    const backing = put(join(cfg, "skills", "before.json"));
    const source = join(root, "outside", "identity-token"); link(backing, source);
    const r = await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source });
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
    const moved = join(cfg, "skills", "after.json"); renameSync(backing, moved);
    unlinkSync(source); link(moved, source);
    // Same inode, link count, size and mtime; all changes precede a new guard decision.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: moved })).toBe(mode ? "aliased" : false);
    expect(cliHomeVerdict(await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: source }), ws, "Read", { file_path: moved })).toBe(mode ? "aliased" : false);
    // The old name is no longer the secret's.
    put(backing);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(false);
    expect(readFileSync(source, "utf8")).toBe(dummy);
  });
  test(`S2 the legacy state file's staging alias is refused, and a search over it (${mode})`, async () => {
    const staging = put(join(cfg, ".config.json.tmp.123.abcdefabcdef"));
    const alias = join(cfg, "skills", "legacy-staging.json"); mkdirSync(dirname(alias)); linkSync(staging, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: staging })).toBe("home");
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe("aliased");
    for (const tool of ["Glob", "Grep"]) expect(cliHomeVerdict(r, ws, tool, { path: dirname(alias), pattern: "**/*" })).toBe("aliased");
    expect(readFileSync(alias, "utf8")).toBe(dummy);
  });
  test(`workspace target scope differs intentionally between modes (${mode})`, async () => {
    const backing = put(join(ws, "backing.json")); link(backing, join(cfg, ".credentials.json"));
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
  });
  test(`B1 a fixed-name secret behind a linked folder on its path is refused at its real place (${mode})`, async () => {
    // Not the leaf but a folder above it is the link: `<outside>/linked/token` -> `skills/store/token`.
    const backing = put(join(cfg, "skills", "store", "token"));
    link(dirname(backing), join(root, "outside", "linked"), true);
    const r = await rule(mode, { ANTHROPIC_IDENTITY_TOKEN_FILE: join(root, "outside", "linked", "token") });
    // Unconfined: the variable's file is guarded; confined it is outside the CLI home's own scope.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: backing })).toBe(mode ? "aliased" : false);
  });
  test(`B1 a linked credential folder's whole subtree is the secret's, past the listing depth (${mode})`, async () => {
    const deep = put(join(cfg, "skills", "store", "a", "b", "c.json"));
    link(join(cfg, "skills", "store"), join(home, ".config", "anthropic", "credentials"), true);
    expect(cliHomeVerdict(await rule(mode), ws, "Read", { file_path: deep })).toBe("aliased");
  });
}
