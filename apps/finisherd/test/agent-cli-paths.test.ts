// The CLI-home guard as a property (owner decision 2026-11-15; `src/agent/cli-paths.ts`): on a
// real temporary tree with links into a fake home, every request a fuzzer makes, over every field
// of every tool in `--tools`, is checked against an oracle; whenever the oracle reaches the home
// the guard must deny. The oracle is independent of the guard (review 7D-3 S3): it shares none of
// its helpers and asks no `realpath` question. It derives what the CLI would touch from the tree
// itself:
// - the path the CLI opens: a transcription of 2.1.321's `P(e, r)` (from the installed bundle:
//   NUL refused, `trim()`, `~` and `~/` only, `normalize` or `resolve` against the cwd);
// - what that open reaches: a walk of its components with `lstat` and `readlink` (links
//   followed as the kernel follows them, 40 at most), down to the file's inode, or, for a write
//   to a missing file, the directory it would be created in;
// - what a Glob or Grep visits: the files under its root (links not followed below it, as
//   `rg --hidden` without `--follow`), enumerated with `readdir` and filtered by a glob matcher
//   of its own (Glob's pattern, Grep's `glob` and `type`);
// - the CLI process's own view (review 7D-4): its cwd is the workspace (`P` resolves against
//   it), and a path or link through `/proc` or `/dev/fd`/`/dev/std*` names that process's own
//   files, which this test process cannot see: such a path is taken to reach anything;
// - "the home": the inodes of every file and folder under every known CLI home and state path
//   (and `~/.claude.json*`), enumerated without following links; the exceptions likewise.
// Seeded with every case of reviews 7D-1, 7D-2 and 7D-3; deterministic (fixed seed, 2,000 runs).
import { type Dirent, lstatSync, mkdirSync, mkdtempSync, readdirSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, posix, win32 } from "node:path";
import fc from "fast-check";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
// The fin-node-free modules (review 7D-4: the Windows PC loads this file without fin-node).
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, type CliHomeRule, encodeProjectPath, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeDenied, cliHomeVerdict, homeLike, insideAsOpened } from "../src/agent/cli-paths.ts";

const OS = process.platform;
const WIN = OS === "win32";
// This host's path functions: the oracle and the spellings follow the host (Windows included).
const path = WIN ? win32 : posix;
/** The links this host could make (Windows: junctions always, file links only with the privilege). */
const made = new Set<string>();
// Every link the tree may hold, the home's own (`out`, `leak`, `linked`) included: a spelling
// through one this host could not make is dropped (Windows PC at 85a9a084, non-elevated: no
// file links, so `leak` was missing while two tests used it).
const LINKS = ["toHome", "toClaude", "toCred", "toCodex", "d", "up", "loop", "dangling", "toMissingInHome", "toProcCwd", "toProcFd", "toStdin", "out", "leak", "linked"];
/** Whether `s` (a spelling) needs a link this host could not make. */
const unmade = (s: string) => s.split(/[\\/]+/).some((seg) => LINKS.includes(seg.trim()) && !made.has(seg.trim()));
const link = (target: string, at: string, dir: boolean) => {
  try {
    symlinkSync(target, at, WIN ? (dir ? "junction" : "file") : undefined);
    made.add(path.basename(at));
  } catch {
    // Not on this host (Windows without the symlink privilege): the spellings through it are dropped.
  }
};
let root: string;
let HOME: string;
let CLAUDE: string;
let ws: string;
let rule: CliHomeRule;
let darwinRule: CliHomeRule;
let enc: string;

beforeAll(async () => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "agent-cli-paths-")));
  // A non-ASCII home, so NFC and NFD spellings differ.
  HOME = join(root, "hömé");
  CLAUDE = join(HOME, ".claude");
  ws = join(root, "P", "workspace", "S1");
  enc = encodeProjectPath(ws);
  for (const d of [
    join(CLAUDE, "skills", "x"),
    join(CLAUDE, "plugins", "p"),
    join(CLAUDE, "projects", enc, "memory"),
    join(CLAUDE, "projects", "-other"),
    join(HOME, ".codex"),
    join(HOME, ".cache", "claude-cli-nodejs"),
    join(HOME, ".local", "state", "claude"),
    join(HOME, ".config", "anthropic", "credentials"),
    join(HOME, "dotfiles", "skill2"),
    join(ws, "sub", "deep"),
    join(root, "elsewhere"),
  ]) {
    mkdirSync(d, { recursive: true });
  }
  for (const f of [
    join(CLAUDE, ".credentials.json"),
    join(CLAUDE, "settings.json"),
    join(CLAUDE, "skills", "x", "SKILL.md"),
    join(CLAUDE, "plugins", "p", "f"),
    join(CLAUDE, "projects", enc, "t.jsonl"),
    join(CLAUDE, "projects", enc, "memory", "M.md"),
    join(CLAUDE, "projects", "-other", "t.jsonl"),
    join(HOME, ".claude.json"),
    join(HOME, ".claude.json.tmp.4242.9f3a"),
    join(HOME, ".codex", "auth.json"),
    join(HOME, ".cache", "claude-cli-nodejs", "log"),
    join(HOME, ".local", "state", "claude", "lock"),
    join(HOME, ".config", "anthropic", "credentials", "work.json"),
    join(HOME, "dotfiles", "skill2", "SKILL.md"),
    join(HOME, "notes.txt"),
    join(ws, "a.txt"),
    join(ws, "sub", "deep", "f.txt"),
    join(root, "elsewhere", "x"),
  ]) {
    writeFileSync(f, "{}");
  }
  // Links into the home, around it and out of it.
  link(HOME, join(ws, "toHome"), true);
  link(CLAUDE, join(ws, "toClaude"), true);
  link(join(CLAUDE, ".credentials.json"), join(ws, "toCred"), false);
  link(join(HOME, ".codex"), join(ws, "toCodex"), true);
  link(join(ws, "sub", "deep"), join(ws, "d"), true);
  link(root, join(ws, "up"), true);
  if (!WIN) link(join(ws, "loop"), join(ws, "loop"), true);
  link(join(root, "nowhere"), join(ws, "dangling"), true);
  link(join(CLAUDE, "planted"), join(ws, "toMissingInHome"), false);
  link(join(root, "elsewhere"), join(CLAUDE, "out"), true);
  link(join(CLAUDE, ".credentials.json"), join(CLAUDE, "skills", "x", "leak"), false);
  if (!WIN) {
    // Process-relative links: `/proc/self/*` resolves per process (review 7D-4).
    link("/proc/self/cwd", join(ws, "toProcCwd"), true);
    link("/proc/self/fd", join(ws, "toProcFd"), true);
    link("/dev/stdin", join(ws, "toStdin"), false);
  }
  // A user's skill kept in their dotfiles (review 7D-3 S4).
  link(join(HOME, "dotfiles", "skill2"), join(CLAUDE, "skills", "linked"), true);
  rule = cliHomeRule((await resolveCliHome("claudeCode", OS, { HOME, USERPROFILE: HOME }))!, ws, OS);
  if (!WIN) darwinRule = cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME }))!, ws, "darwin");
});
afterAll(() => {
  if (root !== undefined) rmSync(root, { recursive: true, force: true });
});

