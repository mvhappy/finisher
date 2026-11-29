// The guard's identity inventory (`cli-inventory.ts`; review 7D opus-r3 S4, S5, S6 and nits): which
// files count, what an incomplete inventory refuses, the cache, and that a search is judged by
// path before anything under it is listed. Real files under a temp root; listing and `stat`
// failures are injected through `PathEnv`. fin-node-free.
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { withMountTable } from "./support/mount-table.ts";

const HOST = process.platform;
const homeVar = (home: string): NodeJS.ProcessEnv => (HOST === "win32" ? { USERPROFILE: home } : { HOME: home });
let root: string, home: string, ws: string, cred: string, rule: CliHomeRule;
const put = (p: string, v = "x") => (mkdirSync(dirname(p), { recursive: true }), writeFileSync(p, v), p);

beforeEach(async () => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-cli-inventory-")));
  home = join(root, "home");
  ws = join(root, "P", "workspace", "S1");
  mkdirSync(ws, { recursive: true });
  cred = put(join(home, ".claude", ".credentials.json"));
  rule = cliHomeRule((await resolveCliHome("claudeCode", HOST, homeVar(home)))!, ws, HOST);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

/** This host's file system, recording each listing; `fail` lists nothing (as an unreadable folder). */
function listing(over: Partial<PathEnv> = {}, fail: (p: string) => boolean = () => false) {
  const native = withMountTable(hostEnv());
  const listed: string[] = [];
  const env: PathEnv = { ...native, ...over, readdir: (p) => (listed.push(p), fail(p) ? null : native.readdir(p)) };
  return { env, listed };
}
const under = (p: string, dir: string) => p === dir || p.startsWith(dir + (HOST === "win32" ? "\\" : "/"));

test("only secrets count: a hardlinked settings.json or CLAUDE.md neither denies nor makes a search scan (S5)", () => {
  const outside = join(root, "dotfiles");
  mkdirSync(outside);
  for (const f of ["settings.json", "CLAUDE.md"]) linkSync(put(join(home, ".claude", f)), join(outside, `${f}.link`));
  for (let i = 0; i < 3; i++) put(join(ws, `f${i}.txt`));
  const { env, listed } = listing();
  expect(cliHomeVerdict(rule, ws, "Grep", { pattern: "x", path: ws }, env)).toBe(false);
  expect(listed.some((p) => under(p, ws)), "the search root was listed").toBe(false);
  // Their aliases are guarded by path only (spec §8.6.4, a residual).
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(outside, "settings.json.link") }, env)).toBe(false);
  // A CLI home is listed at its top (reviews 7D codexo-6 B1, codexo-7) and for its plugins' git
  // metadata (codexo-8 B1); with no other subfolder here, nothing else under it is listed.
  for (const h of [join(home, ".claude"), join(home, ".codex")]) {
    const git = (p: string) => under(p, join(h, "plugins", "marketplaces")) || under(p, join(h, "plugins", "cache"));
    expect(listed.filter((p) => under(p, h) && p !== h && !git(p)), h).toEqual([]);
  }
});

test("the inventory lists only its credential folders (S4: the spy's listing allowance)", () => {
  linkSync(cred, join(root, "outside-alias"));
  put(join(home, ".config", "anthropic", "credentials", "federation", "f.json"));
  const { env, listed } = listing();
  cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env);
  const allowed = rule.credentialDirs.map((d) => d.dir);
  expect(listed.length).toBeGreaterThan(0);
  for (const p of listed) expect(allowed.some((d) => under(p, d)), p).toBe(true);
});

test("a search inside the home is refused before anything under it is listed (S4)", () => {
  linkSync(cred, join(root, "outside-alias"));
  put(join(home, ".claude", "projects", "other", "t.jsonl"));
  const { env, listed } = listing();
  expect(cliHomeVerdict(rule, ws, "Grep", { pattern: "x", path: join(home, ".claude", "projects") }, env)).toBe("home");
  expect(cliHomeVerdict(rule, ws, "Glob", { pattern: "**", path: join(home, ".claude") }, env)).toBe("home");
  expect(listed.filter((p) => under(p, join(home, ".claude")))).toEqual([]);
});

