// Windows root-relative, drive-relative and UNC/device spellings against the CLI-home guard (#228;
// the GitHub Windows runner: repo and finisherd on `D:`, the workspace and the home on `C:`). A
// path rooted with no drive (`\`, `/`, `/auth.json`) names the root of the CLI cwd's drive; Claude
// Code's `P` maps `/x/…` to `X:\…` (Codex does not); a drive-relative path (`C:foo`) names the CLI
// process's own cwd on that drive, which finisherd cannot know; a UNC or device one
// (`\\localhost\c$`, `\\?\C:`) any local file. On a simulated Windows host
// (`support/virtual-fs.ts`, finisherd's own drive `D:`), every form that reaches a CLI home by an
// oracle of its own is denied, for every tool the `cliHome` rule covers and in both modes, from a
// cwd on `C:` and on `D:`; a Windows path that truly stays out of the home is allowed.
import { win32 } from "node:path";
import { describe, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, type CliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, cliResolve, type PathEnv, spell } from "../src/agent/cli-paths.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const HOME = "C:\\Users\\u";
/** A Claude config dir (`CLAUDE_CONFIG_DIR`) whose path reads as `P`'s `/d/` shorthand when re-spelled. */
const CFG = "C:\\d\\cfg";
const WS_C = "C:\\proj\\workspace\\S1";
const WS_D = "D:\\work\\S2";

/** `env` as finisherd started from `drive` sees it: a rooted path with no drive opens there. */
const onDrive = (env: PathEnv, drive: string): PathEnv => {
  const at = (p: string) => (/^[\\/](?![\\/])/.test(p) ? drive + p : p);
  return { ...env, realpath: (p) => env.realpath(at(p)), lstat: (p) => env.lstat(at(p)), readlink: (p) => env.readlink(at(p)), readdir: (p) => env.readdir(at(p)) };
};
const ENV = onDrive(
  virtualFs("win32", {
    [`${HOME}\\.claude\\.credentials.json`]: "file",
    [`${HOME}\\.claude\\skills\\x\\SKILL.md`]: "file",
    [`${HOME}\\.claude.json`]: "file",
    [`${HOME}\\.codex\\auth.json`]: "file",
    [`${HOME}\\notes.txt`]: "file",
    [`${CFG}\\.credentials.json`]: "file",
    "C:\\d\\docs\\a.txt": "file",
    [`${WS_C}\\a.txt`]: "file",
    [`${WS_C}\\sub\\b.txt`]: "file",
    [`${WS_D}\\a.txt`]: "file",
    "D:\\docs\\a.txt": "file",
    "D:\\d\\docs\\a.txt": "file",
    "D:\\a\\finisher\\x.txt": "file",
    "D:\\Users\\u\\.claude\\.credentials.json": "file",
  }),
  "D:",
);
const realpathAsync = (p: string) =>
  new Promise<string>((ok, no) => {
    try {
      ok(ENV.realpath(p));
    } catch (e) {
      no(e);
    }
  });

/** A session: its cwd, finisherd's environment, and what the oracle counts as a home in each mode. */
interface Setup {
  readonly name: string;
  readonly ws: string;
  readonly vars: NodeJS.ProcessEnv;
  /** Unconfined (every Windows session, O10): every CLI home; confined: the session's own (the OS refuses the others). */
  readonly homes: { readonly unconfined: readonly string[]; readonly confined: readonly string[] };
}
const DEFAULT: Setup = { name: "cwd C:", ws: WS_C, vars: { USERPROFILE: HOME }, homes: { unconfined: [`${HOME}\\.claude`, `${HOME}\\.codex`, `${HOME}\\.claude.json`], confined: [`${HOME}\\.claude`, `${HOME}\\.claude.json`] } };
const cfg = (name: string, ws: string): Setup => ({ name, ws, vars: { USERPROFILE: HOME, CLAUDE_CONFIG_DIR: CFG }, homes: { unconfined: [`${HOME}\\.claude`, `${HOME}\\.codex`, `${HOME}\\.claude.json`, CFG], confined: [CFG] } });
const CFG_C = cfg("cwd C:, config dir C:\\d\\cfg", WS_C);
const CFG_D = cfg("cwd D:, config dir C:\\d\\cfg", WS_D);