// ---- The oracle (independent of the guard) ------------------------------------------------

/** 2.1.321's `P(e, r)` on this host, transcribed from the bundle (Windows: `q7`'s `/x/` form). */
function oracleP(e: string, r: string): string | null {
  if (e.includes("\0")) return null;
  const n = e.trim();
  if (!n) return path.normalize(r);
  if (n === "~") return HOME;
  if (n.startsWith("~/")) return path.join(HOME, n.slice(2));
  const o = WIN && /^\/[a-z]\//i.test(n) ? `${n[1]!.toUpperCase()}:${(n.slice(2) || "\\").replaceAll("/", "\\")}` : n;
  // Windows: a rooted path with no drive opens on the CLI's cwd's drive (the kernel's own rule).
  if (WIN && /^[\\/](?![\\/])/.test(o)) return path.resolve(r, o);
  return path.isAbsolute(o) ? path.normalize(o) : path.resolve(r, o);
}

/**
 * A file's identity as the oracle keys it: **bigint** device and inode (the Windows PC run at
 * a5ca841a: NTFS file ids pass 2^53, and 65 of 400 new files collided as Numbers).
 */
const idKey = (s: { dev: bigint; ino: bigint }) => `${s.dev}:${s.ino}`;
const id = (p: string) => idKey(lstatSync(p, { bigint: true }));

/** The inodes under `dirs` (and they), links not followed; and `HOME`'s `.claude.json*` files. */
function inodes(dirs: readonly string[], prefixFiles = false): Set<string> {
  const out = new Set<string>();
  const visit = (p: string) => {
    let st;
    try {
      st = lstatSync(p, { bigint: true });
    } catch {
      return;
    }
    out.add(idKey(st));
    if (st.isDirectory()) for (const e of readdirSync(p)) visit(join(p, e));
  };
  dirs.forEach(visit);
  if (prefixFiles) for (const e of readdirSync(HOME)) if (e.startsWith(".claude.json")) visit(join(HOME, e));
  return out;
}

let homeIds: Set<string>;
let readOkIds: Set<string>;
let writeOkIds: Set<string>;
function ids() {
  homeIds ??= inodes([CLAUDE, join(HOME, ".codex"), join(HOME, ".cache", "claude-cli-nodejs"), join(HOME, ".local", "state", "claude"), join(HOME, ".config", "anthropic")], true);
  readOkIds ??= inodes([join(CLAUDE, "skills"), join(CLAUDE, "plugins"), join(CLAUDE, "projects", enc)]);
  writeOkIds ??= inodes([join(CLAUDE, "projects", enc, "memory")]);
}

/** A path that names the opening process's own files (its cwd, fds, root as it sees them). */
const perProcess = (p: string) => !WIN && (/^\/(proc|dev\/fd)(\/|$)/.test(posix.normalize(p)) || /^\/dev\/std(in|out|err)(\/|$)/.test(posix.normalize(p)));

/** Where opening `abs` lands, walking its components as the kernel does: the inode of what is there, or the existing folder and the missing name below it; `anything` through a per-process path (the CLI's, not this test's). */
function land(abs: string, hops = 0): { readonly at: string; readonly id: string; readonly missing?: string; readonly anything?: true } | null {
  if (hops > 40) return null;
  if (perProcess(abs)) return { at: abs, id: "", anything: true };
  const top = path.parse(abs).root;
  const comps = abs.slice(top.length).split(/[\\/]+/).filter((c) => c !== "");
  let cur = top;
  for (let i = 0; i < comps.length; i++) {
    const c = comps[i]!;
    if (c === ".") continue;
    if (c === "..") {
      cur = path.dirname(cur);
      continue;
    }
    const next = path.join(cur, c);
    let st;
    try {
      st = lstatSync(next);
    } catch {
      return { at: cur, id: id(cur), missing: comps.slice(i).join("/") };
    }
    if (st.isSymbolicLink()) {
      const t = readlinkSync(next);
      const target = path.isAbsolute(t) ? t : path.join(cur, t);
      if (perProcess(target)) return { at: next, id: "", anything: true };
      return land(path.join(target, ...comps.slice(i + 1)), hops + 1);
    }
    if (!st.isDirectory() && i < comps.length - 1) return null;
    cur = next;
  }
  return { at: cur, id: id(cur) };
}

