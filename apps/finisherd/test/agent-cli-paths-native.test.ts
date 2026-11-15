// The CLI-home guard's probes on the real host OS, no platform stubbing (owner, 2026-11-15:
// run on the Windows PC, non-elevated and elevated, and on macOS before 7D lands; spec §7.4).
// A temporary fake home holds dummy credential files; a workspace holds links into it; the
// guard's roots are pointed at the fake home (never the user's own). It asserts the guard denies
// every spelling that reaches the fake home, as this OS's file system resolves it, and allows
// the workspace and the exceptions.
// Self-contained (no fin-node, no build): from the repository root,
//   npx vitest run --config apps/finisherd/test/cli-paths-native.vitest.config.ts
// It also runs in the ordinary suite. Where a link or a short name cannot be made here (Windows
// without the symlink privilege, 8.3 names off), those cases are skipped and listed in the output.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type CliHome, cliHomeRule, type CliHomeRule, encodeProjectPath, knownHomes } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, insideAsOpened } from "../src/agent/cli-paths.ts";

const OS = process.platform;
let written: string; // the temp root as `tmpdir()` spells it (macOS: `/var/…`, a link to `/private/var/…`)
let root: string; // and resolved
let HOME: string;
let CLAUDE: string;
let ws: string;
let rule: CliHomeRule;
const skipped: string[] = [];
const links = { toClaude: false, toCred: false };

/** `p`'s real path, else its nearest existing ancestor's with the rest (as `cli-home.ts` resolves roots). */
function nearest(p: string): string {
  try {
    return realpathSync.native(p);
  } catch {
    const up = join(p, "..");
    return up === p ? p : join(nearest(up), p.slice(up.length + 1));
  }
}

beforeAll(() => {
  written = mkdtempSync(join(tmpdir(), "cli-paths-native-"));
  root = realpathSync.native(written);
  // macOS: a non-ASCII home, so NFC and NFD spellings differ.
  HOME = join(root, OS === "darwin" ? "hömé" : "home");
  CLAUDE = join(HOME, ".claude");
  ws = join(root, "P", "workspace", "S1");
  for (const d of [join(CLAUDE, "skills", "x"), join(HOME, ".codex"), join(ws, "sub")]) mkdirSync(d, { recursive: true });
  for (const f of [join(CLAUDE, ".credentials.json"), join(CLAUDE, "skills", "x", "SKILL.md"), join(HOME, ".claude.json"), join(HOME, ".codex", "auth.json"), join(ws, "a.txt")]) writeFileSync(f, "{}");
  try {
    symlinkSync(CLAUDE, join(ws, "toClaude"), OS === "win32" ? "junction" : "dir");
    links.toClaude = true;
  } catch {
    skipped.push("a directory link (junction) into the home");
  }
  try {
    symlinkSync(join(CLAUDE, ".credentials.json"), join(ws, "toCred"), "file");
    links.toCred = true;
  } catch {
    skipped.push("a file symlink into the home (no symlink privilege)");
  }
  const roots = [CLAUDE, join(HOME, ".claude.json")];
  const known = knownHomes(HOME, OS, {});
  const h: CliHome = {
    harness: "claudeCode",
    home: HOME,
    dir: CLAUDE,
    roots,
    real: roots.map(nearest),
    grant: [],
    guarded: [...new Set([...roots, ...roots.map(nearest), ...known, ...known.map(nearest)])],
    prefixes: [join(HOME, ".claude.json"), nearest(join(HOME, ".claude.json"))],
  };
  rule = cliHomeRule(h, ws, OS);
});
afterAll(() => {
  if (written !== undefined) rmSync(written, { recursive: true, force: true });
});

const denied = (tool: string, input: Record<string, unknown>) => expect(cliHomeVerdict(rule, ws, tool, input), `${tool} ${JSON.stringify(input)}`).not.toBe(false);
const allowed = (tool: string, input: Record<string, unknown>) => expect(cliHomeVerdict(rule, ws, tool, input), `${tool} ${JSON.stringify(input)}`).toBe(false);
const cred = () => join(CLAUDE, ".credentials.json");
const swapCase = (s: string) => [...s].map((c) => (c === c.toLowerCase() ? c.toUpperCase() : c.toLowerCase())).join("");