test("an incomplete inventory fails every in-scope decision closed, with its own verdict (review 7D codexo-5)", () => {
  const credentials = join(home, ".config", "anthropic", "credentials");
  put(join(credentials, "work.json"));
  // A pnpm-style store and a plain file: what an unread credential folder might hold is unknown (a
  // hardlink, or a link to any file), so neither is judged safe until the folder can be read.
  const pkg = put(join(ws, "node_modules", ".pnpm", "x", "index.js"));
  linkSync(pkg, join(root, "store-index.js"));
  const plain = put(join(ws, "plain.txt"));
  const { env } = listing({}, (p) => p === credentials);
  for (const file_path of [pkg, plain]) expect(cliHomeVerdict(rule, ws, "Read", { file_path }, env), file_path).toBe("incomplete");
  expect(cliHomeVerdict(rule, ws, "Grep", { pattern: "x", path: ws }, env)).toBe("incomplete");
  // Readable again: complete, and neither is a secret.
  for (const file_path of [pkg, plain]) expect(cliHomeVerdict(rule, ws, "Read", { file_path }, listing().env), file_path).toBe(false);
});

test("a stat that fails other than 'not there' (EACCES) leaves the inventory incomplete (nit)", () => {
  const pkg = put(join(ws, "linked.txt"));
  linkSync(pkg, join(root, "other-link"));
  const native = hostEnv();
  const env: PathEnv = { ...native, fileId: (p) => {
    if (p === cred) throw Object.assign(new Error("EACCES"), { code: "EACCES" });
    return native.fileId(p);
  } };
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: pkg }, env)).toBe("incomplete");
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: pkg })).toBe(false);
});

test("the inventory is recomputed on every check: a new credential folder entry or link counts at once (S5; codexo-4)", () => {
  const credentials = join(home, ".config", "anthropic", "credentials");
  const work = put(join(credentials, "work.json"));
  // Nothing is kept between decisions (reviews 7D codexo-4 B1/S1, the PC run at f5d0799d): the
  // folder is listed on every check.
  const { env, listed } = listing();
  for (let i = 0; i < 3; i++) expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env)).toBe(false);
  expect(listed.filter((p) => p === credentials)).toHaveLength(3);
  expect(work).toBe(join(credentials, "work.json"));
  // A new profile file, linked into the workspace: the folder's stamp changed, so it is rebuilt.
  const fresh = put(join(credentials, "new.json"));
  linkSync(fresh, join(ws, "a.txt"));
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env)).toBe("aliased");
  // A fixed-name secret that gains a link: its own stamp changed.
  linkSync(cred, join(ws, "b.txt"));
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "b.txt") }, env)).toBe("aliased");
});

test("confined (owner, 2026-11-15): identities are judged inside the granted home only; unconfined, everywhere", async () => {
  // Under the launcher the agent's own shell reads the workspace as the CLI does, so an alias there
  // is the OS's to bound (and the user's own link); inside the home only the CLI process reaches,
  // an alias in a read exception is still the guard's.
  const cfg = join(home, ".claude-work");
  const secret = put(join(cfg, ".credentials.json"));
  const base = cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg }))!, ws, HOST);
  linkSync(secret, join(ws, "alias.txt"));
  linkSync(secret, put(join(cfg, "skills", "x", "SKILL.md")) + ".alias");
  const skills = join(cfg, "skills", "x");
  const confined = ruleFor(base, false);
  const unconfined = ruleFor(base, true);
  const c = listing();
  expect(cliHomeVerdict(confined, ws, "Read", { file_path: join(ws, "alias.txt") }, c.env)).toBe(false);
  expect(cliHomeVerdict(confined, ws, "Grep", { pattern: "x", path: ws }, c.env)).toBe(false);
  expect(c.listed.some((p) => under(p, ws)), "a confined search outside the home is not scanned").toBe(false);
  // The confined inventory lists only the granted store's folders.
  for (const p of c.listed) expect(confined.credentialDirs.some((d) => under(p, d.dir)), p).toBe(true);
  expect(cliHomeVerdict(confined, ws, "Read", { file_path: join(skills, "SKILL.md.alias") }, c.env)).toBe("aliased");
  expect(cliHomeVerdict(confined, ws, "Grep", { pattern: "x", path: skills }, c.env)).toBe("aliased");
  const u = listing();
  expect(cliHomeVerdict(unconfined, ws, "Read", { file_path: join(ws, "alias.txt") }, u.env)).toBe("aliased");
  expect(cliHomeVerdict(unconfined, ws, "Grep", { pattern: "x", path: ws }, u.env)).toBe("aliased");
  expect(cliHomeVerdict(unconfined, ws, "Read", { file_path: join(skills, "SKILL.md.alias") }, u.env)).toBe("aliased");
});