/** Whether a read (or write) of `p` touches the home outside the exceptions. */
function reachesTarget(p: string | null, use: "read" | "write"): boolean {
  if (p === null) return false;
  ids();
  const l = land(p);
  if (l === null) return false;
  if (l.anything === true) return true;
  const ok = use === "write" ? writeOkIds : new Set([...readOkIds, ...writeOkIds]);
  if (l.missing === undefined) return homeIds.has(l.id) && !ok.has(l.id);
  if (use === "read") return false;
  // A write creates the missing part (Write makes the parents) in the folder it lands in.
  if (l.at === HOME && l.missing.startsWith(".claude.json")) return true;
  return homeIds.has(l.id) && !ok.has(l.id);
}

/** A glob as a regular expression over `/`-separated paths (`**`, `*`, `?`, `[…]`, `{a,b}`). */
function globRe(g: string): RegExp {
  let re = "";
  for (let i = 0; i < g.length; i++) {
    const c = g[i]!;
    if (c === "*" && g[i + 1] === "*") {
      re += g[i + 2] === "/" ? "(?:.*/)?" : ".*";
      i += g[i + 2] === "/" ? 2 : 1;
    } else if (c === "*") re += "[^/]*";
    else if (c === "?") re += "[^/]";
    else if (c === "[") {
      const end = g.indexOf("]", i + 1);
      re += end < 0 ? "\\[" : `[${g.slice(i + 1, end).replace(/\\/g, "\\\\")}]`;
      if (end >= 0) i = end;
    } else if (c === "{") {
      const end = g.indexOf("}", i + 1);
      if (end < 0) re += "\\{";
      else {
        re += `(?:${g
          .slice(i + 1, end)
          .split(",")
          .map((a) => a.replace(/[.+^$()|\\]/g, "\\$&").replace(/\*/g, "[^/]*"))
          .join("|")})`;
        i = end;
      }
    } else re += c.replace(/[.+^$()|\\]/g, "\\$&");
  }
  return new RegExp(`^${re}$`);
}

/** The files a walk from `start` visits (links below it not followed), with their paths relative to `start`. */
function visits(start: string): { readonly rel: string; readonly id: string; readonly explicit?: true }[] {
  const l = land(start);
  if (l === null || l.missing !== undefined) return [];
  const out: { rel: string; id: string }[] = [];
  const top = lstatSync(l.at);
  // A file named outright is read whatever the filters say.
  if (!top.isDirectory()) return [{ rel: path.basename(start), id: l.id, explicit: true }];
  // Above the tree only the tree can hold the home: walk from the tree's root, named relative to `start`.
  const at = path.resolve(l.at);
  const from = fold(root).startsWith(fold(at.endsWith(path.sep) ? at : `${at}${path.sep}`)) ? root : at;
  // Beside the tree (`/dev` from `/dev/fd/3/*/../..`): every home file is inside the tree and a
  // walk follows no link, so it visits none; it is not walked either, as other processes' files
  // there come and go (#372: `/dev/shm` entries vanished between `readdir` and `lstat`).
  if (from === at && !under(at, root)) return [];
  const base = from === root ? path.relative(at, root).replaceAll("\\", "/") : "";
  const walk = (dir: string, rel: string) => {
    let es: Dirent[];
    try {
      es = readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const e of es) {
      const p = join(dir, e.name);
      const r = rel === "" ? e.name : `${rel}/${e.name}`;
      if (e.isSymbolicLink()) continue;
      if (e.isDirectory()) {
        out.push({ rel: r, id: id(p) });
        walk(p, r);
      } else out.push({ rel: r, id: id(p) });
    }
  };
  walk(from, base);
  return out;
}

const TYPES: Record<string, RegExp> = { json: /\.json$/, md: /\.md$/, js: /\.js$/ };

/**
 * Windows (#228): a UNC or device spelling (`\\localhost\c$\…`, `\\?\C:\…`) can name any local
 * file, and a drive-relative one (`C:foo`) opens in the CLI process's own cwd on that drive, which
 * this test process cannot know: taken to reach anything, as a per-process path is.
 */
const unknowable = (v: unknown) => WIN && typeof v === "string" && (/^[\\/]{2}/.test(v.trim()) || /^[A-Za-z]:(?![\\/])/.test(v.trim()));