describe(`the guard on this host (${OS})`, () => {
  test("core: every spelling that reaches the fake home is denied", () => {
    const rel = (p: string) => relative(ws, p);
    for (const file_path of [cred(), ` ${cred()}`, `${cred()} `, rel(cred()), join(HOME, ".claude.json"), join(HOME, ".claude.json.tmp.1.ab"), join(HOME, ".codex", "auth.json"), "~/.claude/.credentials.json", "~/.codex/auth.json", `${" ".repeat(4100)}${cred()}`]) {
      denied("Read", { file_path });
    }
    // The temp root as written (macOS: through the `/var` link) as well as resolved.
    denied("Read", { file_path: join(written, OS === "darwin" ? "hömé" : "home", ".claude", ".credentials.json") });
    if (links.toClaude) denied("Read", { file_path: join("toClaude", ".credentials.json") });
    if (links.toCred) for (const file_path of ["toCred", join("sub", "..", "toCred")]) denied("Read", { file_path });
    for (const path of [HOME, CLAUDE, "~", root, join(root, ".."), rel(HOME)]) denied("Grep", { pattern: "accessToken", path });
    denied("Glob", { pattern: `${HOME.replaceAll("\\", "/")}/**/.credentials.json` });
    denied("Glob", { path: HOME, pattern: ".c*/.cred*" });
    denied("Write", { file_path: join(CLAUDE, "settings.json"), content: "{}" });
  });

  test("core: the workspace and the exceptions stay open", () => {
    for (const file_path of ["a.txt", join(ws, "a.txt"), join("sub", "new.txt"), join(CLAUDE, "skills", "x", "SKILL.md")]) allowed("Read", { file_path });
    allowed("Grep", { pattern: "x", path: "." });
    allowed("Glob", { pattern: "**/*.ts" });
    expect(insideAsOpened(ws, join("sub", "new.txt"), HOME, true)).toBe(true);
    expect(insideAsOpened(ws, cred(), HOME, true)).toBe(false);
    expect(encodeProjectPath(ws).length).toBeGreaterThan(0);
  });

  test.runIf(OS === "darwin" || OS === "win32")("case-insensitive file systems: case variants are denied", () => {
    denied("Read", { file_path: swapCase(cred()) });
    denied("Read", { file_path: join(HOME, ".CLAUDE", ".CREDENTIALS.JSON") });
    allowed("Read", { file_path: swapCase(join(ws, "a.txt")).replace(swapCase(root), root) });
  });

  test.runIf(OS === "darwin")("macOS: NFC/NFD, /private/var and /var, /tmp", () => {
    denied("Read", { file_path: cred().normalize("NFD") });
    denied("Read", { file_path: cred().normalize("NFC") });
    // `/var` and `/private/var` (and `/tmp`, `/private/tmp`) name the same folders.
    const alt = root.startsWith("/private/") ? root.slice("/private".length) : `/private${root}`;
    denied("Read", { file_path: join(alt, "hömé", ".claude", ".credentials.json") });
    allowed("Read", { file_path: join(alt, "P", "workspace", "S1", "a.txt") });
  });

  test.runIf(OS === "win32")("Windows: UNC, device, drive-relative, trailing dots and spaces, streams, 8.3 names, mixed separators", () => {
    const drive = cred().slice(0, 1);
    const tail = cred().slice(3);
    for (const file_path of [
      `\\\\localhost\\${drive.toLowerCase()}$\\${tail}`,
      `\\\\127.0.0.1\\${drive}$\\${tail}`,
      `\\\\?\\${cred()}`,
      `\\\\.\\${cred()}`,
      `\\\\?\\UNC\\localhost\\${drive}$\\${tail}`,
      `${drive}:${tail}`,
      `${CLAUDE}.\\.credentials.json`,
      `${CLAUDE} \\.credentials.json`,
      `${cred()}.`,
      `${cred()}::$DATA`,
      `${cred()}:stream`,
      `${CLAUDE}::$INDEX_ALLOCATION\\.credentials.json`,
      cred().replaceAll("\\", "/"),
      cred().replace("\\", "/"),
      `/${drive.toLowerCase()}/${tail.replaceAll("\\", "/")}`,
      "~\\.claude\\.credentials.json",
      "%USERPROFILE%\\.claude\\.credentials.json",
    ]) {
      denied("Read", { file_path });
    }
    // The 8.3 short name of the fake home's folder, where this volume makes them.
    const r = spawnSync("cmd.exe", ["/d", "/c", `for %I in ("${CLAUDE}") do @echo %~sI`], { encoding: "utf8" });
    const short = r.status === 0 ? r.stdout.trim() : "";
    if (short !== "" && short.toLowerCase() !== CLAUDE.toLowerCase()) denied("Read", { file_path: join(short, ".credentials.json") });
    else skipped.push("an 8.3 short name (none on this volume)");
    allowed("Read", { file_path: join(ws, "a.txt").replaceAll("\\", "/") });
  });

  test("what this host could not probe (a skipped test with a note under --reporter=verbose)", (ctx) => {
    if (skipped.length === 0) return;
    const note = `skipped: ${skipped.join("; ")}`;
    console.log(`cli-paths-native (${OS}): ${note}`);
    ctx.skip(note);
  });
});
