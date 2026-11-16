// The guard's identity layer (owner, 2026-11-16: the alias class). File identity is the first
// check: every file the inventory walks is protected whatever its link count; a request whose walk
// meets a protected folder by identity (a bind mount, a firmlink, any other spelling) is judged at
// that folder's own path; a search rooted at a protected folder or an ancestor of one, by any
// spelling, is refused; an identity that cannot be read fails closed. The path rules stay the
// second layer: darwin folds `/System/Volumes/Data` away and refuses `/.vol`, `/.resolve`,
// `/.nofollow`. Real files under a temp root; `aliasMount` stands in for a bind mount or firmlink
// (`realpath` does not cross it). Runs on every OS (the native config).
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv, within } from "../src/agent/cli-paths.ts";
import { aliasMount } from "./support/alias-mount.ts";

const HOST = process.platform;
const homeVar = (home: string): NodeJS.ProcessEnv => (HOST === "win32" ? { USERPROFILE: home } : { HOME: home });
let root: string, home: string, cfg: string, ws: string, rule: CliHomeRule;
const put = (p: string, v = "DUMMY-ID") => (mkdirSync(dirname(p), { recursive: true }), writeFileSync(p, v), p);
const files = () => ({
  cred: join(cfg, ".credentials.json"),
  state: join(home, ".claude.json"),
  codex: join(home, ".codex", "auth.json"),
  store: join(home, ".config", "anthropic", "credentials", "default.json"),
  lock: join(cfg, "ide", "1.lock"),
  transcript: join(cfg, "projects", "other", "t.jsonl"),
  skill: join(cfg, "skills", "x", "SKILL.md"),
  plain: join(ws, "a.txt"),
});
beforeEach(async () => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-cli-identity-")));
  home = join(root, "home");
  cfg = join(home, ".claude");
  ws = join(root, "P", "workspace", "S1");
  mkdirSync(ws, { recursive: true });
  for (const f of Object.values(files())) put(f);
  rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));
const read = (r: CliHomeRule, file_path: string, env: PathEnv = hostEnv()) => cliHomeVerdict(r, ws, "Read", { file_path }, env);
const at = (alias: string, p: string, to: string) => join(alias, p.slice(to.length));