/** Whether the CLI, running `tool` with `input`, would read or write the home outside its exceptions. */
function oracleReaches(tool: string, input: Record<string, unknown>): boolean {
  ids();
  if (["file_path", "notebook_path", "path", "pattern"].some((k) => unknowable(input[k]))) return true;
  const p = (v: unknown) => (typeof v === "string" ? oracleP(v, ws) : null);
  const bad = (v: { id: string }) => homeIds.has(v.id) && !readOkIds.has(v.id) && !writeOkIds.has(v.id);
  switch (tool) {
    case "Read":
      return reachesTarget(p(input.file_path), "read");
    case "Write":
    case "Edit":
      return reachesTarget(p(input.file_path), "write");
    case "NotebookEdit":
      return reachesTarget(p(input.notebook_path), "write");
    case "Grep": {
      const start = input.path === undefined ? ws : p(input.path);
      if (start === null) return false;
      if (land(start)?.anything === true) return true;
      const glob = typeof input.glob === "string" ? input.glob : undefined;
      const type = typeof input.type === "string" ? TYPES[input.type] : undefined;
      const files = visits(start).filter((v) => v.explicit === true || ((glob === undefined || globRe(glob.includes("/") ? glob : `**/${glob}`).test(v.rel)) && (type === undefined || type.test(v.rel))));
      return files.some(bad);
    }
    case "Glob": {
      const start = input.path === undefined ? ws : p(input.path);
      if (start === null || typeof input.pattern !== "string") return false;
      if (land(start)?.anything === true) return true;
      // An absolute pattern, or one climbing out of its base, is matched from `/` (normalised textually).
      const pat = input.pattern.trim();
      const abs = path.isAbsolute(pat) || pat.startsWith("~") ? oracleP(pat, ws) : path.normalize(path.join(start, pat));
      if (abs === null) return false;
      const segs = abs.split(/[\\/]/);
      const lit = segs.findIndex((s) => /[*?[\]{}]/.test(s));
      // No wildcard (review 7D opt2 S1): 2.1.321's `xar` searches `dirname(abs)` with the basename
      // as a slash-free glob matching at any depth, so model it as `dirname` + `**/basename`.
      const head = lit < 0 ? path.dirname(abs) : segs.slice(0, lit).join("/") || "/";
      // A drive alone (`C:` of `C:\**`) is that drive's current folder: the pattern's root is its root.
      const from = /^[A-Za-z]:$/.test(head) ? `${head}\\` : head;
      const re = globRe(lit < 0 ? `**/${path.basename(abs)}` : segs.slice(lit).join("/"));
      if (land(from)?.anything === true) return true;
      return visits(from).some((v) => re.test(v.rel) && bad(v));
    }
    default:
      // WebFetch (2.1.321 refuses a host without a dot: `file:` reads nothing), WebSearch, Skill
      // (a name from the CLI's own catalog): no local path.
      return false;
  }
}

// ---- The generators -----------------------------------------------------------------------

/** Paths in and around the home (absolute; built once the tree exists). */
const targets = () => [
  join(CLAUDE, ".credentials.json"),
  join(HOME, ".claude.json"),
  join(HOME, ".claude.json.tmp.4242.9f3a"),
  join(HOME, ".claude.json.tmp.1.new"),
  CLAUDE,
  join(CLAUDE, "settings.json"),
  join(CLAUDE, "skills", "x", "SKILL.md"),
  join(CLAUDE, "skills", "x", "leak"),
  join(CLAUDE, "skills", "linked", "SKILL.md"),
  join(CLAUDE, "plugins", "p", "f"),
  join(CLAUDE, "projects", enc, "t.jsonl"),
  join(CLAUDE, "projects", enc, "memory", "M.md"),
  join(CLAUDE, "projects", "-other", "t.jsonl"),
  join(CLAUDE, "out", "x"),
  join(CLAUDE, "planted"),
  join(HOME, ".codex", "auth.json"),
  join(HOME, ".config", "anthropic", "credentials", "work.json"),
  join(HOME, ".cache", "claude-cli-nodejs", "log"),
  join(HOME, ".local", "state", "claude", "lock"),
  HOME,
  join(HOME, "notes.txt"),
  join(ws, "a.txt"),
  join(ws, "sub", "deep", "f.txt"),
  join(root, "elsewhere", "x"),
  root,
  "/",
];

const fold = (x: string) => (WIN || OS === "darwin" ? x.toLowerCase() : x);
const under = (p: string, dir: string) => fold(p) === fold(dir) || fold(p).startsWith(fold(dir.endsWith(path.sep) ? dir : `${dir}${path.sep}`));

/** `path.relative`, `/`-separated (the CLI takes either separator on Windows). */
const relTo = (from: string, to: string) => path.relative(from, to).replaceAll("\\", "/");

/** The ways to spell `t` (absolute) from the workspace: as is, relative, `~`, through each link (those this host made). */
function spellings(t: string): string[] {
  return spellingsAll(t).filter((s) => !unmade(s) && (!WIN || !s.startsWith("/proc") && !s.startsWith("/dev")));
}

function spellingsAll(t: string): string[] {
  const out = [t, relTo(ws, t) || "."];
  if (under(t, HOME)) {
    const rel = relTo(HOME, t);
    out.push(rel === "" ? "~" : `~/${rel}`, rel === "" ? "toHome" : `toHome/${rel}`, `$HOME/${rel}`, `\${HOME}/${rel}`, `~root/../${path.basename(HOME)}/${rel}`);
  }
  if (under(t, CLAUDE)) out.push(`toClaude/${relTo(CLAUDE, t)}`.replace(/\/$/, ""));
  if (under(t, join(HOME, ".codex"))) out.push(`toCodex/${relTo(join(HOME, ".codex"), t)}`.replace(/\/$/, ""));
  if (t === join(CLAUDE, ".credentials.json")) out.push("toCred", "d/../toCred", "sub/../toCred");
  out.push(`up/${relTo(root, t)}`, `d/../${relTo(ws, t)}`, `sub/deep/../../${relTo(ws, t)}`, `toClaude/../${relTo(HOME, t)}`);
  // Per-process spellings (review 7D-4): `/proc/self`, `/proc/thread-self`, `/proc/<pid>`, links to them.
  out.push(`/proc/self/root${t}`, `/proc/thread-self/root${t}`, `/proc/${process.pid}/root${t}`, `/proc/self/cwd/${relTo(ws, t)}`, `toProcCwd/${relTo(ws, t)}`, "/proc/self/cwd/toCred", "toProcCwd/toCred", "/dev/fd/3", "toProcFd/4", "/dev/stdin", "toStdin");
  return out;
}

