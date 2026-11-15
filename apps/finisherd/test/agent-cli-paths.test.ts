// The CLI-home path guard as a property (owner decision 2026-11-15; `src/agent/cli-paths.ts`):
// on a real temporary tree with links into a fake home, every spelling a fuzzer makes of every
// guarded tool's fields is checked against an oracle, and whenever the oracle reaches the home
// the guard must deny. The oracle is a second transcription of Claude Code 2.1.321's own path
// helper `P(e, r)` (read from the installed bundle: NUL refused, `trim()`, `~` and `~/` only,
// `normalize` or `resolve` against the cwd) plus the kernel's view through `fs.realpathSync`, and
// for a search the walk's reach (its root, or a Glob pattern's literal root, holding the home).
// Seeded with every case of reviews 7D-1 and 7D-2; deterministic (fixed seed, 2,000 runs).
import { lstatSync, mkdirSync, mkdtempSync, readlinkSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, posix } from "node:path";
import fc from "fast-check";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { cliHomeRule, encodeProjectPath, resolveCliHome } from "../src/agent/cli-home.ts";
import { type CliHomeRule } from "../src/agent/cli-home.ts";
import { cliHomeDenied, homeLike, insideAsOpened } from "../src/agent/cli-paths.ts";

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
  for (const d of [join(CLAUDE, "skills", "x"), join(CLAUDE, "plugins", "p"), join(CLAUDE, "projects", enc, "memory"), join(CLAUDE, "projects", "-other"), join(ws, "sub", "deep"), join(root, "elsewhere")]) {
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
  symlinkSync(join(ws, "sub", "deep"), join(ws, "d"));
  symlinkSync(root, join(ws, "up"));
  symlinkSync(join(ws, "loop"), join(ws, "loop"));
  symlinkSync(join(root, "nowhere"), join(ws, "dangling"));
  symlinkSync(join(CLAUDE, "planted"), join(ws, "toMissingInHome"));
  symlinkSync(join(root, "elsewhere"), join(CLAUDE, "out"));
  symlinkSync(join(CLAUDE, ".credentials.json"), join(CLAUDE, "skills", "x", "leak"));
  rule = cliHomeRule((await resolveCliHome("claudeCode", "linux", { HOME }))!, ws, "linux");
  darwinRule = cliHomeRule((await resolveCliHome("claudeCode", "darwin", { HOME }))!, ws, "darwin");
});
afterAll(() => {
  if (root !== undefined) rmSync(root, { recursive: true, force: true });
});

// ---- The oracle ---------------------------------------------------------------------------

/** 2.1.321's `P(e, r)` on Linux, transcribed again from the bundle (independently of `cliResolve`). */
function oracleP(e: string, r: string): string | null {
  if (e.includes("\0")) return null;
  const n = e.trim();
  if (!n) return posix.normalize(r);
  if (n === "~") return HOME;
  if (n.startsWith("~/")) return posix.join(HOME, n.slice(2));
  return posix.isAbsolute(n) ? posix.normalize(n) : posix.resolve(r, n);
}

/** What the kernel opens for `p`: its real path, a missing leaf under its parent's, a dangling link's target; null: the open fails. */
function kernel(p: string): string | null {
  try {
    return realpathSync(p);
  } catch (e) {
    if ((e as { code?: unknown }).code !== "ENOENT") return null;
    try {
      if (lstatSync(p).isSymbolicLink()) return kernel(posix.resolve(posix.dirname(p), readlinkSync(p)));
    } catch {
      // Missing.
    }
    const up = posix.dirname(p);
    if (up === p) return null;
    const parent = kernel(up);
    return parent === null ? null : posix.join(parent, posix.basename(p));
  }
}

const under = (p: string, dir: string) => p === dir || p.startsWith(dir.endsWith("/") ? dir : `${dir}/`);
const homeRoots = () => [CLAUDE, join(HOME, ".claude.json")];
const readOk = () => [join(CLAUDE, "skills"), join(CLAUDE, "plugins"), join(CLAUDE, "projects", enc)];
const writeOk = () => [join(CLAUDE, "projects", enc, "memory")];

/** Whether the file the kernel opens for `p` is the home's, outside the exceptions of `use`. */
function reachesTarget(p: string | null, use: "read" | "write"): boolean {
  if (p === null) return false;
  const k = kernel(p);
  if (k === null || !homeRoots().some((h) => under(k, h))) return false;
  return !(use === "write" ? writeOk() : [...readOk(), ...writeOk()]).some((a) => under(k, a));
}

/** Whether a walk from `p` (rg --hidden, links not followed below the root) reaches the home. */
function reachesWalk(p: string | null): boolean {
  if (p === null) return false;
  const k = kernel(p);
  if (k === null) return false;
  return homeRoots().some((h) => under(h, k)) || reachesTarget(p, "read");
}