for (const mode of [false, true]) {
  test(`a protected file with one link, reached through an alias of its folder, is refused (${mode})`, () => {
    const r = ruleFor(rule, mode), f = files();
    for (const [folder, file] of [[home, f.cred], [home, f.state], [cfg, f.cred], [join(cfg, "ide"), f.lock], [join(cfg, "projects"), f.transcript], [join(home, ".config", "anthropic"), f.store]] as const) {
      const alias = join(root, "mnt");
      const env = aliasMount(hostEnv(), alias, folder);
      expect(read(r, at(alias, file, folder), env), `${folder} -> ${file}`).not.toBe(false);
    }
    if (mode) {
      const env = aliasMount(hostEnv(), join(root, "mnt"), join(home, ".codex"));
      expect(read(r, join(root, "mnt", "auth.json"), env)).not.toBe(false);
    }
  });

  test(`rebasing keeps the read exceptions and the workspace allowed through an alias (${mode})`, () => {
    const r = ruleFor(rule, mode), f = files();
    const env = aliasMount(hostEnv(), join(root, "mnt"), cfg);
    expect(read(r, join(root, "mnt", "skills", "x", "SKILL.md"), env)).toBe(false);
    expect(read(r, f.skill)).toBe(false);
    const wsAlias = aliasMount(hostEnv(), join(root, "wsmnt"), join(root, "P"));
    expect(read(r, join(root, "wsmnt", "workspace", "S1", "a.txt"), wsAlias)).toBe(false);
    // A write to an existing protected file through the alias is refused too.
    expect(cliHomeVerdict(r, ws, "Write", { file_path: join(root, "mnt", ".credentials.json") }, env)).not.toBe(false);
    expect(cliHomeVerdict(r, ws, "Edit", { file_path: join(root, "mnt", "ide", "1.lock") }, env)).not.toBe(false);
  });

  test(`a search rooted at an alias of a protected folder or of an ancestor is refused (${mode})`, () => {
    const r = ruleFor(rule, mode);
    for (const folder of [cfg, home, root, join(cfg, "projects")]) {
      const env = aliasMount(hostEnv(), join(root, "mnt"), folder);
      expect(cliHomeVerdict(r, ws, "Grep", { pattern: "DUMMY", path: join(root, "mnt") }, env), folder).not.toBe(false);
      expect(cliHomeVerdict(r, ws, "Glob", { pattern: "**/*.json", path: join(root, "mnt") }, env), folder).not.toBe(false);
    }
    // The workspace's own folders stay searchable.
    expect(cliHomeVerdict(r, ws, "Grep", { pattern: "DUMMY", path: ws })).toBe(false);
  });

  test(`a hard link of a protected file with any link count is refused inside the scope (${mode})`, () => {
    const r = ruleFor(rule, mode), f = files();
    // In the home's read exception: in scope in both modes.
    const inSkill = join(cfg, "skills", "x", "cred-alias");
    linkSync(f.lock, inSkill);
    expect(read(r, inSkill)).toBe("aliased");
    // In the workspace: unconfined refused; confined the OS and the agent's shell read alike (trade-off 6).
    const inWs = join(ws, "store-alias");
    linkSync(f.store, inWs);
    expect(read(r, inWs)).toBe(mode ? "aliased" : false);
  });

  test(`an identity that cannot be read fails closed (${mode})`, () => {
    const r = ruleFor(rule, mode), f = files(), native = hostEnv();
    let fired = 0;
    const eio: PathEnv = {
      ...native,
      lstat: (p) => {
        if (p === join(root, "mnt")) {
          fired++;
          throw Object.assign(new Error("injected EIO"), { code: "EIO" });
        }
        return native.lstat(p);
      },
    };
    // The request's own walk meets the failure first (`unresolvable`); either way it is refused.
    expect(read(r, join(root, "mnt", "x.txt"), eio)).not.toBe(false);
    expect(fired).toBeGreaterThan(0);
    // An inode number of 0 (a file system without stable file ids).
    let zeroed = 0;
    const zero: PathEnv = {
      ...native,
      lstat: (p) => {
        const st = native.lstat(p) as { isSymbolicLink(): boolean; dev: bigint; ino: bigint };
        if (p !== ws) return st;
        zeroed++;
        return { isSymbolicLink: () => st.isSymbolicLink(), dev: st.dev, ino: 0n };
      },
    };
    expect(read(r, f.plain, zero)).toBe("unscannable");
    expect(zeroed).toBeGreaterThan(0);
  });
}

test("darwin: the /System/Volumes/Data spelling and the kernel's inode prefixes are refused (emulated)", async (ctx) => {
  // The emulation uses this host's POSIX file system with darwin's rules; a Windows host has none (the Mac runs it natively).
  if (HOST === "win32") return ctx.skip("darwin emulation needs a POSIX host file system");
  const env: PathEnv = { ...hostEnv(), platform: "darwin" };
  const r = cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME: home }))!, ws, "darwin");
  const f = files();
  for (const mode of [false, true]) {
    const rr = ruleFor(r, mode);
    for (const p of [f.cred, f.state, f.store]) {
      for (const spelled of [`/System/Volumes/Data${p}`, `/system/volumes/data${p}`, `/SYSTEM/Volumes/DATA${p.toUpperCase()}`]) {
        expect(cliHomeVerdict(rr, ws, "Read", { file_path: spelled }, env), spelled).not.toBe(false);
      }
    }
    for (const p of ["/.vol/16777220/2", "/.vol/16777220/2/x", "/.resolve/1/etc/hosts", "/.nofollow/etc/hosts", "/.VOL/1/2"]) {
      expect(cliHomeVerdict(rr, ws, "Read", { file_path: p }, env), p).not.toBe(false);
    }
    for (const p of [`/System/Volumes/Data${home}`, `/System/Volumes/Data${cfg}`]) {
      expect(cliHomeVerdict(rr, ws, "Grep", { pattern: "x", path: p }, env), p).not.toBe(false);
      expect(cliHomeVerdict(rr, ws, "Glob", { pattern: "**", path: p }, env), p).not.toBe(false);
    }
  }
  // A root that resolved to the firmlink spelling, asked by its plain path, and the reverse.
  expect(within(`${cfg}/x`, `/System/Volumes/Data${cfg}`, env)).toBe(true);
  expect(within(`/System/Volumes/Data${cfg}/x`, cfg, env)).toBe(true);
  const firm = cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME: `/System/Volumes/Data${home}` }))!, ws, "darwin");
  expect(cliHomeVerdict(ruleFor(firm, true), ws, "Read", { file_path: f.cred }, env)).not.toBe(false);
});

