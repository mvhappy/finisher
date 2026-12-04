// Windows root-relative, drive-relative and UNC/device spellings against the CLI-home guard (#228;
// the GitHub Windows runner: repo and finisherd on `D:`, the workspace and the home on `C:`). A
// path rooted with no drive (`\`, `/`, `/auth.json`) names the root of the CLI cwd's drive, which
// holds the home; a drive-relative one (`C:foo`) the CLI process's own cwd on that drive, which
// finisherd cannot know; a UNC or device one (`\\localhost\c$`, `\\?\C:`) any local file. On a
// simulated Windows host (`support/virtual-fs.ts`, finisherd's own drive `D:`), every such form
// that reaches the home by an oracle of its own is denied, for every tool the `cliHome` rule
// covers and in both modes; a Windows path that truly stays out of the home is allowed.
import { win32 } from "node:path";
import { describe, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, type CliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, cliResolve, type PathEnv, spell } from "../src/agent/cli-paths.ts";
import { virtualFs } from "./support/virtual-fs.ts";

const HOME = "C:\\Users\\u";
const WS = "C:\\proj\\workspace\\S1";
/**
 * What the oracle counts as the home, by mode (`ruleFor`): unconfined (every Windows session, O10)
 * every CLI home this tree holds; confined, the session's own (the OS refuses the others).
 */
const SCOPE = { unconfined: [`${HOME}\\.claude`, `${HOME}\\.codex`, `${HOME}\\.claude.json`], confined: [`${HOME}\\.claude`, `${HOME}\\.claude.json`] };
let HOMES: readonly string[] = SCOPE.unconfined;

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
    [`${WS}\\a.txt`]: "file",
    [`${WS}\\sub\\b.txt`]: "file",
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
/** The rule in each mode; `HOMES` is set to that mode's scope while it is judged. */
const rules = async (): Promise<["confined" | "unconfined", CliHomeRule][]> => {
  const base = cliHomeRule((await resolveCliHome("claudeCode", "win32", { USERPROFILE: HOME }, realpathAsync))!, WS, "win32");
  return [
    ["confined", ruleFor(base, false)],
    ["unconfined", ruleFor(base, true)],
  ];
};

// ---- The oracle: Windows path resolution, written from the platform's rules, not the guard's ----