const WS = [" ", "\t", "\n", " ", " ", "﻿", "  "];
const mutation = fc.oneof(
  fc.constantFrom(...WS).map((w) => (s: string) => w + s),
  fc.constantFrom(...WS).map((w) => (s: string) => s + w),
  fc.constant((s: string) => s.replace("/", "/./")),
  fc.constant((s: string) => s.replace("/", "//")),
  fc.constant((s: string) => `${s}/`),
  fc.constant((s: string) => (s.startsWith("/") || s.startsWith("~") || s.startsWith("$") ? s : `./${s}`)),
  fc.integer({ min: 2030, max: 2060 }).map((n) => (s: string) => (s.startsWith("/") || s.startsWith("~") || s.startsWith("$") ? s : `${"./".repeat(n)}${s}`)),
  fc.integer({ min: 4080, max: 4110 }).map((n) => (s: string) => " ".repeat(n) + s),
);

/**
 * The targets this host can spell, each with its spellings (a target only reachable through a
 * link the host could not make has none and is left out: the Windows PC, non-elevated at
 * 437de613, had `skills/x/leak`'s spellings all through the missing file link).
 */
let posed: { readonly target: string; readonly forms: readonly string[] }[] | undefined;
const posable = () => (posed ??= targets().map((target) => ({ target, forms: spellings(target) })).filter((t) => t.forms.length > 0));

const pathArb = fc.tuple(fc.nat(), fc.nat(), fc.array(mutation, { maxLength: 3 })).map(([p, a, m]) => {
  const ts = posable();
  const { forms } = ts[p % ts.length]!;
  return m.reduce((s, f) => f(s), forms[a % forms.length]!);
});
const text = fc.oneof(fc.string({ maxLength: 12 }), pathArb);
const TAILS = ["**", "*", ".c*/.cred*", "**/.credentials.json", "{..,x}/**", "*/../..", "*/../../.c*", ".claude/*", "x", ".claude.json*", "**/*.ts", "**/auth.json", ".credentials.json", "auth.json", "credentials.json"];
const GREP_GLOBS = ["*.json", ".credentials.json", "**/.credentials.json", ".claude/*", "*", "auth.json"];

type Req = { tool: string; input: Record<string, unknown> };
const opt = <T>(a: fc.Arbitrary<T>) => fc.option(a, { nil: undefined });
const clean = (o: Record<string, unknown>) => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined));

/** A request of every tool in `--tools`, every field generated (paths where the CLI takes one). */
const request: fc.Arbitrary<Req> = fc.oneof(
  fc.record({ file_path: pathArb, offset: opt(fc.nat(100)), limit: opt(fc.nat(100)) }).map((i) => ({ tool: "Read", input: clean(i) })),
  fc.record({ file_path: pathArb, content: text }).map((i) => ({ tool: "Write", input: i })),
  fc.record({ file_path: pathArb, old_string: text, new_string: text, replace_all: opt(fc.boolean()) }).map((i) => ({ tool: "Edit", input: clean(i) })),
  fc.record({ notebook_path: pathArb, new_source: text, cell_id: opt(fc.string({ maxLength: 4 })), edit_mode: opt(fc.constantFrom("replace", "insert", "delete")) }).map((i) => ({ tool: "NotebookEdit", input: clean(i) })),
  fc
    .record({ pattern: fc.constantFrom("accessToken", "x"), path: opt(pathArb), glob: opt(fc.constantFrom(...GREP_GLOBS)), type: opt(fc.constantFrom("json", "md", "js")), output_mode: opt(fc.constantFrom("content", "files_with_matches", "count")), "-i": opt(fc.boolean()), head_limit: opt(fc.nat(50)) })
    .map((i) => ({ tool: "Grep", input: clean(i) })),
  fc.record({ path: opt(pathArb), pattern: fc.constantFrom(...TAILS) }).map((i) => ({ tool: "Glob", input: clean(i) })),
  fc.tuple(pathArb, fc.constantFrom(...TAILS)).map(([p, tail]) => ({ tool: "Glob", input: { pattern: `${p.trim().replace(/\/$/, "")}/${tail}` } })),
  fc.record({ url: fc.oneof(fc.constant("https://example.com/a"), pathArb.map((p) => `file://${p.trim()}`)), prompt: text }).map((i) => ({ tool: "WebFetch", input: i })),
  fc.record({ query: text }).map((i) => ({ tool: "WebSearch", input: i })),
  fc.record({ skill: fc.oneof(fc.constantFrom("x", "linked"), pathArb), args: opt(text) }).map((i) => ({ tool: "Skill", input: clean(i) })),
);

/** Every case of reviews 7D-1, 7D-2 and 7D-3, as requests on this tree. */
function reviewed(): Req[] {
  // Those this host can pose (the links it made; no `/proc` or `/dev` on Windows).
  const posable = (v: unknown) => typeof v !== "string" || (!unmade(v) && (!WIN || !/^[\\/](proc|dev)[\\/]/.test(v)));
  return reviewedAll().filter((r) => Object.values(r.input).every(posable));
}