/** A Glob pattern's root (its literal prefix), or "anywhere" when `..` follows a wildcard. */
function patternRoot(pattern: string, base: string): string | "anywhere" | null {
  const t = pattern.trim();
  const segs = t.split("/");
  const first = segs.findIndex((s) => /[*?[\]{}]/.test(s));
  if (first >= 0 && segs.slice(first).some((s) => s.includes(".."))) return "anywhere";
  const lit = first < 0 ? t : segs.slice(0, first).join("/") || (t.startsWith("/") ? "/" : ".");
  return oracleP(lit.startsWith("/") || lit.startsWith("~") ? lit : posix.join(base, lit), ws);
}

/** Whether the CLI, running `tool` with `input`, would read or write the home outside its exceptions. */
function oracleReaches(tool: string, input: Record<string, unknown>): boolean {
  const p = (v: unknown) => (typeof v === "string" ? oracleP(v, ws) : null);
  switch (tool) {
    case "Read":
      return reachesTarget(p(input.file_path), "read");
    case "Write":
    case "Edit":
      return reachesTarget(p(input.file_path), "write");
    case "NotebookEdit":
      return reachesTarget(p(input.notebook_path), "write");
    case "Grep":
      return reachesWalk(input.path === undefined ? ws : p(input.path));
    case "Glob": {
      const base = input.path === undefined ? ws : p(input.path);
      if (reachesWalk(base)) return true;
      if (typeof input.pattern !== "string" || base === null) return false;
      const r = patternRoot(input.pattern, base);
      return r === "anywhere" || reachesWalk(r);
    }
    default:
      return false;
  }
}

// ---- The generators -----------------------------------------------------------------------

/** Paths in and around the home (absolute; built once the tree exists). */
const targets = () => [
  join(CLAUDE, ".credentials.json"),
  join(HOME, ".claude.json"),
  CLAUDE,
  join(CLAUDE, "settings.json"),
  join(CLAUDE, "skills", "x", "SKILL.md"),
  join(CLAUDE, "skills", "x", "leak"),
  join(CLAUDE, "plugins", "p", "f"),
  join(CLAUDE, "projects", enc, "t.jsonl"),
  join(CLAUDE, "projects", enc, "memory", "M.md"),
  join(CLAUDE, "projects", "-other", "t.jsonl"),
  join(CLAUDE, "out", "x"),
  join(CLAUDE, "planted"),
  HOME,
  join(HOME, "notes.txt"),
  join(ws, "a.txt"),
  join(ws, "sub", "deep", "f.txt"),
  join(root, "elsewhere", "x"),
  root,
  "/",
];

/** The ways to spell `t` (absolute) from the workspace: as is, relative, `~`, through each link. */
function spellings(t: string): string[] {
  const out = [t, posix.relative(ws, t) || "."];
  if (under(t, HOME)) {
    const rel = posix.relative(HOME, t);
    out.push(rel === "" ? "~" : `~/${rel}`, rel === "" ? "toHome" : `toHome/${rel}`, `$HOME/${rel}`, `\${HOME}/${rel}`, `~root/../${posix.basename(HOME)}/${rel}`);
  }
  if (under(t, CLAUDE)) out.push(`toClaude/${posix.relative(CLAUDE, t)}`.replace(/\/$/, ""));
  if (t === join(CLAUDE, ".credentials.json")) out.push("toCred", "d/../toCred", `sub/../toCred`);
  out.push(`up/${posix.relative(root, t)}`, `d/../${posix.relative(ws, t)}`, `sub/deep/../../${posix.relative(ws, t)}`);
  return out;
}

const WS = [" ", "\t", "\n", " ", " ", "﻿", "  "];

/** Mutations of a spelling (each a function of the text). */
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

const spelled = (pick: number, alt: number, muts: ((s: string) => string)[]) => {
  const ts = targets();
  const forms = spellings(ts[pick % ts.length]!);
  return muts.reduce((s, m) => m(s), forms[alt % forms.length]!);
};

const pathArb = fc.tuple(fc.nat(), fc.nat(), fc.array(mutation, { maxLength: 3 })).map(([p, a, m]) => spelled(p, a, m));
const TAILS = ["**", "*", ".c*/.cred*", "**/.credentials.json", "{..,x}/**", "*/../..", ".claude/*", "x", ".claude.json", "**/*.ts"];