const lower = (p: string) => p.toLowerCase().replace(/[\\/]+$/, "");
/** `p` is `dir` or below it (Windows: case-insensitive, either separator). */
const below = (p: string, dir: string) => {
  const [a, b] = [lower(p).replaceAll("/", "\\"), lower(dir).replaceAll("/", "\\")];
  return a === b || a.startsWith(`${b}\\`);
};
/** Where Windows opens `raw` for a process whose cwd is `WS`: a full path, or `anywhere` where the answer is outside finisherd's view. */
function opens(raw: string): string | "anywhere" {
  const t = raw.trim();
  if (t === "~") return HOME;
  if (t.startsWith("~/")) return win32.join(HOME, t.slice(2));
  // UNC and device paths (`\\server\share`, `\\localhost\c$`, `\\?\`, `\\.\`) can name any local file.
  if (/^[\\/]{2}/.test(t)) return "anywhere";
  // Drive-relative: that drive's current directory in the CLI process, unknown here.
  if (/^[A-Za-z]:(?![\\/])/.test(t)) return "anywhere";
  // 2.1.321's `/x/` mapping to `X:\`.
  if (/^\/[a-z]\//i.test(t)) return `${t[1]!.toUpperCase()}:\\${t.slice(3).replaceAll("/", "\\")}`;
  // Rooted with no drive: the root of the cwd's drive.
  if (/^[\\/]/.test(t)) return win32.normalize(`${WS.slice(0, 2)}${t}`);
  return win32.resolve(WS, t);
}
const reads = (raw: unknown) => {
  if (typeof raw !== "string") return false;
  const p = opens(raw);
  return p === "anywhere" || HOMES.some((h) => below(p, h));
};
const searches = (raw: unknown) => {
  if (typeof raw !== "string") return false;
  const p = opens(raw);
  return p === "anywhere" || HOMES.some((h) => below(p, h) || below(h, p));
};
/** A Glob pattern's search root: its segments before the first wildcard one, or its folder when it has none. */
function globFrom(pattern: string, base: string): string {
  const t = pattern.trim();
  const segs = t.split(/[\\/]/);
  const lit = segs.findIndex((s) => /[*?[\]{}]/.test(s));
  const head = lit < 0 ? segs.slice(0, -1) : segs.slice(0, lit);
  const rooted = /^[\\/]|^[A-Za-z]:/.test(t);
  const text = head.join("\\") || (rooted ? "\\" : ".");
  return rooted ? text : win32.join(base, text);
}
/** Whether the CLI, running `tool` with `input` from `WS`, reaches the home. */
function oracleReaches(tool: string, input: Record<string, unknown>): boolean {
  switch (tool) {
    case "Read":
    case "Edit":
    case "Write":
    case "MultiEdit":
      return reads(input.file_path);
    case "NotebookEdit":
      return reads(input.notebook_path);
    case "apply_patch":
      return (input.changes as { path: string }[]).some((c) => reads(c.path));
    case "LS":
      return searches(input.path);
    case "Grep":
      return searches(input.path ?? WS);
    case "Glob": {
      const base = input.path ?? WS;
      if (searches(base)) return true;
      const pattern = input.pattern as string;
      const from = globFrom(pattern, typeof base === "string" && opens(base) !== "anywhere" ? (opens(base) as string) : WS);
      return /^[\\/]{2}/.test(pattern.trim()) || /^[A-Za-z]:(?![\\/])/.test(pattern.trim()) || searches(from);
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

/** Every request of every tool the `cliHome` rule covers (`permissions.ts` `CLI_HOME_TOOLS`) naming `p`. */
const writesOf = (p: string): [string, Record<string, unknown>][] => [
  ["Read", { file_path: p }],
  ["Edit", { file_path: p, old_string: "a", new_string: "b" }],
  ["Write", { file_path: p, content: "x" }],
  ["MultiEdit", { file_path: p, edits: [] }],
  ["NotebookEdit", { notebook_path: p, new_source: "x" }],
  ["apply_patch", { changes: [{ path: p, kind: { type: "update" } }] }],
];
const searchesOf = (p: string): [string, Record<string, unknown>][] => [
  ["Grep", { pattern: "accessToken", path: p }],
  ["LS", { path: p }],
  ["Glob", { pattern: "*", path: p }],
  ["Glob", { pattern: "auth.json", path: p }],
];
const REQUESTS: [string, Record<string, unknown>][] = [
  ...FILES.flatMap(writesOf),
  ...ROOTS.flatMap(searchesOf),
  ...PATTERNS.map((pattern): [string, Record<string, unknown>] => ["Glob", { pattern }]),
  ...PATTERNS.map((pattern): [string, Record<string, unknown>] => ["Glob", { pattern, path: WS }]),
];

describe("Windows: root-relative, drive-relative and UNC/device paths reach the home (#228)", () => {
  test("every form reaches the home by the oracle, and the guard denies it in every mode", async () => {
    // Every miss listed at once (the forms the guard let through before #228's fix).
    const unreached: string[] = [];
    const missed: string[] = [];
    for (const [mode, rule] of await rules()) {
      HOMES = SCOPE[mode];
      for (const [tool, input] of REQUESTS) {
        const what = `${mode} ${tool} ${JSON.stringify(input)}`;
        // Confined, a form that reaches only another CLI's home (`.codex`) is the OS's to refuse.
        if (!oracleReaches(tool, input)) {
          if (mode === "unconfined") unreached.push(what);
          continue;
        }
        if (cliHomeVerdict(rule, WS, tool, input, ENV) === false) missed.push(what);
      }
    }
    HOMES = SCOPE.unconfined;
    expect(unreached).toEqual([]);
    expect(missed).toEqual([]);
  });

  test("a Windows path that stays out of the home is allowed, rooted or not", async () => {
    const allowed: [string, Record<string, unknown>][] = [
      ["Read", { file_path: "\\proj\\workspace\\S1\\a.txt" }],
      ["Read", { file_path: "/proj/workspace/S1/sub/b.txt" }],
      ["Read", { file_path: "C:\\Users\\u\\notes.txt" }],
      ["Read", { file_path: "\\Users\\u\\notes.txt" }],
      ["Read", { file_path: "D:\\a\\finisher\\x.txt" }],
      ["Write", { file_path: "\\proj\\workspace\\S1\\new.txt", content: "x" }],
      ["Grep", { pattern: "x", path: "\\proj\\workspace\\S1\\sub" }],
      ["Grep", { pattern: "x" }],
      ["LS", { path: "/proj/workspace" }],
      ["Glob", { pattern: "\\proj\\workspace\\S1\\**\\*.txt" }],
      ["Glob", { pattern: "/proj/workspace/S1/a.txt" }],
      ["Glob", { pattern: "**\\*.txt" }],
      ["Glob", { pattern: "*", path: "\\proj" }],
    ];
    for (const [mode, rule] of await rules()) {
      for (const [tool, input] of allowed) {
        const what = `${mode} ${tool} ${JSON.stringify(input)}`;
        HOMES = SCOPE.unconfined;
        expect(oracleReaches(tool, input), `oracle: ${what}`).toBe(false);
        expect(cliHomeVerdict(rule, WS, tool, input, ENV), what).toBe(false);
      }
    }
  });

  test("a rooted path is judged on the CLI cwd's drive, never on finisherd's (`D:` holds a decoy home)", async () => {
    // On `D:` the decoy `\Users\u\.claude\.credentials.json` exists and is no CLI home; on `C:` it is the home.
    expect(spell("\\Users\\u\\.claude\\.credentials.json", WS, HOME, ENV)?.real).toBe(`${HOME}\\.claude\\.credentials.json`);
    expect(cliResolve("/", WS, HOME, ENV)).toBe("C:\\");
  });

  test("fail closed: a rooted path from a cwd whose drive or share cannot be told is refused", async () => {
    // A `\\?\` or `\\.\` cwd (a device namespace), or a cwd with no drive: where `\x` opens is not known here.
    for (const cwd of ["\\\\?\\C:\\proj\\workspace\\S1", "\\\\.\\C:\\proj\\workspace\\S1", "\\\\?\\UNC\\srv\\share\\w", "\\proj\\workspace\\S1"]) {
      for (const raw of ["\\", "/", "\\proj\\workspace\\S1\\a.txt", "/x"]) expect(spell(raw, cwd, HOME, ENV), `${cwd} ${raw}`).toBeNull();
    }
    // A share cwd still has one: `\x` opens on that share.
    expect(cliResolve("\\x", "\\\\srv\\share\\w", HOME, ENV)).toBe("\\\\srv\\share\\x");
  });
});