test("confined: an incomplete inventory refuses only inside the granted home", async () => {
  const cfg = join(home, ".claude-work");
  put(join(cfg, ".credentials.json"));
  const credentials = join(home, ".config", "anthropic", "credentials");
  put(join(credentials, "work.json"));
  const base = cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_CONFIG_DIR: cfg }))!, ws, HOST);
  const pkg = put(join(ws, "node_modules", ".pnpm", "x", "index.js"));
  linkSync(pkg, join(root, "store-index.js"));
  const { env } = listing({}, (p) => p === credentials);
  expect(cliHomeVerdict(ruleFor(base, false), ws, "Read", { file_path: pkg }, env)).toBe(false);
  expect(cliHomeVerdict(ruleFor(base, true), ws, "Read", { file_path: pkg }, env)).toBe("incomplete");
});

test("a new credential file is seen even when its folder's mtime does not change (PC run at f5d0799d: NTFS)", () => {
  // NTFS does not reliably bump a folder's mtime on a new entry, so the cache may not trust it: the
  // listed folders are re-listed on every check and their names compared. Simulated here by a
  // folder stamp without its mtime.
  const credentials = join(home, ".config", "anthropic", "credentials");
  put(join(credentials, "work.json"));
  const native = hostEnv();
  const env: PathEnv = { ...native, fileId: (p) => {
    const id = native.fileId(p);
    return id !== null && !id.isFile ? { ...id, stamp: id.key } : id;
  } };
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env)).toBe(false);
  const fresh = put(join(credentials, "new.json"));
  linkSync(fresh, join(ws, "a.txt"));
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env)).toBe("aliased");
  // And a removed one is noticed too (no stale identity kept).
  rmSync(join(ws, "a.txt"));
  rmSync(fresh);
  put(join(ws, "a.txt"));
  expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(ws, "a.txt") }, env)).toBe(false);
});

test("a heavy CLI home is never walked whole: a secure-storage folder at ~/.claude holding 50,001 transcripts locks nothing out", async () => {
  // 2.1.321's secure-storage folder (`SB()`, `CLAUDE_SECURESTORAGE_CONFIG_DIR`, default `~/.claude`)
  // holds the fixed-name `.credentials.json` (and its `.storage-write` lock), so it is listed at its
  // top by that name only; its transcript and state trees are path-protected roots, never walked
  // for identity (spec §7.4 point 3d).
  const claude = join(home, ".claude");
  mkdirSync(join(claude, "projects"), { recursive: true });
  const native = hostEnv();
  const heavy: PathEnv = { ...native, readdir: (p) => (p === join(claude, "projects") ? (function* () { for (let i = 0; i <= 50_000; i++) yield { name: `t${i}.jsonl`, isDir: false, isSymbolicLink: false }; })() : native.readdir(p)) };
  const secure = cliHomeRule((await resolveCliHome("claudeCode", HOST, { ...homeVar(home), CLAUDE_SECURESTORAGE_CONFIG_DIR: claude }))!, ws, HOST);
  const plain = put(join(ws, "plain.txt"));
  expect(cliHomeVerdict(secure, ws, "Read", { file_path: plain }, heavy)).toBe(false);
  // Its credential is still the guard's, by path and by identity.
  linkSync(cred, join(ws, "cred-alias"));
  expect(cliHomeVerdict(secure, ws, "Read", { file_path: join(ws, "cred-alias") }, heavy)).toBe("aliased");
  expect(secure.credentials).toContain(join(claude, ".credentials.json"));
});