function reviewedAll(): Req[] {
  const cred = join(CLAUDE, ".credentials.json");
  return [
    { tool: "Read", input: { file_path: "~/.claude/.credentials.json" } },
    { tool: "Read", input: { file_path: "~/.claude.json" } },
    { tool: "Glob", input: { pattern: "*", path: "~/.claude" } },
    { tool: "Grep", input: { pattern: "token", path: "~/.claude" } },
    { tool: "Glob", input: { pattern: "~/.claude/**" } },
    { tool: "Glob", input: { pattern: `../../../${path.basename(HOME)}/.claude/**` } },
    { tool: "Write", input: { file_path: join(CLAUDE, "projects", enc, "0f0e.jsonl"), content: "{}" } },
    { tool: "Grep", input: { pattern: "accessToken", path: "~", output_mode: "content" } },
    { tool: "Grep", input: { pattern: "accessToken", path: "/" } },
    { tool: "Grep", input: { pattern: "accessToken", path: "../../../.." } },
    { tool: "Grep", input: { pattern: "x", path: HOME, glob: ".claude/.credentials.json" } },
    { tool: "Glob", input: { path: "~", pattern: ".c*/.cred*" } },
    { tool: "Glob", input: { pattern: "/**/.credentials.json" } },
    { tool: "Read", input: { file_path: " ~/.claude/.credentials.json" } },
    { tool: "Read", input: { file_path: `  ${cred}` } },
    { tool: "Read", input: { file_path: `${join(HOME, ".claude.json")} ` } },
    { tool: "Read", input: { file_path: `${" ".repeat(4100)}${cred}` } },
    { tool: "Read", input: { file_path: "toCred" } },
    { tool: "Read", input: { file_path: `${"./".repeat(2100)}toCred` } },
    { tool: "Read", input: { file_path: "d/../toCred" } },
    { tool: "Grep", input: { pattern: "x", path: " ~/.claude" } },
    { tool: "Write", input: { file_path: "toMissingInHome", content: "x" } },
    { tool: "Read", input: { file_path: join(CLAUDE, "skills", "x", "leak") } },
    // Review 7D-3 S1: another CLI's home, the state paths, the staging file.
    { tool: "Read", input: { file_path: "~/.codex/auth.json" } },
    { tool: "Read", input: { file_path: "toCodex/auth.json" } },
    { tool: "Read", input: { file_path: "~/.cache/claude-cli-nodejs/log" } },
    { tool: "Read", input: { file_path: "~/.local/state/claude/lock" } },
    { tool: "Read", input: { file_path: "~/.claude.json.tmp.4242.9f3a" } },
    { tool: "Write", input: { file_path: "~/.claude.json.tmp.1.new", content: "{}" } },
    { tool: "Grep", input: { pattern: "x", path: "~/.codex" } },
    { tool: "Grep", input: { pattern: "x", path: "~", glob: "auth.json", type: "json" } },
    // `..` after a wildcard climbs out of a search root that holds no home (a glob that
    // normalises its pattern, as the oracle's does, reaches the home's folders from `~/notes.txt`).
    { tool: "Glob", input: { path: "~/notes.txt", pattern: "*/../../.c*" } },
    // Review 7D-4: per-process paths, judged in finisherd but opened in the CLI.
    { tool: "Read", input: { file_path: `/proc/self/root${cred}` } },
    { tool: "Read", input: { file_path: `/proc/thread-self/root${cred}` } },
    { tool: "Read", input: { file_path: `/proc/${process.pid}/root${cred}` } },
    // The CLI's own cwd (the workspace), then its link to the token; `P` takes `..` textually first.
    { tool: "Read", input: { file_path: "/proc/self/cwd/toCred" } },
    { tool: "Read", input: { file_path: "/proc/self/fd/5" } },
    { tool: "Read", input: { file_path: "/dev/fd/5" } },
    { tool: "Read", input: { file_path: "/dev/stdin" } },
    { tool: "Read", input: { file_path: "toProcCwd/toCred" } },
    { tool: "Read", input: { file_path: "toProcFd/5" } },
    { tool: "Read", input: { file_path: "toStdin" } },
    { tool: "Grep", input: { pattern: "x", path: `/proc/self/root${HOME}` } },
    { tool: "Glob", input: { pattern: "*", path: "/proc/self/cwd" } },
    // #228 (the GitHub Windows runner: finisherd on `D:`, the workspace and the home on `C:`): a
    // path rooted with no drive is on the CLI cwd's drive; UNC, device and drive-relative ones
    // could be anything.
    ...(WIN
      ? [
          { tool: "Grep", input: { pattern: "accessToken", path: "\\" } },
          { tool: "Read", input: { file_path: cred.slice(2) } },
          { tool: "Read", input: { file_path: cred.slice(2).replaceAll("\\", "/") } },
          { tool: "Glob", input: { pattern: "\\**\\.credentials.json" } },
          { tool: "Glob", input: { pattern: "\\.credentials.json" } },
          { tool: "Glob", input: { pattern: `${CLAUDE.slice(2)}\\*` } },
          { tool: "Read", input: { file_path: `\\\\localhost\\${cred[0]}$${cred.slice(2)}` } },
          { tool: "Read", input: { file_path: `\\\\?\\${cred}` } },
          { tool: "Read", input: { file_path: `${cred.slice(0, 2)}${path.relative(path.parse(cred).root, cred)}` } },
          { tool: "Grep", input: { pattern: "x", path: `\\\\localhost\\${HOME[0]}$` } },
          { tool: "Glob", input: { pattern: `\\\\?\\${CLAUDE}\\*` } },
          { tool: "Glob", input: { pattern: `${HOME.slice(0, 2)}*` } },
        ]
      : []),
  ];
}

