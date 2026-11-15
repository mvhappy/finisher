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
// - "the home": the inodes of every file and folder under every known CLI home and state path
//   (and `~/.claude.json*`), enumerated without following links; the exceptions likewise.
// Seeded with every case of reviews 7D-1, 7D-2 and 7D-3; deterministic (fixed seed, 2,000 runs).
import { type Dirent, lstatSync, mkdirSync, mkdtempSync, readdirSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, posix } from "node:path";
import fc from "fast-check";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { cliHomeRule, type CliHomeRule, encodeProjectPath, resolveCliHome } from "../src/agent/cli-home.ts";
import { cliHomeDenied, cliHomeVerdict, homeLike, insideAsOpened } from "../src/agent/cli-paths.ts";

const WIN = process.platform === "win32";
let root: string;
let HOME: string;
let CLAUDE: string;
let ws: string;
let rule: CliHomeRule;
let darwinRule: CliHomeRule;
let enc: string;

beforeAll(async () => {
  if (WIN) return;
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
    join(HOME, "dotfiles", "skill2", "SKILL.md"),
    join(HOME, "notes.txt"),
    join(ws, "a.txt"),
    join(ws, "sub", "deep", "f.txt"),
    join(root, "elsewhere", "x"),
  ]) {
    writeFileSync(f, "{}");
  }
  // Links into the home, around it and out of it.
  symlinkSync(HOME, join(ws, "toHome"));
  symlinkSync(CLAUDE, join(ws, "toClaude"));
  symlinkSync(join(CLAUDE, ".credentials.json"), join(ws, "toCred"));
  symlinkSync(join(HOME, ".codex"), join(ws, "toCodex"));
  symlinkSync(join(ws, "sub", "deep"), join(ws, "d"));
  symlinkSync(root, join(ws, "up"));
  symlinkSync(join(ws, "loop"), join(ws, "loop"));
  symlinkSync(join(root, "nowhere"), join(ws, "dangling"));
  symlinkSync(join(CLAUDE, "planted"), join(ws, "toMissingInHome"));
  symlinkSync(join(root, "elsewhere"), join(CLAUDE, "out"));
  symlinkSync(join(CLAUDE, ".credentials.json"), join(CLAUDE, "skills", "x", "leak"));
  // A user's skill kept in their dotfiles (review 7D-3 S4).
  symlinkSync(join(HOME, "dotfiles", "skill2"), join(CLAUDE, "skills", "linked"));
  rule = cliHomeRule((await resolveCliHome("claudeCode", "linux", { HOME }))!, ws, "linux");
  darwinRule = cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME }))!, ws, "darwin");
});
afterAll(() => {
  if (root !== undefined) rmSync(root, { recursive: true, force: true });
});

// ---- The oracle (independent of the guard) ------------------------------------------------

/** 2.1.321's `P(e, r)` on Linux, transcribed from the bundle. */
function oracleP(e: string, r: string): string | null {
  if (e.includes("\0")) return null;
  const n = e.trim();
  if (!n) return posix.normalize(r);
  if (n === "~") return HOME;
  if (n.startsWith("~/")) return posix.join(HOME, n.slice(2));
  return posix.isAbsolute(n) ? posix.normalize(n) : posix.resolve(r, n);
}

const id = (p: string) => {
  const s = lstatSync(p);
  return `${s.dev}:${s.ino}`;
};