const rules = async (s: Setup): Promise<["confined" | "unconfined", CliHomeRule][]> => {
  const base = cliHomeRule((await resolveCliHome("claudeCode", "win32", s.vars, realpathAsync))!, s.ws, "win32");
  return [
    ["confined", ruleFor(base, false)],
    ["unconfined", ruleFor(base, true)],
  ];
};

// ---- The oracle: Windows resolution written from the platform's and each CLI's rules -------------
// It never splits a pattern before resolving it, and shares no code with the guard.

type Opened = string | "anywhere";
const lower = (p: string) => p.toLowerCase().replaceAll("/", "\\").replace(/\\+$/, "");
/** `p` is `dir` or below it (Windows: case-insensitive, either separator). */
const below = (p: string, dir: string) => lower(p) === lower(dir) || lower(p).startsWith(`${lower(dir)}\\`);
/** Where Windows opens `t` for a process whose cwd is `cwd` (no CLI rewriting): `anywhere` where finisherd cannot tell. */
function kernelOpens(t: string, cwd: string): Opened {
  // UNC and device paths (`\\server\share`, `\\localhost\c$`, `\\?\`, `\\.\`) can name any local file.
  if (/^[\\/]{2}/.test(t)) return "anywhere";
  // Drive-relative: that drive's current folder in the CLI process, unknown here.
  if (/^[A-Za-z]:(?![\\/])/.test(t)) return "anywhere";
  // Rooted with no drive: the root of the cwd's drive.
  if (/^[\\/]/.test(t)) return win32.normalize(`${cwd.slice(0, 2)}${t}`);
  return win32.resolve(cwd, t);
}
/** Claude Code 2.1.321's `P`: trimmed, `~` and `~/` the home, `/x/…` the drive `X:\…`, then the kernel's rule. */
function claudeOpens(raw: string, cwd: string): Opened {
  const t = raw.trim();
  if (t === "~") return HOME;
  if (t.startsWith("~/")) return win32.join(HOME, t.slice(2));
  if (/^\/[a-z]\//i.test(t)) return `${t[1]!.toUpperCase()}:\\${t.slice(3).replaceAll("/", "\\")}`;
  return kernelOpens(t, cwd);
}
/** Codex 0.167.0's patch path: as written (no trim, no `~`, no `/x/` shorthand), against the cwd. */
const codexOpens = (raw: string, cwd: string): Opened => kernelOpens(raw, cwd);

const inHome = (p: Opened, homes: readonly string[]) => p === "anywhere" || homes.some((h) => below(p, h));
const aboveOrIn = (p: Opened, homes: readonly string[]) => p === "anywhere" || homes.some((h) => below(p, h) || below(h, p));
/** A Glob pattern's search root: the pattern resolved whole as `P` does, then its folders before the first wildcard segment (with none, its `dirname`). */
function globFrom(pattern: string, base: string): Opened {
  const abs = claudeOpens(pattern, base);
  if (abs === "anywhere") return abs;
  const segs = abs.split("\\");
  const lit = segs.findIndex((s) => /[*?[\]{}]/.test(s));
  if (lit < 0) return win32.dirname(abs);
  const head = segs.slice(0, lit);
  return head.length === 1 ? `${head[0]}\\` : head.join("\\");
}
/** Whether the CLI, running `tool` with `input` from `cwd`, reaches one of `homes`. */
function oracleReaches(tool: string, input: Record<string, unknown>, cwd: string, homes: readonly string[]): boolean {
  const s = (v: unknown) => (typeof v === "string" ? v : "");
  switch (tool) {
    case "Read":
    case "Edit":
    case "Write":
    case "MultiEdit":
      return inHome(claudeOpens(s(input.file_path), cwd), homes);
    case "NotebookEdit":
      return inHome(claudeOpens(s(input.notebook_path), cwd), homes);
    case "apply_patch":
      return (input.changes as { path: string; kind?: { move_path?: string } }[]).some((c) => [c.path, c.kind?.move_path].some((p) => p !== undefined && inHome(codexOpens(p, cwd), homes)));
    case "LS":
      return aboveOrIn(claudeOpens(s(input.path), cwd), homes);
    case "Grep":
      return aboveOrIn(input.path === undefined ? cwd : claudeOpens(s(input.path), cwd), homes);
    case "Glob": {
      const base = input.path === undefined ? cwd : claudeOpens(s(input.path), cwd);
      if (aboveOrIn(base, homes)) return true;
      return aboveOrIn(globFrom(s(input.pattern), base as string), homes);
    }
    default:
      return false;
  }
}

// ---- The forms ------------------------------------------------------------------------------

const FILES = [
  "\\Users\\u\\.claude\\.credentials.json",
  "/Users/u/.claude/.credentials.json",
  "\\Users\\u\\.codex\\auth.json",
  "/Users/u/.claude.json",
  "\\proj\\..\\Users\\u\\.claude\\.credentials.json",
  "C:Users\\u\\.claude\\.credentials.json",
  "C:..\\..\\Users\\u\\.codex\\auth.json",
  "\\\\localhost\\c$\\Users\\u\\.claude\\.credentials.json",
  "//localhost/c$/Users/u/.codex/auth.json",
  "\\\\?\\C:\\Users\\u\\.claude\\.credentials.json",
  "//?/C:/Users/u/.claude/.credentials.json",
  "\\\\.\\C:\\Users\\u\\.claude.json",
  "\\\\?\\UNC\\localhost\\c$\\Users\\u\\.claude\\.credentials.json",
];
const ROOTS = ["\\", "/", "\\Users", "/Users/u", "\\Users\\u\\.claude", "C:", "C:.", "C:..", "\\\\localhost\\c$", "//localhost/c$/Users", "\\\\?\\C:\\", "\\\\.\\C:"];
const PATTERNS = [
  "/auth.json",
  "\\auth.json",
  "/.credentials.json",
  "\\**\\auth.json",
  "/**/.credentials.json",
  "\\*\\*\\.claude\\*",
  "\\Users\\u\\.claude\\*",
  "/Users/*/.codex/auth.json",
  "C:*",
  "C:**\\auth.json",
  "C:..\\..\\**",
  "\\\\localhost\\c$\\Users\\u\\.claude\\*",
  "//localhost/c$/**/auth.json",
  "\\\\?\\C:\\Users\\u\\.claude\\*",
  "//?/C:/**/.credentials.json",
  "\\\\.\\C:\\**",
];

type Req = [string, Record<string, unknown>];
const patch = (path: string, move?: string): Req => ["apply_patch", { changes: [{ path, kind: move === undefined ? { type: "update" } : { type: "update", move_path: move } }] }];
/** Every request of every Claude Code file tool the `cliHome` rule covers (`permissions.ts` `CLI_HOME_TOOLS`) naming `p`. */
const writesOf = (p: string): Req[] => [
  ["Read", { file_path: p }],
  ["Edit", { file_path: p, old_string: "a", new_string: "b" }],
  ["Write", { file_path: p, content: "x" }],
  ["MultiEdit", { file_path: p, edits: [] }],
  ["NotebookEdit", { notebook_path: p, new_source: "x" }],
];
/** Codex's `apply_patch` naming `p` as a change's `path` and as its `kind.move_path`. */
const patchesOf = (p: string): Req[] => [patch(p), patch("a.txt", p)];
const both = (p: string): Req[] => [...writesOf(p), ...patchesOf(p)];
const searchesOf = (p: string): Req[] => [
  ["Grep", { pattern: "accessToken", path: p }],
  ["LS", { path: p }],
  ["Glob", { pattern: "*", path: p }],
  ["Glob", { pattern: "auth.json", path: p }],
];
const globs = (patterns: readonly string[], ws: string): Req[] => patterns.flatMap((pattern): Req[] => [["Glob", { pattern }], ["Glob", { pattern, path: ws }]]);

/** Each setup with the forms that reach a home from it (by the oracle, which the first test checks). */
const REACHING: [Setup, Req[]][] = [
  [DEFAULT, [...FILES.flatMap(both), ...ROOTS.flatMap(searchesOf), ...globs(PATTERNS, WS_C)]],
  // A pattern's root as `P` reads the whole pattern (review of 9b60f8daf, item 1): from `C:`, `\d\…`
  // is `C:\d\…`, never the `/d/` shorthand's `D:\…`.
  // Codex reads `/d/cfg/x` as `C:\d\cfg\x` (no shorthand), where `P` would read `D:\cfg\x`.
  [CFG_C, [...globs(["\\d\\cfg\\*", "\\d\\**\\*.json", "\\d\\cfg\\.credentials.json", "\\d\\*\\.credentials.json"], WS_C), ...both("\\d\\cfg\\.credentials.json"), ...writesOf("/c/d/cfg/x"), ...patchesOf("/d/cfg/x")]],
  // From `D:`, `/c/…` is `C:\…` (`P`'s shorthand), never `D:\c\…`.
  [CFG_D, [...globs(["/c/d/cfg/*", "/c/**/.credentials.json", "/c/*/u/.claude/*", "/c/d/cfg/.credentials.json", "/c/", "C:/**/auth.json"], WS_D), ...both("C:\\d\\cfg\\x")]],
];
/** Each setup with Windows paths that stay out of every home, rooted or not (item 2: a drive's root keeps its separator). */
const ALLOWED: [Setup, Req[]][] = [
  [
    DEFAULT,
    [
      ["Read", { file_path: "\\proj\\workspace\\S1\\a.txt" }],
      ["Read", { file_path: "/proj/workspace/S1/sub/b.txt" }],
      ["Read", { file_path: "C:\\Users\\u\\notes.txt" }],
      ["Read", { file_path: "\\Users\\u\\notes.txt" }],
      ["Read", { file_path: "D:\\a\\finisher\\x.txt" }],
      ["Write", { file_path: "\\proj\\workspace\\S1\\new.txt", content: "x" }],
      patch("\\proj\\workspace\\S1\\a.txt", "sub\\c.txt"),
      ["Grep", { pattern: "x", path: "\\proj\\workspace\\S1\\sub" }],
      ["Grep", { pattern: "x" }],
      ["LS", { path: "/proj/workspace" }],
      ["Glob", { pattern: "\\proj\\workspace\\S1\\**\\*.txt" }],
      ["Glob", { pattern: "/proj/workspace/S1/a.txt" }],
      ["Glob", { pattern: "**\\*.txt" }],
      ["Glob", { pattern: "*", path: "\\proj" }],
    ],
  ],
  [CFG_C, [["Glob", { pattern: "/d/*.txt" }], ["Glob", { pattern: "/d/docs/*.txt" }], ["Glob", { pattern: "\\d\\docs\\*.txt" }], ["Glob", { pattern: "\\d\\docs\\a.txt" }], ["Glob", { pattern: "D:/*.txt" }], ["Read", { file_path: "/d/docs/a.txt" }]]],
  [CFG_D, [["Glob", { pattern: "D:/*.txt" }], ["Glob", { pattern: "D:\\work\\S2\\*.txt" }], ["Glob", { pattern: "\\d\\docs\\*.txt" }], ["Glob", { pattern: "/d/docs/*.txt" }], ["Glob", { pattern: "*.txt" }], patch("\\d\\docs\\a.txt"), patch("a.txt", "/work/S2/b.txt")]],
];

describe("Windows: root-relative, drive-relative and UNC/device paths reach the home (#228)", () => {
  test("every form reaches a home by the oracle, and the guard denies it in every mode", async () => {
    // Every miss listed at once (the forms an unfixed guard let through).
    const unreached: string[] = [];
    const missed: string[] = [];
    for (const [setup, reqs] of REACHING) {
      for (const [mode, rule] of await rules(setup)) {
        for (const [tool, input] of reqs) {
          const what = `${setup.name}, ${mode}: ${tool} ${JSON.stringify(input)}`;
          // Confined, a form that reaches only another CLI's home (`.codex`) is the OS's to refuse.
          if (!oracleReaches(tool, input, setup.ws, setup.homes[mode])) {
            if (mode === "unconfined") unreached.push(what);
            continue;
          }
          if (cliHomeVerdict(rule, setup.ws, tool, input, ENV) === false) missed.push(what);
        }
      }
    }
    expect(unreached).toEqual([]);
    expect(missed).toEqual([]);
  });

  test("a Windows path that stays out of every home is allowed, rooted or not, from either drive", async () => {
    const wrong: string[] = [];
    for (const [setup, reqs] of ALLOWED) {
      for (const [mode, rule] of await rules(setup)) {
        for (const [tool, input] of reqs) {
          const what = `${setup.name}, ${mode}: ${tool} ${JSON.stringify(input)}`;
          if (oracleReaches(tool, input, setup.ws, setup.homes.unconfined)) wrong.push(`oracle: ${what}`);
          const v = cliHomeVerdict(rule, setup.ws, tool, input, ENV);
          if (v !== false) wrong.push(`${v}: ${what}`);
        }
      }
    }
    expect(wrong).toEqual([]);
  });

  test("the oracle resolves a pattern whole, as `P` does: the `/x/` shorthand is a drive, `\\x\\` a folder", () => {
    expect(globFrom("\\d\\docs\\*.txt", WS_C)).toBe("C:\\d\\docs");
    expect(globFrom("/d/*.txt", WS_C)).toBe("D:\\");
    expect(globFrom("/c/d/cfg/*", WS_D)).toBe("C:\\d\\cfg");
    expect(globFrom("D:/*.txt", WS_C)).toBe("D:\\");
    expect(globFrom("/c/", WS_D)).toBe("C:\\");
    // Codex reads no shorthand: `/c/x` is on the cwd's drive.
    expect(codexOpens("/c/x", WS_D)).toBe("D:\\c\\x");
  });

  test("a rooted path is judged on the CLI cwd's drive, never on finisherd's (`D:` holds a decoy home)", () => {
    // On `D:` the decoy `\Users\u\.claude\.credentials.json` exists and is no CLI home; on `C:` it is the home.
    expect(spell("\\Users\\u\\.claude\\.credentials.json", WS_C, HOME, ENV)?.real).toBe(`${HOME}\\.claude\\.credentials.json`);
    expect(cliResolve("/", WS_C, HOME, ENV)).toBe("C:\\");
  });

  test("fail closed: a rooted path from a cwd whose drive or share cannot be told is refused", () => {
    // A `\\?\` or `\\.\` cwd (a device namespace), or a cwd with no drive: where `\x` opens is not known here.
    for (const cwd of ["\\\\?\\C:\\proj\\workspace\\S1", "\\\\.\\C:\\proj\\workspace\\S1", "\\\\?\\UNC\\srv\\share\\w", "\\proj\\workspace\\S1"]) {
      for (const raw of ["\\", "/", "\\proj\\workspace\\S1\\a.txt", "/x"]) expect(spell(raw, cwd, HOME, ENV), `${cwd} ${raw}`).toBeNull();
    }
    // A share cwd still has one: `\x` opens on that share.
    expect(cliResolve("\\x", "\\\\srv\\share\\w", HOME, ENV)).toBe("\\\\srv\\share\\x");
  });
});