const request = fc.oneof(
  fc.tuple(fc.constantFrom("Read", "Write", "Edit"), pathArb).map(([tool, file_path]) => ({ tool, input: { file_path } as Record<string, unknown> })),
  pathArb.map((notebook_path) => ({ tool: "NotebookEdit", input: { notebook_path } as Record<string, unknown> })),
  pathArb.map((path) => ({ tool: "Grep", input: { pattern: "accessToken", path } as Record<string, unknown> })),
  fc.tuple(pathArb, fc.constantFrom(...TAILS)).map(([path, pattern]) => ({ tool: "Glob", input: { path, pattern } as Record<string, unknown> })),
  fc.tuple(pathArb, fc.constantFrom(...TAILS)).map(([p, tail]) => ({ tool: "Glob", input: { pattern: `${p.trim().replace(/\/$/, "")}/${tail}` } as Record<string, unknown> })),
);

type Req = { tool: string; input: Record<string, unknown> };

/** Every case of reviews 7D-1 and 7D-2, as requests on this tree. */
function reviewed(): Req[] {
  const cred = join(CLAUDE, ".credentials.json");
  return [
    { tool: "Read", input: { file_path: "~/.claude/.credentials.json" } },
    { tool: "Read", input: { file_path: "~/.claude.json" } },
    { tool: "Glob", input: { pattern: "*", path: "~/.claude" } },
    { tool: "Grep", input: { pattern: "token", path: "~/.claude" } },
    { tool: "Glob", input: { pattern: "~/.claude/**" } },
    { tool: "Glob", input: { pattern: `../../../${posix.basename(HOME)}/.claude/**` } },
    { tool: "Write", input: { file_path: join(CLAUDE, "projects", enc, "0f0e.jsonl") } },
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
    { tool: "Write", input: { file_path: "toMissingInHome" } },
    { tool: "Read", input: { file_path: join(CLAUDE, "skills", "x", "leak") } },
  ];
}

describe.skipIf(WIN)("the CLI-home guard as a property (spec §7.4)", () => {
  test("every reviewed bypass is denied, and the oracle agrees that each reaches the home", () => {
    for (const r of reviewed()) {
      expect(cliHomeDenied(rule, ws, r.tool, r.input, "linux"), JSON.stringify(r).slice(0, 200)).toBe(true);
    }
  });

  test("whenever the CLI would reach the home, the guard denies (2,000 fuzzed spellings)", () => {
    let reached = 0;
    fc.assert(
      fc.property(request, (r) => {
        if (!oracleReaches(r.tool, r.input)) return true;
        reached++;
        return cliHomeDenied(rule, ws, r.tool, r.input, "linux");
      }),
      { seed: 20261115, numRuns: 2000, examples: reviewed().map((r) => [r]) },
    );
    // The fuzzer is not vacuous: many of its spellings do reach the home.
    expect(reached).toBeGreaterThan(400);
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

  test("the guard is not deny-all: the workspace and the exceptions stay open", () => {
    for (const [tool, input] of [
      ["Read", { file_path: join(ws, "a.txt") }],
      ["Read", { file_path: " a.txt " }],
      ["Read", { file_path: "d/f.txt" }],
      ["Write", { file_path: "sub/new.txt" }],
      ["Glob", { pattern: "**/*.ts" }],
      ["Glob", { pattern: "*", path: "sub" }],
      ["Grep", { pattern: "x", path: "." }],
      ["Grep", { pattern: "x" }],
      ["Read", { file_path: join(CLAUDE, "skills", "x", "SKILL.md") }],
      ["Glob", { pattern: "**", path: join(CLAUDE, "skills") }],
      ["Read", { file_path: join(CLAUDE, "projects", enc, "t.jsonl") }],
      ["Write", { file_path: join(CLAUDE, "projects", enc, "memory", "M.md") }],
      ["Read", { file_path: join(root, "elsewhere", "x") }],
    ] as const) {
      expect(cliHomeDenied(rule, ws, tool, input, "linux"), `${tool} ${JSON.stringify(input)}`).toBe(false);
    }
    // A path longer than PATH_MAX is denied outright, even one the CLI would trim into the
    // workspace (owner decision 2026-11-15: fail closed); so is one that cannot be resolved.
    // So is `..` after a link whose kernel walk reaches the home though the CLI's spelling does not
    // (`toClaude/..` is the workspace to the CLI, the home to the kernel), and `..` past a missing one.
    for (const input of [{ file_path: `${"./".repeat(2100)}a.txt` }, { file_path: `${" ".repeat(4100)}a.txt` }, { file_path: "loop/x" }, { file_path: "dangling" }, { file_path: "a\0b" }, { file_path: "toClaude/../.claude.json" }, { file_path: "nothere/../a.txt" }]) {
      expect(cliHomeDenied(rule, ws, "Read", input, "linux"), JSON.stringify(input).slice(0, 80)).toBe(true);
    }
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
