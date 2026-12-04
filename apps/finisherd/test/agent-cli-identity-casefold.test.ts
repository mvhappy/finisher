// Linux case-insensitive folders (ext4/f2fs `casefold`; spec §8.6.7 R5): the guard folds no case on
// Linux (`foldFor`), so a case variant of a CLI home, a home's top-level folder or a deny-read root
// is another path to its path rules. On such a folder every variant names the same entry, so the
// identity layer (`cli-identity.ts` `rebase`) meets the protected folder by its `dev`+`ino` and
// judges the request at the folder's own path: refused, except where that path is a read exception.
// `casefoldDir` stands in for the folder (`realpath` keeps the spelling as written, as glibc does).
// Linux only: macOS and Windows fold case themselves (their own tests), and a darwin host's APFS is
// itself case-insensitive, so `realpath` there reports the stored case, not the spelling as written.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
// Free of native builds: the deny-read list below is injected.
vi.mock("@finisher/fin-node", () => ({ testHooks: undefined, sandboxAgentDenyRead: () => { throw Error("inject fixture deny list"); } }));
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { unconfinedGuard } from "../src/agent/cli-unconfined.ts";
import { casefoldDir } from "./support/casefold-dir.ts";

const POSIX = process.platform === "linux";
let root: string, home: string, cfg: string, ws: string, data: string, rule: CliHomeRule, env: PathEnv;
const put = (p: string) => (mkdirSync(dirname(p), { recursive: true }), writeFileSync(p, "DUMMY-R5"), p);

beforeEach(async () => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-cli-casefold-")));
  home = join(root, "home");
  cfg = join(home, ".claude");
  ws = join(root, "P", "workspace", "S1");
  data = join(root, "data");
  for (const f of [
    join(cfg, ".credentials.json"),
    join(cfg, "settings.json"),
    join(cfg, "projects", "other", "t.jsonl"),
    join(cfg, "skills", "x", "SKILL.md"),
    join(home, ".claude.json"),
    join(home, ".claude.json.backup"),
    join(home, ".ssh", "id_ed25519"),
    join(data, "auth", "local.key"),
    join(ws, "a.txt"),
  ]) put(f);
  if (!POSIX) return;
  const h = (await resolveCliHome("claudeCode", "linux", { HOME: home }))!;
  const input = { home, serverData: data, sessionDir: join(data, "agents", "s1") } as Parameters<typeof unconfinedGuard>[0];
  const u = await unconfinedGuard(input, "linux", h, "linux", (_os, i) => [{ path: i.serverData, source: "serverData" as const }, { path: join(i.home, ".ssh"), source: "sensitive" as const }]);
  rule = cliHomeRule(h, ws, "linux", u);
  // The whole HOME is one case-insensitive folder (`chattr +F` on it before it was filled).
  env = casefoldDir({ ...hostEnv("linux"), platform: "linux" }, home);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

const read = (r: CliHomeRule, file_path: string) => cliHomeVerdict(r, ws, "Read", { file_path }, env);
/** Refused by a rule (a guarded path, a deny-read root, a protected identity), not by a failure to resolve or list. */
const BY_RULE = ["home", "protected", "aliased"];

test("the casefold stand-in gives a case variant the stored entry's identity", (ctx) => {
  if (!POSIX) return ctx.skip("the Linux casefold emulation runs on Linux only");
  const a = env.lstat(join(home, ".CLAUDE", "Projects")), b = env.lstat(join(cfg, "projects"));
  expect([a.dev, a.ino]).toEqual([b.dev, b.ino]);
  expect(env.realpath(join(home, ".CLAUDE"))).toBe(join(home, ".CLAUDE"));
});

for (const mode of [false, true]) {
  test(`a case variant of a CLI home and of its top-level folders is refused by identity (unconfined=${mode})`, (ctx) => {
    if (!POSIX) return ctx.skip("the Linux casefold emulation runs on Linux only");
    const r = ruleFor(rule, mode);
    // Each spelling is outside every root by its path (Linux folds no case), so only identity refuses it.
    for (const p of [
      join(home, ".CLAUDE", ".credentials.json"),
      join(home, ".Claude", "settings.json"),
      join(home, ".CLAUDE", "projects", "other", "t.jsonl"),
      join(home, ".claude", "PROJECTS", "other", "t.jsonl"),
      join(home, ".CLAUDE.JSON"),
    ]) expect(BY_RULE, p).toContain(read(r, p));
    for (const tool of ["Grep", "Glob"]) {
      expect(BY_RULE, tool).toContain(cliHomeVerdict(r, ws, tool, { pattern: "**/*", path: join(home, ".CLAUDE") }, env));
    }
    expect(BY_RULE).toContain(cliHomeVerdict(r, ws, "Write", { file_path: join(home, ".CLAUDE", "settings.json"), content: "{}" }, env));
    // Judged at the folder's own path: a read exception stays allowed by its variant spelling.
    expect(read(r, join(home, ".CLAUDE", "skills", "x", "SKILL.md"))).toBe(false);
  });
}

test("a case variant of a `.claude.json*` prefix sibling is refused by identity while unconfined", (ctx) => {
  if (!POSIX) return ctx.skip("the Linux casefold emulation runs on Linux only");
  const r = ruleFor(rule, true);
  for (const p of [join(home, ".CLAUDE.JSON.BACKUP"), join(home, ".Claude.Json.Backup")]) expect(BY_RULE, p).toContain(read(r, p));
});

test("a case variant of a deny-read root is refused by identity while unconfined", (ctx) => {
  if (!POSIX) return ctx.skip("the Linux casefold emulation runs on Linux only");
  const r = ruleFor(rule, true);
  for (const p of [join(home, ".SSH", "id_ed25519"), join(home, ".Ssh", "id_ed25519")]) expect(BY_RULE, p).toContain(read(r, p));
  expect(BY_RULE).toContain(cliHomeVerdict(r, ws, "Grep", { pattern: "x", path: join(home, ".SSH") }, env));
  // Confined, the deny-read list is the OS's (trade-off 6): the guard does not judge it.
  expect(read(ruleFor(rule, false), join(home, ".SSH", "id_ed25519"))).toBe(false);
});