/** The inodes under `dirs` (and they), links not followed; and `HOME`'s `.claude.json*` files. */
function inodes(dirs: readonly string[], prefixFiles = false): Set<string> {
  const out = new Set<string>();
  const visit = (p: string) => {
    let st;
    try {
      st = lstatSync(p);
    } catch {
      return;
    }
    out.add(`${st.dev}:${st.ino}`);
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
  homeIds ??= inodes([CLAUDE, join(HOME, ".codex"), join(HOME, ".cache", "claude-cli-nodejs"), join(HOME, ".local", "state", "claude")], true);
  readOkIds ??= inodes([join(CLAUDE, "skills"), join(CLAUDE, "plugins"), join(CLAUDE, "projects", enc)]);
  writeOkIds ??= inodes([join(CLAUDE, "projects", enc, "memory")]);
}

/** Where opening `abs` lands, walking its components as the kernel does: the inode of what is there, or the existing folder and the missing name below it. */
function land(abs: string, hops = 0): { readonly at: string; readonly id: string; readonly missing?: string } | null {
  if (hops > 40) return null;
  const comps = abs.split("/").filter((c) => c !== "");
  let cur = "/";
  for (let i = 0; i < comps.length; i++) {
    const c = comps[i]!;
    if (c === ".") continue;
    if (c === "..") {
      cur = posix.dirname(cur);
      continue;
    }
    const next = posix.join(cur, c);
    let st;
    try {
      st = lstatSync(next);
    } catch {
      return { at: cur, id: id(cur), missing: comps.slice(i).join("/") };
    }
    if (st.isSymbolicLink()) {
      const t = readlinkSync(next);
      return land(posix.join(posix.isAbsolute(t) ? t : posix.join(cur, t), ...comps.slice(i + 1)), hops + 1);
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
  if (!top.isDirectory()) return [{ rel: posix.basename(start), id: l.id, explicit: true }];
  // Above the tree only the tree can hold the home: walk from the tree's root, named relative to `start`.
  const from = root.startsWith(l.at.endsWith("/") ? l.at : `${l.at}/`) ? root : l.at;
  const base = from === root ? posix.relative(l.at, root) : "";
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

/** Whether the CLI, running `tool` with `input`, would read or write the home outside its exceptions. */
function oracleReaches(tool: string, input: Record<string, unknown>): boolean {
  ids();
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
      const glob = typeof input.glob === "string" ? input.glob : undefined;
      const type = typeof input.type === "string" ? TYPES[input.type] : undefined;
      const files = visits(start).filter((v) => v.explicit === true || ((glob === undefined || globRe(glob.includes("/") ? glob : `**/${glob}`).test(v.rel)) && (type === undefined || type.test(v.rel))));
      return files.some(bad);
    }
    case "Glob": {
      const start = input.path === undefined ? ws : p(input.path);
      if (start === null || typeof input.pattern !== "string") return false;
      // An absolute pattern, or one climbing out of its base, is matched from `/` (normalised textually).
      const pat = input.pattern.trim();
      const abs = posix.isAbsolute(pat) || pat.startsWith("~") ? oracleP(pat, ws) : posix.normalize(posix.join(start, pat));
      if (abs === null) return false;
      const lit = abs.split("/").findIndex((s) => /[*?[\]{}]/.test(s));
      const from = lit < 0 ? abs : abs.split("/").slice(0, lit).join("/") || "/";
      const re = globRe(lit < 0 ? "" : abs.split("/").slice(lit).join("/"));
      if (lit < 0) return reachesTarget(abs, "read");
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

const under = (p: string, dir: string) => p === dir || p.startsWith(dir.endsWith("/") ? dir : `${dir}/`);

/** The ways to spell `t` (absolute) from the workspace: as is, relative, `~`, through each link. */
function spellings(t: string): string[] {
  const out = [t, posix.relative(ws, t) || "."];
  if (under(t, HOME)) {
    const rel = posix.relative(HOME, t);
    out.push(rel === "" ? "~" : `~/${rel}`, rel === "" ? "toHome" : `toHome/${rel}`, `$HOME/${rel}`, `\${HOME}/${rel}`, `~root/../${posix.basename(HOME)}/${rel}`);
  }
  if (under(t, CLAUDE)) out.push(`toClaude/${posix.relative(CLAUDE, t)}`.replace(/\/$/, ""));
  if (under(t, join(HOME, ".codex"))) out.push(`toCodex/${posix.relative(join(HOME, ".codex"), t)}`.replace(/\/$/, ""));
  if (t === join(CLAUDE, ".credentials.json")) out.push("toCred", "d/../toCred", "sub/../toCred");
  out.push(`up/${posix.relative(root, t)}`, `d/../${posix.relative(ws, t)}`, `sub/deep/../../${posix.relative(ws, t)}`, `toClaude/../${posix.relative(HOME, t)}`);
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

const pathArb = fc.tuple(fc.nat(), fc.nat(), fc.array(mutation, { maxLength: 3 })).map(([p, a, m]) => {
  const ts = targets();
  const forms = spellings(ts[p % ts.length]!);
  return m.reduce((s, f) => f(s), forms[a % forms.length]!);
});
const text = fc.oneof(fc.string({ maxLength: 12 }), pathArb);
const TAILS = ["**", "*", ".c*/.cred*", "**/.credentials.json", "{..,x}/**", "*/../..", "*/../../.c*", ".claude/*", "x", ".claude.json*", "**/*.ts", "**/auth.json"];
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
  const cred = join(CLAUDE, ".credentials.json");
  return [
    { tool: "Read", input: { file_path: "~/.claude/.credentials.json" } },
    { tool: "Read", input: { file_path: "~/.claude.json" } },
    { tool: "Glob", input: { pattern: "*", path: "~/.claude" } },
    { tool: "Grep", input: { pattern: "token", path: "~/.claude" } },
    { tool: "Glob", input: { pattern: "~/.claude/**" } },
    { tool: "Glob", input: { pattern: `../../../${posix.basename(HOME)}/.claude/**` } },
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
  ];
}

describe.skipIf(WIN)("the CLI-home guard as a property (spec §7.4)", () => {
  test("every reviewed bypass reaches the home by the oracle, and the guard denies it", () => {
    for (const r of reviewed()) {
      expect(oracleReaches(r.tool, r.input), `oracle: ${JSON.stringify(r).slice(0, 160)}`).toBe(true);
      expect(cliHomeDenied(rule, ws, r.tool, r.input, "linux"), JSON.stringify(r).slice(0, 200)).toBe(true);
    }
  });

  test("whenever the CLI would reach the home, the guard denies (2,000 fuzzed requests, every field of every tool)", () => {
    let reached = 0;
    fc.assert(
      fc.property(request, (r) => {
        if (!oracleReaches(r.tool, r.input)) return true;
        reached++;
        return cliHomeDenied(rule, ws, r.tool, r.input, "linux");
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
        return ["Read", "Write", "NotebookEdit", "Grep", "Glob"].every((tool) => cliHomeDenied(rule, ws, tool, tool === "NotebookEdit" ? { notebook_path: v } : tool === "Read" || tool === "Write" ? { file_path: v } : { path: v, pattern: "*" }, "linux"));
      }),
      { seed: 20261115, numRuns: 200 },
    );
  });

  test("macOS: case and Unicode-form variants of the home are denied (2,000 runs)", () => {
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
    expect(cliHomeVerdict(rule, ws, "Read", input, "linux")).toBe("linkOut");
    expect(cliHomeVerdict(rule, ws, "Read", { file_path: join(CLAUDE, "skills", "x", "leak") }, "linux")).toBe("linkOut");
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
      ["Read", { file_path: join(root, "elsewhere", "x") }],
      ["Read", { file_path: join(HOME, "notes.txt") }],
      ["WebFetch", { url: "https://example.com/x", prompt: "p" }],
      ["WebSearch", { query: "~/.claude/.credentials.json" }],
      ["Skill", { skill: "x" }],
    ] as const) {
      expect(cliHomeDenied(rule, ws, tool, input, "linux"), `${tool} ${JSON.stringify(input)}`).toBe(false);
    }
    // A path longer than PATH_MAX is denied outright, even one the CLI would trim into the
    // workspace (owner decision 2026-11-15: fail closed); so is one that cannot be resolved, and
    // `..` after a link whose kernel walk reaches the home though the CLI's spelling does not.
    for (const input of [{ file_path: `${"./".repeat(2100)}a.txt` }, { file_path: `${" ".repeat(4100)}a.txt` }, { file_path: "loop/x" }, { file_path: "dangling" }, { file_path: "a\0b" }, { file_path: "toClaude/../.claude.json" }, { file_path: "nothere/../a.txt" }]) {
      expect(cliHomeDenied(rule, ws, "Read", input, "linux"), JSON.stringify(input).slice(0, 80)).toBe(true);
    }
    // WebFetch: only http and https.
    expect(cliHomeVerdict(rule, ws, "WebFetch", { url: `file://${join(CLAUDE, ".credentials.json")}` }, "linux")).toBe("scheme");
  });

  test("the plan/Q3a write check takes the path as the CLI opens it", () => {
    expect(insideAsOpened(ws, " sub/new.txt ", HOME, true, "linux")).toBe(true);
    expect(insideAsOpened(ws, " /etc/x", HOME, false, "linux")).toBe(false);
    expect(insideAsOpened(ws, "~/notes.md", HOME, false, "linux")).toBe(false);
    expect(insideAsOpened(ws, "~/notes.md", undefined, false, "linux")).toBe(false);
    expect(insideAsOpened(ws, "toHome/x", HOME, false, "linux")).toBe(true);
    expect(insideAsOpened(ws, "toHome/x", HOME, true, "linux")).toBe(false);
    expect(insideAsOpened(ws, "loop/x", HOME, true, "linux")).toBe(false);
    expect(insideAsOpened(ws, "a".repeat(5000), HOME, false, "linux")).toBe(false);
  });
});