test("linux: /System/Volumes/Data and /.vol are only paths", (ctx) => {
  if (HOST === "win32") return ctx.skip("linux emulation needs a POSIX host file system");
  expect(within("/System/Volumes/Data/x", "/x", "linux")).toBe(false);
  expect(read(ruleFor(rule, true), "/System/Volumes/Data/x", { ...hostEnv(), platform: "linux" })).toBe(false);
  expect(read(ruleFor(rule, true), "/.vol/1/2", { ...hostEnv(), platform: "linux" })).toBe(false);
});

for (const mode of [false, true]) test(`an alias of a root the walk never enters (a state path) is judged at the root (${mode})`, (ctx) => {
  // Windows sessions always run unconfined (O10): its confined rule has no state paths (PC run at 231732dc).
  if (HOST === "win32" && !mode) return ctx.skip("Windows runs every session unconfined (O10); the confined rule has no state paths");
  const state = rule.roots.find((x) => x.includes("claude-cli-nodejs"))!;
  const log = put(join(state, "log.txt"));
  const env = aliasMount(hostEnv(), join(root, "mnt"), state);
  expect(read(ruleFor(rule, mode), join(root, "mnt", "log.txt"), env)).not.toBe(false);
  expect(read(ruleFor(rule, mode), log)).not.toBe(false);
});

test("a protected file bind-mounted by itself (one link, no folder alias) is refused by its identity", () => {
  const f = files();
  for (const file of [f.cred, f.lock, f.store]) {
    const at = join(ws, "mounted.json");
    const env = aliasMount(hostEnv(), at, file);
    // Unconfined, by identity anywhere; confined, outside the home it is the OS's and the shell's alike (trade-off 6).
    expect(read(ruleFor(rule, true), at, env), file).toBe("aliased");
    expect(read(ruleFor(rule, false), at, env), file).toBe(false);
  }
});

test("a search of an alias of HOME is refused for a CLI home that does not exist yet", async () => {
  // No `~/.codex`: its root cannot be resolved, so HOME is known as an ancestor of the root as written.
  rmSync(join(home, ".codex"), { recursive: true, force: true });
  const r = ruleFor(cliHomeRule((await resolveCliHome("codex", HOST, homeVar(home)))!, ws, HOST), false);
  const env = aliasMount(hostEnv(), join(root, "mnt"), home);
  expect(cliHomeVerdict(r, ws, "Grep", { pattern: "x", path: join(root, "mnt") }, env)).not.toBe(false);
});

test("a target file without a stable file id (inode 0) is refused", () => {
  const f = files(), native = hostEnv();
  let asked = 0;
  const env: PathEnv = {
    ...native,
    fileId: (p) => {
      const id = native.fileId(p);
      if (p !== f.plain || id === null) return id;
      asked++;
      return { ...id, key: `${id.dev}:0` };
    },
  };
  expect(read(ruleFor(rule, true), f.plain, env)).toBe("unscannable");
  expect(asked).toBeGreaterThan(0);
});