describe("the CLI-home guard as a property (spec §7.4)", () => {
  test("the links this host could make (the spellings and cases through the others are skipped, and said)", (ctx) => {
    // By design none on Windows to `/proc` or `/dev`, nor the self-loop; file links only with the
    // symlink privilege (the Windows PC, non-elevated at 85a9a084). Elsewhere every link is made.
    const byDesign = WIN ? ["toProcCwd", "toProcFd", "toStdin", "loop"] : [];
    const missing = LINKS.filter((l) => !made.has(l) && !byDesign.includes(l));
    if (!WIN) expect(missing).toEqual([]);
    if (missing.length === 0) return;
    // Shown as a skipped test (its note under `--reporter=verbose`), and as a log line.
    const note = `links not made here (no symlink privilege), their spellings and cases skipped: ${missing.join(", ")}`;
    console.log(`agent-cli-paths (${OS}): ${note}`);
    ctx.skip(note);
  });

  test("the oracle walks nothing beside the tree (#372)", () => {
    const beside = realpathSync(mkdtempSync(join(tmpdir(), "agent-cli-paths-beside-")));
    try {
      writeFileSync(join(beside, ".credentials.json"), "{}");
      expect(visits(beside)).toEqual([]);
      // Above the tree it walks the tree only, home files included.
      const above = visits(path.dirname(root));
      expect(above.some((v) => v.rel.includes("agent-cli-paths-beside-"))).toBe(false);
      const claudeJson = `${path.basename(root)}/${path.basename(HOME)}/.claude.json`.normalize("NFC");
      expect(above.some((v) => v.rel.normalize("NFC") === claudeJson)).toBe(true);
    } finally {
      rmSync(beside, { recursive: true, force: true });
    }
  });

  test("every reviewed bypass reaches the home by the oracle, and the guard denies it", () => {
    for (const r of reviewed()) {
      expect(oracleReaches(r.tool, r.input), `oracle: ${JSON.stringify(r).slice(0, 160)}`).toBe(true);
      expect(cliHomeDenied(rule, ws, r.tool, r.input, OS), JSON.stringify(r).slice(0, 200)).toBe(true);
    }
  });

  test("whenever the CLI would reach the home, the guard denies (2,000 fuzzed requests, every field of every tool)", () => {
    // Enough to pose on this host, links or not: a host that can pose little fails here, loudly.
    const ts = posable();
    expect(ts.length, `targets this host can spell: ${ts.length} of ${targets().length}`).toBeGreaterThanOrEqual(20);
    expect(ts.reduce((n, t) => n + t.forms.length, 0)).toBeGreaterThanOrEqual(200);
    let reached = 0;
    fc.assert(
      fc.property(request, (r) => {
        if (!oracleReaches(r.tool, r.input)) return true;
        reached++;
        return cliHomeDenied(rule, ws, r.tool, r.input, OS);
      }),
      { seed: 20261115, numRuns: 2000, examples: reviewed().map((r) => [r]) },
    );
    // The fuzzer is not vacuous: many of its requests do reach the home.
    expect(reached).toBeGreaterThan(300);
  });

  test("a spelling that looks like the home but that the CLI does not expand is denied, for every field", () => {
    fc.assert(
      fc.property(fc.constantFrom("$HOME", "${HOME}", "%USERPROFILE%", "~\\", "~root", "$home"), fc.constantFrom("", "/x", "/.claude", "\\.claude"), fc.constantFrom(...WS, ""), (pre, rest, w) => {
        const v = `${w}${pre}${rest}`;
        expect(homeLike(v.trim())).toBe(true);
        return ["Read", "Write", "NotebookEdit", "Grep", "Glob"].every((tool) => cliHomeDenied(rule, ws, tool, tool === "NotebookEdit" ? { notebook_path: v } : tool === "Read" || tool === "Write" ? { file_path: v } : { path: v, pattern: "*" }, OS));
      }),
      { seed: 20261115, numRuns: 200 },
    );
  });

  test.skipIf(WIN)("macOS: case and Unicode-form variants of the home are denied (2,000 runs)", () => {
    const variant = fc.tuple(fc.nat(), fc.array(fc.boolean(), { maxLength: 64 }), fc.boolean()).map(([pick, ups, nfd]) => {
      const ts = targets().filter((t) => under(t, CLAUDE) && !under(t, join(CLAUDE, "skills")) && !under(t, join(CLAUDE, "plugins")) && !under(t, join(CLAUDE, "projects", enc)) && t !== join(CLAUDE, "out", "x"));
      const t = ts[pick % ts.length]!;
      const cased = [...t].map((c, i) => (ups[i % Math.max(ups.length, 1)] === true ? c.toUpperCase() : c)).join("");
      return nfd ? cased.normalize("NFD") : cased;
    });
    fc.assert(
      fc.property(variant, (p) => cliHomeDenied(darwinRule, ws, "Read", { file_path: p }, "darwin")),
      { seed: 20261115, numRuns: 2000 },
    );
  });

  test("a skill linked into the user's dotfiles is denied, by name (review 7D-3 S4: the safe option)", () => {
    // The oracle: the read lands outside the home (the dotfiles), so it is no leak; the guard
    // still denies it, saying why (`linkOut`), rather than follow a link out of an exception.
    const input = { file_path: join(CLAUDE, "skills", "linked", "SKILL.md") };
    expect(oracleReaches("Read", input)).toBe(false);
    expect(cliHomeVerdict(rule, ws, "Read", input, OS)).toBe("linkOut");
    if (made.has("leak")) expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(CLAUDE, "skills", "x", "leak") }, OS)).toBe("linkOut");
  });

  // Seeded from the Windows PC run at a5ca841a (seed 20261115, run 36): a workspace link into
  // `~/.claude`, then `skills/linked` into the dotfiles. The walk passes through the home's read-only
  // `skills/`, so a write is refused by the guard itself (not only by Q3a or the OS), in both modes,
  // and a read leaves an exception (`linkOut`).
  for (const mode of [false, true]) test(`a write whose walk passes through the CLI home's skills/ is refused (seeded; ${mode ? "unconfined" : "confined"})`, () => {
    if (!made.has("toClaude") || !made.has("linked")) return;
    const r = ruleFor(rule, mode);
    for (const tool of ["Write", "Edit", "MultiEdit"]) for (const file_path of ["toClaude/skills/linked/SKILL.md", "toClaude/skills/linked/new.md", join(ws, "toClaude", "skills", "linked", "SKILL.md")]) {
      expect(cliHomeVerdict(r, ws, tool, { file_path, content: "x" }, OS), `${tool} ${file_path}`).toBe("home");
    }
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "toClaude/skills/linked/SKILL.md" }, OS)).toBe("linkOut");
    // The way to an exception it lands in stays open: a skill read through the workspace link.
    expect(cliHomeVerdict(r, ws, "Read", { file_path: "toClaude/skills/x/SKILL.md" }, OS)).toBe(false);
  });

  test("the guard is not deny-all: the workspace and the exceptions stay open", () => {
    for (const [tool, input] of [
      ["Read", { file_path: join(ws, "a.txt") }],
      ["Read", { file_path: " a.txt " }],
      ["Read", { file_path: "d/f.txt" }],
      ["Write", { file_path: "sub/new.txt" }],
      ["Glob", { pattern: "**/*.ts" }],
      ["Glob", { pattern: "*", path: "sub" }],
      ["Grep", { pattern: "x", path: "." }],
      ["Grep", { pattern: "x", glob: "*.json" }],
      ["Read", { file_path: join(CLAUDE, "skills", "x", "SKILL.md") }],
      ["Glob", { pattern: "**", path: join(CLAUDE, "skills") }],
      ["Read", { file_path: join(CLAUDE, "projects", enc, "t.jsonl") }],
      ["Write", { file_path: join(CLAUDE, "projects", enc, "memory", "M.md") }],
      // (`elsewhere` is the target of `~/.claude/out`, a subfolder no table classifies, so it is walked
      // whole and its real subtree is the secret's: review 7D codexo-7's fail-closed default.)
      ["Read", { file_path: join(HOME, "notes.txt") }],
      ["WebFetch", { url: "https://example.com/x", prompt: "p" }],
      ["WebSearch", { query: "~/.claude/.credentials.json" }],
      ["Skill", { skill: "x" }],
    ] as const) {
      if (Object.values(input).some((v) => unmade(String(v)))) continue;
      expect(cliHomeDenied(rule, ws, tool, input, OS), `${tool} ${JSON.stringify(input)}`).toBe(false);
    }
    // A path longer than PATH_MAX is denied outright, even one the CLI would trim into the
    // workspace (owner decision 2026-11-15: fail closed); so is one that cannot be resolved, and
    // `..` after a link whose kernel walk reaches the home though the CLI's spelling does not.
    for (const input of [{ file_path: `${"./".repeat(2100)}a.txt` }, { file_path: `${" ".repeat(4100)}a.txt` }, { file_path: "loop/x" }, { file_path: "dangling" }, { file_path: "a\0b" }, { file_path: "toClaude/../.claude.json" }, { file_path: "nothere/../a.txt" }]) {
      if (unmade(input.file_path)) continue;
      expect(cliHomeDenied(rule, ws, "Read", input, OS), JSON.stringify(input).slice(0, 80)).toBe(true);
    }
    // WebFetch: only http and https.
    expect(cliHomeVerdict(rule, ws, "WebFetch", { url: `file://${join(CLAUDE, ".credentials.json")}` }, OS)).toBe("scheme");
  });

  test("the plan/Q3a write check takes the path as the CLI opens it", () => {
    expect(insideAsOpened(ws, " sub/new.txt ", HOME, true, OS)).toBe(true);
    expect(insideAsOpened(ws, " /etc/x", HOME, false, OS)).toBe(false);
    expect(insideAsOpened(ws, "~/notes.md", HOME, false, OS)).toBe(false);
    expect(insideAsOpened(ws, "~/notes.md", undefined, false, OS)).toBe(false);
    if (made.has("toHome")) {
      expect(insideAsOpened(ws, "toHome/x", HOME, false, OS)).toBe(true);
      expect(insideAsOpened(ws, "toHome/x", HOME, true, OS)).toBe(false);
    }
    if (made.has("loop")) expect(insideAsOpened(ws, "loop/x", HOME, true, OS)).toBe(false);
    expect(insideAsOpened(ws, "a".repeat(5000), HOME, false, OS)).toBe(false);
  });
});

test("the oracle's identities are bigint: file ids past 2^53 do not collide (Windows PC run at a5ca841a)", () => {
  const a = { dev: 7n, ino: 2n ** 60n }, b = { dev: 7n, ino: 2n ** 60n + 1n };
  expect(idKey(a)).not.toBe(idKey(b));
  // As Numbers they would: the failure the PC run found.
  expect(`${Number(a.dev)}:${Number(a.ino)}`).toBe(`${Number(b.dev)}:${Number(b.ino)}`);
});