// Windows PC run at af4889d3: a link a listing shows is walked by its link text (no `lstat` of it
// first) and its kind's `stat` serves its walk too; nothing else changes. Folder links are junctions
// on Windows (`linkOrSkip`), so these run there unprivileged.
function linkFarm(n: number) {
  const farm = join(home, ".claude", "unknown-folder");
  const target = join(root, "elsewhere");
  mkdirSync(target, { recursive: true });
  put(join(target, "plain.txt"));
  const links = Array.from({ length: n }, (_, i) => join(farm, `link${i}`));
  for (const l of links) linkOrSkip(target, l, true);
  return { farm, target, links };
}
function counted(over: Partial<PathEnv> = {}) {
  const native = { ...hostEnv(), ...over };
  const calls: Record<string, string[]> = { lstat: [], readlink: [], fileId: [] };
  const env: PathEnv = {
    ...native,
    lstat: (p) => (calls.lstat!.push(p), native.lstat(p)),
    readlink: (p) => (calls.readlink!.push(p), native.readlink(p)),
    fileId: (p) => (calls.fileId!.push(p), native.fileId(p)),
  };
  return { env, calls };
}

test("a listed link costs one readlink and one stat, no lstat (Windows PC run at af4889d3)", () => {
  const { links } = linkFarm(50);
  const { env, calls } = counted();
  expect(cliHomeVerdict(ruleFor(rule, true), ws, "Read", { file_path: put(join(ws, "plain.txt")) }, env)).toBe(false);
  for (const l of links) {
    expect(calls.lstat!.filter((p) => p === l)).toHaveLength(0);
    expect(calls.readlink!.filter((p) => p === l)).toHaveLength(1);
    expect(calls.fileId!.filter((p) => p === l)).toHaveLength(1);
  }
});

test("a listed link whose text cannot be read is asked of lstat, and then fails closed", () => {
  const { links } = linkFarm(3);
  const bad = links[1]!;
  const native = hostEnv();
  const { env, calls } = counted({ readlink: (p) => (p === bad ? (() => { throw Object.assign(new Error("injected EIO"), { code: "EIO" }); })() : native.readlink(p)) });
  expect(cliHomeVerdict(ruleFor(rule, true), ws, "Read", { file_path: put(join(ws, "plain.txt")) }, env)).toBe("incomplete");
  expect(calls.lstat!.filter((p) => p === bad)).toHaveLength(1);
});

test("an entry a listing calls a link that lstat does not (a non-link reparse point) is walked as a folder", () => {
  const farm = join(home, ".claude", "unknown-folder");
  const plain = join(farm, "placeholder");
  put(join(plain, "inside.txt"));
  const native = hostEnv();
  const env: PathEnv = {
    ...native,
    readdir: (p) => {
      const es = native.readdir(p);
      return p === farm && es !== null ? [...es].map((e) => (e.name === "placeholder" ? { ...e, isSymbolicLink: true } : e)) : es;
    },
  };
  expect(cliHomeVerdict(ruleFor(rule, true), ws, "Read", { file_path: put(join(ws, "plain.txt")) }, env)).toBe(false);
});

// A recent Codex's managed daemon leaves links to Unix sockets in its home (`app-server-daemon/
// daemon-updater.sock`, `app-server-control/app-server-control.sock`, pointing into /tmp). A socket,
// FIFO or device is neither a credential nor a folder: the walk passes it by, where it used to call
// any non-file link target a folder, fail to list it and refuse every in-workspace Read and Write.
test.skipIf(HOST === "win32")("a link to a socket in a CLI home is neither a folder nor incomplete", async () => {
  const sockDir = join(root, "sock");
  mkdirSync(sockDir, { recursive: true });
  const sock = join(sockDir, "daemon.sock");
  const server = createServer();
  await new Promise<void>((done) => server.listen(sock, done));
  try {
    for (const at of [join(home, ".claude", "app-server-daemon", "daemon-updater.sock"), join(home, ".claude", "control.sock")]) {
      mkdirSync(dirname(at), { recursive: true });
      symlinkSync(sock, at);
    }
    expect(cliHomeVerdict(ruleFor(rule, true), ws, "Read", { file_path: put(join(ws, "plain.txt")) }, hostEnv())).toBe(false);
  } finally {
    await new Promise<void>((done) => server.close(() => done()));
  }
});
